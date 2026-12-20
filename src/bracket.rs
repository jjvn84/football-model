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
//! [`TieProgress`] tracks a two-legged tie after zero, one or two legs, so an
//! editor can show a running aggregate and whether the tie is waiting for its
//! second leg or a shoot-out.
//! [`Bracket::resolve_leg_results`] rebuilds the whole bracket from per-leg
//! scores, handling both single matches and two-legged ties in one pass.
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

use crate::fixture::{Match, MatchDate, Side};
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

/// How a knockout tie is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LegFormat {
    /// A single match decides the tie.
    Single,
    /// Two legs decide the tie: aggregate score, then away goals when enabled,
    /// then a penalty shoot-out.
    TwoLegged {
        /// Which side hosts the first leg.
        first_leg_host: Side,
        /// Whether the away-goals rule breaks a level aggregate score.
        away_goals: bool,
    },
}

impl LegFormat {
    /// A two-legged tie with the home side hosting first and no away-goals rule.
    pub fn two_legged() -> Self {
        Self::TwoLegged {
            first_leg_host: Side::Home,
            away_goals: false,
        }
    }

    /// Returns a copy with the away-goals rule enabled or disabled for a
    /// two-legged tie. Single-match ties are unaffected.
    pub fn with_away_goals(mut self, enabled: bool) -> Self {
        if let Self::TwoLegged { away_goals, .. } = &mut self {
            *away_goals = enabled;
        }
        self
    }

    /// Returns a copy with the specified first-leg host for a two-legged tie.
    /// Single-match ties are unaffected.
    pub fn with_first_leg_host(mut self, host: Side) -> Self {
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

/// Identifies an entry passed to [`Bracket::resolve_leg_results`].
///
/// A key without a leg addresses a single-match result. Keys for a two-legged
/// tie address either its first or second leg.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LegKey {
    match_id: BracketMatchId,
    leg: Option<LegIndex>,
}

impl LegKey {
    /// Creates a key for a single-match result.
    pub fn single(match_id: impl Into<BracketMatchId>) -> Self {
        Self {
            match_id: match_id.into(),
            leg: None,
        }
    }

    /// Creates a key for one leg of a two-legged tie.
    pub fn leg(match_id: impl Into<BracketMatchId>, leg: LegIndex) -> Self {
        Self {
            match_id: match_id.into(),
            leg: Some(leg),
        }
    }

    /// Creates a key for the first leg of a two-legged tie.
    pub fn first(match_id: impl Into<BracketMatchId>) -> Self {
        Self::leg(match_id, LegIndex::First)
    }

    /// Creates a key for the second leg of a two-legged tie.
    pub fn second(match_id: impl Into<BracketMatchId>) -> Self {
        Self::leg(match_id, LegIndex::Second)
    }

    /// The bracket match ID.
    pub fn match_id(&self) -> &BracketMatchId {
        &self.match_id
    }

    /// The leg addressed by this key, or `None` for a single-match result.
    pub fn leg_index(&self) -> Option<LegIndex> {
        self.leg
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

impl TieDecision {
    /// Whether the tie's home participant won.
    fn home_wins(self) -> bool {
        match self {
            Self::Aggregate(home, away) => home > away,
            Self::AwayGoals(home, away) => home > away,
            Self::Penalties(home, away) => home > away,
        }
    }
}

impl fmt::Display for TieDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Aggregate(home, away) => write!(f, "Aggregate {home}–{away}"),
            Self::AwayGoals(home, away) => write!(f, "Away goals {home}–{away}"),
            Self::Penalties(home, away) => write!(f, "Penalties {home}–{away}"),
        }
    }
}

/// The result of one played leg.
///
/// Scores are written from the tie's home participant's perspective, matching
/// [`TieDecision`] and [`BracketFixture::home`]: the first number belongs to
/// the bracket home team regardless of which side hosted the leg.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegResult {
    score: (u8, u8),
    penalties: Option<(u8, u8)>,
}

impl LegResult {
    /// Creates a leg result from its final score.
    pub fn new(score: (u8, u8)) -> Self {
        Self {
            score,
            penalties: None,
        }
    }

    /// Adds a shoot-out score, from the tie's home participant's perspective.
    ///
    /// A shoot-out belongs to the second leg. Supplying penalties on a first leg
    /// is rejected by [`BracketResults::record_legs`] and
    /// [`Bracket::resolve_leg_results`].
    pub fn with_penalties(mut self, penalties: (u8, u8)) -> Self {
        self.penalties = Some(penalties);
        self
    }

    /// The final score, from the tie's home participant's perspective.
    pub fn score(&self) -> (u8, u8) {
        self.score
    }

    /// The shoot-out score, from the tie's home participant's perspective.
    pub fn penalties(&self) -> Option<(u8, u8)> {
        self.penalties
    }
}

/// The two played legs of a two-legged tie and its decision.
#[derive(Debug, Clone)]
pub struct TieLegs {
    first: Match,
    second: Match,
    decision: TieDecision,
    aggregate: (u16, u16),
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

    /// The aggregate score, from the tie's home participant's perspective.
    pub fn aggregate(&self) -> (u16, u16) {
        self.aggregate
    }
}

/// The current state of a two-legged tie tracked by [`TieProgress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TieStatus {
    /// No legs have been recorded.
    NotStarted,
    /// The first leg is complete; the second leg is still to come.
    AwaitingSecondLeg,
    /// Both legs are level after aggregate and any away-goals rule, but no
    /// shoot-out has decided the tie.
    AwaitingPenalties,
    /// The tie has a winner.
    Decided(TieDecision),
}

/// Tracks a two-legged tie after zero, one or two legs.
///
/// [`TieLegs`] only exists once both legs have been recorded and the tie has a
/// winner. `TieProgress` fills the gap for an editor or a live view: it accepts
/// legs one at a time, reports the running aggregate, and says whether the tie
/// is waiting for its second leg or a shoot-out.
///
/// Legs are validated like [`BracketResults::record_legs`]: each leg must be
/// played, contain exactly the tie's two teams and be hosted by the side
/// required by the format, and a shoot-out may only be attached to the second
/// leg.
///
/// ```
/// use football_model::{
///     Bracket, BracketFixture, BracketMatch, BracketResults, LegFormat, Match, Participant,
///     SlotAssignments, Team, TieProgress, TieStatus, TieDecision,
/// };
///
/// let bracket = Bracket::new().with_match(
///     BracketMatch::new("TIE", Participant::team(Team::new("A", "A")), Participant::team(Team::new("B", "B")))
///         .with_leg_format(LegFormat::two_legged()),
/// );
/// let resolution = bracket.resolve(&SlotAssignments::new(), &BracketResults::new()).unwrap();
/// let fixture: &BracketFixture = &resolution.fixtures()[0];
///
/// let mut progress = TieProgress::new(fixture).unwrap();
/// assert_eq!(progress.status(), TieStatus::NotStarted);
///
/// progress
///     .record_first(Match::played(None, Team::new("A", "A").into(), Team::new("B", "B").into(), 2, 0))
///     .unwrap();
/// assert_eq!(progress.status(), TieStatus::AwaitingSecondLeg);
/// assert_eq!(progress.aggregate(), Some((2, 0)));
/// assert!(progress.winner().is_none());
///
/// progress
///     .record_second(Match::played(None, Team::new("B", "B").into(), Team::new("A", "A").into(), 0, 1))
///     .unwrap();
/// assert_eq!(progress.status(), TieStatus::Decided(TieDecision::Aggregate(3, 0)));
/// assert_eq!(progress.winner().unwrap().id(), "A");
/// ```
#[derive(Debug, Clone)]
pub struct TieProgress {
    fixture: BracketFixture,
    first: Option<Match>,
    second: Option<Match>,
}

impl TieProgress {
    /// Starts tracking a two-legged fixture.
    ///
    /// Returns [`BracketError::LegFormatMismatch`] when the fixture is a single
    /// match.
    pub fn new(fixture: &BracketFixture) -> Result<Self, BracketError> {
        if !fixture.is_two_legged() {
            return Err(BracketError::LegFormatMismatch {
                match_id: fixture.id().clone(),
                expected: LegFormat::two_legged(),
                found: fixture.leg_format(),
            });
        }

        Ok(Self {
            fixture: fixture.clone(),
            first: None,
            second: None,
        })
    }

    /// The fixture being tracked.
    pub fn fixture(&self) -> &BracketFixture {
        &self.fixture
    }

    /// The first leg, once recorded.
    pub fn first(&self) -> Option<&Match> {
        self.first.as_ref()
    }

    /// The second leg, once recorded.
    pub fn second(&self) -> Option<&Match> {
        self.second.as_ref()
    }

    /// Records or replaces the first leg.
    pub fn record_first(&mut self, leg: Match) -> Result<(), BracketError> {
        validate_leg(self.fixture.id(), &self.fixture, &leg, LegIndex::First)?;
        self.first = Some(leg);
        Ok(())
    }

    /// Records or replaces the second leg.
    ///
    /// The first leg must already be recorded.
    pub fn record_second(&mut self, leg: Match) -> Result<(), BracketError> {
        if self.first.is_none() {
            return Err(BracketError::LegNotPlayed {
                match_id: self.fixture.id().clone(),
                leg: LegIndex::First,
            });
        }
        validate_leg(self.fixture.id(), &self.fixture, &leg, LegIndex::Second)?;
        self.second = Some(leg);
        Ok(())
    }

    /// The tie's current state.
    pub fn status(&self) -> TieStatus {
        let Some(first) = &self.first else {
            return TieStatus::NotStarted;
        };
        let Some(second) = &self.second else {
            return TieStatus::AwaitingSecondLeg;
        };

        match tie_outcome(&self.fixture, first, second) {
            TieOutcome::Decided(decision) => TieStatus::Decided(decision),
            TieOutcome::AwaitingPenalties => TieStatus::AwaitingPenalties,
        }
    }

    /// The aggregate score from the tie's home participant's perspective.
    ///
    /// After one leg this is the running total; after two it is the final
    /// aggregate. Returns [`None`] before any leg is recorded.
    pub fn aggregate(&self) -> Option<(u16, u16)> {
        let mut total = (0u16, 0u16);
        let mut any = false;

        for leg in [self.first.as_ref(), self.second.as_ref()]
            .into_iter()
            .flatten()
        {
            let (home, away) = normalise_leg(leg, &self.fixture);
            total.0 += u16::from(home);
            total.1 += u16::from(away);
            any = true;
        }

        any.then_some(total)
    }

    /// Away goals scored by each participant, from the tie's home perspective.
    ///
    /// Returns [`None`] until both legs have been recorded. The counts are
    /// available even when the away-goals rule is disabled.
    pub fn away_goals(&self) -> Option<(u8, u8)> {
        let (first, second) = (self.first.as_ref()?, self.second.as_ref()?);
        let LegFormat::TwoLegged { first_leg_host, .. } = self.fixture.leg_format() else {
            return None;
        };
        Some(away_goals_scored(
            first,
            second,
            &self.fixture,
            first_leg_host,
        ))
    }

    /// The winner, once the tie has been decided.
    pub fn winner(&self) -> Option<&SharedTeam> {
        let TieStatus::Decided(decision) = self.status() else {
            return None;
        };

        Some(if decision.home_wins() {
            self.fixture.home_shared()
        } else {
            self.fixture.away_shared()
        })
    }

    /// Records the tie in `results` once it has been decided.
    ///
    /// Returns `Ok(false)` while the tie is still in progress or waiting for a
    /// shoot-out. On success the legs are stored too, so
    /// [`BracketResults::legs`] and [`BracketResults::decision`] work as usual.
    pub fn record_into(&self, results: &mut BracketResults) -> Result<bool, BracketError> {
        if !matches!(self.status(), TieStatus::Decided(_)) {
            return Ok(false);
        }
        let (Some(first), Some(second)) = (self.first.clone(), self.second.clone()) else {
            return Ok(false);
        };
        results.record_legs(self.fixture.id().clone(), &self.fixture, first, second)?;
        Ok(true)
    }
}

/// How a completed two-legged tie stands after both legs.
enum TieOutcome {
    Decided(TieDecision),
    AwaitingPenalties,
}

/// Validates one leg against a two-legged fixture.
///
/// Both legs of a tie must be played, contain the tie's two teams exactly once,
/// follow the configured home/away order, and only the second leg may carry a
/// shoot-out.
fn validate_leg(
    match_id: &BracketMatchId,
    fixture: &BracketFixture,
    leg: &Match,
    index: LegIndex,
) -> Result<(), BracketError> {
    if !leg.is_played() {
        return Err(BracketError::LegNotPlayed {
            match_id: match_id.clone(),
            leg: index,
        });
    }

    let home_id = leg.home_team().id();
    let away_id = leg.away_team().id();
    let fixture_home = fixture.home().id();
    let fixture_away = fixture.away().id();

    for team in [home_id, away_id] {
        if team != fixture_home && team != fixture_away {
            return Err(BracketError::LegTeamMismatch {
                match_id: match_id.clone(),
                leg: index,
                team_id: team.to_owned(),
            });
        }
    }

    // Membership alone would accept "A vs A"; a leg must contain both teams.
    if home_id == away_id {
        return Err(BracketError::LegTeamMismatch {
            match_id: match_id.clone(),
            leg: index,
            team_id: home_id.to_owned(),
        });
    }

    let LegFormat::TwoLegged { first_leg_host, .. } = fixture.leg_format() else {
        return Err(BracketError::LegFormatMismatch {
            match_id: match_id.clone(),
            expected: LegFormat::two_legged(),
            found: fixture.leg_format(),
        });
    };
    let expected_home = expected_leg_home(fixture, first_leg_host, index);
    if home_id != expected_home.id() {
        return Err(BracketError::LegHostMismatch {
            match_id: match_id.clone(),
            leg: index,
            expected_home: expected_home.id().to_owned(),
            found_home: home_id.to_owned(),
        });
    }

    if index == LegIndex::First && leg.penalties().is_some() {
        return Err(BracketError::PenaltiesOnFirstLeg(match_id.clone()));
    }

    Ok(())
}

/// The aggregate score of two played legs, from the tie's home perspective.
fn aggregate_score(fixture: &BracketFixture, first: &Match, second: &Match) -> (u16, u16) {
    let (first_home, first_away) = normalise_leg(first, fixture);
    let (second_home, second_away) = normalise_leg(second, fixture);
    (
        u16::from(first_home) + u16::from(second_home),
        u16::from(first_away) + u16::from(second_away),
    )
}

/// Decides a tie from two played legs using aggregate, away goals and penalties.
fn tie_outcome(fixture: &BracketFixture, first: &Match, second: &Match) -> TieOutcome {
    let (aggregate_home, aggregate_away) = aggregate_score(fixture, first, second);
    if aggregate_home != aggregate_away {
        return TieOutcome::Decided(TieDecision::Aggregate(aggregate_home, aggregate_away));
    }

    let LegFormat::TwoLegged {
        first_leg_host,
        away_goals,
    } = fixture.leg_format()
    else {
        return TieOutcome::AwaitingPenalties;
    };

    if away_goals {
        let (home_away, away_away) = away_goals_scored(first, second, fixture, first_leg_host);
        if home_away != away_away {
            return TieOutcome::Decided(TieDecision::AwayGoals(home_away, away_away));
        }
    }

    let Some(penalties) = second.penalties() else {
        return TieOutcome::AwaitingPenalties;
    };
    let side = fixture
        .side_of(second.home_team())
        .expect("recorded leg teams belong to the tie");
    let (home, away) = side.orient(penalties);
    if home == away {
        TieOutcome::AwaitingPenalties
    } else {
        TieOutcome::Decided(TieDecision::Penalties(home, away))
    }
}

/// The team that must host a leg for the configured first-leg host.
fn expected_leg_home(fixture: &BracketFixture, first_leg_host: Side, index: LegIndex) -> &Team {
    let host = match index {
        LegIndex::First => first_leg_host,
        LegIndex::Second => first_leg_host.flip(),
    };
    fixture.team(host)
}

/// A leg's score in the tie's home/away order.
fn normalise_leg(leg: &Match, fixture: &BracketFixture) -> (u8, u8) {
    let score = leg.score().expect("recorded legs are played");
    let side = fixture
        .side_of(leg.home_team())
        .expect("recorded leg teams belong to the tie");
    side.orient(score)
}

/// Away goals for each participant, from the tie's home perspective.
fn away_goals_scored(
    first: &Match,
    second: &Match,
    fixture: &BracketFixture,
    first_leg_host: Side,
) -> (u8, u8) {
    let (first_home, first_away) = normalise_leg(first, fixture);
    let (second_home, second_away) = normalise_leg(second, fixture);

    match first_leg_host {
        Side::Home => (second_home, first_away),
        Side::Away => (first_home, second_away),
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

    /// The participant on `side`.
    pub fn participant(&self, side: Side) -> &Participant {
        match side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
    }

    /// The home participant.
    pub fn home(&self) -> &Participant {
        self.participant(Side::Home)
    }

    /// The away participant.
    pub fn away(&self) -> &Participant {
        self.participant(Side::Away)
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
    /// Both maps are keyed by bracket match IDs. This method is for
    /// single-match ties. Matches may be defined in any order; the rebuild
    /// walks the dependency graph so feeders are resolved before the matches
    /// that use their winners or losers. Unplayed matches, draws without a
    /// shoot-out and ties whose participants cannot yet be resolved are
    /// skipped; structural resolution errors such as
    /// [`BracketError::SameTeam`] are returned.
    ///
    /// A two-legged tie is reported as
    /// [`BracketError::TwoLeggedTieInSingleMatchResults`]; use
    /// [`Bracket::resolve_leg_results`] for brackets containing two-legged
    /// ties.
    pub fn resolve_results(
        &self,
        slots: &SlotAssignments,
        scores: &HashMap<BracketMatchId, Option<(u8, u8)>>,
        penalties: &HashMap<BracketMatchId, Option<(u8, u8)>>,
    ) -> Result<BracketResults, BracketError> {
        let mut results = BracketResults::new();

        for definition in self.ordered_matches()? {
            if definition.is_two_legged() {
                return Err(BracketError::TwoLeggedTieInSingleMatchResults(
                    definition.id().clone(),
                ));
            }
            let id = definition.id();
            let Some(Some(score)) = scores.get(id) else {
                continue;
            };
            let resolution = self.resolve(slots, &results)?;
            let Some(fixture) = resolution
                .fixtures()
                .iter()
                .find(|fixture| fixture.id() == id)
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

    /// Rebuilds recorded outcomes from per-leg scores and shoot-outs.
    ///
    /// Unlike [`Bracket::resolve_results`], this understands two-legged ties.
    /// Results are keyed by [`LegKey`]: use [`LegKey::first`] and
    /// [`LegKey::second`] for a two-legged tie. A single-match tie accepts
    /// either [`LegKey::single`] or [`LegKey::first`]. Scores in [`LegResult`]
    /// are written from the tie's home participant's perspective, so the same
    /// stored result works regardless of which side hosts the first leg.
    ///
    /// Matches may be defined in any order; the rebuild walks the dependency
    /// graph so feeders are resolved before the matches that use their winners
    /// or losers. Ties without both legs, draws without a shoot-out and ties
    /// whose participants cannot be resolved are skipped. Invalid leg data,
    /// such as a shoot-out attached to the first leg, is returned as a
    /// [`BracketError`].
    pub fn resolve_leg_results(
        &self,
        slots: &SlotAssignments,
        legs: &HashMap<LegKey, LegResult>,
    ) -> Result<BracketResults, BracketError> {
        let mut results = BracketResults::new();

        for definition in self.ordered_matches()? {
            let id = definition.id();
            let resolution = self.resolve(slots, &results)?;
            let Some(fixture) = resolution
                .fixtures()
                .iter()
                .find(|fixture| fixture.id() == id)
            else {
                continue;
            };

            match fixture.leg_format() {
                LegFormat::TwoLegged { first_leg_host, .. } => {
                    let (Some(first), Some(second)) = (
                        legs.get(&LegKey::first(fixture.id())),
                        legs.get(&LegKey::second(fixture.id())),
                    ) else {
                        continue;
                    };

                    let first = build_leg(fixture, *first, first_leg_host);
                    let second = build_leg(fixture, *second, first_leg_host.flip());
                    match results.record_legs(id, fixture, first, second) {
                        Ok(()) => {}
                        // A level tie without a shoot-out has no winner yet, so
                        // it is simply left out of the results.
                        Err(BracketError::TieHasNoWinner(_)) => {}
                        // Everything else is invalid input and should not be
                        // hidden behind an empty result set.
                        Err(error) => return Err(error),
                    }
                }
                LegFormat::Single => {
                    let result = legs
                        .get(&LegKey::single(fixture.id()))
                        .or_else(|| legs.get(&LegKey::first(fixture.id())));
                    let Some(result) = result else {
                        continue;
                    };
                    let played = build_leg(fixture, *result, Side::Home);
                    if let Some(outcome) = BracketOutcome::from_match(&played) {
                        results.insert(id, outcome);
                    }
                }
            }
        }

        Ok(results)
    }

    /// Returns the bracket matches in dependency order.
    ///
    /// Every match appears after the matches whose winners or losers it uses.
    fn ordered_matches(&self) -> Result<Vec<&BracketMatch>, BracketError> {
        self.validate()?;

        let mut order = Vec::with_capacity(self.matches.len());
        let mut visited = HashSet::new();
        for bracket_match in &self.matches {
            self.visit_in_order(bracket_match.id(), &mut visited, &mut order);
        }
        Ok(order)
    }

    fn visit_in_order<'a>(
        &'a self,
        id: &BracketMatchId,
        visited: &mut HashSet<BracketMatchId>,
        order: &mut Vec<&'a BracketMatch>,
    ) {
        if !visited.insert(id.clone()) {
            return;
        }

        let bracket_match = self
            .match_by_id(id.as_str())
            .expect("validated bracket match IDs must exist");

        for participant in [bracket_match.home(), bracket_match.away()] {
            if let Participant::Winner(dependency) | Participant::Loser(dependency) = participant {
                self.visit_in_order(dependency, visited, order);
            }
        }

        order.push(bracket_match);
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

/// Builds one played leg from a tie-relative result.
///
/// `host` is the side that hosts this leg. When the away participant hosts,
/// both the teams and the score are reversed.
fn build_leg(fixture: &BracketFixture, result: LegResult, host: Side) -> Match {
    let home = fixture.team_shared(host).clone();
    let away = fixture.team_shared(host.flip()).clone();
    let score = host.orient(result.score);
    let penalties = result.penalties.map(|penalties| host.orient(penalties));

    let mut played = Match::played(None, home, away, score.0, score.1);
    if let Some((home, away)) = penalties {
        played = played.with_penalties(home, away);
    }
    played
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
        let winning_side = fixture.winner_side()?;
        Some(Self {
            winner: fixture.team_shared(winning_side).clone(),
            loser: fixture.team_shared(winning_side.flip()).clone(),
        })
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

/// A recorded bracket result: the routing outcome plus optional two-legged detail.
#[derive(Debug, Clone)]
struct RecordedResult {
    outcome: BracketOutcome,
    legs: Option<TieLegs>,
}

impl RecordedResult {
    fn single(outcome: BracketOutcome) -> Self {
        Self {
            outcome,
            legs: None,
        }
    }

    fn two_legged(outcome: BracketOutcome, legs: TieLegs) -> Self {
        Self {
            outcome,
            legs: Some(legs),
        }
    }

    fn outcome(&self) -> &BracketOutcome {
        &self.outcome
    }

    fn legs(&self) -> Option<&TieLegs> {
        self.legs.as_ref()
    }

    fn decision(&self) -> Option<TieDecision> {
        self.legs.as_ref().map(|legs| legs.decision)
    }

    fn into_outcome(self) -> BracketOutcome {
        self.outcome
    }
}

/// The recorded results of bracket matches.
#[derive(Debug, Clone, Default)]
pub struct BracketResults {
    results: HashMap<BracketMatchId, RecordedResult>,
}

impl BracketResults {
    /// Creates an empty result set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an outcome, returning the previous outcome if any.
    ///
    /// Replaces any previous result for the same ID, including recorded legs.
    pub fn insert(
        &mut self,
        id: impl Into<BracketMatchId>,
        outcome: BracketOutcome,
    ) -> Option<BracketOutcome> {
        self.results
            .insert(id.into(), RecordedResult::single(outcome))
            .map(RecordedResult::into_outcome)
    }

    /// Records the outcome of a played match.
    ///
    /// Replaces any previous result for the same ID, including recorded legs.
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
        self.results.insert(id, RecordedResult::single(outcome));
        Ok(())
    }

    /// The outcome recorded for a bracket match, if any.
    pub fn get(&self, id: &BracketMatchId) -> Option<&BracketOutcome> {
        self.results.get(id).map(RecordedResult::outcome)
    }

    /// Whether a result has been recorded for a bracket match.
    pub fn contains(&self, id: &BracketMatchId) -> bool {
        self.results.contains_key(id)
    }

    /// The number of recorded outcomes.
    pub fn len(&self) -> usize {
        self.results.len()
    }

    /// Whether no outcomes have been recorded.
    pub fn is_empty(&self) -> bool {
        self.results.is_empty()
    }

    /// Records both legs of a two-legged tie and derives its outcome.
    ///
    /// Replaces any previous result for the same ID. The winner is decided by
    /// aggregate score, then by away goals when the format enables them, then by
    /// a penalty shoot-out on the second leg. Both legs must be played, contain
    /// exactly the tie's two teams and be hosted by the side required by the
    /// configured [`LegFormat`]; only the second leg may carry a shoot-out. All
    /// validation happens before anything is written.
    pub fn record_legs(
        &mut self,
        id: impl Into<BracketMatchId>,
        fixture: &BracketFixture,
        first: Match,
        second: Match,
    ) -> Result<(), BracketError> {
        let id = id.into();
        if !fixture.is_two_legged() {
            return Err(BracketError::LegFormatMismatch {
                match_id: id,
                expected: LegFormat::two_legged(),
                found: fixture.leg_format(),
            });
        }

        validate_leg(&id, fixture, &first, LegIndex::First)?;
        validate_leg(&id, fixture, &second, LegIndex::Second)?;

        let aggregate = aggregate_score(fixture, &first, &second);
        let (decision, home_wins) = match tie_outcome(fixture, &first, &second) {
            TieOutcome::Decided(decision) => (decision, decision.home_wins()),
            TieOutcome::AwaitingPenalties => {
                return Err(BracketError::TieHasNoWinner(id));
            }
        };

        let outcome = if home_wins {
            BracketOutcome::new(fixture.home_shared().clone(), fixture.away_shared().clone())
        } else {
            BracketOutcome::new(fixture.away_shared().clone(), fixture.home_shared().clone())
        };
        let legs = TieLegs {
            first,
            second,
            decision,
            aggregate,
        };
        self.results
            .insert(id, RecordedResult::two_legged(outcome, legs));
        Ok(())
    }

    /// The recorded legs of a tie, if any.
    pub fn legs(&self, id: &BracketMatchId) -> Option<&TieLegs> {
        self.results.get(id).and_then(RecordedResult::legs)
    }

    /// How a recorded two-legged tie was decided, if any.
    pub fn decision(&self, id: &BracketMatchId) -> Option<TieDecision> {
        self.results.get(id).and_then(RecordedResult::decision)
    }

    /// Whether both legs of a tie have been recorded.
    pub fn has_legs(&self, id: &BracketMatchId) -> bool {
        self.legs(id).is_some()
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

    /// The team on `side`.
    pub fn team(&self, side: Side) -> &Team {
        self.team_shared(side).as_ref()
    }

    /// The team on `side` as a shared handle.
    pub fn team_shared(&self, side: Side) -> &SharedTeam {
        match side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
    }

    /// The side on which `team` plays, if it belongs to this fixture.
    pub fn side_of(&self, team: &Team) -> Option<Side> {
        if team.id() == self.home.id() {
            Some(Side::Home)
        } else if team.id() == self.away.id() {
            Some(Side::Away)
        } else {
            None
        }
    }

    /// The home team.
    pub fn home(&self) -> &Team {
        self.team(Side::Home)
    }

    /// The away team.
    pub fn away(&self) -> &Team {
        self.team(Side::Away)
    }

    /// The home team as a shared handle.
    pub fn home_shared(&self) -> &SharedTeam {
        self.team_shared(Side::Home)
    }

    /// The away team as a shared handle.
    pub fn away_shared(&self) -> &SharedTeam {
        self.team_shared(Side::Away)
    }

    /// How this tie is played.
    pub fn leg_format(&self) -> LegFormat {
        self.leg_format
    }

    /// Whether this tie is played over two legs.
    pub fn is_two_legged(&self) -> bool {
        matches!(self.leg_format, LegFormat::TwoLegged { .. })
    }

    /// Converts the resolved pairing into an unplayed [`Match`] using the
    /// fixture's home/away order.
    ///
    /// For a two-legged tie this ignores the configured first-leg host; use
    /// [`to_legs`](BracketFixture::to_legs) to get the legs in playing order.
    pub fn to_match(&self, date: Option<MatchDate>) -> Match {
        self.leg(date, Side::Home)
    }

    /// The two legs in playing order, as unplayed matches.
    ///
    /// For a single-match tie both entries use the fixture's home/away order.
    /// For a two-legged tie the first leg's home side follows the configured
    /// [`Side`] and the second leg is reversed.
    pub fn to_legs(
        &self,
        first_date: Option<MatchDate>,
        second_date: Option<MatchDate>,
    ) -> (Match, Match) {
        match self.leg_format {
            LegFormat::Single => (
                self.leg(first_date, Side::Home),
                self.leg(second_date, Side::Home),
            ),
            LegFormat::TwoLegged { first_leg_host, .. } => (
                self.leg(first_date, first_leg_host),
                self.leg(second_date, first_leg_host.flip()),
            ),
        }
    }

    /// An unplayed match for a leg hosted by `host`.
    fn leg(&self, date: Option<MatchDate>, host: Side) -> Match {
        Match::unplayed(
            date,
            self.team_shared(host).clone(),
            self.team_shared(host.flip()).clone(),
        )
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
    /// A leg contains a team that is not a participant of the tie, or names the
    /// same team on both sides.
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
    /// A leg is hosted by the wrong participant for the configured format.
    LegHostMismatch {
        /// The affected bracket match.
        match_id: BracketMatchId,
        /// The leg with the unexpected host.
        leg: LegIndex,
        /// The team that should be at home.
        expected_home: String,
        /// The team that is actually at home.
        found_home: String,
    },
    /// A two-legged tie was passed to single-match result resolution.
    TwoLeggedTieInSingleMatchResults(BracketMatchId),
    /// The first leg carries a penalty shoot-out; only the second leg may have
    /// one.
    PenaltiesOnFirstLeg(BracketMatchId),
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
            Self::LegHostMismatch {
                match_id,
                leg,
                expected_home,
                found_home,
            } => write!(
                f,
                "the {leg} leg of bracket match \"{match_id}\" should be hosted by \"{expected_home}\", but \"{found_home}\" is at home"
            ),
            Self::TwoLeggedTieInSingleMatchResults(id) => write!(
                f,
                "bracket match \"{id}\" is two-legged; use Bracket::resolve_leg_results instead of Bracket::resolve_results"
            ),
            Self::PenaltiesOnFirstLeg(id) => write!(
                f,
                "the first leg of bracket match \"{id}\" carries a penalty shoot-out; only the second leg may have one"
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
        assert_eq!(fixture.away_team().id(), "B");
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
    fn recording_a_single_outcome_replaces_recorded_legs() {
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
        assert!(results.has_legs(&BracketMatchId::new("TIE")));

        results.insert("TIE", BracketOutcome::new(team("B"), team("A")));

        assert!(!results.has_legs(&BracketMatchId::new("TIE")));
        assert_eq!(results.decision(&BracketMatchId::new("TIE")), None);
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
            .with_first_leg_host(Side::Away);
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
        let fixture = two_legged_fixture(LegFormat::two_legged().with_first_leg_host(Side::Away));
        let (first, second) = fixture.to_legs(None, None);
        assert_eq!(first.home_team().id(), "B");
        assert_eq!(second.home_team().id(), "A");
    }

    #[test]
    fn fixture_reports_whether_it_is_two_legged() {
        assert!(!two_legged_fixture(LegFormat::Single).is_two_legged());
        assert!(two_legged_fixture(LegFormat::two_legged()).is_two_legged());
    }

    #[test]
    fn tie_decision_displays_its_rule_and_score() {
        assert_eq!(TieDecision::Aggregate(8, 2).to_string(), "Aggregate 8–2");
        assert_eq!(TieDecision::AwayGoals(2, 1).to_string(), "Away goals 2–1");
        assert_eq!(TieDecision::Penalties(4, 3).to_string(), "Penalties 4–3");
    }

    #[test]
    fn tie_legs_expose_the_aggregate_from_the_tie_perspective() {
        let format = LegFormat::two_legged()
            .with_away_goals(true)
            .with_first_leg_host(Side::Away);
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

        let legs = results.legs(&BracketMatchId::new("TIE")).unwrap();
        assert_eq!(legs.aggregate(), (2, 2));
        assert_eq!(legs.decision(), TieDecision::AwayGoals(0, 1));
    }

    #[test]
    fn resolve_leg_results_rebuilds_a_two_legged_bracket() {
        let bracket = Bracket::new()
            .with_match(
                BracketMatch::new(
                    "SF1",
                    Participant::team(team("A")),
                    Participant::team(team("B")),
                )
                .with_two_legs(),
            )
            .with_match(
                BracketMatch::new(
                    "SF2",
                    Participant::team(team("C")),
                    Participant::team(team("D")),
                )
                .with_two_legs(),
            )
            .with_match(BracketMatch::new(
                "FINAL",
                Participant::winner("SF1"),
                Participant::winner("SF2"),
            ));

        let mut legs = HashMap::new();
        legs.insert(LegKey::first("SF1"), LegResult::new((2, 0)));
        legs.insert(LegKey::second("SF1"), LegResult::new((0, 1)));
        legs.insert(LegKey::first("SF2"), LegResult::new((1, 1)));
        legs.insert(
            LegKey::second("SF2"),
            LegResult::new((2, 2)).with_penalties((4, 3)),
        );
        legs.insert(LegKey::single("FINAL"), LegResult::new((1, 0)));

        let results = bracket
            .resolve_leg_results(&SlotAssignments::new(), &legs)
            .unwrap();

        assert_eq!(results.len(), 3);
        assert_eq!(
            results
                .get(&BracketMatchId::new("SF1"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );
        assert_eq!(
            results
                .get(&BracketMatchId::new("SF2"))
                .unwrap()
                .winner()
                .id(),
            "C"
        );
        assert_eq!(
            results
                .get(&BracketMatchId::new("FINAL"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );

        let sf1 = results.legs(&BracketMatchId::new("SF1")).unwrap();
        assert_eq!(sf1.aggregate(), (2, 1));
        assert_eq!(sf1.first().home_team().id(), "A");
        assert_eq!(sf1.second().home_team().id(), "B");

        let sf2 = results.legs(&BracketMatchId::new("SF2")).unwrap();
        assert_eq!(sf2.aggregate(), (3, 3));
        assert_eq!(sf2.decision(), TieDecision::Penalties(4, 3));
    }

    #[test]
    fn resolve_leg_results_follows_the_first_leg_host() {
        let bracket = Bracket::new().with_match(
            BracketMatch::new(
                "TIE",
                Participant::team(team("A")),
                Participant::team(team("B")),
            )
            .with_leg_format(LegFormat::two_legged().with_first_leg_host(Side::Away)),
        );

        let mut legs = HashMap::new();
        legs.insert(LegKey::first("TIE"), LegResult::new((1, 0)));
        legs.insert(LegKey::second("TIE"), LegResult::new((0, 2)));

        let results = bracket
            .resolve_leg_results(&SlotAssignments::new(), &legs)
            .unwrap();
        let tie = results.legs(&BracketMatchId::new("TIE")).unwrap();

        assert_eq!(tie.first().home_team().id(), "B");
        assert_eq!(tie.first().score(), Some((0, 1)));
        assert_eq!(tie.second().home_team().id(), "A");
        assert_eq!(tie.second().score(), Some((0, 2)));
        assert_eq!(tie.aggregate(), (1, 2));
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
    fn resolve_leg_results_skips_ties_without_a_winner() {
        let bracket = Bracket::new().with_match(
            BracketMatch::new(
                "TIE",
                Participant::team(team("A")),
                Participant::team(team("B")),
            )
            .with_two_legs(),
        );

        let mut legs = HashMap::new();
        legs.insert(LegKey::first("TIE"), LegResult::new((1, 0)));
        assert!(
            bracket
                .resolve_leg_results(&SlotAssignments::new(), &legs)
                .unwrap()
                .is_empty(),
            "one played leg cannot decide the tie"
        );

        legs.insert(LegKey::second("TIE"), LegResult::new((0, 1)));
        assert!(
            bracket
                .resolve_leg_results(&SlotAssignments::new(), &legs)
                .unwrap()
                .is_empty(),
            "a level aggregate without a shoot-out has no winner"
        );
    }

    #[test]
    fn resolve_leg_results_accepts_both_single_match_key_forms() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "FINAL",
            Participant::team(team("A")),
            Participant::team(team("B")),
        ));

        for key in [LegKey::single("FINAL"), LegKey::first("FINAL")] {
            let mut legs = HashMap::new();
            legs.insert(key.clone(), LegResult::new((1, 0)));
            let results = bracket
                .resolve_leg_results(&SlotAssignments::new(), &legs)
                .unwrap();
            assert_eq!(results.len(), 1, "key {key:?}");
            assert_eq!(
                results
                    .get(&BracketMatchId::new("FINAL"))
                    .unwrap()
                    .winner()
                    .id(),
                "A",
                "key {key:?}"
            );
        }
    }

    #[test]
    fn tie_progress_tracks_a_tie_leg_by_leg() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut progress = TieProgress::new(&fixture).unwrap();

        assert_eq!(progress.status(), TieStatus::NotStarted);
        assert_eq!(progress.aggregate(), None);
        assert!(progress.winner().is_none());

        progress
            .record_first(Match::played(None, team("A"), team("B"), 2, 0))
            .unwrap();
        assert_eq!(progress.status(), TieStatus::AwaitingSecondLeg);
        assert_eq!(progress.aggregate(), Some((2, 0)));
        assert!(progress.winner().is_none());

        progress
            .record_second(Match::played(None, team("B"), team("A"), 0, 1))
            .unwrap();
        assert_eq!(
            progress.status(),
            TieStatus::Decided(TieDecision::Aggregate(3, 0))
        );
        assert_eq!(progress.aggregate(), Some((3, 0)));
        assert_eq!(progress.winner().unwrap().id(), "A");
    }

    #[test]
    fn tie_progress_waits_for_a_shoot_out_after_a_level_tie() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut progress = TieProgress::new(&fixture).unwrap();
        progress
            .record_first(Match::played(None, team("A"), team("B"), 1, 1))
            .unwrap();
        progress
            .record_second(Match::played(None, team("B"), team("A"), 0, 0))
            .unwrap();

        assert_eq!(progress.status(), TieStatus::AwaitingPenalties);
        assert!(progress.winner().is_none());

        // A level shoot-out still has no winner.
        progress
            .record_second(Match::played(None, team("B"), team("A"), 0, 0).with_penalties(3, 3))
            .unwrap();
        assert_eq!(progress.status(), TieStatus::AwaitingPenalties);

        progress
            .record_second(Match::played(None, team("B"), team("A"), 0, 0).with_penalties(4, 3))
            .unwrap();
        assert_eq!(
            progress.status(),
            TieStatus::Decided(TieDecision::Penalties(3, 4))
        );
        assert_eq!(progress.winner().unwrap().id(), "B");
    }

    #[test]
    fn tie_progress_applies_away_goals_with_an_away_first_leg() {
        let format = LegFormat::two_legged()
            .with_away_goals(true)
            .with_first_leg_host(Side::Away);
        let fixture = two_legged_fixture(format);
        let mut progress = TieProgress::new(&fixture).unwrap();

        progress
            .record_first(Match::played(None, team("B"), team("A"), 1, 2))
            .unwrap();
        progress
            .record_second(Match::played(None, team("A"), team("B"), 0, 1))
            .unwrap();

        assert_eq!(progress.aggregate(), Some((2, 2)));
        assert_eq!(progress.away_goals(), Some((2, 1)));
        assert_eq!(
            progress.status(),
            TieStatus::Decided(TieDecision::AwayGoals(2, 1))
        );
        assert_eq!(progress.winner().unwrap().id(), "A");
    }

    #[test]
    fn tie_progress_rejects_invalid_legs_without_changing_state() {
        let single = Bracket::new()
            .with_match(BracketMatch::new(
                "FINAL",
                Participant::team(team("A")),
                Participant::team(team("B")),
            ))
            .resolve(&SlotAssignments::new(), &BracketResults::new())
            .unwrap()
            .fixtures()[0]
            .clone();
        assert!(matches!(
            TieProgress::new(&single),
            Err(BracketError::LegFormatMismatch { .. })
        ));

        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut progress = TieProgress::new(&fixture).unwrap();

        assert!(matches!(
            progress.record_second(Match::played(None, team("B"), team("A"), 0, 1)),
            Err(BracketError::LegNotPlayed {
                leg: LegIndex::First,
                ..
            })
        ));
        assert!(matches!(
            progress
                .record_first(Match::played(None, team("A"), team("B"), 1, 0).with_penalties(4, 3)),
            Err(BracketError::PenaltiesOnFirstLeg(_))
        ));
        assert!(matches!(
            progress.record_first(Match::played(None, team("A"), team("C"), 1, 0)),
            Err(BracketError::LegTeamMismatch {
                leg: LegIndex::First,
                ..
            })
        ));
        assert_eq!(progress.status(), TieStatus::NotStarted);
    }

    #[test]
    fn resolve_results_uses_dependency_order() {
        let bracket = Bracket::new()
            .with_match(BracketMatch::new(
                "FINAL",
                Participant::winner("SF1"),
                Participant::winner("SF2"),
            ))
            .with_match(BracketMatch::new(
                "SF1",
                Participant::team(team("A")),
                Participant::team(team("B")),
            ))
            .with_match(BracketMatch::new(
                "SF2",
                Participant::team(team("C")),
                Participant::team(team("D")),
            ));

        let mut scores = HashMap::new();
        scores.insert(BracketMatchId::new("SF1"), Some((1, 0)));
        scores.insert(BracketMatchId::new("SF2"), Some((2, 0)));
        scores.insert(BracketMatchId::new("FINAL"), Some((1, 0)));

        let results = bracket
            .resolve_results(&SlotAssignments::new(), &scores, &HashMap::new())
            .unwrap();

        assert_eq!(results.len(), 3);
        assert_eq!(
            results
                .get(&BracketMatchId::new("FINAL"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );
    }

    #[test]
    fn resolve_results_routes_losers_in_dependency_order() {
        let bracket = Bracket::new()
            .with_match(BracketMatch::new(
                "THIRD",
                Participant::loser("SF1"),
                Participant::loser("SF2"),
            ))
            .with_match(BracketMatch::new(
                "SF1",
                Participant::team(team("A")),
                Participant::team(team("B")),
            ))
            .with_match(BracketMatch::new(
                "SF2",
                Participant::team(team("C")),
                Participant::team(team("D")),
            ));

        let mut scores = HashMap::new();
        scores.insert(BracketMatchId::new("SF1"), Some((1, 0)));
        scores.insert(BracketMatchId::new("SF2"), Some((2, 0)));
        scores.insert(BracketMatchId::new("THIRD"), Some((1, 0)));

        let results = bracket
            .resolve_results(&SlotAssignments::new(), &scores, &HashMap::new())
            .unwrap();

        assert_eq!(
            results
                .get(&BracketMatchId::new("THIRD"))
                .unwrap()
                .winner()
                .id(),
            "B"
        );
    }

    #[test]
    fn resolve_leg_results_uses_dependency_order() {
        let bracket = Bracket::new()
            .with_match(BracketMatch::new(
                "FINAL",
                Participant::winner("SF1"),
                Participant::winner("SF2"),
            ))
            .with_match(
                BracketMatch::new(
                    "SF1",
                    Participant::team(team("A")),
                    Participant::team(team("B")),
                )
                .with_two_legs(),
            )
            .with_match(
                BracketMatch::new(
                    "SF2",
                    Participant::team(team("C")),
                    Participant::team(team("D")),
                )
                .with_two_legs(),
            );

        let mut legs = HashMap::new();
        legs.insert(LegKey::first("SF1"), LegResult::new((2, 0)));
        legs.insert(LegKey::second("SF1"), LegResult::new((0, 1)));
        legs.insert(LegKey::first("SF2"), LegResult::new((2, 0)));
        legs.insert(LegKey::second("SF2"), LegResult::new((0, 1)));
        legs.insert(LegKey::single("FINAL"), LegResult::new((1, 0)));

        let results = bracket
            .resolve_leg_results(&SlotAssignments::new(), &legs)
            .unwrap();

        assert_eq!(results.len(), 3);
        assert_eq!(
            results
                .get(&BracketMatchId::new("FINAL"))
                .unwrap()
                .winner()
                .id(),
            "A"
        );
    }

    #[test]
    fn resolve_results_rejects_two_legged_ties() {
        let bracket = Bracket::new().with_match(
            BracketMatch::new(
                "TIE",
                Participant::team(team("A")),
                Participant::team(team("B")),
            )
            .with_two_legs(),
        );

        let mut scores = HashMap::new();
        scores.insert(BracketMatchId::new("TIE"), Some((1, 0)));

        let error = bracket
            .resolve_results(&SlotAssignments::new(), &scores, &HashMap::new())
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::TwoLeggedTieInSingleMatchResults(BracketMatchId::new("TIE"))
        );
    }

    #[test]
    fn resolve_leg_results_reports_first_leg_penalties() {
        let bracket = Bracket::new().with_match(
            BracketMatch::new(
                "TIE",
                Participant::team(team("A")),
                Participant::team(team("B")),
            )
            .with_two_legs(),
        );

        let mut legs = HashMap::new();
        legs.insert(
            LegKey::first("TIE"),
            LegResult::new((1, 1)).with_penalties((4, 3)),
        );
        legs.insert(LegKey::second("TIE"), LegResult::new((0, 0)));

        let error = bracket
            .resolve_leg_results(&SlotAssignments::new(), &legs)
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::PenaltiesOnFirstLeg(BracketMatchId::new("TIE"))
        );
    }

    #[test]
    fn record_legs_rejects_a_wrong_leg_host() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut results = BracketResults::new();

        let error = results
            .record_legs(
                "TIE",
                &fixture,
                // The default format hosts the first leg at the tie's home team.
                Match::played(None, team("B"), team("A"), 1, 0),
                Match::played(None, team("B"), team("A"), 0, 1),
            )
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::LegHostMismatch {
                match_id: BracketMatchId::new("TIE"),
                leg: LegIndex::First,
                expected_home: "A".to_owned(),
                found_home: "B".to_owned(),
            }
        );
        assert!(results.is_empty(), "validation must happen before writing");
    }

    #[test]
    fn tie_progress_rejects_a_wrong_leg_host() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut progress = TieProgress::new(&fixture).unwrap();

        let error = progress
            .record_first(Match::played(None, team("B"), team("A"), 1, 0))
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::LegHostMismatch {
                match_id: BracketMatchId::new("TIE"),
                leg: LegIndex::First,
                expected_home: "A".to_owned(),
                found_home: "B".to_owned(),
            }
        );
        assert_eq!(progress.status(), TieStatus::NotStarted);
    }

    #[test]
    fn tie_progress_records_a_decided_tie_into_results() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut progress = TieProgress::new(&fixture).unwrap();
        let mut results = BracketResults::new();

        progress
            .record_first(Match::played(None, team("A"), team("B"), 2, 0))
            .unwrap();
        assert!(!progress.record_into(&mut results).unwrap());
        assert!(results.is_empty());

        progress
            .record_second(Match::played(None, team("B"), team("A"), 1, 0))
            .unwrap();
        assert!(progress.record_into(&mut results).unwrap());
        assert_eq!(
            results.decision(&BracketMatchId::new("TIE")),
            Some(TieDecision::Aggregate(2, 1))
        );
        assert!(results.has_legs(&BracketMatchId::new("TIE")));
    }

    #[test]
    fn resolve_results_reports_a_same_team_match() {
        let bracket = Bracket::new().with_match(BracketMatch::new(
            "M1",
            Participant::slot("S"),
            Participant::slot("S"),
        ));
        let slots = SlotAssignments::new().with_slot("S", team("A"));
        let mut scores = HashMap::new();
        scores.insert(BracketMatchId::new("M1"), Some((1, 0)));

        let error = bracket
            .resolve_results(&slots, &scores, &HashMap::new())
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::SameTeam {
                match_id: BracketMatchId::new("M1"),
                team_id: "A".to_owned(),
            }
        );
    }

    #[test]
    fn record_legs_rejects_a_leg_with_the_same_team_on_both_sides() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut results = BracketResults::new();

        let error = results
            .record_legs(
                "TIE",
                &fixture,
                Match::played(None, team("A"), team("A"), 1, 0),
                Match::played(None, team("B"), team("A"), 0, 0),
            )
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::LegTeamMismatch {
                match_id: BracketMatchId::new("TIE"),
                leg: LegIndex::First,
                team_id: "A".to_owned(),
            }
        );
        assert!(results.is_empty());
    }

    #[test]
    fn tie_progress_rejects_a_leg_with_the_same_team_on_both_sides() {
        let fixture = two_legged_fixture(LegFormat::two_legged());
        let mut progress = TieProgress::new(&fixture).unwrap();

        let error = progress
            .record_first(Match::played(None, team("A"), team("A"), 1, 0))
            .unwrap_err();

        assert_eq!(
            error,
            BracketError::LegTeamMismatch {
                match_id: BracketMatchId::new("TIE"),
                leg: LegIndex::First,
                team_id: "A".to_owned(),
            }
        );
    }

    #[test]
    fn first_leg_penalty_error_describes_the_first_leg() {
        let error = BracketError::PenaltiesOnFirstLeg(BracketMatchId::new("TIE"));

        assert_eq!(
            error.to_string(),
            "the first leg of bracket match \"TIE\" carries a penalty shoot-out; only the second leg may have one"
        );
    }
}
