use football_model::{
    BestThirdRules, BestThirdStatus, ExactError, ExactOptions, Group, Match, QualificationRules,
    Ranking, Table, Team,
};

fn four_team_group(id: &str, results: &[(usize, usize, u8, u8)]) -> Group {
    let mut group = Group::new(id, id, Ranking::goals_difference());
    let mut teams = Vec::new();

    for index in 1..=4 {
        teams.push(group.add_team(Team::new(format!("{id}{index}"), format!("{id} {index}"))));
    }

    for &(home, guest, home_score, guest_score) in results {
        group
            .add_match(Match::played(
                None,
                teams[home - 1].clone(),
                teams[guest - 1].clone(),
                home_score,
                guest_score,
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
fn calculates_conservative_qualification_for_a_league() {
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

    let conservative = group.qualify(&rules);
    let exact = group
        .qualify_exact(&rules, ExactOptions::default())
        .unwrap();

    let conservative_t = conservative
        .iter()
        .find(|team| team.team_id() == "T")
        .expect("team T");
    let exact_t = exact
        .iter()
        .find(|team| team.team_id() == "T")
        .expect("team T");

    assert_eq!(conservative_t.best_position(), 1);
    assert_eq!(conservative_t.worst_position(), 3);
    assert!(!conservative_t.is_guaranteed("CL"));
    assert!(conservative_t.is_possible("EL"));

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
    let tables: Vec<&Table> = groups.iter().map(|group| group.table()).collect();
    let rules = BestThirdRules::new(1);
    let ranking = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();

    let expected = rules
        .status_exact_with_ranking(&tables, "A3", &ranking, ExactOptions::default())
        .unwrap();
    assert_eq!(
        rules.status_with_fallback(&tables, "A3", &ranking, ExactOptions::default()),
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
    let tables: Vec<&Table> = [&a, &b].iter().map(|group| group.table()).collect();
    let rules = BestThirdRules::new(1);
    let by_points = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();

    assert_eq!(
        rules.status_with_ranking(&tables, "A3", &by_points, 4),
        Some(BestThirdStatus::Eliminated)
    );

    let by_goals_for = Ranking::from_strategy("Points,GoalsFor").unwrap();
    assert_eq!(
        rules.status_with_ranking(&tables, "A3", &by_goals_for, 4),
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
