//! Qualification places and result-based assurance.
//!
//! Tables only calculate standings. This module maps ordinal table positions
//! to qualification slots (for example Champions League, Europa League or
//! relegation) and reports which slots a team is assured of or can still
//! reach.
//!
//! # Qualification from results and outcomes
//!
//! [`QualificationRules::qualify_table`] uses the table's selected ranking.
//! Once a table has no remaining matches, its final goal statistics are known
//! and the full selected ranking decides the final positions.
//!
//! While matches remain, a goal criterion cannot be speculated about because a
//! pending scoreline can change it arbitrarily. The calculation therefore
//! models the prefix of the ranking that can be decided from win/draw/loss
//! outcomes: points, wins, away wins and the manual tie-breaker. It stops at the
//! first goal criterion, so `Points,GoalsDifference,Wins` is treated as points
//! only, while `Points,Wins,AwayWins` uses all three criteria in that order.
//!
//! Two rivals cannot both take three points from the same remaining fixture.
//! Without a head-to-head child, a dynamic program computes the endpoints on
//! the path/cycle fixture graphs that occur in a league phase. With a
//! direct-comparison child, the remaining win/draw/loss outcomes are enumerated
//! so that the child can be applied to the correct tie groups. When outcomes
//! are enumerated (for direct comparison or for best-third summaries), a tie
//! group whose teams have all completed their matches is refined with the full
//! selected ranking. Other ties that the modelled criteria cannot break are
//! treated adversarially.
//!
//! Guarantees are sound: this never claims that a team is assured when it is
//! not. While matches remain, a pending goal difference or goal-based
//! head-to-head criterion can still move a team inside the reported endpoints;
//! it cannot move it outside them. [`TeamQualification::bounds_kind`] reports
//! whether direct comparison was applied and whether an irregular fixture graph
//! forced a conservative fallback.
//!
//! # Example
//!
//! ```
//! use football_model::{Group, Match, QualificationRules, Ranking, SlotId, Team};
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
//! assert!(team_a.is_guaranteed(&SlotId::new("CL")));
//! ```

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::RangeInclusive;

use crate::exact_points::{self, MatchOutcome, ScoreSpec};
use crate::fixture::Match;
use crate::group::Group;
use crate::ranking::{Criterion, CriterionStats, Ranking, compare_table_rows, group_tied_rows};
use crate::table::{Table, TableRow};
use crate::team::{SharedTeam, Team};

/// A group stage needs at most a few thousand outcomes. This limit keeps the
/// infallible APIs responsive for large league phases, which fall back to the
/// analytical calculation instead.
const MAX_SCENARIOS: u128 = 531_441; // 3^12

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

    /// Calculates qualification status using the table's selected ranking.
    ///
    /// Completed tables use their final standings with the full selected
    /// ranking, including existing goal statistics. While matches remain, the
    /// calculation models points, wins, away wins and the manual tie-breaker;
    /// goal-based criteria are unresolved because pending results could change
    /// them. The modelled criteria are taken from the table ranking in their
    /// original order and truncated at the first criterion that cannot be
    /// modelled. If the ranking uses a direct-comparison child, the relevant
    /// head-to-head criteria are applied too.
    ///
    /// The table should already be refreshed; use [`Table::qualify`] or
    /// [`Group::qualify`] to refresh it automatically.
    pub fn qualify_table(&self, table: &Table, matches: &[Match]) -> Vec<TeamQualification> {
        let bounds = PositionAnalysis::new(table, matches).calculate_all_points(table.ranking());
        let team_count = table.rows().len();

        table
            .rows()
            .iter()
            .zip(&bounds)
            .map(|(row, candidate)| {
                // `bounds()` guarantees at least one reached position, so the
                // filtered `all` below is never vacuously true.
                let position_bounds = candidate.bounds();
                let reached = &candidate.positions;

                let mut guaranteed = Vec::new();
                let mut possible = Vec::new();

                for slot in &self.slots {
                    let slot_possible = (1..=team_count)
                        .any(|position| reached[position] && slot.contains(position));
                    let slot_guaranteed = (1..=team_count)
                        .filter(|&position| reached[position])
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
                    bounds: position_bounds,
                    bounds_kind: candidate.kind(),
                    guaranteed,
                    possible,
                }
            })
            .collect()
    }

    /// Refreshes the table and renders it with a `Zone` column containing the
    /// first slot ID for each position.
    pub fn render_table(&self, table: &mut Table, matches: &[Match]) -> String {
        table.refresh(matches);

        let zone_width = self
            .slots()
            .iter()
            .map(|slot| slot.id().as_str().chars().count())
            .max()
            .unwrap_or(4)
            .max(4);

        table.render_with_zone_column(zone_width, |row| {
            self.slot_at(row.position())
                .map(|slot| slot.id().as_str().to_owned())
                .unwrap_or_default()
        })
    }
}

/// The range of final positions a team can occupy.
///
/// `best` is the highest position and `worst` the lowest. The range is always
/// non-empty and contains the team's current position. For
/// [`BoundsKind::ExactRanking`] and
/// [`BoundsKind::ExactPointsWithDirectComparison`] every position in the range
/// is reachable. For [`BoundsKind::ExactPoints`] the endpoints are exact for
/// the modelled ranking prefix but intermediate positions may not be
/// reachable. For [`BoundsKind::Conservative`] the range is an
/// over-approximation.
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

        let min_points = i64::from(row.total_points());
        let max_points = min_points + 3 * i64::from(remaining_matches(matches, team_id));

        let mut best = 1usize;
        let mut worst = 1usize;

        for rival in table.rows() {
            if rival.team().id() == team_id {
                continue;
            }

            let rival_points = i64::from(rival.total_points());
            let rival_max =
                rival_points + 3 * i64::from(remaining_matches(matches, rival.team().id()));

            if rival_points > max_points {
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
    /// When the bounds are conservative or the ranking has unresolved
    /// tie-breakers, this does not necessarily mean the position is
    /// reachable.
    pub fn contains(&self, position: usize) -> bool {
        self.best <= position && position <= self.worst
    }

    /// The bounds as an inclusive range.
    pub fn range(&self) -> RangeInclusive<usize> {
        self.best..=self.worst
    }
}

/// Whether any unplayed fixture involves a team in `table`.
fn table_has_remaining_matches(table: &Table, matches: &[Match]) -> bool {
    let known: HashSet<&str> = table.rows().iter().map(|row| row.team().id()).collect();
    matches.iter().any(|fixture| {
        fixture.score().is_none()
            && (known.contains(fixture.home_team().id())
                || known.contains(fixture.away_team().id()))
    })
}

/// The remaining match indices and win/draw/loss outcome count for `table`.
///
/// Returns [`None`] when a remaining fixture references a team outside the
/// table or when the outcome search would exceed [`MAX_SCENARIOS`].
fn scenario_plan(table: &Table, matches: &[Match]) -> Option<(Vec<usize>, u128)> {
    let known: HashSet<&str> = table.rows().iter().map(|row| row.team().id()).collect();
    let mut remaining = Vec::new();

    for (index, fixture) in matches.iter().enumerate() {
        if fixture.score().is_some() {
            continue;
        }
        if !known.contains(fixture.home_team().id()) || !known.contains(fixture.away_team().id()) {
            return None;
        }
        remaining.push(index);
    }

    let exponent = u32::try_from(remaining.len()).ok()?;
    let scenarios = 3u128.checked_pow(exponent)?;
    if scenarios > MAX_SCENARIOS {
        return None;
    }
    Some((remaining, scenarios))
}

/// The team IDs involved in the remaining fixtures at `remaining`.
fn teams_with_remaining(matches: &[Match], remaining: &[usize]) -> HashSet<String> {
    let mut teams = HashSet::new();
    for &match_index in remaining {
        teams.insert(matches[match_index].home_team().id().to_owned());
        teams.insert(matches[match_index].away_team().id().to_owned());
    }
    teams
}

/// Applies a win/draw/loss outcome using representatives of each result.
fn apply_outcome(matches: &mut [Match], match_index: usize, outcome: MatchOutcome) {
    let (home_goals, away_goals) = outcome.score();
    matches[match_index].set_score(home_goals, away_goals);
}

/// Orders the rows of `table` into tie groups under `ranking`.
///
/// Rows inside a group are tied on every modelled criterion and can occupy any
/// of the group's positions.
fn tie_groups_by_ranking(ranking: &Ranking, table: &Table, matches: &[Match]) -> Vec<Vec<usize>> {
    group_tied_rows(
        ranking,
        table.rows(),
        matches,
        (0..table.rows().len()).collect(),
    )
}

/// How a set of position bounds was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BoundsKind {
    /// The endpoints are exact for the modelled points-only ranking prefix.
    ///
    /// The prefix may include points, wins, away wins and the manual
    /// tie-breaker. Goal criteria and later criteria were treated as
    /// unresolved. Intermediate positions between the endpoints are not
    /// tracked and may not be reachable.
    ExactPoints,
    /// The endpoints are exact for the modelled prefix, including its
    /// direct-comparison (head-to-head) child.
    ///
    /// Goal criteria are still treated as unresolved for ties involving a team
    /// with a pending match; a tie group whose teams have all completed their
    /// matches is refined with the full selected ranking. Reachable positions
    /// are tracked exactly.
    ExactPointsWithDirectComparison,
    /// The endpoints are exact for the full selected ranking because no
    /// matches remain to be played.
    ///
    /// Reachable positions are tracked exactly; teams tied on every selected
    /// criterion can occupy any position in their tie group.
    ExactRanking,
    /// The endpoints are a sound over-approximation.
    ///
    /// This is reported when the fixture graph is too irregular for the exact
    /// dynamic program, when a fixture references a team outside the table,
    /// when a direct-comparison search exceeds its internal limit, or when the
    /// ranking starts with a criterion that needs exact goals.
    Conservative,
}

/// Candidate positions and bounds for one team, together with the model that
/// produced them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PositionCandidates {
    /// Candidate positions for the team, indexed by ordinal position
    /// (`1..=n`); index 0 is unused.
    ///
    /// These are exact reachable positions for [`BoundsKind::ExactRanking`]
    /// and [`BoundsKind::ExactPointsWithDirectComparison`]. The other kinds
    /// fill the `best..=worst` range, which is a sound over-approximation.
    positions: Vec<bool>,
    kind: BoundsKind,
}

impl PositionCandidates {
    fn from_range(bounds: PositionBounds, team_count: usize, kind: BoundsKind) -> Self {
        debug_assert!(bounds.best <= bounds.worst);
        debug_assert!(bounds.worst <= team_count);
        let mut positions = vec![false; team_count + 1];
        for position in bounds.range() {
            positions[position] = true;
        }
        Self { positions, kind }
    }

    fn with_positions(kind: BoundsKind, positions: Vec<bool>) -> Self {
        Self { positions, kind }
    }

    fn with_kind(mut self, kind: BoundsKind) -> Self {
        self.kind = kind;
        self
    }

    /// The outer endpoints of the candidate positions.
    pub(crate) fn bounds(&self) -> PositionBounds {
        let best = self
            .positions
            .iter()
            .position(|&reached| reached)
            .expect("every team has at least one candidate position");
        let worst = self
            .positions
            .iter()
            .rposition(|&reached| reached)
            .expect("every team has at least one candidate position");
        PositionBounds { best, worst }
    }

    /// How the bounds were obtained.
    pub(crate) fn kind(&self) -> BoundsKind {
        self.kind
    }
}

/// Shared inputs and precomputed indices for position analysis.
struct PositionAnalysis<'a> {
    table: &'a Table,
    matches: &'a [Match],
    team_count: usize,
    team_indices: HashMap<&'a str, usize>,
}

impl<'a> PositionAnalysis<'a> {
    fn new(table: &'a Table, matches: &'a [Match]) -> Self {
        let team_indices = table
            .rows()
            .iter()
            .enumerate()
            .map(|(index, row)| (row.team().id(), index))
            .collect();
        Self {
            table,
            matches,
            team_count: table.rows().len(),
            team_indices,
        }
    }

    /// Calculates position bounds for every team in `table`.
    ///
    /// Completed tables use the full selected ranking because no pending
    /// result can change their existing goal statistics. While matches remain,
    /// the modelled prefix is the part of the ranking that can be decided from
    /// win/draw/loss outcomes: points, wins, away wins and the manual
    /// tie-breaker. The prefix stops at the first goal criterion; later criteria
    /// are treated as unresolved while matches remain.
    ///
    /// Without a direct-comparison child, a dynamic program computes the
    /// endpoints over the modelled prefix, accounting for the fact that rivals
    /// play each other. With a direct-comparison child, the remaining
    /// win/draw/loss outcomes are enumerated so that the child can be applied to
    /// the correct tie groups. Both paths treat ties that the modelled prefix
    /// cannot break adversarially.
    ///
    /// The returned vector is in the same order as [`Table::rows`]. Bounds are
    /// marked [`BoundsKind::Conservative`] when the fixture graph is too
    /// irregular for the dynamic program, when a fixture references a team
    /// outside the table, or when the direct-comparison search would exceed its
    /// internal limit. When matches remain and even the first ranking criterion
    /// needs goals, every position is reported as possible.
    fn calculate_all_points(&self, ranking: &Ranking) -> Vec<PositionCandidates> {
        if !table_has_remaining_matches(self.table, self.matches) {
            return self.completed_ranking_bounds(ranking);
        }

        let Some(projected) = ranking.points_only_projection() else {
            return self.all_positions_possible();
        };

        if projected.uses_direct_comparison() {
            if let Some(bounds) = self.direct_comparison_bounds(&projected, ranking) {
                return bounds;
            }

            // If the direct-comparison search is too large, drop the child and
            // everything after it, then use the analytical fallback. The result
            // stays sound because the unresolved head-to-head ties are treated
            // as positions that could go either way.
            let fallback = projected.without_direct_comparison();
            return self
                .linear_bounds(&fallback)
                .map(|bounds| {
                    bounds
                        .into_iter()
                        .map(|bound| bound.with_kind(BoundsKind::Conservative))
                        .collect()
                })
                .unwrap_or_else(|| self.conservative_all());
        }

        self.linear_bounds(&projected)
            .unwrap_or_else(|| self.conservative_all())
    }

    /// Exact position bounds from a completed table using all ranking criteria.
    fn completed_ranking_bounds(&self, ranking: &Ranking) -> Vec<PositionCandidates> {
        let mut reachable = vec![vec![false; self.team_count + 1]; self.team_count];
        let mut first_position = 1;

        for group in tie_groups_by_ranking(ranking, self.table, self.matches) {
            let last_position = first_position + group.len() - 1;

            for &row_index in &group {
                let positions =
                    &mut reachable[self.team_indices[self.table.rows()[row_index].team().id()]];
                for reached in positions
                    .iter_mut()
                    .take(last_position + 1)
                    .skip(first_position)
                {
                    *reached = true;
                }
            }

            first_position = last_position + 1;
        }

        reachable
            .into_iter()
            .map(|positions| {
                PositionCandidates::with_positions(BoundsKind::ExactRanking, positions)
            })
            .collect()
    }

    /// Exact points-only bounds, or [`None`] when the ranking is not linear or
    /// a remaining fixture references a team outside the table.
    fn linear_bounds(&self, ranking: &Ranking) -> Option<Vec<PositionCandidates>> {
        let criteria = ranking.linear_criteria()?;
        let spec = ScoreSpec::new(criteria);
        let scores: Vec<_> = self
            .table
            .rows()
            .iter()
            .map(|row| spec.initial(row))
            .collect();

        let mut remaining = Vec::new();
        for fixture in self.matches {
            if fixture.score().is_none() {
                let home = *self.team_indices.get(fixture.home_team().id())?;
                let away = *self.team_indices.get(fixture.away_team().id())?;
                remaining.push((home, away));
            }
        }

        let exact = exact_points::position_bounds(&scores, &remaining, &spec);
        let kind = if exact.exact {
            BoundsKind::ExactPoints
        } else {
            BoundsKind::Conservative
        };

        Some(
            (0..self.team_count)
                .map(|index| {
                    PositionCandidates::from_range(
                        PositionBounds {
                            best: exact.best[index],
                            worst: exact.worst[index],
                        },
                        self.team_count,
                        kind,
                    )
                })
                .collect(),
        )
    }

    /// Runs every win/draw/loss outcome and passes the refreshed table,
    /// refined tie groups, and teams with remaining fixtures to `visit`.
    ///
    /// Returns [`None`] when the search would exceed the internal limit or when
    /// a remaining fixture references a team outside the table.
    fn for_each_outcome(
        &self,
        ranking: &Ranking,
        full_ranking: &Ranking,
        mut visit: impl FnMut(&Table, &[Vec<usize>], &HashSet<String>),
    ) -> Option<()> {
        let (remaining, scenarios) = scenario_plan(self.table, self.matches)?;
        let teams_with_remaining = teams_with_remaining(self.matches, &remaining);

        let mut simulation = self.table.clone();
        let mut simulated_matches = self.matches.to_vec();

        for scenario in 0..scenarios {
            let mut value = scenario;

            for &match_index in &remaining {
                let outcome = MatchOutcome::ALL[(value % 3) as usize];
                value /= 3;
                apply_outcome(&mut simulated_matches, match_index, outcome);
            }

            simulation.refresh(&simulated_matches);
            let groups = tie_groups_by_ranking(ranking, &simulation, &simulated_matches);
            let groups = if ranking == full_ranking {
                groups
            } else {
                refine_complete_tie_groups(
                    full_ranking,
                    &simulation,
                    &simulated_matches,
                    groups,
                    &teams_with_remaining,
                )
            };
            visit(&simulation, &groups, &teams_with_remaining);
        }

        Some(())
    }

    /// Enumerates win/draw/loss outcomes so a direct-comparison child can be
    /// applied to the correct tie groups.
    ///
    /// Returns [`None`] when the search would exceed the internal limit or when
    /// a remaining fixture references a team outside the table. The caller then
    /// falls back to the analytical points-only calculation and reports a
    /// conservative result.
    fn direct_comparison_bounds(
        &self,
        ranking: &Ranking,
        full_ranking: &Ranking,
    ) -> Option<Vec<PositionCandidates>> {
        let mut reachable = vec![vec![false; self.team_count + 1]; self.team_count];

        self.for_each_outcome(ranking, full_ranking, |simulation, groups, _| {
            self.track_positions(groups, simulation, &mut reachable);
        })?;

        Some(
            reachable
                .into_iter()
                .map(|positions| {
                    PositionCandidates::with_positions(
                        BoundsKind::ExactPointsWithDirectComparison,
                        positions,
                    )
                })
                .collect(),
        )
    }

    /// Records every position in each unresolved tie group.
    ///
    /// A team tied at rank `r` in a group of `k` teams can finish anywhere from
    /// `r` to `r + k - 1`. Using [`TableRow::position`] instead would silently
    /// break the tie by team ID and could claim a guarantee that is not real.
    fn track_positions(&self, groups: &[Vec<usize>], table: &Table, reachable: &mut [Vec<bool>]) {
        let rows = table.rows();
        let mut first_position = 1;

        for group in groups {
            let last_position = first_position + group.len() - 1;

            for &row_index in group {
                let positions = &mut reachable[self.team_indices[rows[row_index].team().id()]];
                for reached in positions
                    .iter_mut()
                    .take(last_position + 1)
                    .skip(first_position)
                {
                    *reached = true;
                }
            }

            first_position = last_position + 1;
        }
    }

    fn conservative_all(&self) -> Vec<PositionCandidates> {
        self.table
            .rows()
            .iter()
            .map(|row| {
                let bounds = PositionBounds::calculate(self.table, self.matches, row.team().id())
                    .expect("a table row's team is always present in the table");
                PositionCandidates::from_range(bounds, self.team_count, BoundsKind::Conservative)
            })
            .collect()
    }

    fn all_positions_possible(&self) -> Vec<PositionCandidates> {
        self.table
            .rows()
            .iter()
            .map(|_| {
                PositionCandidates::from_range(
                    PositionBounds {
                        best: 1,
                        worst: self.team_count,
                    },
                    self.team_count,
                    BoundsKind::Conservative,
                )
            })
            .collect()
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
    /// Exact for completed tables' full ranking, or for the modelled
    /// points-only ranking prefix while matches remain. Use
    /// [`bounds_kind`](Self::bounds_kind) to see when a conservative fallback
    /// was needed.
    pub fn bounds(&self) -> PositionBounds {
        self.bounds
    }

    /// How the position bounds were obtained.
    ///
    /// This is [`BoundsKind::ExactRanking`], [`BoundsKind::ExactPoints`] or
    /// [`BoundsKind::ExactPointsWithDirectComparison`] when exact bounds could
    /// be calculated, and [`BoundsKind::Conservative`] when a fallback was
    /// needed.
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
    pub fn guaranteed(&self) -> &[SlotId] {
        &self.guaranteed
    }

    /// Slots that a reachable final position belongs to.
    ///
    /// For [`BoundsKind::ExactRanking`] and
    /// [`BoundsKind::ExactPointsWithDirectComparison`] this is exact. For
    /// [`BoundsKind::ExactPoints`] and [`BoundsKind::Conservative`] only the
    /// position range is known, so this is an upper bound: a slot can appear
    /// here even if no remaining-results outcome reaches it. A slot that is
    /// absent is definitely unreachable.
    pub fn possible(&self) -> &[SlotId] {
        &self.possible
    }

    /// Whether the team is guaranteed to reach `slot_id`.
    pub fn is_guaranteed(&self, slot_id: &SlotId) -> bool {
        self.guaranteed.contains(slot_id)
    }

    /// Whether `slot_id` is among the reachable slots.
    ///
    /// See [`possible`](TeamQualification::possible) for the upper-bound
    /// caveat.
    pub fn is_possible(&self, slot_id: &SlotId) -> bool {
        self.possible.contains(slot_id)
    }
}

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

    /// The ID of the group the team is currently placed third in.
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

    /// Whether the team's status is [`BestThirdStatus::Possible`]: it could
    /// still qualify through the third-place route but is not yet guaranteed.
    pub fn is_possible(&self) -> bool {
        matches!(self.status, BestThirdStatus::Possible)
    }

    /// Whether the team can no longer qualify through the third-place route.
    pub fn is_eliminated(&self) -> bool {
        matches!(self.status, BestThirdStatus::Eliminated)
    }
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

    /// The default ranking for best-third comparisons: points, then goal
    /// difference, then goals scored.
    ///
    /// Completed groups use the full ranking, while pending matches use the
    /// points-only prefix (just points for this ranking). Pass a
    /// competition-specific ranking directly to [`status`](BestThirdRules::status)
    /// when needed.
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
        let prepared = PreparedThirds::new(&tables);
        let mut standings = Vec::new();

        for (group, (table, _matches)) in groups.iter().zip(&tables) {
            let Some(row) = table.rows().get(2) else {
                continue;
            };
            let status = prepared
                .status(&tables, row.team().id(), ranking, self.qualify)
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
        standings.sort_by(|a, b| compare_table_rows(ranking, &rows, &[], &a.row, &b.row));
        standings
    }

    /// Calculates best-third status using `ranking` for third-place teams.
    ///
    /// Group positions use each table's own selected ranking, as in group
    /// qualification. Completed groups use their final goal statistics; groups
    /// with matches remaining use the points-only prefix of the table ranking
    /// and win/draw/loss outcomes. A tie group whose teams have all played
    /// their matches is then refined with the full selected ranking. Pending
    /// goal criteria stay unresolved.
    ///
    /// Third-placed teams are compared across groups using `ranking`, with the
    /// full criteria when their goal statistics are final and with goal
    /// criteria unresolved while they have pending matches. Head-to-head
    /// children are ignored across groups because teams from different groups
    /// have no mutual matches.
    ///
    /// The tables should already be refreshed. Returns [`None`] if the team is
    /// not present in any of them.
    ///
    /// The result concerns the best-third route only. A team that is assured
    /// of a top-two finish is reported as [`BestThirdStatus::NotApplicable`].
    /// Conservative fallbacks never report a guarantee that was not proved.
    pub fn status(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        ranking: &Ranking,
    ) -> Option<BestThirdStatus> {
        PreparedThirds::new(tables).status(tables, team_id, ranking, self.qualify)
    }
}

/// The per-group third-place summaries used by [`BestThirdRules`].
///
/// Summaries are computed once so ranking every third-placed team does not
/// re-enumerate each group's remaining outcomes.
struct PreparedThirds {
    rankings: Vec<Option<Ranking>>,
    summaries: Vec<Option<ThirdSummary>>,
}

impl PreparedThirds {
    fn new(tables: &[(&Table, &[Match])]) -> Self {
        let mut rankings = Vec::with_capacity(tables.len());
        let mut summaries = Vec::with_capacity(tables.len());

        for (table, matches) in tables {
            if table.rows().len() < 3 {
                rankings.push(None);
                summaries.push(None);
                continue;
            }

            let group_ranking = ranking_for_group(table, matches, table.ranking());
            let summary = group_ranking.as_ref().and_then(|group_ranking| {
                summarize_thirds(table, matches, group_ranking, table.ranking())
            });
            rankings.push(group_ranking);
            summaries.push(summary);
        }

        Self {
            rankings,
            summaries,
        }
    }

    fn status(
        &self,
        tables: &[(&Table, &[Match])],
        team_id: &str,
        ranking: &Ranking,
        qualify: usize,
    ) -> Option<BestThirdStatus> {
        let own_index = tables
            .iter()
            .position(|(table, _)| table.row_by_id(team_id).is_some())?;

        let (own_table, own_matches) = tables[own_index];
        if own_table.rows().len() < 3 {
            return Some(BestThirdStatus::NotApplicable);
        }

        let own_group_ranking = own_table.ranking();
        if self.rankings[own_index].is_none() {
            return Some(BestThirdStatus::Possible);
        }
        let Some(own_summary) = &self.summaries[own_index] else {
            return Some(conservative_third_status(
                own_table,
                own_matches,
                team_id,
                own_group_ranking,
            ));
        };

        let own_row_index = own_table
            .rows()
            .iter()
            .position(|row| row.team().id() == team_id)?;
        let own_positions = own_summary.positions.get(own_row_index)?;
        let reaches_outside_top_two = own_positions.iter().skip(3).any(|&reached| reached);
        if !reaches_outside_top_two {
            return Some(BestThirdStatus::NotApplicable);
        }
        if !own_positions[3] {
            return Some(BestThirdStatus::Eliminated);
        }

        let target_third_rows: Vec<&ThirdRow> = own_summary
            .third_rows
            .iter()
            .filter(|row| row.team_id == team_id)
            .collect();

        let mut other_summaries = Vec::new();
        for (index, (table, _matches)) in tables.iter().enumerate() {
            if index == own_index || table.rows().len() < 3 {
                continue;
            }
            let (Some(_), Some(summary)) = (&self.rankings[index], &self.summaries[index]) else {
                return Some(BestThirdStatus::Possible);
            };
            other_summaries.push(summary);
        }

        let mut always_qualifies = true;
        let mut ever_qualifies = false;

        for target in &target_third_rows {
            let mut max_ahead = 0usize;
            let mut min_ahead = 0usize;

            for summary in &other_summaries {
                let rows = &summary.third_rows;
                let can_exceed = rows
                    .iter()
                    .any(|row| compare_third_rows(ranking, row, target) != Ordering::Greater);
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

            if max_ahead >= qualify {
                always_qualifies = false;
            }
            if min_ahead < qualify {
                ever_qualifies = true;
            }
        }

        let always_third = own_positions
            .iter()
            .enumerate()
            .filter(|&(position, reached)| position > 0 && *reached)
            .all(|(position, _)| position == 3);

        if always_third && always_qualifies {
            return Some(BestThirdStatus::Guaranteed);
        }
        if ever_qualifies {
            Some(BestThirdStatus::Possible)
        } else {
            Some(BestThirdStatus::Eliminated)
        }
    }
}

/// Conservative best-third status for a group whose outcome search is too
/// large.
///
/// Group positions use the group's own ranking, not the cross-group ranking
/// used to compare third-placed teams.
fn conservative_third_status(
    own_table: &Table,
    own_matches: &[Match],
    team_id: &str,
    group_ranking: &Ranking,
) -> BestThirdStatus {
    let bounds = PositionAnalysis::new(own_table, own_matches).calculate_all_points(group_ranking);
    let Some(own) = own_table
        .rows()
        .iter()
        .zip(&bounds)
        .find(|(row, _)| row.team().id() == team_id)
        .map(|(_, bounds)| bounds.bounds())
    else {
        return BestThirdStatus::Possible;
    };

    if own.best() > 3 {
        BestThirdStatus::Eliminated
    } else if own.worst() < 3 {
        BestThirdStatus::NotApplicable
    } else {
        BestThirdStatus::Possible
    }
}

/// Uses the full ranking for a completed group, and only its points-only
/// prefix while matches remain so pending goals are not speculated about.
fn ranking_for_group(table: &Table, matches: &[Match], ranking: &Ranking) -> Option<Ranking> {
    if table_has_remaining_matches(table, matches) {
        ranking.points_only_projection()
    } else {
        Some(ranking.clone())
    }
}

/// Refines tie groups with the full ranking when every team in the tie has
/// completed all its matches.
///
/// The projected ranking is conservative: it can leave teams tied because a
/// goal criterion is unresolved. When all teams in such a tie have final goal
/// statistics, those criteria can safely split the group even if another match
/// elsewhere in the table is still pending.
fn refine_complete_tie_groups(
    full_ranking: &Ranking,
    table: &Table,
    matches: &[Match],
    groups: Vec<Vec<usize>>,
    teams_with_remaining: &HashSet<String>,
) -> Vec<Vec<usize>> {
    let rows = table.rows();
    let mut refined = Vec::with_capacity(groups.len());

    for group in groups {
        let all_final = group
            .iter()
            .all(|&index| !teams_with_remaining.contains(rows[index].team().id()));
        if group.len() < 2 || !all_final {
            refined.push(group);
            continue;
        }

        refined.extend(group_tied_rows(full_ranking, rows, matches, group));
    }

    refined
}

struct ThirdSummary {
    /// Reachable positions per team, indexed like [`Table::rows`] and then by
    /// ordinal position.
    positions: Vec<Vec<bool>>,
    /// Distinct rows that can finish third in at least one outcome.
    third_rows: Vec<ThirdRow>,
}

/// The statistics of a team that can finish third in some outcome.
///
/// Goal statistics are used only when every match involving the team is
/// already played; otherwise a remaining match could change them to any
/// value and the goal criteria stay unresolved.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ThirdRow {
    team_id: String,
    stats: CriterionStats,
}

impl ThirdRow {
    fn from_table_row(row: &TableRow, goals_final: bool) -> Self {
        Self {
            team_id: row.team().id().to_owned(),
            stats: CriterionStats::from_row(row, goals_final),
        }
    }

    fn key(&self) -> (String, CriterionStats) {
        (self.team_id.clone(), self.stats)
    }

    fn value(&self, criterion: Criterion) -> Option<i64> {
        self.stats.value(criterion)
    }
}

/// Enumerates win/draw/loss outcomes for `table` and records the positions
/// each team can reach and the distinct rows that can finish third.
fn summarize_thirds(
    table: &Table,
    matches: &[Match],
    ranking: &Ranking,
    full_ranking: &Ranking,
) -> Option<ThirdSummary> {
    let analysis = PositionAnalysis::new(table, matches);
    let mut positions = vec![vec![false; analysis.team_count + 1]; analysis.team_count];
    let mut third_rows = Vec::new();
    let mut seen = HashSet::new();

    analysis.for_each_outcome(
        ranking,
        full_ranking,
        |simulation, groups, teams_with_remaining| {
            analysis.track_positions(groups, simulation, &mut positions);

            let mut first_position = 1;
            for group in groups {
                let last_position = first_position + group.len() - 1;
                if first_position <= 3 && 3 <= last_position {
                    for &row_index in group {
                        let row = &simulation.rows()[row_index];
                        let goals_final = !teams_with_remaining.contains(row.team().id());
                        let third = ThirdRow::from_table_row(row, goals_final);
                        if seen.insert(third.key()) {
                            third_rows.push(third);
                        }
                    }
                }
                first_position = last_position + 1;
            }
        },
    )?;

    Some(ThirdSummary {
        positions,
        third_rows,
    })
}

/// Compares two third-placed rows across groups.
///
/// Goal criteria can be compared only when both teams' goal statistics are
/// final. Direct-comparison children are ignored across groups because teams
/// from different groups have no mutual matches, so the successor criteria
/// apply after a tie on the parent criterion.
fn compare_third_rows(ranking: &Ranking, left: &ThirdRow, right: &ThirdRow) -> Ordering {
    let mut current = Some(ranking);
    while let Some(node) = current {
        let criterion = node.criterion();
        let (Some(left_value), Some(right_value)) = (left.value(criterion), right.value(criterion))
        else {
            return Ordering::Equal;
        };
        match left_value.cmp(&right_value).reverse() {
            Ordering::Equal => current = node.successor(),
            ordering => return ordering,
        }
    }
    Ordering::Equal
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
    /// This is an upper bound: a criterion that is not modelled while matches
    /// remain, or a conservative fallback, may still keep the team out.
    Possible,
    /// The team cannot be one of the qualifying third-placed teams. The team
    /// may still qualify directly through a top-two finish.
    Eliminated,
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
    fn third_place_outcomes_account_for_rivals_playing_each_other() {
        let (table, matches) = rivals_play_each_other_table();
        let ranking = Ranking::from_strategy("Points").unwrap();
        let summary = summarize_thirds(&table, &matches, &ranking, &ranking).unwrap();

        // A naive per-team maximum would let both R1 and R2 reach six points,
        // implying a third-placed team on six. Their remaining mutual match can
        // only put the third-placed team on four.
        assert!(
            summary
                .third_rows
                .iter()
                .all(|row| row.value(Criterion::Points).unwrap() <= 4)
        );
        assert!(
            summary
                .third_rows
                .iter()
                .any(|row| row.value(Criterion::Points).unwrap() == 4)
        );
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
    fn points_offset_applies_to_ranking_and_pending_bounds() {
        let a = team("A");
        let b = team("B");
        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());
        table.add_team(b.clone());
        let matches = [Match::played(None, a.clone(), b.clone(), 1, 0)];
        table.refresh(&matches);
        table.set_points_offset("A", -3).unwrap();
        table.refresh(&matches);

        assert_eq!(table.row_by_id("A").unwrap().total_points(), 0);
        assert_eq!(table.row_by_id("B").unwrap().total_points(), 0);
        assert_eq!(table.rows()[0].team().id(), "A");

        let rules = QualificationRules::new().slot("CL", "Champions League", 1..=1);
        let completed = rules.qualify_table(&table, &matches);
        let completed_a = completed.iter().find(|team| team.team_id() == "A").unwrap();
        assert!(completed_a.is_guaranteed(&SlotId::new("CL")));

        let pending_matches = [Match::unplayed(None, a, b)];
        table.refresh(&pending_matches);
        let pending = rules.qualify_table(&table, &pending_matches);
        let pending_a = pending.iter().find(|team| team.team_id() == "A").unwrap();
        assert_eq!(
            (
                pending_a.best_position(),
                pending_a.worst_position(),
                pending_a.bounds_kind()
            ),
            (1, 2, BoundsKind::ExactPoints)
        );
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

        assert!(a.is_guaranteed(&SlotId::new("CL")));
        assert!(a.is_possible(&SlotId::new("CL")));
        assert!(!a.is_possible(&SlotId::new("EL")));

        assert!(!c.is_guaranteed(&SlotId::new("EL")));
        assert!(c.is_possible(&SlotId::new("EL")));
        assert!(c.is_possible(&SlotId::new("REL")));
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
    fn exact_points_tighten_bounds_when_rivals_play_each_other() {
        let (table, matches) = rivals_play_each_other_table();
        let rules = QualificationRules::new()
            .slot("CL", "Champions League", 1..=2)
            .slot("EL", "Europa League", 3..=3);

        let conservative = PositionBounds::calculate(&table, &matches, "T").unwrap();
        let exact_points = rules.qualify_table(&table, &matches);

        let exact_points_t = exact_points
            .iter()
            .find(|team| team.team_id() == "T")
            .unwrap();

        assert_eq!((conservative.best(), conservative.worst()), (1, 3));

        assert_eq!(
            (
                exact_points_t.best_position(),
                exact_points_t.worst_position()
            ),
            (1, 2)
        );
        assert!(exact_points_t.is_guaranteed(&SlotId::new("CL")));
        assert!(!exact_points_t.is_possible(&SlotId::new("EL")));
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

    #[test]
    fn guarantees_a_best_third_when_only_one_other_group_can_match() {
        let a = best_third_group("A");
        let b = best_third_group("B");

        let rules = BestThirdRules::new(2);
        let groups = [&a, &b];
        let tables: Vec<(&Table, &[Match])> = groups
            .iter()
            .map(|group| (group.table(), group.matches()))
            .collect();
        let ranking = BestThirdRules::default_ranking();

        assert_eq!(
            rules.status(&tables, "A3", &ranking),
            Some(BestThirdStatus::Guaranteed)
        );
        assert_eq!(
            rules.status(&tables, "A1", &ranking),
            Some(BestThirdStatus::NotApplicable)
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
        // Both groups are complete, so the final goal difference settles the
        // third-place comparison.
        assert_eq!(standings[0].status(), BestThirdStatus::Guaranteed);
        assert_eq!(standings[1].team().id(), "B3");
        assert_eq!(standings[1].group_id(), "B");
        assert_eq!(standings[1].status(), BestThirdStatus::Eliminated);
    }

    #[test]
    fn conservative_best_third_status_uses_the_groups_own_ranking() {
        let mut group = Group::new("G", "Group", Ranking::from_strategy("Points").unwrap());
        let a = group.add_team(Team::new("A", "A"));
        let b = group.add_team(Team::new("B", "B"));
        let c = group.add_team(Team::new("C", "C"));
        let d = group.add_team(Team::new("D", "D"));
        let e = group.add_team(Team::new("E", "E"));

        for _ in 0..20 {
            group
                .add_match(Match::played(None, a.clone(), b.clone(), 1, 0))
                .unwrap();
        }
        // Thirteen remaining matches exceed MAX_SCENARIOS, forcing the
        // conservative best-third fallback.
        for _ in 0..4 {
            group
                .add_match(Match::unplayed(None, b.clone(), c.clone()))
                .unwrap();
            group
                .add_match(Match::unplayed(None, c.clone(), d.clone()))
                .unwrap();
            group
                .add_match(Match::unplayed(None, d.clone(), e.clone()))
                .unwrap();
        }
        group
            .add_match(Match::unplayed(None, e.clone(), b.clone()))
            .unwrap();

        let tables = [(group.table(), group.matches())];
        let rules = BestThirdRules::new(2);
        let cross_group = Ranking::from_strategy("GoalsDifference,GoalsFor").unwrap();

        // The fallback must rank group positions with the group's own Points
        // ranking, not the cross-group goal ranking.
        assert_eq!(
            rules.status(&tables, "A", &cross_group),
            Some(BestThirdStatus::NotApplicable)
        );
        assert_eq!(
            rules.status(&tables, "A", &Ranking::from_strategy("Points").unwrap()),
            Some(BestThirdStatus::NotApplicable)
        );
    }
}
