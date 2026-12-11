//! Exact points-only position bounds.
//!
//! [`position_bounds`] answers how high and how low a team can still finish
//! when only points decide the table:
//!
//! * the worst position assumes the team loses every remaining match while
//!   rivals take as much as they can;
//! * the best position assumes the team wins every remaining match while
//!   rivals drop as many points as possible.
//!
//! The remaining-match graph is a union of components. When every team in a
//! component has at most two matches left, the component is a path or a cycle
//! and a small dynamic program computes the exact number of rivals that can
//! reach (or stay below) a points total. For irregular graphs the component
//! falls back to the standard per-team bound, and the result is marked as
//! conservative.
//!
//! Ties on points are resolved in favour of the question being asked: the
//! worst-position calculation lets tied rivals finish ahead, and the
//! best-position calculation lets tied rivals finish behind. The resulting
//! interval therefore contains every position the team can actually reach.

use std::collections::HashMap;

/// An undirected remaining fixture. `home` and `away` only decide which side
/// receives the points from a win or a draw.
#[derive(Debug, Clone, Copy)]
struct Edge {
    home: usize,
    away: usize,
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

/// Computes exact points-only position bounds for every team.
pub(crate) fn position_bounds(points: &[u32], remaining: &[(usize, usize)]) -> ExactPoints {
    let edges: Vec<Edge> = remaining
        .iter()
        .map(|&(home, away)| Edge { home, away })
        .collect();
    let (components, _, _, _) = build_components(points.len(), &edges);

    ExactPoints {
        best: best_positions(points.len(), points, remaining),
        worst: worst_positions(points.len(), points, remaining),
        exact: components.iter().all(|component| component.exact),
    }
}

/// The lowest position each team can still finish in.
///
/// `points` contains the team's current points, and `remaining` lists the
/// fixtures that have not been played yet as `(home, away)` indices into
/// `points`.
pub fn worst_positions(
    team_count: usize,
    points: &[u32],
    remaining: &[(usize, usize)],
) -> Vec<usize> {
    assert_eq!(points.len(), team_count);

    let edges: Vec<Edge> = remaining
        .iter()
        .map(|&(home, away)| Edge { home, away })
        .collect();
    let (components, adjacency, degree, component_of) = build_components(team_count, &edges);

    // Current points are the only thresholds the caller asks about. Precompute
    // each exact component's maximum qualifying count for those values.
    let mut max_reaching: Vec<HashMap<u32, usize>> = Vec::with_capacity(components.len());
    for component in &components {
        let mut counts = HashMap::new();
        if component.exact {
            for &threshold in points {
                counts.entry(threshold).or_insert_with(|| {
                    dp_component(component, &edges, points, threshold, None, None, true)
                });
            }
        }
        max_reaching.push(counts);
    }

    let mut worst = vec![0usize; team_count];

    for team in 0..team_count {
        let threshold = points[team];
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
                    .expect("every current points value was precomputed")
            } else {
                conservative_count(component, points, &degree, threshold, None)
            };
        }

        let component = &components[own];
        total += if component.exact {
            // The team loses every remaining match, so each opponent takes all
            // three points from the fixture.
            let mut allowed = vec![[true; 3]; edges.len()];
            for &edge_id in &adjacency[team] {
                let edge = edges[edge_id];
                let losing_outcome = if edge.home == team { 2 } else { 0 };
                allowed[edge_id] = [false; 3];
                allowed[edge_id][losing_outcome] = true;
            }

            dp_component(
                component,
                &edges,
                points,
                threshold,
                Some(team),
                Some(&allowed),
                true,
            )
        } else {
            conservative_count(component, points, &degree, threshold, Some(team))
        };

        worst[team] = total;
    }

    worst
}

/// The highest position each team can still finish in.
///
/// The team wins every remaining match, while rivals are held to their lowest
/// possible totals. A result worse than 24th therefore means the team can no
/// longer reach the play-offs: it is eliminated.
pub fn best_positions(
    team_count: usize,
    points: &[u32],
    remaining: &[(usize, usize)],
) -> Vec<usize> {
    assert_eq!(points.len(), team_count);

    let edges: Vec<Edge> = remaining
        .iter()
        .map(|&(home, away)| Edge { home, away })
        .collect();
    let (components, adjacency, degree, component_of) = build_components(team_count, &edges);

    // A team that wins all of its remaining matches finishes on this total.
    let targets: Vec<u32> = (0..team_count)
        .map(|team| points[team] + 3 * degree[team] as u32)
        .collect();

    // Maximum number of rivals that can be kept at or below each target.
    let mut max_not_above: Vec<HashMap<u32, usize>> = Vec::with_capacity(components.len());
    for component in &components {
        let mut counts = HashMap::new();
        if component.exact {
            for &target in &targets {
                counts.entry(target).or_insert_with(|| {
                    dp_component(component, &edges, points, target, None, None, false)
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
                conservative_above(component, points, target, None)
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
                let winning_outcome = if edge.home == team { 0 } else { 2 };
                allowed[edge_id] = [false; 3];
                allowed[edge_id][winning_outcome] = true;
            }

            rivals
                - dp_component(
                    component,
                    &edges,
                    points,
                    target,
                    Some(team),
                    Some(&allowed),
                    false,
                )
        } else {
            conservative_above(component, points, target, Some(team))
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
    points: &[u32],
    target: u32,
    skip: Option<usize>,
) -> usize {
    component
        .vertices
        .iter()
        .copied()
        .filter(|&vertex| Some(vertex) != skip)
        .filter(|&vertex| points[vertex] > target)
        .count()
}

/// Counts rivals that could reach `threshold` by winning every one of their
/// remaining matches. This ignores the fact that rivals play each other, so it
/// can overstate the number of rivals but never understate it.
fn conservative_count(
    component: &Component,
    points: &[u32],
    degree: &[usize],
    threshold: u32,
    skip: Option<usize>,
) -> usize {
    component
        .vertices
        .iter()
        .copied()
        .filter(|&vertex| Some(vertex) != skip)
        .filter(|&vertex| points[vertex] + 3 * degree[vertex] as u32 >= threshold)
        .count()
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

/// The maximum number of vertices in `component` whose final points reach
/// `threshold` (`at_least`) or stay at or below it (`!at_least`).
///
/// `skip` is excluded from the count and its incident edges are fixed by
/// `allowed`. `allowed[edge][outcome]` is true when that outcome is permitted;
/// outcome 0 is a home win, 1 a draw, and 2 an away win.
fn dp_component(
    component: &Component,
    edges: &[Edge],
    points: &[u32],
    threshold: u32,
    skip: Option<usize>,
    allowed: Option<&[[bool; 3]]>,
    at_least: bool,
) -> usize {
    const NEGATIVE: i32 = i32::MIN / 2;

    let qualifies = |vertex: usize, extra: u32| -> i32 {
        if skip == Some(vertex) {
            return 0;
        }
        let total = points[vertex] + extra;
        let qualifies = if at_least {
            total >= threshold
        } else {
            total <= threshold
        };
        if qualifies { 1 } else { 0 }
    };

    let is_allowed = |edge_id: usize, outcome: usize| -> bool {
        match allowed {
            Some(mask) => mask[edge_id][outcome],
            None => true,
        }
    };

    if component.cycle {
        let count = component.order.len();
        let wrap = component.edges[count - 1];
        let mut best = NEGATIVE;

        // Fix the closing edge, then treat the rest as a path.
        for last in 0..3 {
            if !is_allowed(wrap, last) {
                continue;
            }

            let first_vertex = component.order[0];
            let first_edge = component.edges[0];
            let mut dp = [NEGATIVE; 3];

            for (outcome, slot) in dp.iter_mut().enumerate() {
                if !is_allowed(first_edge, outcome) {
                    continue;
                }
                let extra = extra_points(edges[wrap], last, first_vertex)
                    + extra_points(edges[first_edge], outcome, first_vertex);
                *slot = qualifies(first_vertex, extra);
            }

            for index in 1..count - 1 {
                let edge = component.edges[index];
                let vertex = component.order[index];
                let previous = component.edges[index - 1];
                let mut next = [NEGATIVE; 3];

                for (outcome, slot) in next.iter_mut().enumerate() {
                    if !is_allowed(edge, outcome) {
                        continue;
                    }
                    for (previous_outcome, &previous_value) in dp.iter().enumerate() {
                        if previous_value == NEGATIVE {
                            continue;
                        }
                        let extra = extra_points(edges[previous], previous_outcome, vertex)
                            + extra_points(edges[edge], outcome, vertex);
                        let value = previous_value + qualifies(vertex, extra);
                        *slot = (*slot).max(value);
                    }
                }

                dp = next;
            }

            let last_vertex = component.order[count - 1];
            let previous = component.edges[count - 2];

            for (previous_outcome, &previous_value) in dp.iter().enumerate() {
                if previous_value == NEGATIVE {
                    continue;
                }
                let extra = extra_points(edges[previous], previous_outcome, last_vertex)
                    + extra_points(edges[wrap], last, last_vertex);
                best = best.max(previous_value + qualifies(last_vertex, extra));
            }
        }

        return best.max(0) as usize;
    }

    let count = component.order.len();
    let edge_count = component.edges.len();

    if edge_count == 0 {
        return qualifies(component.order[0], 0).max(0) as usize;
    }

    let first_vertex = component.order[0];
    let first_edge = component.edges[0];
    let mut dp = [NEGATIVE; 3];

    for (outcome, slot) in dp.iter_mut().enumerate() {
        if !is_allowed(first_edge, outcome) {
            continue;
        }
        *slot = qualifies(
            first_vertex,
            extra_points(edges[first_edge], outcome, first_vertex),
        );
    }

    for index in 1..edge_count {
        let edge = component.edges[index];
        let vertex = component.order[index];
        let previous = component.edges[index - 1];
        let mut next = [NEGATIVE; 3];

        for (outcome, slot) in next.iter_mut().enumerate() {
            if !is_allowed(edge, outcome) {
                continue;
            }
            for (previous_outcome, &previous_value) in dp.iter().enumerate() {
                if previous_value == NEGATIVE {
                    continue;
                }
                let extra = extra_points(edges[previous], previous_outcome, vertex)
                    + extra_points(edges[edge], outcome, vertex);
                let value = previous_value + qualifies(vertex, extra);
                *slot = (*slot).max(value);
            }
        }

        dp = next;
    }

    let last_vertex = component.order[count - 1];
    let last_edge = component.edges[edge_count - 1];
    let mut best = NEGATIVE;

    for (previous_outcome, &previous_value) in dp.iter().enumerate() {
        if previous_value == NEGATIVE {
            continue;
        }
        best = best.max(
            previous_value
                + qualifies(
                    last_vertex,
                    extra_points(edges[last_edge], previous_outcome, last_vertex),
                ),
        );
    }

    best.max(0) as usize
}

fn extra_points(edge: Edge, outcome: usize, vertex: usize) -> u32 {
    let home_points = [3u32, 1, 0][outcome];
    let away_points = [0u32, 1, 3][outcome];
    if edge.home == vertex {
        home_points
    } else {
        away_points
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Brute-forces the worst position by enumerating every remaining result.
    fn brute_worst(team: usize, points: &[u32], remaining: &[(usize, usize)]) -> usize {
        let mut best = 0;
        let scenarios = 3usize.pow(remaining.len() as u32);

        for scenario in 0..scenarios {
            let mut value = scenario;
            let mut final_points = points.to_vec();
            let mut valid = true;

            for &(home, away) in remaining {
                let outcome = value % 3;
                value /= 3;

                // The target team has to lose every one of its matches.
                if home == team && outcome != 2 {
                    valid = false;
                    break;
                }
                if away == team && outcome != 0 {
                    valid = false;
                    break;
                }

                match outcome {
                    0 => final_points[home] += 3,
                    1 => {
                        final_points[home] += 1;
                        final_points[away] += 1;
                    }
                    2 => final_points[away] += 3,
                    _ => unreachable!(),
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
        let computed = worst_positions(points.len(), points, remaining);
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
        let worst = worst_positions(4, &points, &remaining);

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
        let worst = worst_positions(2, &points, &remaining);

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
                let outcome = value % 3;
                value /= 3;

                // The target team has to win every one of its matches.
                if home == team && outcome != 0 {
                    valid = false;
                    break;
                }
                if away == team && outcome != 2 {
                    valid = false;
                    break;
                }

                match outcome {
                    0 => final_points[home] += 3,
                    1 => {
                        final_points[home] += 1;
                        final_points[away] += 1;
                    }
                    2 => final_points[away] += 3,
                    _ => unreachable!(),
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
        let computed = best_positions(points.len(), points, remaining);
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
        let best = best_positions(3, &points, &remaining);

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
        let best = best_positions(4, &points, &remaining);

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
        let best = best_positions(6, &points, &remaining);

        assert_eq!(best[5], 6);
        assert_eq!(brute_best(5, &points, &remaining), 6);
    }
}
