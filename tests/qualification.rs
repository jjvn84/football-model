use football_model::{
    BestThirdRules, BestThirdStatus, BoundsKind, Group, Match, QualificationRules, Ranking,
    SharedTeam, SlotId, Table, Team,
};

fn group_tables<'a>(groups: &'a [&'a Group]) -> Vec<(&'a Table, &'a [Match])> {
    groups
        .iter()
        .map(|group| (group.table(), group.matches()))
        .collect()
}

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
    assert!(team_a.is_guaranteed(&SlotId::new("CL")));
    assert!(!team_a.is_possible(&SlotId::new("EL")));

    assert_eq!(team_c.best_position(), 3);
    assert_eq!(team_c.worst_position(), 4);
    assert!(!team_c.is_guaranteed(&SlotId::new("EL")));
    assert!(team_c.is_possible(&SlotId::new("EL")));
    assert!(team_c.is_possible(&SlotId::new("REL")));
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

#[test]
fn guarantees_a_best_third_spot() {
    let a = best_third_group("A");
    let b = best_third_group("B");
    let c = low_third_group("C");

    let rules = BestThirdRules::new(2);
    let groups = [&a, &b, &c];

    assert_eq!(
        rules.status(
            &group_tables(&groups),
            "A3",
            &BestThirdRules::default_ranking()
        ),
        Some(BestThirdStatus::Guaranteed)
    );
    assert_eq!(
        rules.status(
            &group_tables(&groups),
            "B3",
            &BestThirdRules::default_ranking()
        ),
        Some(BestThirdStatus::Guaranteed)
    );
    assert_eq!(
        rules.status(
            &group_tables(&groups),
            "C3",
            &BestThirdRules::default_ranking()
        ),
        Some(BestThirdStatus::Eliminated)
    );
    assert_eq!(
        rules.status(
            &group_tables(&groups),
            "A1",
            &BestThirdRules::default_ranking()
        ),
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
        rules.status(
            &group_tables(&groups),
            "C",
            &BestThirdRules::default_ranking()
        ),
        Some(BestThirdStatus::Possible)
    );
}

#[test]
fn best_third_status_uses_goal_criteria_for_completed_groups() {
    let a = group_with_third_record("A", 10, 15);
    let b = group_with_third_record("B", 7, 2);
    let tables: Vec<(&Table, &[Match])> = [&a, &b]
        .iter()
        .map(|group| (group.table(), group.matches()))
        .collect();
    let rules = BestThirdRules::new(1);

    // Both groups are complete, so the existing goal statistics decide the
    // points tie between the third-placed teams.
    let by_points = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();
    assert_eq!(
        rules.status(&tables, "A3", &by_points),
        Some(BestThirdStatus::Eliminated)
    );

    let by_goals_for = Ranking::from_strategy("Points,GoalsFor").unwrap();
    assert_eq!(
        rules.status(&tables, "A3", &by_goals_for),
        Some(BestThirdStatus::Guaranteed)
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
    let exact = rules.qualify_table(&table, &matches);
    let exact_a = exact.iter().find(|team| team.team_id() == "A").unwrap();

    // A per-team formula lets B and C both win their remaining match. In
    // reality only one of them can, so A cannot finish below second.
    assert_eq!((exact_a.best_position(), exact_a.worst_position()), (1, 2));
    assert_eq!(exact_a.bounds_kind(), BoundsKind::ExactPoints);
}

#[test]
fn points_only_bounds_do_not_speculate_with_pending_goal_difference() {
    let mut table = Table::new(Ranking::from_strategy("Points,GoalsDifference").unwrap());
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    table.add_team(a.clone());
    table.add_team(b.clone());
    table.add_team(c.clone());
    let d: SharedTeam = Team::new("D", "Team D").into();
    table.add_team(d.clone());

    let mut matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 1),
        Match::played(None, a.clone(), c.clone(), 2, 0),
        Match::played(None, a.clone(), d.clone(), 2, 0),
        Match::played(None, a.clone(), c.clone(), 2, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 0, 0),
    ];
    matches.push(Match::unplayed(None, a.clone(), b.clone()));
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
    let qualification = rules.qualify_table(&table, &matches);
    let a = qualification
        .iter()
        .find(|team| team.team_id() == "A")
        .unwrap();

    // A and B are level on points with their mutual match still pending. The
    // existing goal difference cannot guarantee the top spot.
    assert_eq!((a.best_position(), a.worst_position()), (1, 2));
    assert_eq!(a.bounds_kind(), BoundsKind::ExactPoints);
    assert!(!a.is_guaranteed(&SlotId::new("TOP")));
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

    let exact = rules.qualify_table(&table, &matches);
    let exact_a = exact.iter().find(|team| team.team_id() == "A").unwrap();

    assert!(exact_a.is_guaranteed(&SlotId::new("R16")));
    assert_eq!(exact_a.worst_position(), 2);
}

#[test]
fn direct_comparison_can_break_an_overall_points_tie() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    let d: SharedTeam = Team::new("D", "Team D").into();

    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, d.clone(), a.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 1, 0),
    ];

    let mut table = Table::new(Ranking::direct_comparison());
    for team in [a, b, c, d] {
        table.add_team(team);
    }
    table.refresh(&matches);

    assert_eq!(table.row_by_id("A").unwrap().points(), 6);
    assert_eq!(table.row_by_id("B").unwrap().points(), 6);
    assert_eq!(table.row_by_id("C").unwrap().points(), 3);
    assert_eq!(table.row_by_id("D").unwrap().points(), 3);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=4);
    let qualification = rules.qualify_table(&table, &matches);
    let a = qualification
        .iter()
        .find(|team| team.team_id() == "A")
        .unwrap();
    let b = qualification
        .iter()
        .find(|team| team.team_id() == "B")
        .unwrap();

    assert_eq!((a.best_position(), a.worst_position()), (1, 1));
    assert!(a.is_guaranteed(&SlotId::new("TOP")));
    assert_eq!(a.bounds_kind(), BoundsKind::ExactRanking);

    assert_eq!((b.best_position(), b.worst_position()), (2, 2));
    assert!(!b.is_guaranteed(&SlotId::new("TOP")));
}

#[test]
fn completed_direct_comparison_uses_existing_goal_difference() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();

    // A wins 2-0 and loses 1-0. Both teams have three points and the
    // head-to-head points are equal; the existing goal difference puts A
    // ahead.
    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 2, 0),
        Match::played(None, b.clone(), a.clone(), 1, 0),
    ];

    let mut table = Table::new(Ranking::from_strategy("Points(Points,GoalsDifference)").unwrap());
    table.add_team(a);
    table.add_team(b);
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=2);
    let qualification = rules.qualify_table(&table, &matches);
    let a = qualification
        .iter()
        .find(|team| team.team_id() == "A")
        .unwrap();

    assert_eq!((a.best_position(), a.worst_position()), (1, 1));
    assert!(a.is_guaranteed(&SlotId::new("TOP")));
    assert!(!a.is_possible(&SlotId::new("OUT")));
    assert_eq!(a.bounds_kind(), BoundsKind::ExactRanking);
}

#[test]
fn direct_comparison_considers_a_remaining_mutual_match() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let matches = vec![Match::unplayed(None, a.clone(), b.clone())];

    let mut table = Table::new(Ranking::direct_comparison());
    table.add_team(a);
    table.add_team(b);
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=2);
    let qualification = rules.qualify_table(&table, &matches);
    let a = qualification
        .iter()
        .find(|team| team.team_id() == "A")
        .unwrap();
    let b = qualification
        .iter()
        .find(|team| team.team_id() == "B")
        .unwrap();

    // Either team can still win the fixture, and a draw leaves the head-to-head
    // tie unresolved.
    assert_eq!((a.best_position(), a.worst_position()), (1, 2));
    assert_eq!((b.best_position(), b.worst_position()), (1, 2));
    assert!(!a.is_guaranteed(&SlotId::new("TOP")));
    assert!(a.is_possible(&SlotId::new("TOP")));
    assert!(!b.is_guaranteed(&SlotId::new("TOP")));
    assert!(b.is_possible(&SlotId::new("TOP")));
    assert_eq!(a.bounds_kind(), BoundsKind::ExactPointsWithDirectComparison);
}

#[test]
fn direct_comparison_resolves_a_three_way_tie() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    let d: SharedTeam = Team::new("D", "Team D").into();

    // A, B and C all finish on six points. In the mini-league between them, A
    // beat both rivals, B beat C, and C lost to both, so direct comparison
    // separates the three-way tie.
    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 1, 0),
    ];

    let mut table = Table::new(Ranking::direct_comparison());
    for team in [a, b, c, d] {
        table.add_team(team);
    }
    table.refresh(&matches);

    assert_eq!(table.row_by_id("A").unwrap().points(), 6);
    assert_eq!(table.row_by_id("B").unwrap().points(), 6);
    assert_eq!(table.row_by_id("C").unwrap().points(), 6);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("MID", "Mid", 2..=2)
        .slot("OUT", "Out", 3..=4);
    let qualification = rules.qualify_table(&table, &matches);
    let position = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };

    assert_eq!(position("A"), (1, 1));
    assert_eq!(position("B"), (2, 2));
    assert_eq!(position("C"), (3, 3));
    assert_eq!(qualification[0].bounds_kind(), BoundsKind::ExactRanking);
}

#[test]
fn direct_comparison_search_falls_back_conservatively() {
    let mut table = Table::new(Ranking::direct_comparison());
    let mut teams = Vec::new();
    for index in 0..14 {
        let team: SharedTeam = Team::new(format!("T{index}"), format!("Team {index}")).into();
        table.add_team(team.clone());
        teams.push(team);
    }

    // 3^13 = 1_594_323 outcomes, above the direct-comparison search limit.
    let matches: Vec<Match> = teams
        .windows(2)
        .map(|pair| Match::unplayed(None, pair[0].clone(), pair[1].clone()))
        .collect();
    table.refresh(&matches);

    let rules = QualificationRules::new().slot("TOP", "Top", 1..=1);
    let qualification = rules.qualify_table(&table, &matches);

    assert_eq!(qualification.len(), 14);
    for team in &qualification {
        assert_eq!(team.bounds_kind(), BoundsKind::Conservative);
        assert!(team.best_position() <= team.worst_position());
        assert!(team.worst_position() <= 14);
    }
}

#[test]
fn a_goal_criterion_before_wins_truncates_the_ranking() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();

    // A and B both have six points, but A has two wins and B has one win and
    // three draws. With a remaining fixture, goal difference before wins
    // truncates the modelled ranking at points and leaves the tie unresolved.
    let matches = vec![
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 0, 0),
        Match::played(None, b.clone(), c.clone(), 0, 0),
        Match::played(None, b.clone(), c.clone(), 0, 0),
        Match::unplayed(None, a.clone(), c.clone()),
    ];

    let mut table = Table::new(Ranking::from_strategy("Points,GoalsDifference,Wins").unwrap());
    table.add_team(a.clone());
    table.add_team(b.clone());
    table.add_team(c);
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=3);
    let qualification = rules.qualify_table(&table, &matches);
    let bounds = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };

    assert_eq!(bounds("A"), (1, 3));
    assert_eq!(bounds("B"), (1, 3));

    // When wins are modelled, A's extra win breaks the tie with B and
    // guarantees first place. B can still be tied with C on wins if C wins the
    // remaining fixture.
    let mut table = Table::new(Ranking::from_strategy("Points,Wins").unwrap());
    table.add_team(a);
    table.add_team(b);
    table.add_team(Team::new("C", "Team C").into());
    table.refresh(&matches);

    let qualification = rules.qualify_table(&table, &matches);
    let bounds = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };
    assert_eq!(bounds("A"), (1, 1));
    assert_eq!(bounds("B"), (2, 3));
}

#[test]
fn away_wins_break_ties_when_the_ranking_uses_them() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    let d: SharedTeam = Team::new("D", "Team D").into();

    // A and B both have six points and two wins. A's first win came away from
    // home, so away wins separate them.
    let matches = vec![
        Match::played(None, c.clone(), a.clone(), 0, 1),
        Match::played(None, a.clone(), d.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
    ];

    let mut table = Table::new(Ranking::from_strategy("Points,Wins,AwayWins").unwrap());
    for team in [a.clone(), b.clone(), c.clone(), d.clone()] {
        table.add_team(team);
    }
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=4);
    let qualification = rules.qualify_table(&table, &matches);
    let bounds = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };

    assert_eq!(bounds("A"), (1, 1));
    assert_eq!(bounds("B"), (2, 2));
    assert_eq!(qualification[0].bounds_kind(), BoundsKind::ExactRanking);

    // Without the away-wins criterion the two teams stay tied.
    let mut table = Table::new(Ranking::from_strategy("Points,Wins").unwrap());
    for team in [a, b, c, d] {
        table.add_team(team);
    }
    table.refresh(&matches);

    let qualification = rules.qualify_table(&table, &matches);
    let bounds = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };
    assert_eq!(bounds("A"), (1, 2));
    assert_eq!(bounds("B"), (1, 2));
}

#[test]
fn goal_first_ranking_uses_completed_standings() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    let d: SharedTeam = Team::new("D", "Team D").into();
    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, a.clone(), d.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 1, 0),
    ];

    let mut table = Table::new(Ranking::from_strategy("GoalsDifference,Points").unwrap());
    for team in [a, b, c, d] {
        table.add_team(team);
    }
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=4);
    let qualification = rules.qualify_table(&table, &matches);
    let position = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };

    assert_eq!(position("A"), (1, 1));
    assert_eq!(position("B"), (2, 2));
    assert_eq!(position("C"), (3, 3));
    assert_eq!(position("D"), (4, 4));
    assert_eq!(qualification[0].bounds_kind(), BoundsKind::ExactRanking);
}

#[test]
fn goal_first_ranking_with_pending_matches_reports_all_positions_possible() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    let d: SharedTeam = Team::new("D", "Team D").into();
    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, a.clone(), d.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::unplayed(None, c.clone(), d.clone()),
    ];

    let mut table = Table::new(Ranking::from_strategy("GoalsDifference,Points").unwrap());
    for team in [a, b, c, d] {
        table.add_team(team);
    }
    table.refresh(&matches);

    let rules = QualificationRules::new()
        .slot("TOP", "Top", 1..=1)
        .slot("OUT", "Out", 2..=4);
    let qualification = rules.qualify_table(&table, &matches);

    for team in &qualification {
        // A goal-first ranking cannot decide pending matches from outcomes, so
        // every team could still finish anywhere.
        assert_eq!((team.best_position(), team.worst_position()), (1, 4));
        assert_eq!(team.bounds_kind(), BoundsKind::Conservative);
        assert!(!team.is_guaranteed(&SlotId::new("TOP")));
        assert!(team.is_possible(&SlotId::new("TOP")));
    }
}

#[test]
fn completed_teams_use_full_ranking_while_another_group_match_is_pending() {
    // Group J after Argentina-Algeria, Austria-Jordan, Argentina-Austria,
    // Jordan-Algeria and Algeria-Austria. Only Jordan-Argentina remains.
    let mut group = Group::new("J", "J", Ranking::direct_comparison());
    let arg = group.add_team(Team::new("ARG", "Argentina"));
    let aut = group.add_team(Team::new("AUT", "Austria"));
    let alg = group.add_team(Team::new("ALG", "Algeria"));
    let jor = group.add_team(Team::new("JOR", "Jordan"));
    for (home, away, home_goals, away_goals) in [
        (&arg, &alg, 3, 0),
        (&aut, &jor, 3, 1),
        (&arg, &aut, 2, 0),
        (&jor, &alg, 1, 2),
        (&alg, &aut, 3, 3),
    ] {
        group
            .add_match(Match::played(
                None,
                home.clone(),
                away.clone(),
                home_goals,
                away_goals,
            ))
            .unwrap();
    }
    group.add_match(Match::unplayed(None, jor, arg)).unwrap();

    let rules = QualificationRules::new()
        .slot("FIRST", "Winner", 1..=1)
        .slot("SECOND", "Runner-up", 2..=2);
    let qualification = rules.qualify_table(group.table(), group.matches());
    let bounds = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (
            team.best_position(),
            team.worst_position(),
            team.is_guaranteed(&SlotId::new("SECOND")),
        )
    };

    // Austria and Algeria are both on four points with all their matches
    // played. The full ranking separates them by overall goal difference even
    // though Jordan-Argentina is pending, so Austria is assured of second.
    assert_eq!(bounds("ARG"), (1, 1, false));
    assert_eq!(bounds("AUT"), (2, 2, true));
    assert_eq!(bounds("ALG"), (3, 3, false));
    assert_eq!(bounds("JOR"), (4, 4, false));
}

#[test]
fn best_third_uses_the_table_ranking_for_group_positions() {
    let a: SharedTeam = Team::new("A", "Team A").into();
    let b: SharedTeam = Team::new("B", "Team B").into();
    let c: SharedTeam = Team::new("C", "Team C").into();
    let d: SharedTeam = Team::new("D", "Team D").into();
    let matches = vec![
        Match::played(None, a.clone(), b.clone(), 1, 0),
        Match::played(None, a.clone(), c.clone(), 1, 0),
        Match::played(None, d.clone(), a.clone(), 1, 0),
        Match::played(None, b.clone(), c.clone(), 1, 0),
        Match::played(None, b.clone(), d.clone(), 1, 0),
        Match::played(None, c.clone(), d.clone(), 1, 0),
    ];

    let mut table = Table::new(Ranking::direct_comparison());
    for team in [a, b, c, d] {
        table.add_team(team);
    }
    table.refresh(&matches);
    let tables = [(&table, matches.as_slice())];
    let rules = BestThirdRules::new(1);

    // C and D both have three points. The table's direct-comparison ranking
    // puts C third; the ranking passed to `status` only orders third-placed
    // teams across groups.
    assert_eq!(
        rules.status(&tables, "C", &Ranking::direct_comparison()),
        Some(BestThirdStatus::Guaranteed)
    );
    let points = Ranking::from_strategy("Points").unwrap();
    assert_eq!(
        rules.status(&tables, "C", &points),
        Some(BestThirdStatus::Guaranteed)
    );
}

#[test]
fn best_third_uses_direct_comparison_for_a_completed_team_while_group_match_pending() {
    // Group F after Netherlands-Japan, Sweden-Tunisia, Netherlands-Sweden,
    // Tunisia-Japan and Japan-Sweden. Only Tunisia-Netherlands remains.
    let mut group = Group::new("F", "F", Ranking::direct_comparison());
    let jpn = group.add_team(Team::new("JPN", "Japan"));
    let ned = group.add_team(Team::new("NED", "Netherlands"));
    let swe = group.add_team(Team::new("SWE", "Sweden"));
    let tun = group.add_team(Team::new("TUN", "Tunisia"));
    for (home, away, home_goals, away_goals) in [
        (&ned, &jpn, 2, 2),
        (&swe, &tun, 5, 1),
        (&ned, &swe, 5, 1),
        (&tun, &jpn, 0, 4),
        (&jpn, &swe, 1, 1),
    ] {
        group
            .add_match(Match::played(
                None,
                home.clone(),
                away.clone(),
                home_goals,
                away_goals,
            ))
            .unwrap();
    }
    group.add_match(Match::unplayed(None, tun, ned)).unwrap();

    let tables = [(group.table(), group.matches())];
    let rules = BestThirdRules::new(1);
    let third_ranking = Ranking::from_strategy("Points,GoalsDifference,GoalsFor,Tiebreak").unwrap();

    // If Tunisia win, Netherlands and Sweden tie on points, but Netherlands
    // won their head-to-head match 5-1. Sweden has completed all its matches
    // and is always third in its group.
    assert_eq!(
        rules.status(&tables, "SWE", &third_ranking),
        Some(BestThirdStatus::Guaranteed)
    );
}

#[test]
fn completed_teams_use_full_ranking_inside_a_pending_group_tie() {
    // A-B is pending. C and D have completed all their matches and are tied
    // on points; their final goal difference decides third place.
    let mut group = four_team_group(
        "G",
        &[
            (1, 3, 1, 0),
            (1, 4, 3, 0),
            (2, 3, 1, 0),
            (2, 4, 3, 0),
            (3, 4, 0, 0),
        ],
    );
    let a = group.matches()[0].home_team_shared().clone();
    let b = group.matches()[2].home_team_shared().clone();
    group.add_match(Match::unplayed(None, a, b)).unwrap();

    let tables = [(group.table(), group.matches())];
    let rules = BestThirdRules::new(1);
    let ranking = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();

    assert_eq!(
        rules.status(&tables, "G3", &ranking),
        Some(BestThirdStatus::Guaranteed)
    );
    assert_eq!(
        rules.status(&tables, "G4", &ranking),
        Some(BestThirdStatus::Eliminated)
    );
}

#[test]
fn best_third_status_follows_ranking_criteria() {
    let a = four_team_group(
        "A",
        &[
            (1, 2, 1, 0),
            (1, 3, 1, 0),
            (1, 4, 1, 0),
            (2, 3, 1, 0),
            (2, 4, 1, 0),
            (3, 4, 1, 0),
        ],
    );
    // Group B's third-placed team has three points from three draws, so it has
    // the same points as A's third-placed team but no wins.
    let b = four_team_group(
        "B",
        &[
            (1, 2, 1, 0),
            (1, 3, 0, 0),
            (1, 4, 1, 0),
            (2, 3, 0, 0),
            (2, 4, 1, 0),
            (3, 4, 0, 0),
        ],
    );
    let groups = [&a, &b];
    let tables = group_tables(&groups);
    let rules = BestThirdRules::new(1);

    let points = Ranking::from_strategy("Points").unwrap();
    assert_eq!(
        rules.status(&tables, "A3", &points),
        Some(BestThirdStatus::Possible)
    );
    assert_eq!(
        rules.status(&tables, "B3", &points),
        Some(BestThirdStatus::Possible)
    );

    let points_wins = Ranking::from_strategy("Points,Wins").unwrap();
    assert_eq!(
        rules.status(&tables, "A3", &points_wins),
        Some(BestThirdStatus::Guaranteed)
    );
    assert_eq!(
        rules.status(&tables, "B3", &points_wins),
        Some(BestThirdStatus::Eliminated)
    );
}
