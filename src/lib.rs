//! A small library for modelling football (soccer) tournaments.
//!
//! The crate currently provides the core building blocks inspired by the Java
//! project [kriegaex/Soccer-Table](https://github.com/kriegaex/Soccer-Table):
//!
//! * [`Team`] — a team with a stable ID and a display name.
//! * [`Match`] — a fixture with an optional date, score and penalty shoot-out.
//! * [`Group`] — a group or league with teams, matches and a table.
//! * [`Table`] / [`TableRow`] — calculated standings.
//! * [`Ranking`] — configurable ranking criteria with successor and child
//!   (direct-comparison) relations.
//! * [`QualificationRules`] — maps table positions to qualification slots,
//!   calculates conservative "assured spot" information, and offers bounded
//!   exact scenario searches.
//! * [`BestThirdRules`] — conservative and exact best-third calculations
//!   across groups.
//!
//! # Quick start
//!
//! ```
//! use football_data::{Group, Match, Ranking, Team};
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
//! # Ranking strategies
//!
//! ```
//! use football_data::{Ranking, RankingStrategy};
//!
//! // Built-in name:
//! let primera_division = RankingStrategy::PrimeraDivision.ranking();
//!
//! // Or write a custom strategy using the compact syntax:
//! let custom = Ranking::from_strategy(
//!     "Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor",
//! )
//! .unwrap();
//!
//! assert_eq!(primera_division, custom);
//! ```
//!
//! # Acknowledgements
//!
//! The design of the ranking engine and the overall model were inspired by
//! [Soccer-Table](https://github.com/kriegaex/Soccer-Table), an independent
//! Java project by Alexander Kriegisch (kriegaex). This crate is an independent
//! Rust implementation; it does not include source code from that project.
//! Some real-world test fixtures are based on its sample data.

pub mod fixture;
pub mod group;
pub mod qualification;
pub mod ranking;
pub mod table;
pub mod team;

pub use fixture::{Match, MatchDate, MatchResult};
pub use group::{CrossTableError, Group, GroupRenderOptions};
pub use qualification::{
    BestThirdRules, BestThirdStatus, ExactError, ExactOptions, PositionBounds, QualificationRules,
    QualificationSlot, SlotId, TeamQualification,
};
pub use ranking::{Criterion, Ranking, RankingParseError, RankingStrategy};
pub use table::{Table, TableError, TableRow};
pub use team::{SharedTeam, Team};

/// A league is just a group whose teams play a full or partial schedule.
///
/// This alias is provided because "league" is often more natural than "group"
/// when naming a domestic competition.
pub type League = Group;
