//! Euro 2012 group-stage regression tests.
//!
//! These are the same groups used by the Java reference project. They exercise
//! the `Group` API, explicit match dates and the direct-comparison ranking
//! strategy (Greece/Russia and Ukraine/Sweden are separated by head-to-head).
//! The same strategy is used by the Euro 2024 group stage and the Spanish
//! Primera División.

use football_model::{
    BoundsKind, Group, Match, MatchDate, QualificationRules, RankingStrategy, SlotId, Team,
};

fn add_match(
    group: &mut Group,
    date: MatchDate,
    home: &str,
    away: &str,
    home_score: u8,
    away_score: u8,
) {
    let home = group.team_shared(home).expect("home team must exist");
    let away = group.team_shared(away).expect("away team must exist");

    group
        .add_match(Match::played(
            Some(date),
            home,
            away,
            home_score,
            away_score,
        ))
        .expect("both teams are part of the group");
}

fn group_a() -> Group {
    let mut group = Group::new("A", "Group A", RankingStrategy::DirectComparison.ranking());

    for (id, name) in [
        ("CZE", "Czech Republic"),
        ("GRE", "Greece"),
        ("POL", "Poland"),
        ("RUS", "Russia"),
    ] {
        group.add_team(Team::new(id, name));
    }

    add_match(
        &mut group,
        MatchDate::new(2012, 6, 8, 18, 0),
        "POL",
        "GRE",
        1,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 8, 20, 45),
        "RUS",
        "CZE",
        4,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 12, 18, 0),
        "GRE",
        "CZE",
        1,
        2,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 12, 20, 45),
        "POL",
        "RUS",
        1,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 16, 20, 45),
        "GRE",
        "RUS",
        1,
        0,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 16, 20, 45),
        "CZE",
        "POL",
        1,
        0,
    );

    group
}

fn group_b() -> Group {
    let mut group = Group::new("B", "Group B", RankingStrategy::DirectComparison.ranking());

    for (id, name) in [
        ("DEN", "Denmark"),
        ("GER", "Germany"),
        ("NED", "Netherlands"),
        ("POR", "Portugal"),
    ] {
        group.add_team(Team::new(id, name));
    }

    add_match(
        &mut group,
        MatchDate::new(2012, 6, 9, 18, 0),
        "NED",
        "DEN",
        0,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 9, 20, 45),
        "GER",
        "POR",
        1,
        0,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 13, 18, 0),
        "DEN",
        "POR",
        2,
        3,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 13, 20, 45),
        "NED",
        "GER",
        1,
        2,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 17, 20, 45),
        "POR",
        "NED",
        2,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 17, 20, 45),
        "DEN",
        "GER",
        1,
        2,
    );

    group
}

fn group_c() -> Group {
    let mut group = Group::new("C", "Group C", RankingStrategy::DirectComparison.ranking());

    for (id, name) in [
        ("CRO", "Croatia"),
        ("ESP", "Spain"),
        ("IRL", "Ireland"),
        ("ITA", "Italy"),
    ] {
        group.add_team(Team::new(id, name));
    }

    add_match(
        &mut group,
        MatchDate::new(2012, 6, 10, 18, 0),
        "ESP",
        "ITA",
        1,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 10, 20, 45),
        "IRL",
        "CRO",
        1,
        3,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 14, 18, 0),
        "ITA",
        "CRO",
        1,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 14, 20, 45),
        "ESP",
        "IRL",
        4,
        0,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 18, 20, 45),
        "CRO",
        "ESP",
        0,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 18, 20, 45),
        "ITA",
        "IRL",
        2,
        0,
    );

    group
}

fn group_d() -> Group {
    let mut group = Group::new("D", "Group D", RankingStrategy::DirectComparison.ranking());

    for (id, name) in [
        ("ENG", "England"),
        ("FRA", "France"),
        ("SWE", "Sweden"),
        ("UKR", "Ukraine"),
    ] {
        group.add_team(Team::new(id, name));
    }

    add_match(
        &mut group,
        MatchDate::new(2012, 6, 11, 18, 0),
        "FRA",
        "ENG",
        1,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 11, 20, 45),
        "UKR",
        "SWE",
        2,
        1,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 15, 18, 0),
        "UKR",
        "FRA",
        0,
        2,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 15, 20, 45),
        "SWE",
        "ENG",
        2,
        3,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 19, 20, 45),
        "SWE",
        "FRA",
        2,
        0,
    );
    add_match(
        &mut group,
        MatchDate::new(2012, 6, 19, 20, 45),
        "ENG",
        "UKR",
        1,
        0,
    );

    group
}

fn standings(group: &Group) -> Vec<&str> {
    group
        .table()
        .rows()
        .iter()
        .map(|row| row.team().id())
        .collect()
}

#[test]
fn group_a_is_won_by_the_czech_republic() {
    let group = group_a();

    assert_eq!(standings(&group), ["CZE", "GRE", "RUS", "POL"]);

    let greece = group.table().row_by_id("GRE").unwrap();
    let russia = group.table().row_by_id("RUS").unwrap();

    assert_eq!(greece.points(), 4);
    assert_eq!(russia.points(), 4);
    assert!(
        greece.rank() < russia.rank(),
        "Greece beat Russia 1-0 and must win the direct comparison"
    );
}

#[test]
fn group_b_is_won_by_germany() {
    let group = group_b();

    assert_eq!(standings(&group), ["GER", "POR", "DEN", "NED"]);

    assert_eq!(group.table().rows()[0].points(), 9);
}

#[test]
fn group_c_is_won_by_spain() {
    let group = group_c();

    assert_eq!(standings(&group), ["ESP", "ITA", "CRO", "IRL"]);

    assert_eq!(group.table().rows()[0].points(), 7);
}

#[test]
fn group_d_uses_head_to_head_for_third_place() {
    let group = group_d();

    assert_eq!(standings(&group), ["ENG", "FRA", "UKR", "SWE"]);

    let ukraine = group.table().row_by_id("UKR").unwrap();
    let sweden = group.table().row_by_id("SWE").unwrap();

    assert_eq!(ukraine.points(), 3);
    assert_eq!(sweden.points(), 3);
    assert!(
        ukraine.rank() < sweden.rank(),
        "Ukraine beat Sweden 2-1 and must win the direct comparison"
    );
}

#[test]
fn group_d_qualification_uses_head_to_head() {
    let mut group = group_d();
    let rules = QualificationRules::new()
        .slot("KO", "Knockout stage", 1..=2)
        .slot("OUT", "Out", 3..=4);

    let qualification = group.qualify(&rules);
    let bounds = |team_id: &str| {
        let team = qualification
            .iter()
            .find(|team| team.team_id() == team_id)
            .unwrap();
        (team.best_position(), team.worst_position())
    };

    // Every match has been played, so the positions are fully determined.
    // Ukraine and Sweden are level on points, and the head-to-head result puts
    // Ukraine third.
    assert_eq!(bounds("ENG"), (1, 1));
    assert_eq!(bounds("FRA"), (2, 2));
    assert_eq!(bounds("UKR"), (3, 3));
    assert_eq!(bounds("SWE"), (4, 4));

    let england = qualification
        .iter()
        .find(|team| team.team_id() == "ENG")
        .unwrap();
    assert!(england.is_guaranteed(&SlotId::new("KO")));
    assert_eq!(england.bounds_kind(), BoundsKind::ExactRanking);

    let ukraine = qualification
        .iter()
        .find(|team| team.team_id() == "UKR")
        .unwrap();
    assert!(!ukraine.is_guaranteed(&SlotId::new("KO")));
    assert!(!ukraine.is_possible(&SlotId::new("KO")));
}
