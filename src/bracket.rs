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
//! A [`BracketMatch`] represents one tie. For two-legged ties, record the
//! aggregate outcome (including any penalty shoot-out) as a single
//! [`BracketOutcome`].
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

/// A single tie in a knockout bracket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketMatch {
    id: BracketMatchId,
    stage: Option<String>,
    home: Participant,
    away: Participant,
}

impl BracketMatch {
    /// Creates a bracket match from two participants.
    pub fn new(id: impl Into<BracketMatchId>, home: Participant, away: Participant) -> Self {
        Self {
            id: id.into(),
            stage: None,
            home,
            away,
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
}

/// A bracket match with both participants resolved to teams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketFixture {
    id: BracketMatchId,
    stage: Option<String>,
    home: SharedTeam,
    away: SharedTeam,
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

    /// Converts the resolved pairing into an unplayed [`Match`].
    pub fn to_match(&self, date: Option<MatchDate>) -> Match {
        Match::unplayed(date, self.home.clone(), self.away.clone())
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
}
