//! Knockout bracket definitions and resolution.
//!
//! A [`Bracket`] describes the shape of a knockout stage: which match feeds
//! which later match, and which qualification slot or fixed team fills each
//! place. It does not own group tables or results.
//!
//! Resolution combines three pieces:
//!
//! * the [`Bracket`] definition;
//! * [`SlotAssignments`], mapping [`SlotId`] values to teams;
//! * [`BracketResults`], mapping already-played bracket matches to winners and
//!   losers.
//!
//! [`Bracket::resolve`] returns the fixtures whose participants are known and
//! leaves the rest unresolved. Missing slots and missing results are not
//! errors; they simply mean the match cannot be resolved yet. Structural
//! problems such as duplicate IDs, unknown references, dependency cycles or
//! the same team on both sides are reported as [`BracketError`].
//!
//! A [`BracketMatch`] represents one tie. Single-match ties use a normal
//! [`BracketOutcome`]. Two-legged ties are configured with [`LegFormat`]:
//! [`BracketFixture::to_legs`] builds the home and away matches, and
//! [`BracketResults::record_legs`] decides the winner by aggregate score, then
//! away goals when enabled, then a shoot-out, and stores a normal
//! [`BracketOutcome`] so later rounds resolve unchanged.
//!
//! # Example
//!
//! ```
//! use football_model::bracket::{
//!     Bracket, BracketMatch, BracketResults, Participant, SlotAssignments,
//! };
//! use football_model::Team;
//!
//! let mut bracket = Bracket::new();
//! bracket
//!     .add_match(
//!         BracketMatch::new("SF1", Participant::slot("A1"), Participant::slot("B2"))
//!             .with_stage("Semi-final"),
//!     )
//!     .add_match(
//!         BracketMatch::new("SF2", Participant::slot("C1"), Participant::slot("D2"))
//!             .with_stage("Semi-final"),
//!     )
//!     .add_match(
//!         BracketMatch::new(
//!             "FINAL",
//!             Participant::winner("SF1"),
//!             Participant::winner("SF2"),
//!         )
//!         .with_stage("Final"),
//!     );
//!
//! let slots = SlotAssignments::new()
//!     .with_slot("A1", Team::new("GER", "Germany"))
//!     .with_slot("B2", Team::new("FRA", "France"))
//!     .with_slot("C1", Team::new("ESP", "Spain"))
//!     .with_slot("D2", Team::new("ITA", "Italy"));
//!
//! let mut results = BracketResults::new();
//! let resolution = bracket.resolve(&slots, &results).unwrap();
//! assert_eq!(resolution.fixtures().len(), 2);
//! assert_eq!(resolution.unresolved().len(), 1);
//!
//! for fixture in resolution.fixtures() {
//!     results
//!         .record(fixture.id(), &fixture.to_match(None).with_score(1, 0))
//!         .unwrap();
//! }
//!
//! let resolution = bracket.resolve(&slots, &results).unwrap();
//! assert!(resolution.is_complete());
//! assert_eq!(resolution.fixtures().len(), 3);
//! ```

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt;

use crate::fixture::{Match, MatchDate, MatchResult};
use crate::qualification::SlotId;
use crate::team::{SharedTeam, Team};

/// A stable identifier for a match in a bracket.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BracketMatchId(String);

impl BracketMatchId {
    /// Creates a bracket match ID.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The ID as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BracketMatchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for BracketMatchId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<&str> for BracketMatchId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

impl From<String> for BracketMatchId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

impl From<&BracketMatchId> for BracketMatchId {
    fn from(id: &BracketMatchId) -> Self {
        id.clone()
    }
}

impl PartialEq<str> for BracketMatchId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for BracketMatchId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// One side of a bracket match.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Participant {
    /// A qualification slot such as `A1` or `BEST-3-1`.
    Slot(SlotId),
    /// The winner of another bracket match.
    Winner(BracketMatchId),
    /// The loser of another bracket match.
    Loser(BracketMatchId),
    /// A team that is already known, for example a bye or a pre-qualified team.
    Team(SharedTeam),
}

impl Participant {
    /// A participant filled from a qualification slot.
    pub fn slot(id: impl Into<SlotId>) -> Self {
        Self::Slot(id.into())
    }

    /// The winner of another bracket match.
    pub fn winner(id: impl Into<BracketMatchId>) -> Self {
        Self::Winner(id.into())
    }

    /// The loser of another bracket match.
    pub fn loser(id: impl Into<BracketMatchId>) -> Self {
        Self::Loser(id.into())
    }

    /// A fixed team.
    pub fn team(team: impl Into<SharedTeam>) -> Self {
        Self::Team(team.into())
    }
}

/// Which side hosts the first leg of a two-legged tie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirstLegHost {
    /// The bracket match's home participant hosts the first leg.
    Home,
    /// The bracket match's away participant hosts the first leg.
    Away,
}

/// How a knockout tie is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LegFormat {
    /// A single match decides the tie.
    Single,
    /// Two legs decide the tie: aggregate score, then away goals when enabled,
    /// then a penalty shoot-out.
    TwoLegged {
        /// Which side hosts the first leg.
        first_leg_host: FirstLegHost,
        /// Whether the away-goals rule breaks a level aggregate score.
        away_goals: bool,
    },
}

impl LegFormat {
    /// A two-legged tie with the home side hosting first and no away-goals rule.
    pub fn two_legged() -> Self {
        Self::TwoLegged {
            first_leg_host: FirstLegHost::Home,
            away_goals: false,
        }
    }

    /// Returns a copy with the away-goals rule enabled or disabled.
    pub fn with_away_goals(mut self, enabled: bool) -> Self {
        if let Self::TwoLegged { away_goals, .. } = &mut self {
            *away_goals = enabled;
        }
        self
    }

    /// Returns a copy with the specified first-leg host.
    pub fn with_first_leg_host(mut self, host: FirstLegHost) -> Self {
        if let Self::TwoLegged { first_leg_host, .. } = &mut self {
            *first_leg_host = host;
        }
        self
    }
}

/// A specific leg of a two-legged tie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LegIndex {
    /// The first leg.
    First,
    /// The second leg.
    Second,
}

impl fmt::Display for LegIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::First => f.write_str("first"),
            Self::Second => f.write_str("second"),
        }
    }
}

/// How a two-legged tie was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TieDecision {
    /// The aggregate score decided the tie: `(home goals, away goals)`.
    Aggregate(u16, u16),
    /// Away goals broke a level aggregate: `(home away goals, away away goals)`.
    AwayGoals(u8, u8),
    /// A shoot-out broke a level tie: `(home penalties, away penalties)`.
    Penalties(u8, u8),
}

/// The two played legs of a two-legged tie and its decision.
#[derive(Debug, Clone)]
pub struct TieLegs {
    first: Match,
    second: Match,
    decision: TieDecision,
}

impl TieLegs {
    /// The first leg.
    pub fn first(&self) -> &Match {
        &self.first
    }

    /// The second leg.
    pub fn second(&self) -> &Match {
        &self.second
    }

    /// How the tie was decided.
    pub fn decision(&self) -> TieDecision {
        self.decision
    }
}

/// A single tie in a knockout bracket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketMatch {
    id: BracketMatchId,
    stage: Option<String>,
    home: Participant,
    away: Participant,
    leg_format: LegFormat,
}

impl BracketMatch {
    /// Creates a bracket match from two participants.
    pub fn new(id: impl Into<BracketMatchId>, home: Participant, away: Participant) -> Self {
        Self {
            id: id.into(),
            stage: None,
            home,
            away,
            leg_format: LegFormat::Single,
        }
    }

    /// Adds a stage or round label, such as `Semi-final`.
    pub fn with_stage(mut self, stage: impl Into<String>) -> Self {
        self.stage = Some(stage.into());
        self
    }

    /// The bracket match ID.
    pub fn id(&self) -> &BracketMatchId {
        &self.id
    }

    /// The optional stage or round label.
    pub fn stage(&self) -> Option<&str> {
        self.stage.as_deref()
    }

    /// The home participant.
    pub fn home(&self) -> &Participant {
        &self.home
    }

    /// The away participant.
    pub fn away(&self) -> &Participant {
        &self.away
    }

    /// Sets the tie format, for example a two-legged tie with away goals.
    pub fn with_leg_format(mut self, format: LegFormat) -> Self {
        self.leg_format = format;
        self
    }

    /// Marks the tie as two-legged with the home side hosting first.
    pub fn with_two_legs(mut self) -> Self {
        self.leg_format = LegFormat::two_legged();
        self
    }

    /// How this tie is played.
    pub fn leg_format(&self) -> LegFormat {
        self.leg_format
    }

    /// Whether this tie is decided over two legs.
    pub fn is_two_legged(&self) -> bool {
        matches!(self.leg_format, LegFormat::TwoLegged { .. })
    }
}

/// A knockout bracket definition.
///
/// Matches are stored in insertion order. They may reference earlier or later
/// matches through [`Participant::Winner`] and [`Participant::Loser`]; the
/// dependency graph must be acyclic.
#[derive(Debug, Clone, Default)]
pub struct Bracket {
    matches: Vec<BracketMatch>,
}

impl Bracket {
    /// Creates an empty bracket.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a match and returns the updated bracket for builder-style use.
    pub fn add_match(&mut self, bracket_match: BracketMatch) -> &mut Self {
        self.matches.push(bracket_match);
        self
    }

    /// Adds a match and returns the updated bracket.
    pub fn with_match(mut self, bracket_match: BracketMatch) -> Self {
        self.matches.push(bracket_match);
        self
    }

    /// All matches in insertion order.
    pub fn matches(&self) -> &[BracketMatch] {
        &self.matches
    }

    /// Looks up a match by ID.
    pub fn match_by_id(&self, id: &str) -> Option<&BracketMatch> {
        self.matches
            .iter()
            .find(|bracket_match| bracket_match.id().as_str() == id)
    }

    /// The number of matches in the bracket.
    pub fn len(&self) -> usize {
        self.matches.len()
    }

    /// Whether the bracket contains no matches.
    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    /// Resolves the fixtures whose participants are currently known.
    ///
    /// A match is left unresolved when one of its slots is missing or when it
    /// depends on a match result that has not been recorded yet. The returned
    /// [`BracketResolution`] lists both the resolved fixtures and the IDs of
    /// the matches that could not be resolved.
    pub fn resolve(
        &self,
        slots: &SlotAssignments,
        results: &BracketResults,
    ) -> Result<BracketResolution, BracketError> {
        self.validate()?;

        let mut fixtures = Vec::new();
        let mut unresolved = Vec::new();

        for bracket_match in &self.matches {
            let home = resolve_participant(bracket_match.home(), slots, results);
            let away = resolve_participant(bracket_match.away(), slots, results);

            match (home, away) {
                (Some(home), Some(away)) => {
                    if home.id() == away.id() {
                        return Err(BracketError::SameTeam {
                            match_id: bracket_match.id().clone(),
                            team_id: home.id().to_owned(),
                        });
                    }

                    fixtures.push(BracketFixture {
                        id: bracket_match.id().clone(),
                        stage: bracket_match.stage().map(str::to_owned),
                        home,
                        away,
                        leg_format: bracket_match.leg_format(),
                    });
                }
                _ => unresolved.push(bracket_match.id().clone()),
            }
        }

        Ok(BracketResolution {
            fixtures,
            unresolved,
        })
    }

    /// Rebuilds recorded outcomes from per-match score and penalty maps.
    ///
    /// Matches are processed in bracket order, so a later round only gets a
    /// result once its participants are known. Unplayed matches, draws without
    /// a shoot-out and ties whose participants cannot be resolved are skipped.
    /// Only structural bracket errors are returned.
    pub fn resolve_results(
        &self,
        slots: &SlotAssignments,
        scores: &HashMap<String, Option<(u8, u8)>>,
        penalties: &HashMap<String, Option<(u8, u8)>>,
    ) -> Result<BracketResults, BracketError> {
        let mut results = BracketResults::new();

        for definition in &self.matches {
            let id = definition.id().as_str();
            let Some(Some(score)) = scores.get(id) else {
                continue;
            };
            let Ok(resolution) = self.resolve(slots, &results) else {
                continue;
            };
            let Some(fixture) = resolution
                .fixtures()
                .iter()
                .find(|fixture| fixture.id().as_str() == id)
            else {
                continue;
            };

            let mut played = Match::played(
                None,
                fixture.home_shared().clone(),
                fixture.away_shared().clone(),
                score.0,
                score.1,
            );
            if let Some(pens) = penalties.get(id).copied().flatten() {
                played = played.with_penalties(pens.0, pens.1);
            }
            if let Some(outcome) = BracketOutcome::from_match(&played) {
                results.insert(id, outcome);
            }
        }

        Ok(results)
    }

    fn validate(&self) -> Result<(), BracketError> {
        let mut ids = HashSet::new();

        for bracket_match in &self.matches {
            if !ids.insert(bracket_match.id().clone()) {
                return Err(BracketError::DuplicateMatchId(bracket_match.id().clone()));
            }
        }

        for bracket_match in &self.matches {
            for participant in [bracket_match.home(), bracket_match.away()] {
                if let Participant::Winner(id) | Participant::Loser(id) = participant
                    && !ids.contains(id)
                {
                    return Err(BracketError::UnknownMatch(id.clone()));
                }
            }
        }

        let mut visiting = HashSet::new();
        let mut visited = HashSet::new();
        for bracket_match in &self.matches {
            self.visit(bracket_match.id(), &mut visiting, &mut visited)?;
        }

        Ok(())
    }

    fn visit(
        &self,
        id: &BracketMatchId,
        visiting: &mut HashSet<BracketMatchId>,
        visited: &mut HashSet<BracketMatchId>,
    ) -> Result<(), BracketError> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.clone()) {
            return Err(BracketError::CyclicDependency(id.clone()));
        }

        let bracket_match = self
            .match_by_id(id.as_str())
            .expect("validated bracket match IDs must exist");

        for participant in [bracket_match.home(), bracket_match.away()] {
            if let Participant::Winner(dependency) | Participant::Loser(dependency) = participant {
                self.visit(dependency, visiting, visited)?;
            }
        }

        visiting.remove(id);
        visited.insert(id.clone());
        Ok(())
    }
}

fn resolve_participant(
    participant: &Participant,
    slots: &SlotAssignments,
    results: &BracketResults,
) -> Option<SharedTeam> {
    match participant {
        Participant::Slot(slot) => slots.get(slot).cloned(),
        Participant::Winner(id) => results
            .get(id)
            .map(|outcome| outcome.winner_shared().clone()),
        Participant::Loser(id) => results
            .get(id)
            .map(|outcome| outcome.loser_shared().clone()),
        Participant::Team(team) => Some(team.clone()),
    }
}

/// The teams assigned to qualification slots.
#[derive(Debug, Clone, Default)]
pub struct SlotAssignments {
    teams: HashMap<SlotId, SharedTeam>,
}

impl SlotAssignments {
    /// Creates an empty assignment set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Assigns a team to a slot, returning the previous team if any.
    pub fn insert(
        &mut self,
        slot: impl Into<SlotId>,
        team: impl Into<SharedTeam>,
    ) -> Option<SharedTeam> {
        self.teams.insert(slot.into(), team.into())
    }

    /// Assigns a team to a slot and returns the updated set.
    pub fn with_slot(mut self, slot: impl Into<SlotId>, team: impl Into<SharedTeam>) -> Self {
        self.insert(slot, team);
        self
    }

    /// The team assigned to a slot, if any.
    pub fn get(&self, slot: &SlotId) -> Option<&SharedTeam> {
        self.teams.get(slot)
    }

    /// Whether a slot has an assigned team.
    pub fn contains(&self, slot: &SlotId) -> bool {
        self.teams.contains_key(slot)
    }

    /// The number of assigned slots.
    pub fn len(&self) -> usize {
        self.teams.len()
    }

    /// Whether no slots are assigned.
    pub fn is_empty(&self) -> bool {
        self.teams.is_empty()
    }
}

/// Maps qualified entrants to bracket slots.
///
/// An entrant's identity is any stable key the caller chooses: a group (for
/// example `"B"`), a team id, a seed, or a playoff-pairing id. This is a
/// generic mechanism: the competition-specific rule that decides which entrant
/// enters which slot — a published table, a draw, or a seeding rule — belongs
/// in the calling application.
#[derive(Debug, Clone, Default)]
pub struct SlotAllocation {
    mapping: HashMap<String, SlotId>,
}

impl SlotAllocation {
    /// Creates an empty allocation.
    pub fn new() -> Self {
        Self::default()
    }

    /// Assigns an entrant identity (for example `"B"` or a team id) to a slot
    /// (for example `"3-B"`).
    pub fn assign(&mut self, entry_id: impl Into<String>, slot: impl Into<SlotId>) -> &mut Self {
        self.mapping.insert(entry_id.into(), slot.into());
        self
    }

    /// Fills `slots` for `qualifiers`, validating the whole allocation first.
    ///
    /// `qualifiers` yields `(entry_id, team)` pairs, typically taken from
    /// [`BestThirdRules::rank_thirds`](crate::BestThirdRules::rank_thirds).
    pub fn apply<'a>(
        &self,
        qualifiers: impl IntoIterator<Item = (&'a str, &'a SharedTeam)>,
        slots: &mut SlotAssignments,
    ) -> Result<(), AllocationError> {
        let qualifiers: Vec<(&str, &SharedTeam)> = qualifiers.into_iter().collect();
        let mut targets: HashMap<SlotId, String> = HashMap::new();

        for (entry_id, _team) in &qualifiers {
            let slot = self
                .mapping
                .get(*entry_id)
                .ok_or_else(|| AllocationError::MissingMapping((*entry_id).to_owned()))?;

            if let Some(other) = targets.get(slot) {
                return Err(AllocationError::DuplicateSlot {
                    slot: slot.clone(),
                    first: other.clone(),
                    second: (*entry_id).to_owned(),
                });
            }
            targets.insert(slot.clone(), (*entry_id).to_owned());

            if let Some(existing) = slots.get(slot) {
                return Err(AllocationError::SlotOccupied {
                    slot: slot.clone(),
                    team_id: existing.id().to_owned(),
                    entry_id: (*entry_id).to_owned(),
                });
            }
        }

        for (entry_id, team) in qualifiers {
            let slot = self.mapping.get(entry_id).expect("validated above").clone();
            slots.insert(slot, team.clone());
        }
        Ok(())
    }
}

/// An error while applying a [`SlotAllocation`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllocationError {
    /// A qualified entrant has no mapping.
    MissingMapping(String),
    /// Two qualified entrants would occupy the same slot.
    DuplicateSlot {
        /// The contested slot.
        slot: SlotId,
        /// The first entrant assigned to it.
        first: String,
        /// The second entrant assigned to it.
        second: String,
    },
    /// A target slot is already filled by another team.
    SlotOccupied {
        /// The occupied slot.
        slot: SlotId,
        /// The team already in the slot.
        team_id: String,
        /// The entrant that would have used the slot.
        entry_id: String,
    },
}

impl fmt::Display for AllocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingMapping(entry) => {
                write!(f, "no bracket slot mapped for entry \"{entry}\"")
            }
            Self::DuplicateSlot {
                slot,
                first,
                second,
            } => write!(
                f,
                "slot \"{slot}\" is assigned to both \"{first}\" and \"{second}\""
            ),
            Self::SlotOccupied {
                slot,
                team_id,
                entry_id,
            } => write!(
                f,
                "slot \"{slot}\" already holds \"{team_id}\" and cannot take \"{entry_id}\""
            ),
        }
    }
}

impl Error for AllocationError {}

/// The winner and loser of a bracket match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketOutcome {
    winner: SharedTeam,
    loser: SharedTeam,
}

impl BracketOutcome {
    /// Creates an outcome from explicit winner and loser teams.
    pub fn new(winner: impl Into<SharedTeam>, loser: impl Into<SharedTeam>) -> Self {
        Self {
            winner: winner.into(),
            loser: loser.into(),
        }
    }

    /// Derives an outcome from a played match.
    ///
    /// Returns [`None`] when the match has no winner, for example a draw
    /// without a penalty shoot-out. Penalties are used when the regular-time
    /// score is level.
    pub fn from_match(fixture: &Match) -> Option<Self> {
        match fixture.result() {
            MatchResult::Winner(winner) => {
                let (winner, loser) = if winner.id() == fixture.home_team().id() {
                    (
                        fixture.home_team_shared().clone(),
                        fixture.guest_team_shared().clone(),
                    )
                } else {
                    (
                        fixture.guest_team_shared().clone(),
                        fixture.home_team_shared().clone(),
                    )
                };

                Some(Self { winner, loser })
            }
            MatchResult::Draw | MatchResult::NotPlayed => None,
        }
    }

    /// The winning team.
    pub fn winner(&self) -> &Team {
        self.winner.as_ref()
    }

    /// The losing team.
    pub fn loser(&self) -> &Team {
        self.loser.as_ref()
    }

    /// The winning team as a shared handle.
    pub fn winner_shared(&self) -> &SharedTeam {
        &self.winner
    }

    /// The losing team as a shared handle.
    pub fn loser_shared(&self) -> &SharedTeam {
        &self.loser
    }
}

/// The recorded outcomes of bracket matches.
#[derive(Debug, Clone, Default)]
pub struct BracketResults {
    outcomes: HashMap<BracketMatchId, BracketOutcome>,
    legs: HashMap<BracketMatchId, TieLegs>,
}

impl BracketResults {
    /// Creates an empty result set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an outcome, returning the previous outcome if any.
    pub fn insert(
        &mut self,
        id: impl Into<BracketMatchId>,
        outcome: BracketOutcome,
    ) -> Option<BracketOutcome> {
        self.outcomes.insert(id.into(), outcome)
    }

    /// Records the outcome of a played match.
    ///
    /// Returns [`BracketError::MatchNotPlayed`] if the match has no score and
    /// [`BracketError::MatchHasNoWinner`] if it is a draw without penalties.
    pub fn record(
        &mut self,
        id: impl Into<BracketMatchId>,
        fixture: &Match,
    ) -> Result<(), BracketError> {
        let id = id.into();

        if !fixture.is_played() {
            return Err(BracketError::MatchNotPlayed(id));
        }

        let outcome = BracketOutcome::from_match(fixture)
            .ok_or_else(|| BracketError::MatchHasNoWinner(id.clone()))?;
        self.outcomes.insert(id, outcome);
        Ok(())
    }

    /// The outcome recorded for a bracket match, if any.
    pub fn get(&self, id: &BracketMatchId) -> Option<&BracketOutcome> {
        self.outcomes.get(id)
    }

    /// Whether a result has been recorded for a bracket match.
    pub fn contains(&self, id: &BracketMatchId) -> bool {
        self.outcomes.contains_key(id)
    }

    /// The number of recorded outcomes.
    pub fn len(&self) -> usize {
        self.outcomes.len()
    }

    /// Whether no outcomes have been recorded.
    pub fn is_empty(&self) -> bool {
        self.outcomes.is_empty()
    }

    /// Records both legs of a two-legged tie and derives its outcome.
    ///
    /// The winner is decided by aggregate score, then by away goals when the
    /// format enables them, then by a penalty shoot-out on the second leg.
    /// Both legs must be played and contain exactly the tie's two teams. All
    /// validation happens before anything is written.
    pub fn record_legs(
        &mut self,
        id: impl Into<BracketMatchId>,
        fixture: &BracketFixture,
        first: Match,
        second: Match,
    ) -> Result<(), BracketError> {
        let id = id.into();
        let LegFormat::TwoLegged {
            first_leg_host,
            away_goals,
        } = fixture.leg_format()
        else {
            return Err(BracketError::LegFormatMismatch {
                match_id: id,
                expected: LegFormat::two_legged(),
                found: LegFormat::Single,
            });
        };

        for (leg_index, leg) in [(LegIndex::First, &first), (LegIndex::Second, &second)] {
            if !leg.is_played() {
                return Err(BracketError::LegNotPlayed {
                    match_id: id,
                    leg: leg_index,
                });
            }
            for team in [leg.home_team().id(), leg.guest_team().id()] {
                if team != fixture.home().id() && team != fixture.away().id() {
                    return Err(BracketError::LegTeamMismatch {
                        match_id: id,
                        leg: leg_index,
                        team_id: team.to_owned(),
                    });
                }
            }
        }

        let normalize = |leg: &Match| {
            if leg.home_team().id() == fixture.home().id() {
                leg.score().unwrap()
            } else {
                let (home, guest) = leg.score().unwrap();
                (guest, home)
            }
        };
        let (first_home, first_away) = normalize(&first);
        let (second_home, second_away) = normalize(&second);
        let aggregate_home = u16::from(first_home) + u16::from(second_home);
        let aggregate_away = u16::from(first_away) + u16::from(second_away);

        let (decision, home_wins) = if aggregate_home != aggregate_away {
            (
                TieDecision::Aggregate(aggregate_home, aggregate_away),
                aggregate_home > aggregate_away,
            )
        } else if away_goals {
            let (home_away_goals, away_away_goals) = match first_leg_host {
                FirstLegHost::Home => (second_home, first_away),
                FirstLegHost::Away => (first_home, second_away),
            };
            if home_away_goals != away_away_goals {
                (
                    TieDecision::AwayGoals(home_away_goals, away_away_goals),
                    home_away_goals > away_away_goals,
                )
            } else {
                Self::penalty_decision(&id, fixture, &first, &second)?
            }
        } else {
            Self::penalty_decision(&id, fixture, &first, &second)?
        };

        let outcome = if home_wins {
            BracketOutcome::new(fixture.home_shared().clone(), fixture.away_shared().clone())
        } else {
            BracketOutcome::new(fixture.away_shared().clone(), fixture.home_shared().clone())
        };
        self.outcomes.insert(id.clone(), outcome);
        self.legs.insert(
            id,
            TieLegs {
                first,
                second,
                decision,
            },
        );
        Ok(())
    }

    fn penalty_decision(
        id: &BracketMatchId,
        fixture: &BracketFixture,
        first: &Match,
        second: &Match,
    ) -> Result<(TieDecision, bool), BracketError> {
        if first.penalties().is_some() {
            return Err(BracketError::AmbiguousPenalties(id.clone()));
        }
        let Some(penalties) = second.penalties() else {
            return Err(BracketError::TieHasNoWinner(id.clone()));
        };
        let (home, away) = if second.home_team().id() == fixture.home().id() {
            penalties
        } else {
            (penalties.1, penalties.0)
        };
        if home == away {
            return Err(BracketError::TieHasNoWinner(id.clone()));
        }
        Ok((TieDecision::Penalties(home, away), home > away))
    }

    /// The recorded legs of a tie, if any.
    pub fn legs(&self, id: &BracketMatchId) -> Option<&TieLegs> {
        self.legs.get(id)
    }

    /// How a recorded two-legged tie was decided, if any.
    pub fn decision(&self, id: &BracketMatchId) -> Option<TieDecision> {
        self.legs.get(id).map(|legs| legs.decision)
    }

    /// Whether both legs of a tie have been recorded.
    pub fn has_legs(&self, id: &BracketMatchId) -> bool {
        self.legs.contains_key(id)
    }
}

/// A bracket match with both participants resolved to teams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketFixture {
    id: BracketMatchId,
    stage: Option<String>,
    home: SharedTeam,
    away: SharedTeam,
    leg_format: LegFormat,
}

impl BracketFixture {
    /// The bracket match ID.
    pub fn id(&self) -> &BracketMatchId {
        &self.id
    }

    /// The optional stage or round label.
    pub fn stage(&self) -> Option<&str> {
        self.stage.as_deref()
    }

    /// The home team.
    pub fn home(&self) -> &Team {
        self.home.as_ref()
    }

    /// The away team.
    pub fn away(&self) -> &Team {
        self.away.as_ref()
    }

    /// The home team as a shared handle.
    pub fn home_shared(&self) -> &SharedTeam {
        &self.home
    }

    /// The away team as a shared handle.
    pub fn away_shared(&self) -> &SharedTeam {
        &self.away
    }

    /// How this tie is played.
    pub fn leg_format(&self) -> LegFormat {
        self.leg_format
    }

    /// Converts the resolved pairing into an unplayed [`Match`].
    pub fn to_match(&self, date: Option<MatchDate>) -> Match {
        Match::unplayed(date, self.home.clone(), self.away.clone())
    }

    /// The two legs in playing order, as unplayed matches.
    ///
    /// For a single-match tie both entries use the fixture's home/away order.
    /// For a two-legged tie the first leg's venue follows the configured
    /// [`FirstLegHost`] and the second leg is reversed.
    pub fn to_legs(
        &self,
        first_date: Option<MatchDate>,
        second_date: Option<MatchDate>,
    ) -> (Match, Match) {
        match self.leg_format {
            LegFormat::Single => (
                Match::unplayed(first_date, self.home.clone(), self.away.clone()),
                Match::unplayed(second_date, self.home.clone(), self.away.clone()),
            ),
            LegFormat::TwoLegged { first_leg_host, .. } => match first_leg_host {
                FirstLegHost::Home => (
                    Match::unplayed(first_date, self.home.clone(), self.away.clone()),
                    Match::unplayed(second_date, self.away.clone(), self.home.clone()),
                ),
                FirstLegHost::Away => (
                    Match::unplayed(first_date, self.away.clone(), self.home.clone()),
                    Match::unplayed(second_date, self.home.clone(), self.away.clone()),
                ),
            },
        }
    }
}

/// The result of resolving a bracket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketResolution {
    fixtures: Vec<BracketFixture>,
    unresolved: Vec<BracketMatchId>,
}

impl BracketResolution {
    /// Fixtures whose participants are known.
    pub fn fixtures(&self) -> &[BracketFixture] {
        &self.fixtures
    }

    /// IDs of matches that cannot be resolved yet.
    pub fn unresolved(&self) -> &[BracketMatchId] {
        &self.unresolved
    }

    /// Whether every bracket match has been resolved.
    pub fn is_complete(&self) -> bool {
        self.unresolved.is_empty()
    }
}

/// An error in a bracket definition or a recorded result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BracketError {
    /// Two bracket matches use the same ID.
    DuplicateMatchId(BracketMatchId),
    /// A participant references a match that is not part of the bracket.
    UnknownMatch(BracketMatchId),
    /// A match is part of a winner/loser dependency cycle.
    CyclicDependency(BracketMatchId),
    /// Both participants resolve to the same team.
    SameTeam {
        /// The affected bracket match.
        match_id: BracketMatchId,
        /// The team that appears on both sides.
        team_id: String,
    },
    /// A result was recorded for a match that has not been played.
    MatchNotPlayed(BracketMatchId),
    /// A result was recorded for a match that has no winner.
    MatchHasNoWinner(BracketMatchId),
    /// A leg of a two-legged tie has not been played.
    LegNotPlayed {
        /// The affected bracket match.
        match_id: BracketMatchId,
        /// The missing leg.
        leg: LegIndex,
    },
    /// A leg contains a team that is not a participant of the tie.
    LegTeamMismatch {
        /// The affected bracket match.
        match_id: BracketMatchId,
        /// The leg with the unexpected team.
        leg: LegIndex,
        /// The unexpected team ID.
        team_id: String,
    },
    /// Leg results were supplied for a tie that is not two-legged.
    LegFormatMismatch {
        /// The affected bracket match.
        match_id: BracketMatchId,
        /// The format a two-legged tie needs.
        expected: LegFormat,
        /// The format configured on the bracket match.
        found: LegFormat,
    },
    /// Both legs carry a penalty shoot-out, so the shoot-out is ambiguous.
    AmbiguousPenalties(BracketMatchId),
    /// The tie is level on aggregate and away goals and has no shoot-out winner.
    TieHasNoWinner(BracketMatchId),
}

impl fmt::Display for BracketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateMatchId(id) => write!(f, "duplicate bracket match ID \"{id}\""),
            Self::UnknownMatch(id) => {
                write!(f, "bracket match \"{id}\" references an unknown match")
            }
            Self::CyclicDependency(id) => {
                write!(f, "bracket match \"{id}\" is part of a dependency cycle")
            }
            Self::SameTeam { match_id, team_id } => write!(
                f,
                "bracket match \"{match_id}\" resolves both participants to team \"{team_id}\""
            ),
            Self::MatchNotPlayed(id) => write!(f, "bracket match \"{id}\" has not been played"),
            Self::MatchHasNoWinner(id) => write!(
                f,
                "bracket match \"{id}\" has no winner (a draw needs a penalty shoot-out)"
            ),
            Self::LegNotPlayed { match_id, leg } => {
                write!(f, "bracket match \"{match_id}\" has no played {leg} leg")
            }
            Self::LegTeamMismatch {
                match_id,
                leg,
                team_id,
            } => write!(
                f,
                "the {leg} leg of bracket match \"{match_id}\" contains unexpected team \"{team_id}\""
            ),
            Self::LegFormatMismatch {
                match_id,
                expected,
                found,
            } => write!(
                f,
                "bracket match \"{match_id}\" needs {expected:?} but is configured as {found:?}"
            ),
            Self::AmbiguousPenalties(id) => write!(
                f,
                "both legs of bracket match \"{id}\" carry a penalty shoot-out"
            ),
            Self::TieHasNoWinner(id) => write!(
                f,
                "bracket match \"{id}\" is level and has no shoot-out winner"
            ),
        }
    }
}

impl Error for BracketError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: &str) -> SharedTeam {
        Team::new(id, id).into()
    }

    fn semi_final_bracket() -> Bracket {
        Bracket::new()
            .with_match(
                BracketMatch::new("SF1", Participant::slot("A1"), Participant::slot("B2"))
                    .with_stage("Semi-final"),
            )
            .with_match(
                BracketMatch::new("SF2", Participant::slot("C1"), Participant::slot("D2"))
                    .with_stage("Semi-final"),
            )
            .with_match(
                BracketMatch::new(
                    "FINAL",
                    Participant::winner("SF1"),
                    Participant::winner("SF2"),
                )
                .with_stage("Final"),
            )
    }

    fn assigned_slots() -> SlotAssignments {
        SlotAssignments::new()
            .with_slot("A1", team("A"))
            .with_slot("B2", team("B"))
            .with_slot("C1", team("C"))
            .with_slot("D2", team("D"))
    }

    #[test]
    fn resolves_slot_matches_and_leaves_later_rounds_pending() {
        let bracket = semi_final_bracket();
        let resolution = bracket
            .resolve(&assigned_slots(), &BracketResults::new())
            .unwrap();

        assert_eq!(resolution.fixtures().len(), 2);
        assert_eq!(resolution.unresolved().len(), 1);
        assert_eq!(resolution.unresolved()[0].as_str(), "FINAL");
        assert!(!resolution.is_complete());

        let first = &resolution.fixtures()[0];
        assert_eq!(first.id().as_str(), "SF1");
        assert_eq!(first.stage(), Some("Semi-final"));
        assert_eq!(first.home().id(), "A");
        assert_eq!(first.away().id(), "B");
    }

    #[test]
    fn resolves_later_rounds_from_recorded_results() {
        let bracket = semi_final_bracket();
        let slots = assigned_slots();
        let mut results = BracketResults::new();
        results.insert("SF1", BracketOutcome::new(team("A"), team("B")));
        results.insert("SF2", BracketOutcome::new(team("C"), team("D")));

        let resolution = bracket.resolve(&slots, &results).unwrap();

        assert!(resolution.is_complete());
        assert_eq!(resolution.fixtures().len(), 3);

        let final_fixture = resolution
            .fixtures()
            .iter()
            .find(|fixture| fixture.id().as_str() == "FINAL")
            .unwrap();
        assert_eq!(final_fixture.home().id(), "A");
        assert_eq!(final_fixture.away().id(), "C");
    }

    #[test]
    fn supports_loser_participants() {
        let bracket = semi_final_bracket().with_match(
            BracketMatch::new(
                "THIRD",
                Participant::loser("SF1"),
                Participant::loser("SF2"),
            )
            .with_stage("Third place"),
        );
        let mut results = BracketResults::new();
        results.insert("SF1", BracketOutcome::new(team("A"), team("B")));
        results.insert("SF2", BracketOutcome::new(team("C"), team("D")));

        let resolution = bracket.resolve(&assigned_slots(), &results).unwrap();
        let third = resolution
            .fixtures()
            .iter()
            .find(|fixture| fixture.id().as_str() == "THIRD")
            .unwrap();

        assert_eq!(third.home().id(), "B");
        assert_eq!(third.away().id(), "D");
    }

    #[test]
    fn supports_fixed_team_participants() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "M1",
            Participant::team(team("A")),
            Participant::slot("B2"),
        ));
        let slots = SlotAssignments::new().with_slot("B2", team("B"));

        let resolution = bracket.resolve(&slots, &BracketResults::new()).unwrap();

        assert_eq!(resolution.fixtures().len(), 1);
        assert_eq!(resolution.fixtures()[0].home().id(), "A");
        assert_eq!(resolution.fixtures()[0].away().id(), "B");
    }

    #[test]
    fn missing_slots_leave_matches_unresolved() {
        let bracket = semi_final_bracket();
        let slots = SlotAssignments::new().with_slot("A1", team("A"));

        let resolution = bracket.resolve(&slots, &BracketResults::new()).unwrap();

        assert!(resolution.fixtures().is_empty());
        assert_eq!(resolution.unresolved().len(), 3);
    }

    #[test]
    fn missing_results_leave_later_rounds_unresolved() {
        let bracket = semi_final_bracket();
        let mut results = BracketResults::new();
        results.insert("SF1", BracketOutcome::new(team("A"), team("B")));

        let resolution = bracket.resolve(&assigned_slots(), &results).unwrap();

        assert_eq!(resolution.fixtures().len(), 2);
        assert_eq!(resolution.unresolved().len(), 1);
        assert_eq!(resolution.unresolved()[0].as_str(), "FINAL");
    }

    #[test]
    fn rejects_duplicate_match_ids() {
        let bracket = Bracket::new()
            .with_match(BracketMatch::new(
                "M1",
                Participant::slot("A"),
                Participant::slot("B"),
            ))
            .with_match(BracketMatch::new(
                "M1",
                Participant::slot("C"),
                Participant::slot("D"),
            ));

        let error = bracket
            .resolve(&SlotAssignments::new(), &BracketResults::new())
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::DuplicateMatchId(BracketMatchId::new("M1"))
        );
    }

    #[test]
    fn rejects_unknown_references() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "M1",
            Participant::winner("MISSING"),
            Participant::slot("B"),
        ));

        let error = bracket
            .resolve(&SlotAssignments::new(), &BracketResults::new())
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::UnknownMatch(BracketMatchId::new("MISSING"))
        );
    }

    #[test]
    fn rejects_cycles() {
        let bracket = Bracket::new()
            .with_match(BracketMatch::new(
                "M1",
                Participant::winner("M2"),
                Participant::slot("A"),
            ))
            .with_match(BracketMatch::new(
                "M2",
                Participant::winner("M1"),
                Participant::slot("B"),
            ));

        let error = bracket
            .resolve(&SlotAssignments::new(), &BracketResults::new())
            .unwrap_err();

        assert!(matches!(error, BracketError::CyclicDependency(_)));
    }

    #[test]
    fn rejects_a_self_reference() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "M1",
            Participant::winner("M1"),
            Participant::slot("A"),
        ));

        let error = bracket
            .resolve(&SlotAssignments::new(), &BracketResults::new())
            .unwrap_err();

        assert!(matches!(error, BracketError::CyclicDependency(_)));
    }

    #[test]
    fn rejects_the_same_team_on_both_sides() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "M1",
            Participant::slot("A1"),
            Participant::slot("B2"),
        ));
        let slots = SlotAssignments::new()
            .with_slot("A1", team("A"))
            .with_slot("B2", team("A"));

        let error = bracket.resolve(&slots, &BracketResults::new()).unwrap_err();

        assert_eq!(
            error,
            BracketError::SameTeam {
                match_id: BracketMatchId::new("M1"),
                team_id: "A".to_owned(),
            }
        );
    }

    #[test]
    fn record_requires_a_played_match() {
        let mut results = BracketResults::new();

        let error = results
            .record("M1", &Match::unplayed(None, team("A"), team("B")))
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::MatchNotPlayed(BracketMatchId::new("M1"))
        );
    }

    #[test]
    fn record_requires_a_winner() {
        let mut results = BracketResults::new();

        let error = results
            .record("M1", &Match::played(None, team("A"), team("B"), 1, 1))
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::MatchHasNoWinner(BracketMatchId::new("M1"))
        );
    }

    #[test]
    fn record_derives_the_winner_and_loser() {
        let mut results = BracketResults::new();
        let fixture = Match::played(None, team("A"), team("B"), 1, 1).with_penalties(4, 3);

        results.record("M1", &fixture).unwrap();

        let outcome = results.get(&BracketMatchId::new("M1")).unwrap();
        assert_eq!(outcome.winner().id(), "A");
        assert_eq!(outcome.loser().id(), "B");
    }

    #[test]
    fn converts_a_fixture_to_an_unplayed_match() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "M1",
            Participant::slot("A1"),
            Participant::slot("B2"),
        ));
        let slots = SlotAssignments::new()
            .with_slot("A1", team("A"))
            .with_slot("B2", team("B"));
        let resolution = bracket.resolve(&slots, &BracketResults::new()).unwrap();
        let date = MatchDate::date(2024, 7, 1);

        let fixture = resolution.fixtures()[0].to_match(Some(date));

        assert_eq!(fixture.home_team().id(), "A");
        assert_eq!(fixture.guest_team().id(), "B");
        assert_eq!(fixture.date(), Some(date));
        assert!(!fixture.is_played());
    }

    #[test]
    fn slot_allocation_fills_and_validates_targets() {
        let a = team("A");
        let b = team("B");
        let mut allocation = SlotAllocation::new();
        allocation.assign("grpA", "3-A").assign("grpB", "3-B");

        let mut slots = SlotAssignments::new();
        allocation
            .apply([("grpA", &a), ("grpB", &b)], &mut slots)
            .unwrap();
        assert_eq!(slots.get(&SlotId::new("3-A")).unwrap().id(), "A");
        assert_eq!(slots.get(&SlotId::new("3-B")).unwrap().id(), "B");

        let missing = allocation.apply([("grpC", &a)], &mut slots).unwrap_err();
        assert_eq!(missing, AllocationError::MissingMapping("grpC".to_owned()));

        let mut duplicate = SlotAllocation::new();
        duplicate.assign("grpA", "3-A").assign("grpB", "3-A");
        let error = duplicate
            .apply([("grpA", &a), ("grpB", &b)], &mut SlotAssignments::new())
            .unwrap_err();
        assert!(matches!(error, AllocationError::DuplicateSlot { .. }));
    }

    #[test]
    fn slot_allocation_reports_occupied_slots_without_partial_writes() {
        let a = team("A");
        let b = team("B");
        let occupant = team("Z");

        let mut allocation = SlotAllocation::new();
        allocation.assign("grpA", "3-A").assign("grpB", "3-B");

        let mut slots = SlotAssignments::new().with_slot("3-B", occupant.clone());
        let error = allocation
            .apply([("grpA", &a), ("grpB", &b)], &mut slots)
            .unwrap_err();

        assert_eq!(
            error,
            AllocationError::SlotOccupied {
                slot: SlotId::new("3-B"),
                team_id: "Z".to_owned(),
                entry_id: "grpB".to_owned(),
            }
        );
        // Validation happens before mutation: "3-A" must still be empty and
        // the pre-existing occupant untouched.
        assert!(slots.get(&SlotId::new("3-A")).is_none());
        assert_eq!(slots.get(&SlotId::new("3-B")).unwrap().id(), "Z");
    }

    fn two_legged_fixture(format: LegFormat) -> BracketFixture {
        let bracket = Bracket::new().with_match(
            BracketMatch::new(
                "TIE",
                Participant::team(team("A")),
                Participant::team(team("B")),
            )
            .with_leg_format(format),
        );
        bracket
            .resolve(&SlotAssignments::new(), &BracketResults::new())
            .unwrap()
            .fixtures()[0]
            .clone()
    }

    #[test]
    fn two_legged_tie_is_decided_by_aggregate() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut results = BracketResults::new();

        results
            .record_legs(
                "TIE",
                &fixture,
                Match::played(None, team("A"), team("B"), 2, 0),
                Match::played(None, team("B"), team("A"), 0, 1),
            )
            .unwrap();

        assert_eq!(
            results.decision(&BracketMatchId::new("TIE")),
            Some(TieDecision::Aggregate(3, 0))
        );
        assert_eq!(
            results
                .get(&BracketMatchId::new("TIE"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );
        assert!(results.has_legs(&BracketMatchId::new("TIE")));
    }

    #[test]
    fn away_goals_break_a_level_aggregate() {
        let format = LegFormat::two_legged().with_away_goals(true);
        let fixture = two_legged_fixture(format);
        let mut results = BracketResults::new();

        results
            .record_legs(
                "TIE",
                &fixture,
                Match::played(None, team("A"), team("B"), 0, 1),
                Match::played(None, team("B"), team("A"), 1, 2),
            )
            .unwrap();

        assert_eq!(
            results.decision(&BracketMatchId::new("TIE")),
            Some(TieDecision::AwayGoals(2, 1))
        );
        assert_eq!(
            results
                .get(&BracketMatchId::new("TIE"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );
    }

    #[test]
    fn away_goals_respect_the_first_leg_host() {
        let format = LegFormat::two_legged()
            .with_away_goals(true)
            .with_first_leg_host(FirstLegHost::Away);
        let fixture = two_legged_fixture(format);
        let mut results = BracketResults::new();

        results
            .record_legs(
                "TIE",
                &fixture,
                Match::played(None, team("B"), team("A"), 1, 0),
                Match::played(None, team("A"), team("B"), 2, 1),
            )
            .unwrap();

        assert_eq!(
            results.decision(&BracketMatchId::new("TIE")),
            Some(TieDecision::AwayGoals(0, 1))
        );
        assert_eq!(
            results
                .get(&BracketMatchId::new("TIE"))
                .unwrap()
                .winner()
                .id(),
            "B"
        );
    }

    #[test]
    fn penalties_decide_a_level_tie() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut results = BracketResults::new();

        results
            .record_legs(
                "TIE",
                &fixture,
                Match::played(None, team("A"), team("B"), 1, 0),
                Match::played(None, team("B"), team("A"), 1, 0).with_penalties(1, 3),
            )
            .unwrap();

        assert_eq!(
            results.decision(&BracketMatchId::new("TIE")),
            Some(TieDecision::Penalties(3, 1))
        );
        assert_eq!(
            results
                .get(&BracketMatchId::new("TIE"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );
    }

    #[test]
    fn two_legged_errors_leave_results_untouched() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let played = Match::played(None, team("A"), team("B"), 1, 0);

        let mut results = BracketResults::new();
        assert_eq!(
            results.record_legs(
                "TIE",
                &fixture,
                played.clone(),
                Match::unplayed(None, team("A"), team("B"))
            ),
            Err(BracketError::LegNotPlayed {
                match_id: BracketMatchId::new("TIE"),
                leg: LegIndex::Second,
            })
        );
        assert!(results.is_empty());

        assert_eq!(
            results.record_legs(
                "TIE",
                &fixture,
                played.clone(),
                Match::played(None, team("A"), team("C"), 1, 0)
            ),
            Err(BracketError::LegTeamMismatch {
                match_id: BracketMatchId::new("TIE"),
                leg: LegIndex::Second,
                team_id: "C".to_owned(),
            })
        );

        assert_eq!(
            results.record_legs(
                "TIE",
                &fixture,
                played.clone(),
                Match::played(None, team("B"), team("A"), 1, 0)
            ),
            Err(BracketError::TieHasNoWinner(BracketMatchId::new("TIE")))
        );
        assert!(results.is_empty());
    }

    #[test]
    fn to_legs_follows_the_first_leg_host() {
        let fixture =
            two_legged_fixture(LegFormat::two_legged().with_first_leg_host(FirstLegHost::Away));
        let (first, second) = fixture.to_legs(None, None);
        assert_eq!(first.home_team().id(), "B");
        assert_eq!(second.home_team().id(), "A");
    }
}
