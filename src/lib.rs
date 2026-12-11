//! A small library for modelling football (soccer) tournaments.
//!
//! The crate currently provides the core building blocks inspired by the Java
//! project [kriegaex/Soccer-Table](https://github.com/kriegaex/Soccer-Table):
//!
//! * [`Team`] — a team with a stable ID and a display name.
//! * [`Match`] — a fixture with an optional offset-aware date, score,
//!   penalty shoot-out and venue metadata.
//! * [`Group`] — a group or league with teams, matches and a table.
//! * [`Table`] / [`TableRow`] — calculated standings.
//! * [`Ranking`] — configurable ranking criteria with successor and child
//!   (direct-comparison) relations.
//! * [`QualificationRules`] — maps table positions to qualification slots.
//!   [`QualificationModel`] selects exact points-only assurance or
//!   tie-break-aware certification; bounded exact scenario searches are
//!   available separately.
//! * [`BestThirdRules`] — best-third calculations across groups.
//!   [`BestThirdModel`] selects a bounded comparison or a bounded-then-exact
//!   fallback, with the exact search factored by independent group.
//! * [`Bracket`] — knockout stage definitions and resolution from
//!   qualification slots and recorded results, including optional two-legged
//!   ties with away-goals tie-breaking.
//!
//! # Quick start
//!
//! ```
//! use football_model::{Group, Match, Ranking, Team};
//!
//! let mut group = Group::new("demo", "Demo league", Ranking::goals_difference());
//!
//! let a = group.add_team(Team::new("A", "Team A"));
//! let b = group.add_team(Team::new("B", "Team B"));
//!
//! group
//!     .add_match(Match::played(None, a, b, 2, 0))
//!     .unwrap();
//!
//! let leader = &group.table().rows()[0];
//! assert_eq!(leader.team().id(), "A");
//! assert_eq!(leader.points(), 3);
//! assert_eq!(leader.goals_difference(), 2);
//! ```
//!
//! # Dates and venues
//!
//! A [`MatchDate`] stores the venue's wall-clock time and an optional UTC
//! offset, so fixtures can be ordered chronologically and converted to a
//! user's local time. Matches can also carry a city and stadium name.
//!
//! ```
//! use football_model::{Group, Match, MatchDate, Ranking, Team};
//!
//! let mut group = Group::new("A", "Group A", Ranking::goals_difference());
//! let cze = group.add_team(Team::new("CZE", "Czech Republic"));
//! let pol = group.add_team(Team::new("POL", "Poland"));
//!
//! let kick_off = MatchDate::with_utc_offset(2012, 6, 16, 20, 45, 120);
//! assert_eq!(kick_off.to_utc().hour(), 18);
//! assert_eq!(kick_off.to_offset(-300).hour(), 13);
//!
//! group
//!     .add_match(
//!         Match::played(Some(kick_off), cze, pol, 1, 0)
//!             .with_city("Wrocław")
//!             .with_stadium("Stadion Miejski"),
//!     )
//!     .unwrap();
//!
//! let fixture = &group.matches()[0];
//! assert_eq!(fixture.city(), Some("Wrocław"));
//! assert_eq!(fixture.stadium(), Some("Stadion Miejski"));
//! ```
//!
//! # Ranking strategies
//!
//! ```
//! use football_model::{Ranking, RankingStrategy};
//!
//! // Built-in names:
//! let primera_division = RankingStrategy::PrimeraDivision.ranking();
//! let euro_2024 = RankingStrategy::Euro2024.ranking();
//!
//! // Or write a custom strategy using the compact syntax:
//! let custom = Ranking::from_strategy(
//!     "Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor",
//! )
//! .unwrap();
//!
//! assert_eq!(primera_division, custom);
//! assert_eq!(euro_2024, custom);
//! ```
//!
//! # Acknowledgements
//!
//! The design of the ranking engine and the overall model were inspired by
//! [Soccer-Table](https://github.com/kriegaex/Soccer-Table), an independent
//! Java project by Alexander Kriegisch (kriegaex). This crate is an independent
//! Rust implementation; it does not include source code from that project.
//! Some real-world test fixtures are based on its sample data.

#![deny(missing_docs)]

pub mod bracket;
mod exact_points;
pub mod fixture;
pub mod group;
pub mod qualification;
pub mod ranking;
pub mod table;
pub mod team;

pub use bracket::{
    AllocationError, Bracket, BracketError, BracketFixture, BracketMatch, BracketMatchId,
    BracketOutcome, BracketResolution, BracketResults, FirstLegHost, LegFormat, LegIndex,
    LegResult, Participant, SlotAllocation, SlotAssignments, TieDecision, TieLegs, TieProgress,
    TieStatus,
};
pub use fixture::{Match, MatchDate, MatchResult};
pub use group::{CrossTableError, Group, GroupRenderOptions};
pub use qualification::{
    BestThirdModel, BestThirdRules, BestThirdStatus, BoundsKind, ExactError, ExactOptions,
    PositionBounds, QualificationModel, QualificationRules, QualificationSlot, QualificationStatus,
    SlotId, TeamQualification, ThirdPlaceStanding,
};
pub use ranking::{Criterion, Ranking, RankingParseError, RankingStrategy};
pub use table::{Table, TableError, TableRow};
pub use team::{SharedTeam, Team};

/// A league is just a group whose teams play a full or partial schedule.
///
/// This alias is provided because "league" is often more natural than "group"
/// when naming a domestic competition.
pub type League = Group;
