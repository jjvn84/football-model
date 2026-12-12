//! Qualification places, sound assurance models, and bounded exact scenarios.
//!
//! Tables only calculate standings. This module maps ordinal table positions
//! to qualification slots (for example Champions League, Europa League or
//! relegation) and reports which slots a team is assured of or can still
//! reach.
//!
//! The default [`QualificationModel::ExactPoints`] model is points-only but
//! accounts for the fact that rivals play each other: two rivals cannot both
//! take three points from the same remaining fixture. It is sound and
//! infallible. [`QualificationModel::Certified`] adds tie-break refinement
//! within a goal cap. Both models fall back to the conservative count when the
//! remaining-fixture graph is too irregular to solve exactly.
//!
//! Guarantees are sound: this never claims that a team is assured when it is
//! not. A more precise model can announce a guarantee or elimination earlier,
//! but it never changes a correct answer into an incorrect one.
//!
//! # Choosing a model
//!
//! [`QualificationRules::qualify_table_with`] selects the model. On the
//! path/cycle fixture graphs that occur in a league phase, the `ExactPoints`
//! model gives exact points-only endpoints from a small dynamic program.
//! `Certified` then adds a tie-break layer built from per-criterion bounds, so
//! goal difference, goals scored, wins and similar criteria can prove
//! additional guarantees and eliminations. Head-to-head rankings are left to
//! the exact search because a direct comparison depends on the tied teams'
//! mutual matches.
//!
//! [`TeamQualification::bounds_kind`] reports which model produced the bounds
//! and whether an irregular fixture graph forced the conservative fallback.
//!
//! # Exact scenarios
//!
//! [`ExactOptions`] enables a bounded exact search over the remaining
//! scorelines. It enumerates goals in `0..=max_goals_per_team` for every
//! remaining match, applies each scenario to a copy of the table, and records
//! the positions actually reached. The search is exact within that goal cap
//! and refuses to run when the configured match or scenario limits would be
//! exceeded.
//!
//! [`BestThirdRules::status_exact`] extends the same idea across groups. It
//! enumerates each group's remaining matches independently, ranks the
//! third-placed teams with a configurable [`Ranking`] (points, goal difference
//! and goals scored by default), and reports whether a team is assured of,
//! still possible for, or eliminated from the best-third route. Factoring by
//! group avoids enumerating the Cartesian product of every group's scenarios.
//!
//! # Example
//!
//! ```
//! use football_model::{Group, Match, QualificationRules, Ranking, Team};
//!
//! let mut league = Group::new("demo", "Demo league", Ranking::goals_difference());
//! let a = league.add_team(Team::new("A", "Team A"));
//! let b = league.add_team(Team::new("B", "Team B"));
//! let c = league.add_team(Team::new("C", "Team C"));
//!
//! league
//!     .add_match(Match::played(None, a.clone(), b.clone(), 2, 0))
//!     .unwrap();
//! league
//!     .add_match(Match::played(None, a, c.clone(), 1, 0))
//!     .unwrap();
//! league
//!     .add_match(Match::unplayed(None, b, c))
//!     .unwrap();
//!
//! let rules = QualificationRules::new()
//!     .slot("CL", "Champions League", 1..=1)
//!     .slot("EL", "Europa League", 2..=2);
//!
//! let qualification = league.qualify(&rules);
//! let team_a = qualification
//!     .iter()
//!     .find(|team| team.team_id() == "A")
//!     .unwrap();
//!
//! assert!(team_a.is_guaranteed("CL"));
//! ```

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt;
use std::ops::RangeInclusive;

use crate::fixture::Match;
use crate::group::Group;
use crate::ranking::{Criterion, Ranking};
use crate::table::{Table, TableRow};
use crate::team::{SharedTeam, Team};

/// A stable identifier for a qualification slot, such as `CL` or `REL`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId(String);

impl SlotId {
    /// Creates a slot ID.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The ID as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SlotId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<&str> for SlotId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

impl From<String> for SlotId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

impl PartialEq<str> for SlotId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for SlotId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// A qualification place: a destination and the table positions that reach it.
///
/// Slots use ordinal positions (`1..=n`), not shared ranks, because a fixed
/// number of teams is allocated to each destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationSlot {
    id: SlotId,
    label: String,
    positions: RangeInclusive<usize>,
}

impl QualificationSlot {
    /// Creates a slot for the given inclusive position range.
    pub fn new(
        id: impl Into<SlotId>,
        label: impl Into<String>,
        positions: RangeInclusive<usize>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            positions,
        }
    }

    /// The short ID used in rendered tables.
    pub fn id(&self) -> &SlotId {
        &self.id
    }

    /// The human-readable destination name.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The inclusive position range covered by this slot.
    pub fn positions(&self) -> &RangeInclusive<usize> {
        &self.positions
    }

    /// Whether `position` is inside this slot.
    pub fn contains(&self, position: usize) -> bool {
        self.positions.contains(&position)
    }

    /// Whether this slot overlaps `range` at all.
    pub fn overlaps(&self, range: &RangeInclusive<usize>) -> bool {
        !self.positions.is_empty()
            && !range.is_empty()
            && self.positions.start() <= range.end()
            && range.start() <= self.positions.end()
    }

    /// Whether this slot covers every position in `range`.
    pub fn covers(&self, range: &RangeInclusive<usize>) -> bool {
        !self.positions.is_empty()
            && !range.is_empty()
            && self.positions.start() <= range.start()
            && self.positions.end() >= range.end()
    }
}

/// A set of qualification slots for a competition.
///
/// Slots may overlap. [`slot_at`](QualificationRules::slot_at) returns the
/// first matching slot for rendering, while
/// [`slots_at`](QualificationRules::slots_at) returns all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QualificationRules {
    slots: Vec<QualificationSlot>,
}

/// The model used to compute position bounds for qualification slots.
///
/// Every variant is sound: it never reports a slot as guaranteed or eliminated
/// when the opposite outcome is still possible. The variants differ in
/// precision and in the assumptions they make. Exact scenario enumeration is
/// not a model variant; it is available through
/// [`QualificationRules::qualify_table_exact`], whose `Result` return type
/// makes its failure mode explicit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum QualificationModel {
    /// Exact points-only bounds that account for rivals playing each other.
    ///
    /// This is the default baseline. It needs no goal cap and never fails. If
    /// the remaining-fixture graph is too irregular for the dynamic program,
    /// the affected components fall back to the conservative calculation, so
    /// the result is never less precise than the conservative model.
    ExactPoints,
    /// Exact points plus sound criterion bounds for tie-breakers.
    ///
    /// In addition to the points model, it discards rivals that cannot outrank
    /// the target on goal difference, goals scored, wins or the other
    /// non-head-to-head criteria. `goal_cap` is the maximum number of goals
    /// either team can score in a remaining match; a larger cap is sound but
    /// less precise. Rankings with a head-to-head child fall back to the
    /// points-only refinement.
    Certified {
        /// The per-team goal cap used for the criterion bounds.
        goal_cap: u8,
    },
}

impl QualificationRules {
    /// Creates an empty rule set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a slot and returns the updated rule set, for builder-style use.
    pub fn slot(
        mut self,
        id: impl Into<SlotId>,
        label: impl Into<String>,
        positions: RangeInclusive<usize>,
    ) -> Self {
        self.slots
            .push(QualificationSlot::new(id, label, positions));
        self
    }

    /// Adds a pre-built slot.
    pub fn add_slot(&mut self, slot: QualificationSlot) -> &mut Self {
        self.slots.push(slot);
        self
    }

    /// All slots in insertion order.
    pub fn slots(&self) -> &[QualificationSlot] {
        &self.slots
    }

    /// The first slot containing `position`, if any.
    pub fn slot_at(&self, position: usize) -> Option<&QualificationSlot> {
        self.slots.iter().find(|slot| slot.contains(position))
    }

    /// All slots containing `position`.
    pub fn slots_at(&self, position: usize) -> impl Iterator<Item = &QualificationSlot> {
        self.slots
            .iter()
            .filter(move |slot| slot.contains(position))
    }

    /// Calculates qualification status using the default
    /// [`QualificationModel::ExactPoints`] model.
    ///
    /// The table should already be refreshed; use [`Table::qualify`] or
    /// [`Group::qualify`] to refresh it automatically.
    ///
    /// Use [`qualify_table_with`](Self::qualify_table_with) to request a
    /// tie-break-aware model, or
    /// [`qualify_table_exact`](Self::qualify_table_exact) to enumerate
    /// scenarios exactly.
    pub fn qualify_table(&self, table: &Table, matches: &[Match]) -> Vec<TeamQualification> {
        self.qualify_table_with(table, matches, QualificationModel::ExactPoints)
    }

    /// Calculates qualification status using `model`.
    ///
    /// This is the same contract as [`qualify_table`](Self::qualify_table),
    /// but the caller chooses the precision model. Every model is sound and
    /// infallible: the returned vector always contains one entry per table row,
    /// in table order.
    ///
    /// The table should already be refreshed.
    pub fn qualify_table_with(
        &self,
        table: &Table,
        matches: &[Match],
        model: QualificationModel,
    ) -> Vec<TeamQualification> {
        let bounds: Vec<ExactPositionBounds> = match model {
            QualificationModel::ExactPoints => {
                PositionBounds::calculate_all_exact_points(table, matches)
            }
            QualificationModel::Certified { goal_cap } => {
                PositionBounds::calculate_all_with_ranking(
                    table,
                    matches,
                    table.ranking(),
                    goal_cap,
                )
            }
        };

        self.qualify_table_with_bounds(table, &bounds)
    }

    fn qualify_table_with_bounds(
        &self,
        table: &Table,
        bounds: &[ExactPositionBounds],
    ) -> Vec<TeamQualification> {
        table
            .rows()
            .iter()
            .zip(bounds)
            .map(|(row, bounds)| {
                let position_bounds = bounds.bounds();
                let range = position_bounds.range();

                let mut guaranteed = Vec::new();
                let mut possible = Vec::new();

                for slot in &self.slots {
                    if slot.overlaps(&range) && !possible.contains(slot.id()) {
                        possible.push(slot.id().clone());
                    }
                    if slot.covers(&range) && !guaranteed.contains(slot.id()) {
                        guaranteed.push(slot.id().clone());
                    }
                }

                TeamQualification {
                    team_id: row.team().id().to_owned(),
                    position: row.position(),
                    bounds: position_bounds,
                    bounds_kind: bounds.kind(),
                    guaranteed,
                    possible,
                }
            })
            .collect()
    }

    /// Calculates qualification status by enumerating all remaining
    /// scorelines within the configured limits.
    ///
    /// The table should already be refreshed; use [`Table::qualify_exact`] or
    /// [`Group::qualify_exact`] to refresh it automatically.
    ///
    /// The search is exact within `options.max_goals_per_team()`: scorelines
    /// with more goals for either team are not considered. It returns an
    /// error when the configured match or scenario limits would be exceeded.
    pub fn qualify_table_exact(
        &self,
        table: &Table,
        matches: &[Match],
        options: ExactOptions,
    ) -> Result<Vec<TeamQualification>, ExactError> {
        let remaining_indices: Vec<usize> = matches
            .iter()
            .enumerate()
            .filter(|(_, fixture)| fixture.score().is_none())
            .map(|(index, _)| index)
            .collect();

        if remaining_indices.len() > options.max_remaining_matches() {
            return Err(ExactError::TooManyRemainingMatches {
                remaining: remaining_indices.len(),
                limit: options.max_remaining_matches(),
            });
        }

        let exponent = u32::try_from(remaining_indices.len()).unwrap_or(u32::MAX);
        let scenarios =
            match scorelines_per_match(options.max_goals_per_team()).checked_pow(exponent) {
                Some(scenarios) => scenarios,
                None => {
                    return Err(ExactError::ScenarioCountOverflow {
                        limit: options.max_scenarios(),
                    });
                }
            };

        if scenarios > options.max_scenarios() {
            return Err(ExactError::TooManyScenarios {
                scenarios,
                limit: options.max_scenarios(),
            });
        }

        let team_count = table.rows().len();
        let team_indices: HashMap<String, usize> = table
            .rows()
            .iter()
            .enumerate()
            .map(|(index, row)| (row.team().id().to_owned(), index))
            .collect();

        let mut trackers: Vec<PositionTracker> = (0..team_count)
            .map(|_| PositionTracker::new(team_count))
            .collect();

        let mut simulation = table.clone();
        let mut simulated_matches = matches.to_vec();
        enumerate_scenarios(
            &mut simulation,
            &mut simulated_matches,
            &remaining_indices,
            scenarios,
            options.max_goals_per_team(),
            &mut trackers,
            &team_indices,
        );

        Ok(table
            .rows()
            .iter()
            .map(|row| {
                let tracker = &trackers[team_indices[row.team().id()]];

                let mut guaranteed = Vec::new();
                let mut possible = Vec::new();

                for slot in &self.slots {
                    let slot_possible = (1..=team_count)
                        .any(|position| tracker.positions[position] && slot.contains(position));
                    let slot_guaranteed = (1..=team_count)
                        .filter(|&position| tracker.positions[position])
                        .all(|position| slot.contains(position));

                    if slot_possible && !possible.contains(slot.id()) {
                        possible.push(slot.id().clone());
                    }
                    if slot_guaranteed && !guaranteed.contains(slot.id()) {
                        guaranteed.push(slot.id().clone());
                    }
                }

                TeamQualification {
                    team_id: row.team().id().to_owned(),
                    position: row.position(),
                    bounds: PositionBounds {
                        best: tracker.best,
                        worst: tracker.worst,
                    },
                    bounds_kind: BoundsKind::Scenarios,
                    guaranteed,
                    possible,
                }
            })
            .collect())
    }

    /// Refreshes the table and renders it with a `Zone` column containing the
    /// first slot ID for each position.
    pub fn render_table(&self, table: &mut Table, matches: &[Match]) -> String {
        use std::fmt::Write;

        table.refresh(matches);

        let team_width = table
            .rows()
            .iter()
            .map(|row| row.team().name().chars().count())
            .max()
            .unwrap_or(4)
            .max(12);

        let zone_width = self
            .slots()
            .iter()
            .map(|slot| slot.id().as_str().chars().count())
            .max()
            .unwrap_or(4)
            .max(4);

        let mut output = String::new();

        writeln!(
            output,
            "Pos  {:<team_width$}  Pld    W    D    L   GF   GA   GD   GW  Pts  {:<zone_width$}",
            "Team", "Zone"
        )
        .expect("writing to a String cannot fail");

        writeln!(
            output,
            "---  {}  ---  ---  ---  ---  ---  ---  ---  ---  ---  {}",
            "-".repeat(team_width),
            "-".repeat(zone_width)
        )
        .expect("writing to a String cannot fail");

        for row in table.rows() {
            let zone = self
                .slot_at(row.position())
                .map(|slot| slot.id().as_str())
                .unwrap_or("");

            writeln!(
                output,
                "{:>3}  {:<team_width$}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:<zone_width$}",
                row.position(),
                row.team().name(),
                row.played(),
                row.won(),
                row.drawn(),
                row.lost(),
                row.goals_for(),
                row.goals_against(),
                row.goals_difference(),
                row.goals_away(),
                row.points(),
                zone,
            )
            .expect("writing to a String cannot fail");
        }

        output
    }
}

/// The range of final positions a team can occupy.
///
/// `best` is the highest position and `worst` the lowest. The range is always
/// non-empty and contains the team's current position. For the conservative
/// model this is an over-approximation; for the exact model the endpoints are
/// exact, but intermediate positions are not guaranteed to be reachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionBounds {
    best: usize,
    worst: usize,
}

impl PositionBounds {
    /// Calculates conservative bounds for `team_id` in `table`.
    ///
    /// Returns [`None`] if the team is not part of the table.
    pub(crate) fn calculate(table: &Table, matches: &[Match], team_id: &str) -> Option<Self> {
        let row = table.row_by_id(team_id)?;

        let min_points = row.points();
        let max_points = min_points + 3 * remaining_matches(matches, team_id);

        let mut best = 1usize;
        let mut worst = 1usize;

        for rival in table.rows() {
            if rival.team().id() == team_id {
                continue;
            }

            let rival_max = rival.points() + 3 * remaining_matches(matches, rival.team().id());

            if rival.points() > max_points {
                best += 1;
            }
            if rival_max >= min_points {
                worst += 1;
            }
        }

        Some(Self { best, worst })
    }

    /// The best (numerically lowest) position still possible.
    pub fn best(&self) -> usize {
        self.best
    }

    /// The worst (numerically highest) position still possible.
    pub fn worst(&self) -> usize {
        self.worst
    }

    /// Whether `position` is inside these bounds.
    ///
    /// For the exact model this does not necessarily mean the position is
    /// reachable.
    pub fn contains(&self, position: usize) -> bool {
        self.best <= position && position <= self.worst
    }

    /// The bounds as an inclusive range.
    pub fn range(&self) -> RangeInclusive<usize> {
        self.best..=self.worst
    }

    /// Calculates exact points-only bounds for every team in `table`.
    ///
    /// This accounts for rivals playing each other: two rivals cannot both
    /// take three points from the same remaining fixture. On the path/cycle
    /// fixture graphs that occur in a league phase, the endpoints are exact for
    /// the points-only model. The returned vector is in the same order as
    /// [`Table::rows`].
    ///
    /// "Points-only" means the bounds assume the table is decided by points.
    /// Goal difference, goals scored, head-to-head results and other ranking
    /// criteria can still move a team inside those endpoints; they cannot move
    /// it outside them.
    ///
    /// If a fixture references a team that is not in the table, or the
    /// remaining-fixture graph is too irregular to solve exactly, the bounds
    /// fall back to the conservative calculation and report
    /// [`BoundsKind::Conservative`].
    pub(crate) fn calculate_all_exact_points(
        table: &Table,
        matches: &[Match],
    ) -> Vec<ExactPositionBounds> {
        Self::exact_points_for(table, matches).unwrap_or_else(|| {
            table
                .rows()
                .iter()
                .map(|row| {
                    let bounds = Self::calculate(table, matches, row.team().id())
                        .expect("a table row's team is always present in the table");
                    ExactPositionBounds {
                        bounds,
                        kind: BoundsKind::Conservative,
                    }
                })
                .collect()
        })
    }

    fn exact_points_for(table: &Table, matches: &[Match]) -> Option<Vec<ExactPositionBounds>> {
        let mut index_by_id = HashMap::with_capacity(table.rows().len());
        for (index, row) in table.rows().iter().enumerate() {
            index_by_id.insert(row.team().id(), index);
        }

        let points: Vec<u32> = table.rows().iter().map(|row| row.points()).collect();
        let mut remaining = Vec::new();
        for fixture in matches {
            if fixture.score().is_none() {
                let home = *index_by_id.get(fixture.home_team().id())?;
                let away = *index_by_id.get(fixture.away_team().id())?;
                remaining.push((home, away));
            }
        }

        let exact = crate::exact_points::position_bounds(&points, &remaining);
        let kind = if exact.exact {
            BoundsKind::ExactPoints
        } else {
            BoundsKind::Conservative
        };

        Some(
            (0..table.rows().len())
                .map(|index| ExactPositionBounds {
                    bounds: PositionBounds {
                        best: exact.best[index],
                        worst: exact.worst[index],
                    },
                    kind,
                })
                .collect(),
        )
    }

    /// Calculates bounds using exact points and sound criterion bounds for
    /// every team in `table`.
    ///
    /// This starts from [`calculate_all_exact_points`](Self::calculate_all_exact_points)
    /// and then uses `ranking` with a per-team goal cap to discard rivals that
    /// cannot outrank the target even on tie-breakers. The result is always
    /// sound; it is reported as [`BoundsKind::Certified`] because it may still
    /// be conservative. Rankings that use a head-to-head child are not
    /// refined, since direct comparison cannot be summarised by independent
    /// per-team bounds.
    ///
    /// The goal cap is the maximum number of goals either team can score in a
    /// remaining match for the criterion bounds. Larger caps make the bounds
    /// looser; zero assumes every remaining match ends 0–0.
    ///
    /// The returned vector is in the same order as [`Table::rows`].
    pub(crate) fn calculate_all_with_ranking(
        table: &Table,
        matches: &[Match],
        ranking: &Ranking,
        goal_cap: u8,
    ) -> Vec<ExactPositionBounds> {
        let Some(exact_all) = Self::exact_points_for(table, matches) else {
            return Self::calculate_all_exact_points(table, matches);
        };

        if ranking_is_points_only(ranking) || ranking.uses_direct_comparison() {
            return exact_all;
        }

        table
            .rows()
            .iter()
            .enumerate()
            .map(|(index, target)| {
                let exact = exact_all[index];
                let mut possible_above = 0usize;
                let mut must_above = 0usize;

                for (rival_index, rival) in table.rows().iter().enumerate() {
                    if rival_index == index {
                        continue;
                    }

                    match compare_rows_bounded(target, matches, rival, matches, ranking, goal_cap) {
                        Domination::TargetAhead => {}
                        Domination::RivalAhead => {
                            possible_above += 1;
                            must_above += 1;
                        }
                        Domination::Unknown => {
                            possible_above += 1;
                        }
                    }
                }

                let best = (1 + must_above)
                    .max(exact.bounds().best())
                    .min(1 + possible_above);
                let worst = (1 + possible_above).min(exact.bounds().worst()).max(best);

                ExactPositionBounds {
                    bounds: PositionBounds { best, worst },
                    kind: BoundsKind::Certified,
                }
            })
            .collect()
    }
}

/// How a set of position bounds was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BoundsKind {
    /// The endpoints are exact for the points-only model.
    ExactPoints,
    /// The endpoints combine exact points with sound criterion bounds for
    /// goal difference, goals scored, wins and the other non-head-to-head
    /// criteria. They may still be conservative, but never overstate a team's
    /// certainty.
    Certified,
    /// The endpoints are a sound over-approximation.
    Conservative,
    /// The endpoints come from enumerating remaining scorelines. They are
    /// exact within the search's goal cap.
    Scenarios,
}

/// Position bounds together with the model that produced them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExactPositionBounds {
    bounds: PositionBounds,
    kind: BoundsKind,
}

impl ExactPositionBounds {
    /// The position bounds.
    pub(crate) fn bounds(&self) -> PositionBounds {
        self.bounds
    }

    /// How the bounds were obtained.
    pub(crate) fn kind(&self) -> BoundsKind {
        self.kind
    }
}

/// The qualification status of one team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamQualification {
    team_id: String,
    position: usize,
    bounds: PositionBounds,
    bounds_kind: BoundsKind,
    guaranteed: Vec<SlotId>,
    possible: Vec<SlotId>,
}

impl TeamQualification {
    /// The team's stable ID.
    pub fn team_id(&self) -> &str {
        &self.team_id
    }

    /// The team's current ordinal position.
    pub fn position(&self) -> usize {
        self.position
    }

    /// The position bounds.
    ///
    /// Exact for the points-only model, certified (but possibly still
    /// conservative) for [`QualificationModel::Certified`], and exact within
    /// the configured goal cap for
    /// [`QualificationRules::qualify_table_exact`]. Components that the
    /// points model cannot solve exactly fall back to the conservative count.
    pub fn bounds(&self) -> PositionBounds {
        self.bounds
    }

    /// How the position bounds were obtained.
    ///
    /// This is [`BoundsKind::ExactPoints`] or [`BoundsKind::Certified`] for
    /// the model APIs, [`BoundsKind::Conservative`] when an irregular
    /// remaining-fixture component forced a fallback, and
    /// [`BoundsKind::Scenarios`] for
    /// [`QualificationRules::qualify_table_exact`].
    pub fn bounds_kind(&self) -> BoundsKind {
        self.bounds_kind
    }

    /// The best position still possible.
    pub fn best_position(&self) -> usize {
        self.bounds.best()
    }

    /// The worst position still possible.
    pub fn worst_position(&self) -> usize {
        self.bounds.worst()
    }

    /// Slots that are guaranteed no matter how the remaining matches end.
    ///
    /// For [`QualificationRules::qualify_table_exact`] this holds within the
    /// configured goal cap.
    pub fn guaranteed(&self) -> &[SlotId] {
        &self.guaranteed
    }

    /// Slots that a reachable final position belongs to.
    ///
    /// This is an upper bound derived from the position bounds: a slot can
    /// appear here even if no exact remaining-results scenario reaches it. A
    /// slot that is absent is definitely unreachable. For the exact scenario
    /// model it is the set of slots reached by at least one enumerated
    /// scenario.
    pub fn possible(&self) -> &[SlotId] {
        &self.possible
    }

    /// Whether the team is guaranteed to reach `slot_id`.
    pub fn is_guaranteed(&self, slot_id: &str) -> bool {
        self.guaranteed.iter().any(|slot| slot.as_str() == slot_id)
    }

    /// Whether `slot_id` is among the reachable slots.
    ///
    /// See [`possible`](TeamQualification::possible) for the upper-bound
    /// caveat.
    pub fn is_possible(&self, slot_id: &str) -> bool {
        self.possible.iter().any(|slot| slot.as_str() == slot_id)
    }
}

/// Limits for the exact scenario search.
///
/// The exact backend enumerates every scoreline in
/// `0..=max_goals_per_team` for each remaining match. The result is exact
/// with respect to that cap: a scenario that needs more goals for one team is
/// not considered. Increase the cap if extreme scorelines could affect the
/// ranking.
///
/// The search is refused when the number of remaining matches or the total
/// number of scoreline combinations exceeds the configured limits. For the
/// factored best-third search, `max_scenarios` limits the sum of the
/// per-group scenario counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExactOptions {
    max_remaining_matches: usize,
    max_goals_per_team: u8,
    max_scenarios: u128,
}

impl ExactOptions {
    /// Creates options with explicit limits.
    pub const fn new(
        max_remaining_matches: usize,
        max_goals_per_team: u8,
        max_scenarios: u128,
    ) -> Self {
        Self {
            max_remaining_matches,
            max_goals_per_team,
            max_scenarios,
        }
    }

    /// The maximum number of remaining matches that may be enumerated.
    pub const fn max_remaining_matches(&self) -> usize {
        self.max_remaining_matches
    }

    /// The maximum number of goals considered for either team in one match.
    pub const fn max_goals_per_team(&self) -> u8 {
        self.max_goals_per_team
    }

    /// The maximum number of scoreline combinations that may be enumerated.
    pub const fn max_scenarios(&self) -> u128 {
        self.max_scenarios
    }

    /// Returns a copy with a different remaining-match limit.
    pub const fn with_max_remaining_matches(mut self, limit: usize) -> Self {
        self.max_remaining_matches = limit;
        self
    }

    /// Returns a copy with a different per-team goal cap.
    pub const fn with_max_goals_per_team(mut self, max_goals: u8) -> Self {
        self.max_goals_per_team = max_goals;
        self
    }

    /// Returns a copy with a different scenario limit.
    pub const fn with_max_scenarios(mut self, limit: u128) -> Self {
        self.max_scenarios = limit;
        self
    }
}

impl Default for ExactOptions {
    /// Returns limits suitable for a small tournament group.
    fn default() -> Self {
        Self {
            max_remaining_matches: 4,
            max_goals_per_team: 4,
            max_scenarios: 1_000_000,
        }
    }
}

/// Error returned when an exact search would exceed its configured limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExactError {
    /// The table has more remaining matches than the options allow.
    TooManyRemainingMatches {
        /// Number of remaining matches found in the table.
        remaining: usize,
        /// Configured maximum.
        limit: usize,
    },
    /// The number of scoreline combinations exceeds the configured limit.
    TooManyScenarios {
        /// Number of combinations that would be enumerated.
        scenarios: u128,
        /// Configured maximum.
        limit: u128,
    },
    /// The number of scoreline combinations does not fit in a `u128`.
    ScenarioCountOverflow {
        /// Configured maximum.
        limit: u128,
    },
}

impl fmt::Display for ExactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyRemainingMatches { remaining, limit } => write!(
                f,
                "exact search needs to enumerate {remaining} remaining matches, but the limit is {limit}"
            ),
            Self::TooManyScenarios { scenarios, limit } => write!(
                f,
                "exact search would enumerate {scenarios} scenarios, but the limit is {limit}"
            ),
            Self::ScenarioCountOverflow { limit } => write!(
                f,
                "the exact scenario count overflows a u128; the limit is {limit}"
            ),
        }
    }
}

impl Error for ExactError {}

/// Rules for a tournament in which the best `qualify` third-placed teams
/// advance to the next stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BestThirdRules {
    qualify: usize,
}

/// A third-placed team ordered against the third-placed teams of other groups.
///
/// The ranking uses current table statistics only: teams from different groups
/// have not played each other, so head-to-head child criteria fall through to
/// their successors. Ties that the ranking cannot break are ordered by team ID.
#[derive(Debug, Clone)]
pub struct ThirdPlaceStanding {
    team: SharedTeam,
    group_id: String,
    row: TableRow,
    status: BestThirdStatus,
}

impl ThirdPlaceStanding {
    /// The third-placed team.
    pub fn team(&self) -> &Team {
        self.team.as_ref()
    }

    /// The third-placed team as a shared handle.
    pub fn team_shared(&self) -> &SharedTeam {
        &self.team
    }

    /// The ID of the group the team finished third in.
    pub fn group_id(&self) -> &str {
        &self.group_id
    }

    /// The team's current table row.
    pub fn row(&self) -> &TableRow {
        &self.row
    }

    /// The team's default [`BestThirdStatus`].
    pub fn status(&self) -> BestThirdStatus {
        self.status
    }

    /// Whether the team is guaranteed to be among the qualifying third places.
    pub fn is_guaranteed(&self) -> bool {
        matches!(self.status, BestThirdStatus::Guaranteed)
    }

    /// Whether the team can still be among the qualifying third places.
    pub fn is_possible(&self) -> bool {
        matches!(self.status, BestThirdStatus::Possible)
    }

    /// Whether the team can no longer qualify through the third-place route.
    pub fn is_eliminated(&self) -> bool {
        matches!(self.status, BestThirdStatus::Eliminated)
    }
}

/// The model used to compute a team's best-third status.
///
/// Every variant is sound and infallible. Exact enumeration is available
/// separately through [`BestThirdRules::status_exact`], whose `Result` return
/// type makes the scenario-limit failure explicit.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum BestThirdModel<'a> {
    /// Points plus sound criterion bounds for tie-breakers.
    ///
    /// This is the default baseline. It computes the maximum points each
    /// other group's third-placed team can reach from win/draw/loss outcomes,
    /// then discards rivals that are provably behind on the ranking criteria.
    /// `goal_cap` is the maximum number of goals either team can score in a
    /// remaining match; a larger cap is sound but less precise.
    Bounded {
        /// The ranking used to compare third-placed teams from different
        /// groups.
        ranking: &'a Ranking,
        /// The per-team goal cap used for the criterion bounds.
        goal_cap: u8,
    },
    /// Bounded comparison first, exact search only when it is undecided.
    ///
    /// The bounded step uses `options.max_goals_per_team()` as its goal cap.
    /// If it already proves a guarantee, elimination or that the rule does
    /// not apply, that result is returned immediately. Otherwise the exact
    /// search runs within `options`; if its limits are exceeded, the bounded
    /// result is returned instead.
    Fallback {
        /// The ranking used for both the bounded and exact steps.
        ranking: &'a Ranking,
        /// Limits for the exact step.
        options: ExactOptions,
    },
}

impl BestThirdRules {
    /// Creates best-third rules for `qualify` qualifying teams.
    pub fn new(qualify: usize) -> Self {
        Self { qualify }
    }

    /// How many third-placed teams qualify.
    pub fn qualify(&self) -> usize {
        self.qualify
    }

    /// The default per-team goal cap used by
    /// [`status`](BestThirdRules::status).
    ///
    /// Eight goals per team is a deliberately generous bound for the
    /// criterion ranges used by [`BestThirdModel::Bounded`]. Callers that know
    /// their competition's scoring range can pass a tighter cap through
    /// [`status_with`](BestThirdRules::status_with) for more precision.
    pub const DEFAULT_GOAL_CAP: u8 = 8;

    /// The default ranking for exact best-third comparisons: points, then goal
    /// difference, then goals scored.
    ///
    /// [`status`](BestThirdRules::status) uses this ranking with
    /// [`DEFAULT_GOAL_CAP`](Self::DEFAULT_GOAL_CAP). The exact search needs a
    /// deterministic order for third-placed teams from different groups, so it
    /// uses this ranking by default. Use
    /// [`status_exact_with_ranking`](BestThirdRules::status_exact_with_ranking)
    /// to supply a competition-specific ranking.
    pub fn default_ranking() -> Ranking {
        Ranking::from_strategy("Points,GoalsDifference,GoalsFor")
            .expect("built-in best-third ranking must be valid")
    }

    /// Ranks the third-placed teams of the supplied groups.
    ///
    /// Teams are ordered by points, goal difference and goals scored. Ties
    /// unresolved by that ranking are ordered by team ID. Groups with fewer
    /// than three teams cannot contribute a third-placed team and are ignored.
    /// Each standing includes the default [`BestThirdStatus`].
    pub fn rank_thirds(&self, groups: &[&Group]) -> Vec<ThirdPlaceStanding> {
        self.rank_thirds_with_ranking(groups, &Self::default_ranking())
    }

    /// Like [`rank_thirds`](BestThirdRules::rank_thirds), but uses `ranking`
    /// to order third-placed teams from different groups.
    ///
    /// No matches are passed to the ranking, so head-to-head child criteria
    /// are equal and fall through to their successors.
    pub fn rank_thirds_with_ranking(
        &self,
        groups: &[&Group],
        ranking: &Ranking,
    ) -> Vec<ThirdPlaceStanding> {
        let tables: Vec<(&Table, &[Match])> = groups
            .iter()
            .map(|group| (group.table(), group.matches()))
            .collect();
        let mut standings = Vec::new();

        for (group, (table, _matches)) in groups.iter().zip(&tables) {
            let Some(row) = table.rows().get(2) else {
                continue;
            };
            let status = self
                .status(&tables, row.team().id())
                .unwrap_or(BestThirdStatus::Eliminated);
            standings.push(ThirdPlaceStanding {
                team: row.team_shared().clone(),
                group_id: group.id().to_owned(),
                row: row.clone(),
                status,
            });
        }

        let rows: Vec<TableRow> = standings
            .iter()
            .map(|standing| standing.row.clone())
            .collect();
        standings.sort_by(|a, b| {
            ranking
                .compare_rows(&rows, &[], &a.row, &b.row)
                .then_with(|| a.team().id().cmp(b.team().id()))
        });
        standings
    }

    /// Calculates best-third status using the default
    /// [`BestThirdModel::Bounded`] model with
    /// [`default_ranking`](Self::default_ranking) and
    /// [`DEFAULT_GOAL_CAP`](Self::DEFAULT_GOAL_CAP).
    ///
    /// The tables should already be refreshed. Returns [`None`] if the team is
    /// not present in any of them.
    ///
    /// The result concerns the best-third route only. A team that is assured
    /// of a top-two finish is reported as [`BestThirdStatus::NotApplicable`].
    pub fn status(&self, tables: &[(&Table, &[Match])], team_id: &str) -> Option<BestThirdStatus> {
        self.status_with(
            tables,
            team_id,
            BestThirdModel::Bounded {
                ranking: &Self::default_ranking(),
                goal_cap: Self::DEFAULT_GOAL_CAP,
            },
        )
    }

    /// Calculates best-third status using `model`.
    ///
    /// This is the same contract as [`status`](Self::status), but the caller
    /// chooses the precision model. Every model is sound and infallible: the
    /// result is always `Some` when `team_id` is present in one of the tables.
    ///
    /// The tables should already be refreshed. See
    /// [`status_exact`](Self::status_exact) for the fallible exact search.
    pub fn status_with(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        model: BestThirdModel<'_>,
    ) -> Option<BestThirdStatus> {
        match model {
            BestThirdModel::Bounded { ranking, goal_cap } => {
                self.status_impl(tables, team_id, Some(ranking), goal_cap)
            }
            BestThirdModel::Fallback { ranking, options } => {
                self.status_fallback(tables, team_id, ranking, options)
            }
        }
    }

    fn status_fallback(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        ranking: &Ranking,
        options: ExactOptions,
    ) -> Option<BestThirdStatus> {
        let bounded =
            self.status_impl(tables, team_id, Some(ranking), options.max_goals_per_team());
        if matches!(
            bounded,
            Some(BestThirdStatus::Guaranteed)
                | Some(BestThirdStatus::Eliminated)
                | Some(BestThirdStatus::NotApplicable)
        ) {
            return bounded;
        }

        self.status_exact_with_ranking(tables, team_id, ranking, options)
            .ok()
            .flatten()
            .or(bounded)
    }

    fn status_impl(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        ranking: Option<&Ranking>,
        goal_cap: u8,
    ) -> Option<BestThirdStatus> {
        let own_index = tables
            .iter()
            .position(|(table, _)| table.row_by_id(team_id).is_some())?;

        let (own_table, own_matches) = tables[own_index];
        let row = own_table.row_by_id(team_id)?;
        let bounds = PositionBounds::calculate(own_table, own_matches, team_id)?;

        if bounds.best() > 3 {
            return Some(BestThirdStatus::Eliminated);
        }
        if bounds.worst() < 3 {
            return Some(BestThirdStatus::NotApplicable);
        }

        let team_best_points = row.points() + 3 * remaining_matches(own_matches, team_id);
        let team_worst_points = row.points();

        let mut definitely_ahead = 0usize;
        let mut possibly_ahead = 0usize;

        for (index, (table, table_matches)) in tables.iter().enumerate() {
            if index == own_index {
                continue;
            }

            let current_points = current_third_points(table);
            let max_points = max_third_points_exact(table, table_matches)
                .or_else(|| max_third_points(table, table_matches));

            let mut definitely = current_points.is_some_and(|points| points > team_best_points);
            let mut maybe = definitely;

            if max_points.is_some_and(|points| points >= team_worst_points) {
                if let (Some(ranking), Some(target_row)) = (ranking, own_table.row_by_id(team_id)) {
                    let candidates: Vec<&TableRow> = table
                        .rows()
                        .iter()
                        .filter(|candidate| {
                            PositionBounds::calculate(table, table_matches, candidate.team().id())
                                .is_some_and(|bounds| bounds.best() <= 3 && bounds.worst() >= 3)
                        })
                        .collect();
                    let mut all_ahead = !candidates.is_empty();
                    for rival in candidates {
                        match compare_rows_bounded(
                            target_row,
                            own_matches,
                            rival,
                            table_matches,
                            ranking,
                            goal_cap,
                        ) {
                            Domination::TargetAhead => all_ahead = false,
                            Domination::RivalAhead => maybe = true,
                            Domination::Unknown => {
                                all_ahead = false;
                                maybe = true;
                            }
                        }
                    }
                    definitely |= all_ahead;
                } else {
                    maybe = true;
                }
            }

            if definitely {
                definitely_ahead += 1;
            }
            if maybe {
                possibly_ahead += 1;
            }
        }

        if definitely_ahead >= self.qualify {
            return Some(BestThirdStatus::Eliminated);
        }

        let guaranteed_third = bounds.best() == 3 && bounds.worst() == 3;
        if guaranteed_third && possibly_ahead < self.qualify {
            return Some(BestThirdStatus::Guaranteed);
        }

        Some(BestThirdStatus::Possible)
    }

    /// Convenience wrapper around [`status`](BestThirdRules::status) for
    /// groups. The groups' tables are expected to be refreshed. See
    /// [`status_in_groups_exact`](BestThirdRules::status_in_groups_exact) for a
    /// bounded exact search.
    pub fn status_in_groups(&self, groups: &[&Group], team_id: &str) -> Option<BestThirdStatus> {
        let tables: Vec<(&Table, &[Match])> = groups
            .iter()
            .map(|group| (group.table(), group.matches()))
            .collect();
        self.status(&tables, team_id)
    }

    /// Calculates exact best-third status by enumerating the remaining matches
    /// across all supplied tables.
    ///
    /// Third-placed teams are ranked with
    /// [`default_ranking`](BestThirdRules::default_ranking): points, then goal
    /// difference, then goals scored. Use
    /// [`status_exact_with_ranking`](BestThirdRules::status_exact_with_ranking)
    /// for a different ranking.
    ///
    /// Tables with fewer than three teams cannot contribute a third-placed
    /// team and are ignored. If the target team's table has fewer than three
    /// teams, the result is [`BestThirdStatus::NotApplicable`]. Returns
    /// [`None`] if the team is not present in any table. The supplied tables
    /// do not need to be refreshed; the search recalculates them for each
    /// scenario.
    ///
    /// The search is exact within `options.max_goals_per_team()`: scorelines
    /// with more goals for either team are not considered. Each group is
    /// enumerated independently and the results are combined, so the cost is
    /// the sum of the per-group searches rather than their Cartesian product.
    /// `max_remaining_matches` and `max_scenarios` apply to the total work
    /// across all supplied tables. An [`ExactError`] is returned when those
    /// limits would be exceeded.
    ///
    /// Ties that the ranking cannot break are ordered by team ID, so
    /// competitions that use a playoff for unresolved ties must model it
    /// explicitly.
    pub fn status_exact(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        options: ExactOptions,
    ) -> Result<Option<BestThirdStatus>, ExactError> {
        let ranking = Self::default_ranking();
        self.status_exact_with_ranking(tables, team_id, &ranking, options)
    }

    /// Like [`status_exact`](BestThirdRules::status_exact), but uses `ranking`
    /// to order third-placed teams from different groups.
    ///
    /// The ranking is applied without cross-group matches, so head-to-head
    /// child criteria are generally equal and fall through to their
    /// successors.
    pub fn status_exact_with_ranking(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        ranking: &Ranking,
        options: ExactOptions,
    ) -> Result<Option<BestThirdStatus>, ExactError> {
        let Some(own_index) = tables
            .iter()
            .position(|(table, _)| table.row_by_id(team_id).is_some())
        else {
            return Ok(None);
        };

        if tables[own_index].0.rows().len() < 3 {
            return Ok(Some(BestThirdStatus::NotApplicable));
        }

        let relevant_indices: Vec<usize> = tables
            .iter()
            .enumerate()
            .filter(|(_, (table, _))| table.rows().len() >= 3)
            .map(|(index, _)| index)
            .collect();

        let remaining_by_group: Vec<Vec<usize>> = relevant_indices
            .iter()
            .map(|&table_index| {
                tables[table_index]
                    .1
                    .iter()
                    .enumerate()
                    .filter(|(_, fixture)| fixture.score().is_none())
                    .map(|(match_index, _)| match_index)
                    .collect()
            })
            .collect();

        let total_remaining: usize = remaining_by_group.iter().map(Vec::len).sum();
        if total_remaining > options.max_remaining_matches() {
            return Err(ExactError::TooManyRemainingMatches {
                remaining: total_remaining,
                limit: options.max_remaining_matches(),
            });
        }

        // Points, wins and away wins can be enumerated with one win/draw/loss
        // outcome per match. Goal criteria need scorelines, but the search is
        // still factorial-free: each group is enumerated independently.
        let use_outcomes = !ranking_uses_goals(ranking) && options.max_goals_per_team() >= 1;
        let per_match = if use_outcomes {
            3
        } else {
            scorelines_per_match(options.max_goals_per_team())
        };

        let mut scenarios_by_group = Vec::with_capacity(remaining_by_group.len());
        let mut total_scenarios = 0u128;
        let mut any_remaining = false;

        for remaining in &remaining_by_group {
            let exponent = u32::try_from(remaining.len()).unwrap_or(u32::MAX);
            let scenarios = match per_match.checked_pow(exponent) {
                Some(scenarios) => scenarios,
                None => {
                    return Err(ExactError::ScenarioCountOverflow {
                        limit: options.max_scenarios(),
                    });
                }
            };

            if !remaining.is_empty() {
                any_remaining = true;
                total_scenarios = match total_scenarios.checked_add(scenarios) {
                    Some(total) => total,
                    None => {
                        return Err(ExactError::ScenarioCountOverflow {
                            limit: options.max_scenarios(),
                        });
                    }
                };
            }

            scenarios_by_group.push(scenarios);
        }

        // With no remaining matches anywhere there is exactly one scenario.
        if !any_remaining {
            total_scenarios = 1;
        }

        if total_scenarios > options.max_scenarios() {
            return Err(ExactError::TooManyScenarios {
                scenarios: total_scenarios,
                limit: options.max_scenarios(),
            });
        }

        let own_relevant_index = relevant_indices
            .iter()
            .position(|&index| index == own_index)
            .expect("the target team's table has at least three rows");

        let mut simulations: Vec<Table> = relevant_indices
            .iter()
            .map(|&index| tables[index].0.clone())
            .collect();
        let mut simulated_matches: Vec<Vec<Match>> = relevant_indices
            .iter()
            .map(|&index| tables[index].1.to_vec())
            .collect();

        let mut always_top_two = true;
        let mut always_third = true;
        let mut target_third_rows = Vec::new();
        let mut seen_target_rows = HashSet::new();

        enumerate_group_scenarios(
            &mut simulations[own_relevant_index],
            &mut simulated_matches[own_relevant_index],
            &remaining_by_group[own_relevant_index],
            scenarios_by_group[own_relevant_index],
            options.max_goals_per_team(),
            use_outcomes,
            |table| {
                let row = table
                    .row_by_id(team_id)
                    .expect("the target team is present in its own table");
                if row.position() > 2 {
                    always_top_two = false;
                }
                if row.position() == 3 {
                    if seen_target_rows.insert(third_row_key(row)) {
                        target_third_rows.push(row.clone());
                    }
                } else {
                    always_third = false;
                }
            },
        );

        let mut other_third_rows = Vec::new();
        for (relevant_index, (table, matches)) in simulations
            .iter_mut()
            .zip(simulated_matches.iter_mut())
            .enumerate()
        {
            if relevant_index == own_relevant_index {
                continue;
            }

            let mut rows = Vec::new();
            let mut seen = HashSet::new();
            enumerate_group_scenarios(
                table,
                matches,
                &remaining_by_group[relevant_index],
                scenarios_by_group[relevant_index],
                options.max_goals_per_team(),
                use_outcomes,
                |table| {
                    if let Some(third) = table.rows().get(2)
                        && seen.insert(third_row_key(third))
                    {
                        rows.push(third.clone());
                    }
                },
            );
            other_third_rows.push(rows);
        }

        let mut always_qualifying_third = always_third;
        let mut ever_qualifying_third = false;

        for target in &target_third_rows {
            let mut max_ahead = 0;
            let mut min_ahead = 0;

            for rows in &other_third_rows {
                let can_exceed = rows
                    .iter()
                    .any(|row| compare_third_rows(ranking, row, target) == Ordering::Less);
                let must_exceed = !rows.is_empty()
                    && rows
                        .iter()
                        .all(|row| compare_third_rows(ranking, row, target) == Ordering::Less);

                if can_exceed {
                    max_ahead += 1;
                }
                if must_exceed {
                    min_ahead += 1;
                }
            }

            if max_ahead >= self.qualify {
                always_qualifying_third = false;
            }
            if min_ahead < self.qualify {
                ever_qualifying_third = true;
            }
        }

        let status = if always_top_two {
            BestThirdStatus::NotApplicable
        } else if always_qualifying_third {
            BestThirdStatus::Guaranteed
        } else if ever_qualifying_third {
            BestThirdStatus::Possible
        } else {
            BestThirdStatus::Eliminated
        };

        Ok(Some(status))
    }

    /// Convenience wrapper around
    /// [`status_exact`](BestThirdRules::status_exact) for groups.
    pub fn status_in_groups_exact(
        &self,
        groups: &[&Group],
        team_id: &str,
        options: ExactOptions,
    ) -> Result<Option<BestThirdStatus>, ExactError> {
        let tables: Vec<(&Table, &[Match])> = groups
            .iter()
            .map(|group| (group.table(), group.matches()))
            .collect();
        self.status_exact(&tables, team_id, options)
    }

    /// Convenience wrapper around
    /// [`status_exact_with_ranking`](BestThirdRules::status_exact_with_ranking)
    /// for groups.
    pub fn status_in_groups_exact_with_ranking(
        &self,
        groups: &[&Group],
        team_id: &str,
        ranking: &Ranking,
        options: ExactOptions,
    ) -> Result<Option<BestThirdStatus>, ExactError> {
        let tables: Vec<(&Table, &[Match])> = groups
            .iter()
            .map(|group| (group.table(), group.matches()))
            .collect();
        self.status_exact_with_ranking(&tables, team_id, ranking, options)
    }
}

/// The status of a team in the best-third race.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BestThirdStatus {
    /// The team is assured of a top-two finish, so the best-third rule does
    /// not apply.
    NotApplicable,
    /// The team is guaranteed to be one of the qualifying third-placed teams.
    Guaranteed,
    /// The team could still be one of the qualifying third-placed teams.
    ///
    /// The bounds-based models treat this as an upper bound. The exact search
    /// only reports it when at least one enumerated scenario puts the team in
    /// a qualifying third-placed spot.
    Possible,
    /// The team cannot be one of the qualifying third-placed teams. The team
    /// may still qualify directly through a top-two finish.
    ///
    /// The exact search reports this when no enumerated scenario qualifies.
    /// A bounds-based model may still report [`Possible`](Self::Possible) when
    /// goal difference or another tie-breaker could decide the race.
    Eliminated,
}

/// A team's overall qualification outcome across its group position and the
/// best-third route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QualificationStatus {
    /// The team is assured of finishing first in its group.
    GroupWinner,
    /// The team is assured of finishing second in its group.
    GroupRunnerUp,
    /// The team is assured of a top-two finish, but not of which position.
    TopTwo,
    /// The team is assured of qualifying as a best third-placed team.
    BestThird,
    /// The team cannot qualify by either route.
    Eliminated,
    /// No qualification route is settled yet.
    Undecided,
}

impl QualificationStatus {
    /// Combines a team's group qualification with its best-third status.
    pub fn combine(qualification: &TeamQualification, third: Option<BestThirdStatus>) -> Self {
        let bounds = qualification.bounds();
        if bounds.best() == 1 && bounds.worst() == 1 {
            return Self::GroupWinner;
        }
        if bounds.best() == 2 && bounds.worst() == 2 {
            return Self::GroupRunnerUp;
        }
        if bounds.worst() <= 2 {
            return Self::TopTwo;
        }
        if third == Some(BestThirdStatus::Guaranteed) {
            return Self::BestThird;
        }
        if qualification.possible().is_empty() && third == Some(BestThirdStatus::Eliminated) {
            return Self::Eliminated;
        }
        Self::Undecided
    }

    /// Whether this status guarantees a place in the next stage.
    pub fn is_qualified(self) -> bool {
        matches!(
            self,
            Self::GroupWinner | Self::GroupRunnerUp | Self::TopTwo | Self::BestThird
        )
    }

    /// A short badge label for this status, empty when it is undecided.
    pub fn label(self) -> &'static str {
        match self {
            Self::GroupWinner => "Qualified (1st)",
            Self::GroupRunnerUp => "Qualified (2nd)",
            Self::TopTwo => "Qualified",
            Self::BestThird => "Qualified (best third)",
            Self::Eliminated => "Eliminated",
            Self::Undecided => "",
        }
    }
}

fn remaining_matches(matches: &[Match], team_id: &str) -> u32 {
    matches
        .iter()
        .filter(|fixture| {
            fixture.score().is_none()
                && (fixture.home_team().id() == team_id || fixture.away_team().id() == team_id)
        })
        .count() as u32
}

fn current_third_points(table: &Table) -> Option<u32> {
    table.rows().get(2).map(|row| row.points())
}

fn max_third_points(table: &Table, matches: &[Match]) -> Option<u32> {
    let mut maxima: Vec<u32> = table
        .rows()
        .iter()
        .map(|row| row.points() + 3 * remaining_matches(matches, row.team().id()))
        .collect();

    maxima.sort_unstable_by(|left, right| right.cmp(left));
    maxima.get(2).copied()
}

fn third_highest_points(table: &Table) -> Option<u32> {
    let mut points: Vec<u32> = table.rows().iter().map(|row| row.points()).collect();
    points.sort_unstable_by(|left, right| right.cmp(left));
    points.get(2).copied()
}

/// The highest points total the third-placed team can reach, enumerating only
/// win/draw/loss outcomes for the group's remaining matches.
///
/// This is tighter than `max_third_points`: two clubs that still play each
/// other cannot both earn three points from that match. Only `3^n` outcomes
/// are considered (six matches in a four-team group), so this is cheap enough
/// to use from the conservative status calculation.
fn max_third_points_exact(table: &Table, matches: &[Match]) -> Option<u32> {
    if table.rows().len() < 3 {
        return None;
    }

    let remaining: Vec<usize> = matches
        .iter()
        .enumerate()
        .filter(|(_, fixture)| fixture.score().is_none())
        .map(|(index, _)| index)
        .collect();

    let mut best = third_highest_points(table).unwrap_or(0);
    let mut simulation = table.clone();
    let mut simulated_matches = matches.to_vec();
    search_max_third_points(
        &mut simulation,
        &mut simulated_matches,
        &remaining,
        0,
        &mut best,
    );
    Some(best)
}

fn search_max_third_points(
    table: &mut Table,
    matches: &mut [Match],
    remaining: &[usize],
    depth: usize,
    best: &mut u32,
) {
    if depth == remaining.len() {
        if let Some(points) = third_highest_points(table) {
            *best = (*best).max(points);
        }
        return;
    }

    if max_third_points(table, matches).is_some_and(|upper| upper <= *best) {
        return;
    }

    for score in [(1u8, 0u8), (0, 0), (0, 1)] {
        matches[remaining[depth]].set_score(score.0, score.1);
        table.refresh(matches);
        search_max_third_points(table, matches, remaining, depth + 1, best);
    }
}

#[derive(Debug, Clone, Copy)]
struct ValueBounds {
    min: i64,
    max: i64,
}

impl ValueBounds {
    fn exact(value: i64) -> Self {
        Self {
            min: value,
            max: value,
        }
    }
}

fn criterion_bounds(
    row: &TableRow,
    matches: &[Match],
    criterion: Criterion,
    goal_cap: u8,
) -> ValueBounds {
    let remaining = i64::from(remaining_matches(matches, row.team().id()));
    let goals = i64::from(goal_cap) * remaining;
    match criterion {
        Criterion::Points => ValueBounds {
            min: i64::from(row.points()),
            max: i64::from(row.points()) + 3 * remaining,
        },
        Criterion::GoalsDifference => ValueBounds {
            min: i64::from(row.goals_difference()) - goals,
            max: i64::from(row.goals_difference()) + goals,
        },
        Criterion::GoalsFor => ValueBounds {
            min: i64::from(row.goals_for()),
            max: i64::from(row.goals_for()) + goals,
        },
        Criterion::GoalsAway => ValueBounds {
            min: i64::from(row.goals_away()),
            max: i64::from(row.goals_away()) + goals,
        },
        Criterion::Wins => ValueBounds {
            min: i64::from(row.won()),
            max: i64::from(row.won()) + remaining,
        },
        Criterion::AwayWins => ValueBounds {
            min: i64::from(row.wins_away()),
            max: i64::from(row.wins_away()) + remaining,
        },
        Criterion::Tiebreak => ValueBounds::exact(i64::from(row.tiebreak())),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Domination {
    TargetAhead,
    RivalAhead,
    Unknown,
}

/// Compares a target row with a rival row using bounds on every criterion.
/// Head-to-head children are ignored: third-place teams from different groups
/// never play each other, so those criteria fall through to their successors.
fn compare_rows_bounded(
    target: &TableRow,
    target_matches: &[Match],
    rival: &TableRow,
    rival_matches: &[Match],
    ranking: &Ranking,
    goal_cap: u8,
) -> Domination {
    let mut current = ranking;
    loop {
        let criterion = current.criterion();
        let ours = criterion_bounds(target, target_matches, criterion, goal_cap);
        let theirs = criterion_bounds(rival, rival_matches, criterion, goal_cap);

        if theirs.max < ours.min {
            return Domination::TargetAhead;
        }
        if theirs.min > ours.max {
            return Domination::RivalAhead;
        }
        if ours.min != ours.max || theirs.min != theirs.max {
            return Domination::Unknown;
        }

        let Some(next) = current.successor() else {
            break;
        };
        current = next;
    }

    match target.team().id().cmp(rival.team().id()) {
        Ordering::Less => Domination::TargetAhead,
        Ordering::Greater => Domination::RivalAhead,
        Ordering::Equal => Domination::Unknown,
    }
}

fn ranking_is_points_only(ranking: &Ranking) -> bool {
    ranking.criterion() == Criterion::Points
        && ranking.child().is_none()
        && ranking.successor().is_none()
}

/// Whether any criterion in the ranking needs goal counts rather than just
/// win/draw/loss outcomes.
fn ranking_uses_goals(ranking: &Ranking) -> bool {
    matches!(
        ranking.criterion(),
        Criterion::GoalsDifference | Criterion::GoalsFor | Criterion::GoalsAway
    ) || ranking.child().is_some_and(ranking_uses_goals)
        || ranking.successor().is_some_and(ranking_uses_goals)
}

/// A hashable identifier for the statistics that can affect a third-place
/// comparison. The team ID is included because it is the final tie-breaker.
type ThirdRowKey = (String, u32, i32, u32, u32, u32, u32, i32);

fn third_row_key(row: &TableRow) -> ThirdRowKey {
    (
        row.team().id().to_owned(),
        row.points(),
        row.goals_difference(),
        row.goals_for(),
        row.goals_away(),
        row.won(),
        row.wins_away(),
        row.tiebreak(),
    )
}

fn compare_third_rows(ranking: &Ranking, left: &TableRow, right: &TableRow) -> Ordering {
    let rows = [left.clone(), right.clone()];
    ranking
        .compare_rows(&rows, &[], &rows[0], &rows[1])
        .then_with(|| rows[0].team().id().cmp(rows[1].team().id()))
}

fn enumerate_group_scenarios(
    table: &mut Table,
    matches: &mut [Match],
    remaining: &[usize],
    scenarios: u128,
    max_goals_per_team: u8,
    use_outcomes: bool,
    mut visit: impl FnMut(&Table),
) {
    if use_outcomes {
        const OUTCOMES: [(u8, u8); 3] = [(1, 0), (0, 0), (0, 1)];

        for scenario in 0..scenarios {
            let mut value = scenario;
            for &match_index in remaining {
                let outcome = (value % 3) as usize;
                value /= 3;
                let (home, away) = OUTCOMES[outcome];
                matches[match_index].set_score(home, away);
            }
            table.refresh(matches);
            visit(table);
        }
        return;
    }

    let goals_per_team = u128::from(max_goals_per_team) + 1;
    let scorelines = goals_per_team * goals_per_team;

    for scenario in 0..scenarios {
        let mut value = scenario;
        for &match_index in remaining {
            let scoreline = value % scorelines;
            value /= scorelines;
            let home = (scoreline / goals_per_team) as u8;
            let away = (scoreline % goals_per_team) as u8;
            matches[match_index].set_score(home, away);
        }
        table.refresh(matches);
        visit(table);
    }
}

fn scorelines_per_match(max_goals_per_team: u8) -> u128 {
    let goals = u128::from(max_goals_per_team) + 1;
    goals * goals
}

struct PositionTracker {
    best: usize,
    worst: usize,
    positions: Vec<bool>,
}

impl PositionTracker {
    fn new(team_count: usize) -> Self {
        Self {
            best: usize::MAX,
            worst: 0,
            positions: vec![false; team_count + 1],
        }
    }
}

fn enumerate_scenarios(
    table: &mut Table,
    matches: &mut [Match],
    remaining_indices: &[usize],
    scenarios: u128,
    max_goals_per_team: u8,
    trackers: &mut [PositionTracker],
    team_indices: &HashMap<String, usize>,
) {
    let goals_per_team = u128::from(max_goals_per_team) + 1;
    let scorelines = goals_per_team * goals_per_team;

    for scenario in 0..scenarios {
        let mut remaining = scenario;

        for &match_index in remaining_indices {
            let scoreline = remaining % scorelines;
            remaining /= scorelines;

            let home_goals = (scoreline / goals_per_team) as u8;
            let away_goals = (scoreline % goals_per_team) as u8;

            matches[match_index].set_score(home_goals, away_goals);
        }

        table.refresh(matches);

        for row in table.rows() {
            let tracker = &mut trackers[team_indices[row.team().id()]];
            let position = row.position();

            tracker.best = tracker.best.min(position);
            tracker.worst = tracker.worst.max(position);
            tracker.positions[position] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Match;
    use crate::ranking::Ranking;
    use crate::team::Team;
    use std::sync::Arc;

    fn team(id: &str) -> crate::team::SharedTeam {
        Arc::new(Team::new(id, id))
    }

    fn four_team_table() -> (Table, Vec<Match>) {
        let a = team("A");
        let b = team("B");
        let c = team("C");
        let d = team("D");

        let mut table = Table::new(Ranking::goals_difference());
        for team in [a.clone(), b.clone(), c.clone(), d.clone()] {
            table.add_team(team);
        }

        // A and B each win all four matches against C and D.
        let mut matches = vec![
            Match::played(None, a.clone(), c.clone(), 2, 0),
            Match::played(None, c.clone(), a.clone(), 0, 2),
            Match::played(None, a.clone(), d.clone(), 2, 0),
            Match::played(None, d.clone(), a.clone(), 0, 2),
            Match::played(None, b.clone(), c.clone(), 2, 0),
            Match::played(None, c.clone(), b.clone(), 0, 2),
            Match::played(None, b.clone(), d.clone(), 2, 0),
            Match::played(None, d.clone(), b.clone(), 0, 2),
        ];

        // A-B and C-D are still to be played.
        matches.push(Match::unplayed(None, a, b));
        matches.push(Match::unplayed(None, c, d));

        table.refresh(&matches);
        (table, matches)
    }

    fn rivals_play_each_other_table() -> (Table, Vec<Match>) {
        let t = team("T");
        let r1 = team("R1");
        let r2 = team("R2");

        let mut table = Table::new(Ranking::goals_difference());
        for team in [t.clone(), r1.clone(), r2.clone()] {
            table.add_team(team);
        }

        let mut matches = vec![
            Match::played(None, t.clone(), r1.clone(), 1, 0),
            Match::played(None, t.clone(), r2.clone(), 1, 0),
            Match::played(None, r1.clone(), r2.clone(), 5, 0),
            Match::played(None, r2.clone(), r1.clone(), 5, 0),
        ];
        matches.push(Match::unplayed(None, r1, r2));

        table.refresh(&matches);
        (table, matches)
    }

    #[test]
    fn third_place_maximum_accounts_for_rivals_playing_each_other() {
        let (table, matches) = rivals_play_each_other_table();

        assert_eq!(max_third_points(&table, &matches), Some(6));
        assert_eq!(max_third_points_exact(&table, &matches), Some(4));
    }

    #[test]
    fn calculates_conservative_position_bounds() {
        let (table, matches) = four_team_table();

        let a = PositionBounds::calculate(&table, &matches, "A").unwrap();
        let c = PositionBounds::calculate(&table, &matches, "C").unwrap();

        assert_eq!((a.best(), a.worst()), (1, 2));
        assert_eq!((c.best(), c.worst()), (3, 4));
    }

    #[test]
    fn marks_guaranteed_and_possible_slots() {
        let (table, matches) = four_team_table();
        let rules = QualificationRules::new()
            .slot("CL", "Champions League", 1..=2)
            .slot("EL", "Europa League", 3..=3)
            .slot("REL", "Relegation", 4..=4);

        let qualification = rules.qualify_table(&table, &matches);
        let a = qualification
            .iter()
            .find(|team| team.team_id() == "A")
            .unwrap();
        let c = qualification
            .iter()
            .find(|team| team.team_id() == "C")
            .unwrap();

        assert!(a.is_guaranteed("CL"));
        assert!(a.is_possible("CL"));
        assert!(!a.is_possible("EL"));

        assert!(!c.is_guaranteed("EL"));
        assert!(c.is_possible("EL"));
        assert!(c.is_possible("REL"));
    }

    #[test]
    fn renders_a_zone_column() {
        let (mut table, matches) = four_team_table();
        let rules = QualificationRules::new()
            .slot("CL", "Champions League", 1..=2)
            .slot("REL", "Relegation", 4..=4);

        let rendered = rules.render_table(&mut table, &matches);

        assert!(rendered.contains("Zone"));
        assert!(rendered.contains("CL"));
        assert!(rendered.contains("REL"));
    }

    #[test]
    fn exact_points_match_scenario_exact_without_remaining_matches() {
        let group = best_third_group("A");
        let table = group.table();
        let matches = group.matches();
        let rules = QualificationRules::new()
            .slot("TOP", "Top two", 1..=2)
            .slot("BOTTOM", "Bottom two", 3..=4);

        let points = rules.qualify_table(table, matches);
        let exact = rules
            .qualify_table_exact(table, matches, ExactOptions::default())
            .unwrap();

        assert_eq!(points.len(), exact.len());

        for (points, exact) in points.iter().zip(&exact) {
            assert_eq!(points.team_id(), exact.team_id());
            assert_eq!(points.position(), exact.position());
            assert_eq!(points.best_position(), exact.best_position());
            assert_eq!(points.worst_position(), exact.worst_position());
            assert_eq!(points.guaranteed(), exact.guaranteed());
            assert_eq!(points.possible(), exact.possible());
        }
    }

    #[test]
    fn qualification_status_combines_group_and_best_third() {
        let a = team("A");
        let b = team("B");
        let c = team("C");
        let d = team("D");
        let mut table = Table::new(Ranking::goals_difference());
        for team in [&a, &b, &c, &d] {
            table.add_team(team.clone());
        }
        let matches: Vec<Match> = [(&a, &b), (&a, &c), (&a, &d), (&b, &c), (&b, &d), (&c, &d)]
            .into_iter()
            .map(|(home, away)| Match::played(None, home.clone(), away.clone(), 1, 0))
            .collect();
        table.refresh(&matches);

        let rules =
            QualificationRules::new()
                .slot("W", "Winner", 1..=1)
                .slot("R", "Runner-up", 2..=2);
        let statuses = rules.qualify_table(&table, &matches);

        let winner = statuses
            .iter()
            .find(|entry| entry.team_id() == "A")
            .unwrap();
        let status = QualificationStatus::combine(winner, None);
        assert_eq!(status, QualificationStatus::GroupWinner);
        assert!(status.is_qualified());
        assert_eq!(status.label(), "Qualified (1st)");

        let last = statuses
            .iter()
            .find(|entry| entry.team_id() == "D")
            .unwrap();
        assert_eq!(
            QualificationStatus::combine(last, Some(BestThirdStatus::Eliminated)),
            QualificationStatus::Eliminated
        );
    }

    #[test]
    fn exact_points_tighten_bounds_when_rivals_play_each_other() {
        let (table, matches) = rivals_play_each_other_table();
        let rules = QualificationRules::new()
            .slot("CL", "Champions League", 1..=2)
            .slot("EL", "Europa League", 3..=3);

        let conservative = PositionBounds::calculate(&table, &matches, "T").unwrap();
        let exact_points =
            rules.qualify_table_with(&table, &matches, QualificationModel::ExactPoints);
        let exact = rules
            .qualify_table_exact(&table, &matches, ExactOptions::default())
            .unwrap();

        let exact_points_t = exact_points
            .iter()
            .find(|team| team.team_id() == "T")
            .unwrap();
        let exact_t = exact.iter().find(|team| team.team_id() == "T").unwrap();

        assert_eq!((conservative.best(), conservative.worst()), (1, 3));

        assert_eq!(
            (
                exact_points_t.best_position(),
                exact_points_t.worst_position()
            ),
            (1, 2)
        );
        assert!(exact_points_t.is_guaranteed("CL"));
        assert!(!exact_points_t.is_possible("EL"));

        assert_eq!((exact_t.best_position(), exact_t.worst_position()), (1, 2));
        assert!(exact_t.is_guaranteed("CL"));
        assert!(!exact_t.is_possible("EL"));
    }

    #[test]
    fn exact_rejects_too_many_remaining_matches() {
        let (table, matches) = four_team_table();
        let rules = QualificationRules::new();
        let options = ExactOptions::default().with_max_remaining_matches(1);

        let error = rules
            .qualify_table_exact(&table, &matches, options)
            .unwrap_err();

        assert_eq!(
            error,
            ExactError::TooManyRemainingMatches {
                remaining: 2,
                limit: 1,
            }
        );
    }

    #[test]
    fn exact_rejects_too_many_scenarios() {
        let (table, matches) = four_team_table();
        let rules = QualificationRules::new();
        let options = ExactOptions::new(2, 10, 100);

        let error = rules
            .qualify_table_exact(&table, &matches, options)
            .unwrap_err();

        assert_eq!(
            error,
            ExactError::TooManyScenarios {
                scenarios: 14_641,
                limit: 100,
            }
        );
    }

    #[test]
    fn exact_rejects_scenario_count_overflow() {
        let (mut table, mut matches) = four_team_table();
        let a = table.row_by_id("A").unwrap().team_shared().clone();
        let b = table.row_by_id("B").unwrap().team_shared().clone();

        for _ in 0..6 {
            matches.push(Match::unplayed(None, a.clone(), b.clone()));
        }
        table.refresh(&matches);

        let rules = QualificationRules::new();
        let options = ExactOptions::new(8, 255, u128::MAX);

        let error = rules
            .qualify_table_exact(&table, &matches, options)
            .unwrap_err();

        assert_eq!(
            error,
            ExactError::ScenarioCountOverflow { limit: u128::MAX }
        );
    }

    fn best_third_group(id: &str) -> Group {
        let mut group = Group::new(id, id, Ranking::goals_difference());
        let mut teams = Vec::new();
        for index in 1..=4 {
            teams.push(group.add_team(Team::new(format!("{id}{index}"), format!("{id} {index}"))));
        }

        for (home, away, home_score, away_score) in [
            (0, 1, 1, 0),
            (0, 2, 1, 0),
            (0, 3, 1, 0),
            (1, 2, 1, 0),
            (1, 3, 1, 0),
            (2, 3, 1, 0),
        ] {
            group
                .add_match(Match::played(
                    None,
                    teams[home].clone(),
                    teams[away].clone(),
                    home_score,
                    away_score,
                ))
                .unwrap();
        }

        group
    }

    /// A fully played group whose third-placed team has three points, `third_for`
    /// goals scored and `third_against` goals conceded.
    fn group_with_third_record(id: &str, third_for: u8, third_against: u8) -> Group {
        assert!(third_for >= 1, "the third-placed team needs a win");
        assert!(
            third_against >= 1,
            "the third-placed team needs at least one goal against"
        );

        let mut group = Group::new(id, id, Ranking::goals_difference());
        let first = group.add_team(Team::new(format!("{id}1"), format!("{id} 1")));
        let second = group.add_team(Team::new(format!("{id}2"), format!("{id} 2")));
        let third = group.add_team(Team::new(format!("{id}3"), format!("{id} 3")));
        let fourth = group.add_team(Team::new(format!("{id}4"), format!("{id} 4")));

        for opponent in [&second, &third, &fourth] {
            group
                .add_match(Match::played(None, first.clone(), opponent.clone(), 1, 0))
                .unwrap();
        }

        let second_goals = third_against - 1;
        group
            .add_match(Match::played(
                None,
                second.clone(),
                third.clone(),
                second_goals,
                0,
            ))
            .unwrap();
        group
            .add_match(Match::played(None, second, fourth.clone(), 1, 0))
            .unwrap();
        group
            .add_match(Match::played(None, third, fourth, third_for, 0))
            .unwrap();

        group
    }

    /// A group in which the third-placed team is already assured of finishing
    /// third, but its goal difference depends on a remaining match.
    fn group_with_remaining_third_match() -> Group {
        let mut group = Group::new("A", "Group A", Ranking::goals_difference());
        let first = group.add_team(Team::new("A1", "A 1"));
        let second = group.add_team(Team::new("A2", "A 2"));
        let third = group.add_team(Team::new("A3", "A 3"));
        let fourth = group.add_team(Team::new("A4", "A 4"));

        for opponent in [&second, &third, &fourth] {
            group
                .add_match(Match::played(None, first.clone(), opponent.clone(), 1, 0))
                .unwrap();
        }

        for opponent in [&third, &fourth] {
            group
                .add_match(Match::played(None, second.clone(), opponent.clone(), 20, 0))
                .unwrap();
        }

        group
            .add_match(Match::played(None, third.clone(), fourth.clone(), 20, 0))
            .unwrap();
        group
            .add_match(Match::unplayed(None, third, fourth))
            .unwrap();

        group
    }

    #[test]
    fn guarantees_a_best_third_when_only_one_other_group_can_match() {
        let a = best_third_group("A");
        let b = best_third_group("B");

        let rules = BestThirdRules::new(2);
        let groups = [&a, &b];

        assert_eq!(
            rules.status_in_groups(&groups, "A3"),
            Some(BestThirdStatus::Guaranteed)
        );
        assert_eq!(
            rules.status_in_groups(&groups, "A1"),
            Some(BestThirdStatus::NotApplicable)
        );
    }

    #[test]
    fn bounded_best_third_matches_exact_without_remaining_matches() {
        let a = best_third_group("A");
        let b = best_third_group("B");
        let groups = [&a, &b];
        let rules = BestThirdRules::new(2);

        for team in ["A1", "A2", "A3", "A4", "B1", "B2", "B3", "B4"] {
            assert_eq!(
                rules.status_in_groups(&groups, team),
                rules
                    .status_in_groups_exact(&groups, team, ExactOptions::default())
                    .unwrap(),
                "status differs for {team}"
            );
        }
    }

    #[test]
    fn exact_best_third_reports_top_two_and_bottom_teams() {
        let a = best_third_group("A");
        let b = best_third_group("B");
        let groups = [&a, &b];
        let rules = BestThirdRules::new(2);

        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A1", ExactOptions::default())
                .unwrap(),
            Some(BestThirdStatus::NotApplicable)
        );
        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A4", ExactOptions::default())
                .unwrap(),
            Some(BestThirdStatus::Eliminated)
        );
    }

    #[test]
    fn exact_best_third_can_prove_a_guarantee_that_the_bounded_model_cannot() {
        let a = group_with_remaining_third_match();
        let b = group_with_third_record("B", 1, 40);
        let groups = [&a, &b];
        let rules = BestThirdRules::new(1);

        assert_eq!(
            rules.status_in_groups(&groups, "A3"),
            Some(BestThirdStatus::Possible)
        );
        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A3", ExactOptions::default())
                .unwrap(),
            Some(BestThirdStatus::Guaranteed)
        );
    }

    #[test]
    fn exact_best_third_eliminates_a_team_the_points_model_still_considers_possible() {
        let a = group_with_third_record("A", 1, 6);
        let b = group_with_third_record("B", 7, 2);
        let groups = [&a, &b];
        let tables: Vec<(&Table, &[Match])> = groups
            .iter()
            .map(|group| (group.table(), group.matches()))
            .collect();
        let rules = BestThirdRules::new(1);

        assert_eq!(
            rules.status_impl(&tables, "A3", None, 0),
            Some(BestThirdStatus::Possible)
        );
        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A3", ExactOptions::default())
                .unwrap(),
            Some(BestThirdStatus::Eliminated)
        );
    }

    #[test]
    fn exact_best_third_reports_a_possible_spot() {
        let a = group_with_remaining_third_match();
        let b = group_with_third_record("B", 1, 2);
        let groups = [&a, &b];
        let rules = BestThirdRules::new(1);

        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A3", ExactOptions::default())
                .unwrap(),
            Some(BestThirdStatus::Possible)
        );
    }

    #[test]
    fn exact_best_third_uses_the_supplied_ranking() {
        let a = group_with_third_record("A", 10, 15);
        let b = group_with_third_record("B", 7, 2);
        let groups = [&a, &b];
        let rules = BestThirdRules::new(1);

        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A3", ExactOptions::default())
                .unwrap(),
            Some(BestThirdStatus::Eliminated)
        );

        let by_goals_for = Ranking::from_strategy("Points,GoalsFor").unwrap();
        assert_eq!(
            rules
                .status_in_groups_exact_with_ranking(
                    &groups,
                    "A3",
                    &by_goals_for,
                    ExactOptions::default(),
                )
                .unwrap(),
            Some(BestThirdStatus::Guaranteed)
        );
    }

    #[test]
    fn exact_best_third_ignores_groups_with_fewer_than_three_teams() {
        let a = best_third_group("A");
        let b = best_third_group("B");

        let mut small = Group::new("S", "Small", Ranking::goals_difference());
        let s1 = small.add_team(Team::new("S1", "S 1"));
        let s2 = small.add_team(Team::new("S2", "S 2"));
        small.add_match(Match::unplayed(None, s1, s2)).unwrap();

        let groups = [&a, &b, &small];
        let rules = BestThirdRules::new(2);
        let options = ExactOptions::default().with_max_remaining_matches(0);

        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "A3", options)
                .unwrap(),
            Some(BestThirdStatus::Guaranteed)
        );
        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "S1", options)
                .unwrap(),
            Some(BestThirdStatus::NotApplicable)
        );
    }

    #[test]
    fn exact_best_third_returns_none_for_an_unknown_team() {
        let a = best_third_group("A");
        let groups = [&a];
        let rules = BestThirdRules::new(1);

        assert_eq!(
            rules
                .status_in_groups_exact(&groups, "missing", ExactOptions::default())
                .unwrap(),
            None
        );
    }

    #[test]
    fn exact_best_third_rejects_too_many_remaining_matches() {
        let a = group_with_remaining_third_match();
        let b = group_with_third_record("B", 1, 40);
        let groups = [&a, &b];
        let rules = BestThirdRules::new(1);
        let options = ExactOptions::default().with_max_remaining_matches(0);

        let error = rules
            .status_in_groups_exact(&groups, "A3", options)
            .unwrap_err();

        assert_eq!(
            error,
            ExactError::TooManyRemainingMatches {
                remaining: 1,
                limit: 0,
            }
        );
    }

    #[test]
    fn exact_best_third_rejects_too_many_scenarios() {
        let a = group_with_remaining_third_match();
        let b = group_with_third_record("B", 1, 40);
        let groups = [&a, &b];
        let rules = BestThirdRules::new(1);
        let options = ExactOptions::new(1, 4, 10);

        let error = rules
            .status_in_groups_exact(&groups, "A3", options)
            .unwrap_err();

        assert_eq!(
            error,
            ExactError::TooManyScenarios {
                scenarios: 25,
                limit: 10,
            }
        );
    }

    #[test]
    fn exact_best_third_rejects_scenario_count_overflow() {
        let mut a = best_third_group("A");
        let b = best_third_group("B");
        let a1 = a.team_shared("A1").unwrap();
        let a2 = a.team_shared("A2").unwrap();

        for _ in 0..8 {
            a.add_match(Match::unplayed(None, a1.clone(), a2.clone()))
                .unwrap();
        }

        let groups = [&a, &b];
        let rules = BestThirdRules::new(1);
        let options = ExactOptions::new(8, 255, u128::MAX);

        let error = rules
            .status_in_groups_exact(&groups, "A3", options)
            .unwrap_err();

        assert_eq!(
            error,
            ExactError::ScenarioCountOverflow { limit: u128::MAX }
        );
    }

    #[test]
    fn ranks_third_placed_teams_across_groups() {
        let a = group_with_third_record("A", 2, 4);
        let b = group_with_third_record("B", 1, 4);
        let mut small = Group::new("C", "C", Ranking::goals_difference());
        small.add_team(Team::new("C1", "C1"));
        small.add_team(Team::new("C2", "C2"));

        let groups = [&a, &b, &small];
        let standings = BestThirdRules::new(1).rank_thirds(&groups);

        assert_eq!(standings.len(), 2);
        assert_eq!(standings[0].team().id(), "A3");
        assert_eq!(standings[0].group_id(), "A");
        assert!(standings[0].is_guaranteed());
        assert_eq!(standings[1].team().id(), "B3");
        assert_eq!(standings[1].group_id(), "B");
    }
}
