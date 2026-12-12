use std::cmp::Ordering;

use football_model::{
    BestThirdModel, BestThirdRules, BestThirdStatus, BoundsKind, Criterion, ExactError,
    ExactOptions, Group, Match, QualificationModel, QualificationRules, Ranking, SharedTeam, Table,
    TableRow, Team,
};

fn four_team_group(id: &str, results: &[(usize, usize, u8, u8)]) -> Group {
    let mut group = Group::new(id, id, Ranking::goals_difference());
    let mut teams = Vec::new();

    for index in 1..=4 {
        teams.push(group.add_team(Team::new(format!("{id}{index}"), format!("{id} {index}"))));
    }

    for &(home, away, home_score, away_score) in results {
        group
            .add_match(Match::played(
                None,
                teams[home - 1].clone(),
                teams[away - 1].clone(),
                home_score,
                away_score,
            ))
            .unwrap();
    }

    group
}

/// A four-team league in which A and B are clearly ahead, C and D are tied,
/// and the A-B and C-D matches are still to be played.
fn league_with_remaining_matches() -> Group {
    let mut league = Group::new("L", "League", Ranking::goals_difference());
    let a = league.add_team(Team::new("A", "Team A"));
    let b = league.add_team(Team::new("B", "Team B"));
    let c = league.add_team(Team::new("C", "Team C"));
    let d = league.add_team(Team::new("D", "Team D"));

    for fixture in [
        Match::played(None, a.clone(), c.clone(), 2, 0),
        Match::played(None, c.clone(), a.clone(), 0, 2),
        Match::played(None, a.clone(), d.clone(), 2, 0),
        Match::played(None, d.clone(), a.clone(), 0, 2),
        Match::played(None, b.clone(), c.clone(), 2, 0),
        Match::played(None, c.clone(), b.clone(), 0, 2),
        Match::played(None, b.clone(), d.clone(), 2, 0),
        Match::played(None, d.clone(), b.clone(), 0, 2),
    ] {
        league.add_match(fixture).unwrap();
    }

    league.add_match(Match::unplayed(None, a, b)).unwrap();
    league.add_match(Match::unplayed(None, c, d)).unwrap();

    league
}

#[test]
fn calculates_qualification_for_a_league() {
    let mut league = league_with_remaining_matches();
    let rules = QualificationRules::new()
        .slot("CL", "Champions League", 1..=2)
        .slot("EL", "Europa League", 3..=3)
        .slot("REL", "Relegation", 4..=4);

    let qualification = league.qualify(&rules);

    let team_a = qualification
        .iter()
        .find(|team| team.team_id() == "A")
        .expect("team A");
    let team_c = qualification
        .iter()
        .find(|team| team.team_id() == "C")
        .expect("team C");

    assert_eq!(team_a.best_position(), 1);
    assert_eq!(team_a.worst_position(), 2);
    assert!(team_a.is_guaranteed("CL"));
    assert!(!team_a.is_possible("EL"));

    assert_eq!(team_c.best_position(), 3);
    assert_eq!(team_c.worst_position(), 4);
    assert!(!team_c.is_guaranteed("EL"));
    assert!(team_c.is_possible("EL"));
    assert!(team_c.is_possible("REL"));
}

#[test]
fn exact_qualification_uses_remaining_matches() {
    let mut group = Group::new("exact", "Exact", Ranking::goals_difference());
    let t = group.add_team(Team::new("T", "Team T"));
    let r1 = group.add_team(Team::new("R1", "Rival 1"));
    let r2 = group.add_team(Team::new("R2", "Rival 2"));

    for fixture in [
        Match::played(None, t.clone(), r1.clone(), 1, 0),
        Match::played(None, t.clone(), r2.clone(), 1, 0),
        Match::played(None, r1.clone(), r2.clone(), 5, 0),
        Match::played(None, r2.clone(), r1.clone(), 5, 0),
    ] {
        group.add_match(fixture).unwrap();
    }
    group.add_match(Match::unplayed(None, r1, r2)).unwrap();

    let rules = QualificationRules::new()
        .slot("CL", "Champions League", 1..=2)
        .slot("EL", "Europa League", 3..=3);

    let exact_points = rules.qualify_table(group.table(), group.matches());
    let exact = group
        .qualify_exact(&rules, ExactOptions::default())
        .unwrap();

    let exact_points_t = exact_points
        .iter()
        .find(|team| team.team_id() == "T")
        .expect("team T");
    let exact_t = exact
        .iter()
        .find(|team| team.team_id() == "T")
        .expect("team T");

    // R1 and R2 both win their remaining match in the per-team conservative
    // formula. In reality only one of them can, so T cannot finish below
    // second.
    assert_eq!(exact_points_t.bounds_kind(), BoundsKind::ExactPoints);
    assert_eq!(exact_t.bounds_kind(), BoundsKind::Scenarios);

    assert_eq!(exact_points_t.best_position(), 1);
    assert_eq!(exact_points_t.worst_position(), 2);
    assert!(exact_points_t.is_guaranteed("CL"));
    assert!(!exact_points_t.is_possible("EL"));

    assert_eq!(exact_t.best_position(), 1);
    assert_eq!(exact_t.worst_position(), 2);
    assert!(exact_t.is_guaranteed("CL"));
    assert!(!exact_t.is_possible("EL"));
}

#[test]
fn exact_qualification_rejects_searches_over_the_limit() {
    let mut league = league_with_remaining_matches();
    let rules = QualificationRules::new();
    let options = ExactOptions::default().with_max_remaining_matches(1);

    let error = league.qualify_exact(&rules, options).unwrap_err();

    assert_eq!(
        error,
        ExactError::TooManyRemainingMatches {
            remaining: 2,
            limit: 1,
        }
    );
}

#[test]
fn renders_qualification_zones() {
    let mut league = league_with_remaining_matches();
    let rules = QualificationRules::new()
        .slot("CL", "Champions League", 1..=2)
        .slot("EL", "Europa League", 3..=3)
        .slot("REL", "Relegation", 4..=4);

    let rendered = league.render_with_qualification(&rules);

    assert!(rendered.contains("Zone"));
    assert!(rendered.contains("CL"));
    assert!(rendered.contains("EL"));
    assert!(rendered.contains("REL"));
}

/// A group whose third-placed team has three points.
fn best_third_group(id: &str) -> Group {
    four_team_group(
        id,
        &[
            (1, 2, 1, 0),
            (1, 3, 1, 0),
            (1, 4, 1, 0),
            (2, 3, 1, 0),
            (2, 4, 1, 0),
            (3, 4, 1, 0),
        ],
    )
}

/// A group whose third-placed team has zero points and a better goal
/// difference than the fourth-placed team.
fn low_third_group(id: &str) -> Group {
    four_team_group(
        id,
        &[
            (1, 2, 1, 0),
            (1, 3, 1, 0),
            (1, 4, 5, 0),
            (2, 3, 1, 0),
            (2, 4, 5, 0),
        ],
    )
}

/// A fully played group whose third-placed team has three points, `third_for`
/// goals scored and `third_against` goals conceded.
fn group_with_third_record(id: &str, third_for: u8, third_against: u8) -> Group {
    assert!(third_for >= 1, "the third-placed team needs a win");
    assert!(
        third_against >= 1,
        "the third-placed team needs at least one goal against"
    );

    let second_goals = third_against - 1;

    four_team_group(
        id,
        &[
            (1, 2, 1, 0),
            (1, 3, 1, 0),
            (1, 4, 1, 0),
            (2, 3, second_goals, 0),
            (2, 4, 1, 0),
            (3, 4, third_for, 0),
        ],
    )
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
fn guarantees_a_best_third_spot() {
    let a = best_third_group("A");
    let b = best_third_group("B");
    let c = low_third_group("C");

    let rules = BestThirdRules::new(2);
    let groups = [&a, &b, &c];

    assert_eq!(
        rules.status_in_groups(&groups, "A3"),
        Some(BestThirdStatus::Guaranteed)
    );
    assert_eq!(
        rules.status_in_groups(&groups, "B3"),
        Some(BestThirdStatus::Guaranteed)
    );
    assert_eq!(
        rules.status_in_groups(&groups, "C3"),
        Some(BestThirdStatus::Eliminated)
    );
    assert_eq!(
        rules.status_in_groups(&groups, "A1"),
        Some(BestThirdStatus::NotApplicable)
    );
}

#[test]
fn reports_a_best_third_spot_as_possible() {
    let a = league_with_remaining_matches();
    let b = low_third_group("B");
    let c = low_third_group("C");

    let rules = BestThirdRules::new(2);
    let groups = [&a, &b, &c];

    assert_eq!(
        rules.status_in_groups(&groups, "C"),
        Some(BestThirdStatus::Possible)
    );
}

#[test]
fn exact_best_third_uses_remaining_matches() {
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
fn fallback_best_third_status_uses_the_exact_search() {
    let a = group_with_remaining_third_match();
    let b = group_with_third_record("B", 1, 40);
    let groups = [&a, &b];
    let tables: Vec<(&Table, &[Match])> = groups
        .iter()
        .map(|group| (group.table(), group.matches()))
        .collect();
    let rules = BestThirdRules::new(1);
    let ranking = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();

    let expected = rules
        .status_exact_with_ranking(&tables, "A3", &ranking, ExactOptions::default())
        .unwrap();
    assert_eq!(
        rules.status_with(
            &tables,
            "A3",
            BestThirdModel::Fallback {
                ranking: &ranking,
                options: ExactOptions::default(),
            },
        ),
        expected
    );
    assert_eq!(expected, Some(BestThirdStatus::Guaranteed));
}

#[test]
fn exact_best_third_respects_a_custom_ranking() {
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
fn bounded_best_third_status_uses_the_supplied_ranking() {
    let a = group_with_third_record("A", 10, 15);
    let b = group_with_third_record("B", 7, 2);
    let tables: Vec<(&Table, &[Match])> = [&a, &b]
        .iter()
        .map(|group| (group.table(), group.matches()))
        .collect();
    let rules = BestThirdRules::new(1);
    let by_points = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();

    assert_eq!(
        rules.status_with(
            &tables,
            "A3",
            BestThirdModel::Bounded {
                ranking: &by_points,
                goal_cap: 4,
            },
        ),
        Some(BestThirdStatus::Eliminated)
    );

    let by_goals_for = Ranking::from_strategy("Points,GoalsFor").unwrap();
    assert_eq!(
        rules.status_with(
            &tables,
            "A3",
            BestThirdModel::Bounded {
                ranking: &by_goals_for,
                goal_cap: 4,
            },
        ),
        Some(BestThirdStatus::Guaranteed)
    );
}

#[test]
fn exact_best_third_rejects_searches_over_the_limit() {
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
fn exact_points_bounds_account_for_rivals_playing_each_other() {
    let mut table = Table::new(Ranking::goals_difference());
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    table.add_team(a.clone());
    table.add_team(b.clone());
    table.add_team(c.clone());

    let mut matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, a.clone(), b.clone(), 1, 1),
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, c.clone(), b.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, c.clone(), b.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 1),
    ];
    matches.push(Match::unplayed(None, b.clone(), c.clone()));
    table.refresh(&matches);

    assert_eq!(table.row_by_id("A").unwrap().points(), 10);
    assert_eq!(table.row_by_id("B").unwrap().points(), 8);
    assert_eq!(table.row_by_id("C").unwrap().points(), 7);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=2)
        .slot("OUT", "Out", 3..=3);
    let exact = rules.qualify_table_with(&table, &matches, QualificationModel::ExactPoints);
    let exact_a = exact.iter().find(|team| team.team_id() == "A").unwrap();

    // A per-team formula lets B and C both win their remaining match. In
    // reality only one of them can, so A cannot finish below second.
    assert_eq!((exact_a.best_position(), exact_a.worst_position()), (1, 2));
    assert_eq!(exact_a.bounds_kind(), BoundsKind::ExactPoints);
}

#[test]
fn certified_bounds_use_goal_difference_to_break_a_points_tie() {
    let mut table = Table::new(Ranking::from_strategy("Points,GoalsDifference").unwrap());
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    table.add_team(a.clone());
    table.add_team(b.clone());
    table.add_team(c.clone());
    let d: SharedTeam = Team::new("D", "Team D").into();
    table.add_team(d.clone());

    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 1),
        Match::played(None, a.clone(), c.clone(), 2, 0),
        Match::played(None, a.clone(), d.clone(), 2, 0),
        Match::played(None, a.clone(), c.clone(), 2, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 0, 0),
    ];
    table.refresh(&matches);

    assert_eq!(table.row_by_id("A").unwrap().points(), 10);
    assert_eq!(table.row_by_id("B").unwrap().points(), 10);
    assert!(
        table.row_by_id("A").unwrap().goals_difference()
            > table.row_by_id("B").unwrap().goals_difference()
    );

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=4);
    let exact_points = rules.qualify_table_with(&table, &matches, QualificationModel::ExactPoints);
    let certified = rules.qualify_table_with(
        &table,
        &matches,
        QualificationModel::Certified { goal_cap: 4 },
    );
    let exact_a = exact_points
        .iter()
        .find(|team| team.team_id() == "A")
        .unwrap();
    let certified_a = certified.iter().find(|team| team.team_id() == "A").unwrap();

    assert_eq!((exact_a.best_position(), exact_a.worst_position()), (1, 2));
    assert_eq!(
        (certified_a.best_position(), certified_a.worst_position()),
        (1, 1)
    );
    assert_eq!(certified_a.bounds_kind(), BoundsKind::Certified);
    assert!(certified_a.is_guaranteed("TOP"));
}

#[test]
fn exact_points_can_guarantee_a_slot() {
    let mut table = Table::new(Ranking::goals_difference());
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    table.add_team(a.clone());
    table.add_team(b.clone());
    table.add_team(c.clone());

    let mut matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, a.clone(), b.clone(), 1, 1),
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, c.clone(), b.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, c.clone(), b.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 1),
    ];
    matches.push(Match::unplayed(None, b.clone(), c.clone()));
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("R16", "Round of 16", 1..=2)
        .slot("OUT", "Eliminated", 3..=3);

    let exact = rules.qualify_table_with(&table, &matches, QualificationModel::ExactPoints);
    let exact_a = exact.iter().find(|team| team.team_id() == "A").unwrap();

    assert!(exact_a.is_guaranteed("R16"));
    assert_eq!(exact_a.worst_position(), 2);
}

#[test]
fn exact_best_third_factors_independent_groups() {
    let groups: Vec<Group> = (0..12)
        .map(|index| {
            let mut group = Group::new(
                format!("G{index}"),
                format!("Group {index}"),
                Ranking::goals_difference(),
            );
            let teams: Vec<_> = (0..4)
                .map(|team| {
                    group.add_team(Team::new(
                        format!("G{index}T{team}"),
                        format!("G{index} T{team}"),
                    ))
                })
                .collect();

            for home in 0..4 {
                for away in (home + 1)..4 {
                    group
                        .add_match(Match::unplayed(
                            None,
                            teams[home].clone(),
                            teams[away].clone(),
                        ))
                        .unwrap();
                }
            }
            group
        })
        .collect();

    let references: Vec<&Group> = groups.iter().collect();
    let rules = BestThirdRules::new(2);
    let options = ExactOptions::default()
        .with_max_remaining_matches(72)
        .with_max_goals_per_team(1);

    // The old joint search would try 4^72 scorelines and overflow. Factoring
    // by group turns this into 12 independent searches of 4^6 each.
    let status = rules
        .status_in_groups_exact(&references, "G0T3", options)
        .unwrap();
    assert!(status.is_some());
}

/// The same shape as [`group_with_remaining_third_match`] but with a
/// configurable ID, so several groups can coexist in one best-third search.
fn group_with_remaining_third_match_named(id: &str) -> Group {
    let mut group = Group::new(id, format!("Group {id}"), Ranking::goals_difference());
    let first = group.add_team(Team::new(format!("{id}1"), format!("{id} 1")));
    let second = group.add_team(Team::new(format!("{id}2"), format!("{id} 2")));
    let third = group.add_team(Team::new(format!("{id}3"), format!("{id} 3")));
    let fourth = group.add_team(Team::new(format!("{id}4"), format!("{id} 4")));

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

/// Jointly enumerates every remaining scoreline, mirroring the original
/// best-third search. Factoring by group must produce the same status.
fn brute_best_third_status(
    groups: &[&Group],
    team_id: &str,
    qualify: usize,
    ranking: &Ranking,
    max_goals_per_team: u8,
) -> BestThirdStatus {
    let remaining: Vec<Vec<(String, String)>> = groups
        .iter()
        .map(|group| {
            group
                .matches()
                .iter()
                .filter(|fixture| fixture.score().is_none())
                .map(|fixture| {
                    (
                        fixture.home_team().id().to_owned(),
                        fixture.away_team().id().to_owned(),
                    )
                })
                .collect()
        })
        .collect();

    let goals_per_team = usize::from(max_goals_per_team) + 1;
    let per_match = goals_per_team * goals_per_team;
    let total: usize = remaining.iter().map(Vec::len).sum();
    let scenarios = per_match.pow(u32::try_from(total).unwrap());

    let target_group = groups
        .iter()
        .position(|group| group.table().row_by_id(team_id).is_some())
        .expect("the target team is in one of the groups");

    let mut always_top_two = true;
    let mut always_qualifying_third = true;
    let mut ever_qualifying_third = false;

    for scenario in 0..scenarios {
        let mut value = scenario;
        let mut simulations: Vec<Group> = groups.iter().map(|group| Group::clone(group)).collect();

        for (group_index, fixtures) in remaining.iter().enumerate() {
            for (home, away) in fixtures {
                let scoreline = value % per_match;
                value /= per_match;
                let home_goals = (scoreline / goals_per_team) as u8;
                let away_goals = (scoreline % goals_per_team) as u8;
                simulations[group_index]
                    .set_result(home, away, Some((home_goals, away_goals)))
                    .unwrap();
            }
        }

        let position = simulations[target_group]
            .table()
            .row_by_id(team_id)
            .unwrap()
            .position();

        let third_rows: Vec<TableRow> = simulations
            .iter()
            .filter_map(|group| group.table().rows().get(2).cloned())
            .collect();

        let qualifying_third = if position == 3 && qualify > 0 {
            let target = third_rows
                .iter()
                .find(|row| row.team().id() == team_id)
                .unwrap();
            let mut ordinal = 1;

            for other in &third_rows {
                if other.team().id() == team_id {
                    continue;
                }

                let ordering = ranking
                    .compare_rows(&third_rows, &[], other, target)
                    .then_with(|| other.team().id().cmp(target.team().id()));

                if ordering == Ordering::Less {
                    ordinal += 1;
                }
            }

            ordinal <= qualify
        } else {
            false
        };

        if position > 2 {
            always_top_two = false;
        }
        if qualifying_third {
            ever_qualifying_third = true;
        } else {
            always_qualifying_third = false;
        }
    }

    if always_top_two {
        BestThirdStatus::NotApplicable
    } else if always_qualifying_third {
        BestThirdStatus::Guaranteed
    } else if ever_qualifying_third {
        BestThirdStatus::Possible
    } else {
        BestThirdStatus::Eliminated
    }
}

#[test]
fn factored_best_third_search_matches_joint_enumeration() {
    let groups: Vec<Group> = ["A", "B", "C"]
        .into_iter()
        .map(group_with_remaining_third_match_named)
        .collect();
    let references: Vec<&Group> = groups.iter().collect();
    let ranking = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();
    let options = ExactOptions::default()
        .with_max_remaining_matches(3)
        .with_max_goals_per_team(1)
        .with_max_scenarios(1_000);

    for qualify in 1..=2 {
        let rules = BestThirdRules::new(qualify);

        for target in ["A3", "B3", "C3"] {
            let expected = brute_best_third_status(&references, target, qualify, &ranking, 1);
            let actual = rules
                .status_in_groups_exact_with_ranking(&references, target, &ranking, options)
                .unwrap();

            assert_eq!(
                actual,
                Some(expected),
                "target {target} with {qualify} qualifying third place(s)"
            );
        }
    }
}

#[test]
fn direct_comparison_rankings_are_detected() {
    let head_to_head = Ranking::new(Criterion::Points)
        .with_child(Ranking::from_strategy("GoalsDifference").unwrap());
    assert!(head_to_head.uses_direct_comparison());
    assert!(
        !Ranking::from_strategy("Points,GoalsDifference")
            .unwrap()
            .uses_direct_comparison()
    );

    let mut table = Table::new(head_to_head.clone());
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    table.add_team(a.clone());
    table.add_team(b.clone());
    let matches = [Match::played(None, a, b, 1, 0)];
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=2)
        .slot("OUT", "Out", 3..=3);
    let exact = rules.qualify_table_with(&table, &matches, QualificationModel::ExactPoints);
    let certified = rules.qualify_table_with(
        &table,
        &matches,
        QualificationModel::Certified { goal_cap: 4 },
    );
    let exact_a = exact.iter().find(|team| team.team_id() == "A").unwrap();
    let certified_a = certified.iter().find(|team| team.team_id() == "A").unwrap();

    // Head-to-head cannot be summarised by independent per-team bounds, so the
    // certificate falls back to the exact points-only result.
    assert_eq!(certified_a.bounds(), exact_a.bounds());
    assert_eq!(certified_a.bounds_kind(), exact_a.bounds_kind());
}
