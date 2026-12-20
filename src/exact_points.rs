//! Exact bounds for a modelled ranking prefix.
//!
//! [`position_bounds`] answers how high and how low a team can still finish
//! when the table is decided by a lexicographic score built from the modelled
//! criteria (points, wins, away wins and the manual tie-breaker):
//!
//! * the worst position assumes the team loses every remaining match while
//!   rivals take as much as they can;
//! * the best position assumes the team wins every remaining match while
//!   rivals drop as many points as possible.
//!
//! The remaining-match graph is a union of components. When every team in a
//! component has at most two matches left and the component is a simple path
//! or cycle, a small dynamic program computes the exact number of rivals that
//! can reach (or stay below) a score. For irregular graphs the component falls
//! back to the standard per-team bound, and the result is marked as
//! conservative.
//!
//! Ties on the modelled criteria are resolved in favour of the question being
//! asked: the worst-position calculation lets tied rivals finish ahead, and the
//! best-position calculation lets tied rivals finish behind. The resulting
//! interval therefore contains every position the team can actually reach.

use std::collections::HashMap;

use crate::ranking::{Criterion, CriterionStats};
use crate::table::TableRow;

/// An undirected remaining fixture. `home` and `away` only decide which side
/// receives the points from a win or a draw.
#[derive(Debug, Clone, Copy)]
struct Edge {
    home: usize,
    away: usize,
}

/// The three possible results of a remaining fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MatchOutcome {
    HomeWin,
    Draw,
    AwayWin,
}

impl MatchOutcome {
    pub(crate) const ALL: [Self; 3] = [Self::HomeWin, Self::Draw, Self::AwayWin];

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::HomeWin => 0,
            Self::Draw => 1,
            Self::AwayWin => 2,
        }
    }

    /// A representative scoreline for the outcome.
    pub(crate) const fn score(self) -> (u8, u8) {
        match self {
            Self::HomeWin => (1, 0),
            Self::Draw => (0, 0),
            Self::AwayWin => (0, 1),
        }
    }
}

const MAX_SCORE_COMPONENTS: usize = 8;

/// A lexicographic score over the modelled ranking criteria.
///
/// Components are stored in ranking order. Only the first `len` components are
/// significant; the rest are padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Score {
    values: [i64; MAX_SCORE_COMPONENTS],
    len: u8,
}

impl Score {
    pub(crate) fn new(len: usize) -> Self {
        assert!(
            (1..=MAX_SCORE_COMPONENTS).contains(&len),
            "a points-only score needs between 1 and {MAX_SCORE_COMPONENTS} components"
        );
        Self {
            values: [0; MAX_SCORE_COMPONENTS],
            len: len as u8,
        }
    }

    pub(crate) fn set(&mut self, index: usize, value: i64) {
        self.values[index] = value;
    }

    fn components(&self) -> &[i64] {
        &self.values[..usize::from(self.len)]
    }
}

impl Ord for Score {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.components().cmp(other.components())
    }
}

impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl std::ops::Add for Score {
    type Output = Self;

    fn add(mut self, rhs: Self) -> Self::Output {
        for (left, right) in self.values.iter_mut().zip(rhs.values) {
            *left += right;
        }
        self
    }
}

/// Describes the modelled prefix of a ranking as a lexicographic score.
#[derive(Debug, Clone)]
pub(crate) struct ScoreSpec {
    criteria: Vec<Criterion>,
}

impl ScoreSpec {
    pub(crate) fn new(mut criteria: Vec<Criterion>) -> Self {
        assert!(
            !criteria.is_empty(),
            "the modelled ranking prefix must contain at least one criterion"
        );

        // Extra criteria beyond the fixed-size score are still sound to
        // ignore: they are only consulted when the modelled prefix is equal,
        // so the remaining tie is treated as unresolved.
        criteria.truncate(MAX_SCORE_COMPONENTS);
        Self { criteria }
    }

    pub(crate) fn initial(&self, row: &TableRow) -> Score {
        let mut score = Score::new(self.criteria.len());
        let stats = CriterionStats::from_row(row, true);

        for (index, criterion) in self.criteria.iter().enumerate() {
            let value = stats
                .points_value(*criterion)
                .expect("goal criteria are not part of a points-only score");
            score.set(index, value);
        }

        score
    }

    fn extra(&self, edge: Edge, outcome: MatchOutcome, vertex: usize) -> Score {
        let is_home = edge.home == vertex;
        let (points, won, away_win) = match (outcome, is_home) {
            (MatchOutcome::HomeWin, true) => (3, 1, 0),
            (MatchOutcome::HomeWin, false) => (0, 0, 0),
            (MatchOutcome::Draw, _) => (1, 0, 0),
            (MatchOutcome::AwayWin, true) => (0, 0, 0),
            (MatchOutcome::AwayWin, false) => (3, 1, 1),
        };

        let mut score = Score::new(self.criteria.len());
        for (index, criterion) in self.criteria.iter().enumerate() {
            let value = match criterion {
                Criterion::Points => points,
                Criterion::Wins => won,
                Criterion::AwayWins => away_win,
                Criterion::Tiebreak => 0,
                Criterion::GoalsDifference | Criterion::GoalsFor | Criterion::GoalsAway => {
                    unreachable!("goal criteria are not part of a points-only score")
                }
            };
            score.set(index, value);
        }

        score
    }
}

/// One connected component of the remaining-match graph.
#[derive(Debug, Clone)]
struct Component {
    vertices: Vec<usize>,
    /// Vertices in walking order, used by the dynamic program.
    order: Vec<usize>,
    /// Edge indices for the consecutive pairs in `order` (plus the closing
    /// edge for a cycle).
    edges: Vec<usize>,
    cycle: bool,
    /// Whether every vertex has at most two remaining matches. Components
    /// with a higher degree cannot use the path/cycle dynamic program.
    exact: bool,
}

/// Exact best and worst positions for every team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExactPoints {
    /// Highest position (numerically lowest) each team can reach.
    pub best: Vec<usize>,
    /// Lowest position (numerically highest) each team can reach.
    pub worst: Vec<usize>,
    /// Whether every remaining-fixture component was solved exactly.
    pub exact: bool,
}

/// Computes exact bounds for the modelled ranking prefix for every team.
pub(crate) fn position_bounds(
    scores: &[Score],
    remaining: &[(usize, usize)],
    spec: &ScoreSpec,
) -> ExactPoints {
    let edges: Vec<Edge> = remaining
        .iter()
        .map(|&(home, away)| Edge { home, away })
        .collect();
    let (components, _, _, _) = build_components(scores.len(), &edges);

    ExactPoints {
        best: best_positions(scores.len(), scores, remaining, spec),
        worst: worst_positions(scores.len(), scores, remaining, spec),
        exact: components.iter().all(|component| component.exact),
    }
}

/// The lowest position each team can still finish in.
///
/// `scores` contains each team's current modelled score, and `remaining` lists
/// the fixtures that have not been played yet as `(home, away)` indices into
/// `scores`.
pub fn worst_positions(
    team_count: usize,
    scores: &[Score],
    remaining: &[(usize, usize)],
    spec: &ScoreSpec,
) -> Vec<usize> {
    assert_eq!(scores.len(), team_count);

    let edges: Vec<Edge> = remaining
        .iter()
        .map(|&(home, away)| Edge { home, away })
        .collect();
    let (components, adjacency, _, component_of) = build_components(team_count, &edges);

    // Current scores are the only thresholds the caller asks about. Precompute
    // each exact component's maximum qualifying count for those values.
    let mut max_reaching: Vec<HashMap<Score, usize>> = Vec::with_capacity(components.len());
    for component in &components {
        let mut counts = HashMap::new();
        if component.exact {
            for &threshold in scores {
                counts.entry(threshold).or_insert_with(|| {
                    dp_component(component, &edges, scores, spec, threshold, None, true)
                });
            }
        }
        max_reaching.push(counts);
    }

    let mut worst = vec![0usize; team_count];

    for team in 0..team_count {
        let threshold = scores[team];
        let own = component_of[team];
        let mut total = 1;

        for (index, component) in components.iter().enumerate() {
            if index == own {
                continue;
            }

            total += if component.exact {
                max_reaching[index]
                    .get(&threshold)
                    .copied()
                    .expect("every current score value was precomputed")
            } else {
                conservative_count(component, scores, &adjacency, &edges, spec, threshold, None)
            };
        }

        let component = &components[own];
        total += if component.exact {
            // The team loses every remaining match, so each opponent takes all
            // three points from the fixture.
            let mut allowed = vec![[true; 3]; edges.len()];
            for &edge_id in &adjacency[team] {
                let edge = edges[edge_id];
                let losing_outcome = if edge.home == team {
                    MatchOutcome::AwayWin
                } else {
                    MatchOutcome::HomeWin
                };
                allowed[edge_id] = [false; 3];
                allowed[edge_id][losing_outcome.index()] = true;
            }

            dp_component(
                component,
                &edges,
                scores,
                spec,
                threshold,
                Some(FixedOutcomes {
                    skip: team,
                    allowed: &allowed,
                }),
                true,
            )
        } else {
            conservative_count(
                component,
                scores,
                &adjacency,
                &edges,
                spec,
                threshold,
                Some(team),
            )
        };

        worst[team] = total;
    }

    worst
}

/// The highest position each team can still finish in.
///
/// The team wins every remaining match, while rivals are held to their lowest
/// possible totals. If the team's best possible position is below a
/// qualification cut-off, it can no longer reach it.
pub fn best_positions(
    team_count: usize,
    scores: &[Score],
    remaining: &[(usize, usize)],
    spec: &ScoreSpec,
) -> Vec<usize> {
    assert_eq!(scores.len(), team_count);

    let edges: Vec<Edge> = remaining
        .iter()
        .map(|&(home, away)| Edge { home, away })
        .collect();
    let (components, adjacency, _, component_of) = build_components(team_count, &edges);

    // A team that wins all of its remaining matches finishes on this total.
    let targets: Vec<Score> = (0..team_count)
        .map(|team| max_score(scores[team], team, &adjacency, &edges, spec))
        .collect();

    // Maximum number of rivals that can be kept at or below each target.
    let mut max_not_above: Vec<HashMap<Score, usize>> = Vec::with_capacity(components.len());
    for component in &components {
        let mut counts = HashMap::new();
        if component.exact {
            for &target in &targets {
                counts.entry(target).or_insert_with(|| {
                    dp_component(component, &edges, scores, spec, target, None, false)
                });
            }
        }
        max_not_above.push(counts);
    }

    let mut best = vec![0usize; team_count];

    for team in 0..team_count {
        let target = targets[team];
        let own = component_of[team];
        let mut above = 0usize;

        for (index, component) in components.iter().enumerate() {
            if index == own {
                continue;
            }

            above += if component.exact {
                component.vertices.len() - max_not_above[index][&target]
            } else {
                conservative_above(component, scores, target, None)
            };
        }

        let component = &components[own];
        let rivals = component.vertices.len().saturating_sub(1);
        above += if component.exact {
            // The team wins every remaining match, so each opponent takes
            // nothing from the fixture.
            let mut allowed = vec![[true; 3]; edges.len()];
            for &edge_id in &adjacency[team] {
                let edge = edges[edge_id];
                let winning_outcome = if edge.home == team {
                    MatchOutcome::HomeWin
                } else {
                    MatchOutcome::AwayWin
                };
                allowed[edge_id] = [false; 3];
                allowed[edge_id][winning_outcome.index()] = true;
            }

            rivals
                - dp_component(
                    component,
                    &edges,
                    scores,
                    spec,
                    target,
                    Some(FixedOutcomes {
                        skip: team,
                        allowed: &allowed,
                    }),
                    false,
                )
        } else {
            conservative_above(component, scores, target, Some(team))
        };

        best[team] = 1 + above;
    }

    best
}

/// Counts rivals that stay above `target` even when they lose every remaining
/// match. This ignores the fact that some rivals must take points from each
/// other, so it can understate the minimum number of rivals above the team but
/// never overstate it.
fn conservative_above(
    component: &Component,
    scores: &[Score],
    target: Score,
    skip: Option<usize>,
) -> usize {
    component
        .vertices
        .iter()
        .copied()
        .filter(|&vertex| Some(vertex) != skip)
        .filter(|&vertex| scores[vertex] > target)
        .count()
}

/// Counts rivals that could reach `threshold` by winning every one of their
/// remaining matches. This ignores the fact that rivals play each other, so it
/// can overstate the number of rivals but never understate it.
fn conservative_count(
    component: &Component,
    scores: &[Score],
    adjacency: &[Vec<usize>],
    edges: &[Edge],
    spec: &ScoreSpec,
    threshold: Score,
    skip: Option<usize>,
) -> usize {
    component
        .vertices
        .iter()
        .copied()
        .filter(|&vertex| Some(vertex) != skip)
        .filter(|&vertex| max_score(scores[vertex], vertex, adjacency, edges, spec) >= threshold)
        .count()
}

fn max_score(
    initial: Score,
    vertex: usize,
    adjacency: &[Vec<usize>],
    edges: &[Edge],
    spec: &ScoreSpec,
) -> Score {
    let mut score = initial;
    for &edge_id in &adjacency[vertex] {
        let edge = edges[edge_id];
        let winning_outcome = if edge.home == vertex {
            MatchOutcome::HomeWin
        } else {
            MatchOutcome::AwayWin
        };
        score = score + spec.extra(edge, winning_outcome, vertex);
    }
    score
}

/// Builds the remaining-match graph and orders each component.
fn build_components(
    team_count: usize,
    edges: &[Edge],
) -> (Vec<Component>, Vec<Vec<usize>>, Vec<usize>, Vec<usize>) {
    let mut adjacency = vec![Vec::new(); team_count];
    for (edge_id, edge) in edges.iter().enumerate() {
        adjacency[edge.home].push(edge_id);
        adjacency[edge.away].push(edge_id);
    }

    let degree: Vec<usize> = adjacency.iter().map(Vec::len).collect();
    let mut visited = vec![false; team_count];
    let mut component_of = vec![usize::MAX; team_count];
    let mut components = Vec::new();

    for start in 0..team_count {
        if visited[start] {
            continue;
        }

        let mut vertices = Vec::new();
        let mut stack = vec![start];
        visited[start] = true;

        while let Some(vertex) = stack.pop() {
            vertices.push(vertex);
            for &edge_id in &adjacency[vertex] {
                let neighbour = other_endpoint(edges[edge_id], vertex);
                if !visited[neighbour] {
                    visited[neighbour] = true;
                    stack.push(neighbour);
                }
            }
        }

        let low_degree = vertices.iter().all(|&vertex| adjacency[vertex].len() <= 2);
        let wants_cycle = low_degree
            && vertices.len() >= 3
            && vertices.iter().all(|&vertex| adjacency[vertex].len() == 2);

        // The dynamic program needs the component to be a simple path or a
        // simple cycle. Walking it and checking the length rules out repeated
        // pairs, which can only appear when a cleared result is added back by
        // hand.
        let (order, component_edges, cycle) = if low_degree {
            let (order, component_edges) =
                walk_component(&vertices, &adjacency, edges, wants_cycle);
            let expected_edges = if wants_cycle {
                vertices.len()
            } else {
                vertices.len().saturating_sub(1)
            };
            if order.len() == vertices.len() && component_edges.len() == expected_edges {
                (order, component_edges, wants_cycle)
            } else {
                (Vec::new(), Vec::new(), false)
            }
        } else {
            (Vec::new(), Vec::new(), false)
        };

        let exact = !order.is_empty();
        let cycle = cycle && exact;

        let index = components.len();
        for &vertex in &vertices {
            component_of[vertex] = index;
        }

        components.push(Component {
            vertices,
            order,
            edges: component_edges,
            cycle,
            exact,
        });
    }

    (components, adjacency, degree, component_of)
}

/// Walks a path or cycle into a vertex order and the edge indices between
/// consecutive vertices.
fn walk_component(
    vertices: &[usize],
    adjacency: &[Vec<usize>],
    edges: &[Edge],
    cycle: bool,
) -> (Vec<usize>, Vec<usize>) {
    let first = vertices
        .iter()
        .copied()
        .find(|&vertex| adjacency[vertex].len() <= 1)
        .unwrap_or(vertices[0]);

    let mut order = Vec::new();
    let mut component_edges = Vec::new();
    let mut visited = vec![false; adjacency.len()];
    let mut current = first;
    let mut previous_edge = None;

    loop {
        order.push(current);
        visited[current] = true;

        let next_edge = adjacency[current]
            .iter()
            .copied()
            .find(|&edge_id| Some(edge_id) != previous_edge);

        let Some(edge_id) = next_edge else {
            break;
        };

        component_edges.push(edge_id);
        previous_edge = Some(edge_id);
        current = other_endpoint(edges[edge_id], current);

        if cycle && current == first {
            break;
        }
        if visited[current] {
            // The component is not a simple path: a pair of teams appears more
            // than once. The caller falls back to the conservative bound.
            break;
        }
    }

    (order, component_edges)
}

fn other_endpoint(edge: Edge, vertex: usize) -> usize {
    if edge.home == vertex {
        edge.away
    } else {
        edge.home
    }
}

/// A vertex excluded from the count whose incident edges have fixed outcomes.
struct FixedOutcomes<'a> {
    skip: usize,
    /// `allowed[edge][outcome.index()]` is true when that outcome is permitted.
    allowed: &'a [[bool; 3]],
}

/// The maximum number of vertices in `component` whose final modelled score
/// reaches `threshold` (`at_least`) or stays at or below it (`!at_least`).
///
/// `fixed` excludes one vertex from the count and fixes its incident edges.
fn dp_component(
    component: &Component,
    edges: &[Edge],
    scores: &[Score],
    spec: &ScoreSpec,
    threshold: Score,
    fixed: Option<FixedOutcomes<'_>>,
    at_least: bool,
) -> usize {
    const NEGATIVE: i32 = i32::MIN / 2;

    let qualifies = |vertex: usize, extra: Score| -> i32 {
        if fixed.as_ref().is_some_and(|fixed| fixed.skip == vertex) {
            return 0;
        }
        let total = scores[vertex] + extra;
        let qualifies = if at_least {
            total >= threshold
        } else {
            total <= threshold
        };
        if qualifies { 1 } else { 0 }
    };

    let is_allowed = |edge_id: usize, outcome: MatchOutcome| -> bool {
        match &fixed {
            Some(fixed) => fixed.allowed[edge_id][outcome.index()],
            None => true,
        }
    };

    if component.cycle {
        let count = component.order.len();
        let wrap = component.edges[count - 1];
        let mut best = NEGATIVE;

        // Fix the closing edge, then treat the rest as a path.
        for last in MatchOutcome::ALL {
            if !is_allowed(wrap, last) {
                continue;
            }

            let first_vertex = component.order[0];
            let first_edge = component.edges[0];
            let mut dp = [NEGATIVE; 3];

            for outcome in MatchOutcome::ALL {
                if !is_allowed(first_edge, outcome) {
                    continue;
                }
                let extra = spec.extra(edges[wrap], last, first_vertex)
                    + spec.extra(edges[first_edge], outcome, first_vertex);
                dp[outcome.index()] = qualifies(first_vertex, extra);
            }

            for index in 1..count - 1 {
                let edge = component.edges[index];
                let vertex = component.order[index];
                let previous = component.edges[index - 1];
                let mut next = [NEGATIVE; 3];

                for outcome in MatchOutcome::ALL {
                    if !is_allowed(edge, outcome) {
                        continue;
                    }
                    let slot = &mut next[outcome.index()];
                    for previous_outcome in MatchOutcome::ALL {
                        let previous_value = dp[previous_outcome.index()];
                        if previous_value == NEGATIVE {
                            continue;
                        }
                        let extra = spec.extra(edges[previous], previous_outcome, vertex)
                            + spec.extra(edges[edge], outcome, vertex);
                        let value = previous_value + qualifies(vertex, extra);
                        *slot = (*slot).max(value);
                    }
                }

                dp = next;
            }

            let last_vertex = component.order[count - 1];
            let previous = component.edges[count - 2];

            for previous_outcome in MatchOutcome::ALL {
                let previous_value = dp[previous_outcome.index()];
                if previous_value == NEGATIVE {
                    continue;
                }
                let extra = spec.extra(edges[previous], previous_outcome, last_vertex)
                    + spec.extra(edges[wrap], last, last_vertex);
                best = best.max(previous_value + qualifies(last_vertex, extra));
            }
        }

        return best.max(0) as usize;
    }

    let count = component.order.len();
    let edge_count = component.edges.len();

    if edge_count == 0 {
        return qualifies(component.order[0], Score::new(spec.criteria.len())).max(0) as usize;
    }

    let first_vertex = component.order[0];
    let first_edge = component.edges[0];
    let mut dp = [NEGATIVE; 3];

    for outcome in MatchOutcome::ALL {
        if !is_allowed(first_edge, outcome) {
            continue;
        }
        dp[outcome.index()] = qualifies(
            first_vertex,
            spec.extra(edges[first_edge], outcome, first_vertex),
        );
    }

    for index in 1..edge_count {
        let edge = component.edges[index];
        let vertex = component.order[index];
        let previous = component.edges[index - 1];
        let mut next = [NEGATIVE; 3];

        for outcome in MatchOutcome::ALL {
            if !is_allowed(edge, outcome) {
                continue;
            }
            let slot = &mut next[outcome.index()];
            for previous_outcome in MatchOutcome::ALL {
                let previous_value = dp[previous_outcome.index()];
                if previous_value == NEGATIVE {
                    continue;
                }
                let extra = spec.extra(edges[previous], previous_outcome, vertex)
                    + spec.extra(edges[edge], outcome, vertex);
                let value = previous_value + qualifies(vertex, extra);
                *slot = (*slot).max(value);
            }
        }

        dp = next;
    }

    let last_vertex = component.order[count - 1];
    let last_edge = component.edges[edge_count - 1];
    let mut best = NEGATIVE;

    for previous_outcome in MatchOutcome::ALL {
        let previous_value = dp[previous_outcome.index()];
        if previous_value == NEGATIVE {
            continue;
        }
        best = best.max(
            previous_value
                + qualifies(
                    last_vertex,
                    spec.extra(edges[last_edge], previous_outcome, last_vertex),
                ),
        );
    }

    best.max(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points_spec() -> ScoreSpec {
        ScoreSpec::new(vec![Criterion::Points])
    }

    fn points_scores(points: &[u32]) -> Vec<Score> {
        let spec = points_spec();
        points
            .iter()
            .map(|&points| {
                let mut score = Score::new(spec.criteria.len());
                score.set(0, i64::from(points));
                score
            })
            .collect()
    }

    fn points_worst(team_count: usize, points: &[u32], remaining: &[(usize, usize)]) -> Vec<usize> {
        super::worst_positions(
            team_count,
            &points_scores(points),
            remaining,
            &points_spec(),
        )
    }

    fn points_best(team_count: usize, points: &[u32], remaining: &[(usize, usize)]) -> Vec<usize> {
        super::best_positions(
            team_count,
            &points_scores(points),
            remaining,
            &points_spec(),
        )
    }

    /// Brute-forces the worst position by enumerating every remaining result.
    fn brute_worst(team: usize, points: &[u32], remaining: &[(usize, usize)]) -> usize {
        let mut best = 0;
        let scenarios = 3usize.pow(remaining.len() as u32);

        for scenario in 0..scenarios {
            let mut value = scenario;
            let mut final_points = points.to_vec();
            let mut valid = true;

            for &(home, away) in remaining {
                let outcome = MatchOutcome::ALL[value % 3];
                value /= 3;

                // The target team has to lose every one of its matches.
                if home == team && outcome != MatchOutcome::AwayWin {
                    valid = false;
                    break;
                }
                if away == team && outcome != MatchOutcome::HomeWin {
                    valid = false;
                    break;
                }

                match outcome {
                    MatchOutcome::HomeWin => final_points[home] += 3,
                    MatchOutcome::Draw => {
                        final_points[home] += 1;
                        final_points[away] += 1;
                    }
                    MatchOutcome::AwayWin => final_points[away] += 3,
                }
            }

            if !valid {
                continue;
            }

            let rivals = (0..points.len())
                .filter(|&other| other != team && final_points[other] >= final_points[team])
                .count();
            best = best.max(rivals);
        }

        1 + best
    }

    fn assert_matches_brute_force(points: &[u32], remaining: &[(usize, usize)]) {
        let computed = points_worst(points.len(), points, remaining);
        for (team, &position) in computed.iter().enumerate() {
            assert_eq!(
                position,
                brute_worst(team, points, remaining),
                "team {team} in {points:?} over {remaining:?}"
            );
        }
    }

    #[test]
    fn matches_brute_force_on_a_path() {
        assert_matches_brute_force(&[10, 8, 6, 5], &[(0, 1), (1, 2), (2, 3)]);
    }

    #[test]
    fn matches_brute_force_on_a_cycle() {
        assert_matches_brute_force(&[12, 9, 7, 4], &[(0, 1), (1, 2), (2, 3), (3, 0)]);
    }

    #[test]
    fn matches_brute_force_when_two_rivals_play_each_other() {
        // Only one of the two rivals can take the points from their mutual
        // match, so the naive "everyone wins every game" bound is too loose.
        assert_matches_brute_force(&[10, 5, 5], &[(0, 1), (1, 2), (2, 0)]);
    }

    #[test]
    fn matches_brute_force_when_a_team_has_no_matches_left() {
        assert_matches_brute_force(&[15, 11, 9], &[(1, 2)]);
    }

    #[test]
    fn falls_back_to_a_sound_bound_when_a_team_has_three_matches_left() {
        // Clearing a historical result can make the remaining graph a star.
        let points = [10, 9, 8, 7];
        let remaining = [(0, 1), (0, 2), (0, 3)];
        let worst = points_worst(4, &points, &remaining);

        // Team 0 loses all three, and every rival can reach at least ten
        // points by winning its only remaining match.
        assert_eq!(worst[0], 4);
    }

    #[test]
    fn a_repeated_pair_terminates_and_stays_sound() {
        // Two teams with two matches against each other look like a two-team
        // cycle. The walk has to stop instead of looping forever.
        let points = [6, 5];
        let remaining = [(0, 1), (1, 0)];
        let worst = points_worst(2, &points, &remaining);

        // Team 0 loses both, so team 1 takes six points and finishes above it.
        assert_eq!(worst[0], 2);
        // Team 1 loses both: team 0 reaches twelve points, so team 1 is second
        // even though it stays on five points.
        assert_eq!(worst[1], 2);
    }

    /// Brute-forces the best position by letting the team win every match.
    fn brute_best(team: usize, points: &[u32], remaining: &[(usize, usize)]) -> usize {
        let mut best = usize::MAX;
        let scenarios = 3usize.pow(remaining.len() as u32);

        for scenario in 0..scenarios {
            let mut value = scenario;
            let mut final_points = points.to_vec();
            let mut valid = true;

            for &(home, away) in remaining {
                let outcome = MatchOutcome::ALL[value % 3];
                value /= 3;

                // The target team has to win every one of its matches.
                if home == team && outcome != MatchOutcome::HomeWin {
                    valid = false;
                    break;
                }
                if away == team && outcome != MatchOutcome::AwayWin {
                    valid = false;
                    break;
                }

                match outcome {
                    MatchOutcome::HomeWin => final_points[home] += 3,
                    MatchOutcome::Draw => {
                        final_points[home] += 1;
                        final_points[away] += 1;
                    }
                    MatchOutcome::AwayWin => final_points[away] += 3,
                }
            }

            if !valid {
                continue;
            }

            let above = (0..points.len())
                .filter(|&other| other != team && final_points[other] > final_points[team])
                .count();
            best = best.min(1 + above);
        }

        best
    }

    fn assert_best_matches_brute_force(points: &[u32], remaining: &[(usize, usize)]) {
        let computed = points_best(points.len(), points, remaining);
        for (team, &position) in computed.iter().enumerate() {
            assert_eq!(
                position,
                brute_best(team, points, remaining),
                "team {team} in {points:?} over {remaining:?}"
            );
        }
    }

    #[test]
    fn best_position_matches_brute_force_on_a_path() {
        assert_best_matches_brute_force(&[10, 8, 6, 5], &[(0, 1), (1, 2), (2, 3)]);
    }

    #[test]
    fn best_position_matches_brute_force_on_a_cycle() {
        assert_best_matches_brute_force(&[12, 9, 7, 4], &[(0, 1), (1, 2), (2, 3), (3, 0)]);
    }

    #[test]
    fn best_position_matches_brute_force_when_rivals_meet() {
        assert_best_matches_brute_force(&[10, 5, 5], &[(0, 1), (1, 2), (2, 0)]);
    }

    #[test]
    fn a_team_that_can_win_the_table_has_a_best_position_of_one() {
        let points = [4, 9, 9];
        let remaining = [(0, 1), (0, 2)];
        let best = points_best(3, &points, &remaining);

        // Team 0 wins both and reaches ten points; neither rival can pass it.
        assert_eq!(best[0], 1);
    }

    #[test]
    fn the_best_position_fallback_never_claims_elimination_too_early() {
        // With a star component the exact minimum is not available, so the
        // fallback counts only rivals that are above the target even when they
        // lose everything. It may understate the best position, which is safe.
        let points = [10, 9, 8, 7];
        let remaining = [(0, 1), (0, 2), (0, 3)];
        let best = points_best(4, &points, &remaining);

        // Team 3 wins and reaches ten points. The fallback sees no rival that
        // is certainly above ten, so it reports first even though drawing the
        // other two fixtures would leave team 0 on twelve and team 3 second.
        assert_eq!(best[3], 1);
        assert_eq!(brute_best(3, &points, &remaining), 2);
    }

    #[test]
    fn a_team_with_no_reachable_rivals_left_is_last() {
        // Five teams already have more points than the bottom team can reach,
        // even if it wins all five of its remaining matches (fifteen points).
        let points = [20, 19, 18, 17, 16, 0];
        let remaining = [(0, 5), (1, 5), (2, 5), (3, 5), (4, 5)];
        let best = points_best(6, &points, &remaining);

        assert_eq!(best[5], 6);
        assert_eq!(brute_best(5, &points, &remaining), 6);
    }

    fn score(points: i64, wins: i64, away_wins: i64) -> Score {
        let mut score = Score::new(3);
        score.set(0, points);
        score.set(1, wins);
        score.set(2, away_wins);
        score
    }

    fn brute_worst_with_spec(
        team: usize,
        scores: &[Score],
        remaining: &[(usize, usize)],
        spec: &ScoreSpec,
    ) -> usize {
        let mut best = 0;
        let scenarios = 3usize.pow(remaining.len() as u32);

        for scenario in 0..scenarios {
            let mut value = scenario;
            let mut final_scores = scores.to_vec();
            let mut valid = true;

            for &(home, away) in remaining {
                let outcome = MatchOutcome::ALL[value % 3];
                value /= 3;

                if home == team && outcome != MatchOutcome::AwayWin {
                    valid = false;
                    break;
                }
                if away == team && outcome != MatchOutcome::HomeWin {
                    valid = false;
                    break;
                }

                let edge = Edge { home, away };
                final_scores[home] = final_scores[home] + spec.extra(edge, outcome, home);
                final_scores[away] = final_scores[away] + spec.extra(edge, outcome, away);
            }

            if !valid {
                continue;
            }

            let target = final_scores[team];
            let rivals = (0..scores.len())
                .filter(|&other| other != team && final_scores[other] >= target)
                .count();
            best = best.max(rivals);
        }

        1 + best
    }

    fn brute_best_with_spec(
        team: usize,
        scores: &[Score],
        remaining: &[(usize, usize)],
        spec: &ScoreSpec,
    ) -> usize {
        let mut best = usize::MAX;
        let scenarios = 3usize.pow(remaining.len() as u32);

        for scenario in 0..scenarios {
            let mut value = scenario;
            let mut final_scores = scores.to_vec();
            let mut valid = true;

            for &(home, away) in remaining {
                let outcome = MatchOutcome::ALL[value % 3];
                value /= 3;

                if home == team && outcome != MatchOutcome::HomeWin {
                    valid = false;
                    break;
                }
                if away == team && outcome != MatchOutcome::AwayWin {
                    valid = false;
                    break;
                }

                let edge = Edge { home, away };
                final_scores[home] = final_scores[home] + spec.extra(edge, outcome, home);
                final_scores[away] = final_scores[away] + spec.extra(edge, outcome, away);
            }

            if !valid {
                continue;
            }

            let target = final_scores[team];
            let above = (0..scores.len())
                .filter(|&other| other != team && final_scores[other] > target)
                .count();
            best = best.min(1 + above);
        }

        best
    }

    #[test]
    fn lexicographic_scores_match_brute_force_on_a_path() {
        let spec = ScoreSpec::new(vec![
            Criterion::Points,
            Criterion::Wins,
            Criterion::AwayWins,
        ]);
        let scores = vec![
            score(6, 2, 1),
            score(6, 2, 0),
            score(3, 1, 0),
            score(3, 1, 1),
        ];
        let remaining = [(0, 1), (1, 2), (2, 3)];

        let worst = super::worst_positions(scores.len(), &scores, &remaining, &spec);
        let best = super::best_positions(scores.len(), &scores, &remaining, &spec);

        for team in 0..scores.len() {
            assert_eq!(
                worst[team],
                brute_worst_with_spec(team, &scores, &remaining, &spec),
                "worst position for team {team}"
            );
            assert_eq!(
                best[team],
                brute_best_with_spec(team, &scores, &remaining, &spec),
                "best position for team {team}"
            );
        }
    }
}
