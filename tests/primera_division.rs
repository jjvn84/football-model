//! Real-world regression test using the 2006/07 Primera División cross-table
//! from the Java reference project.
//!
//! The comments in the Java project call out two situations that only work
//! with direct comparison (head-to-head) rather than overall goal difference:
//!
//! * Real Madrid and Barcelona both finish on 76 points. Barcelona's overall
//!   goal difference is much better, but Real Madrid wins the direct
//!   comparison 4-1 and is therefore champion.
//! * Espanyol and Mallorca are tied on points. Mallorca's overall goal
//!   difference is one goal better, but Espanyol wins the direct comparison.

use football_model::{Group, RankingStrategy};

const PD_2006_07: &str = r#"R. Madrid   ,---,2,0,3,2,2,1,0,0,1,0,1,1,0,3,1,1,3,1,4,3,3,1,3,1,2,0,0,1,0,0,2,1,1,2,2,0,2,0
FC Barcelona,3,3,---,3,1,1,1,4,0,3,1,1,1,3,0,1,0,2,0,2,2,1,0,2,1,3,0,1,0,1,1,3,0,3,1,1,0,3,0
Sevilla     ,2,1,2,1,---,3,0,0,1,3,1,3,1,2,1,1,0,0,0,3,1,1,2,4,0,2,0,4,0,3,2,4,1,2,0,0,0,2,1
Valencia    ,0,1,2,1,2,0,---,2,3,2,0,3,1,2,0,2,0,0,2,3,2,3,1,4,0,1,0,3,0,2,1,1,1,1,0,3,3,4,0
Villarreal  ,1,0,2,0,0,0,0,1,---,3,2,0,1,0,1,1,0,2,1,0,0,2,1,0,2,1,4,1,1,3,2,3,1,1,0,1,1,2,0
Saragossa   ,2,2,1,0,2,1,0,1,1,0,---,1,0,0,0,3,1,0,0,3,0,2,0,1,1,1,2,2,2,2,1,4,3,2,0,3,2,3,0
A. Madrid   ,1,1,0,6,2,1,0,1,3,1,0,1,---,2,1,1,0,1,1,1,2,1,1,2,0,1,0,1,0,0,0,1,0,2,3,1,1,0,0
Huelva      ,2,3,0,4,1,3,2,0,2,1,1,1,1,0,---,1,2,4,2,0,1,1,1,1,1,2,0,0,1,2,0,0,0,4,2,1,0,2,1
Getafe      ,1,0,1,1,0,0,3,0,3,0,2,2,1,4,1,1,---,1,0,0,1,1,0,2,0,2,0,0,0,1,1,0,0,1,0,1,0,0,1
Santander   ,2,1,0,3,0,0,1,0,2,1,0,2,0,1,4,3,1,0,---,1,1,0,2,0,0,1,0,2,3,0,2,5,4,1,1,1,0,4,1
Es Barcelona,0,1,3,1,2,1,1,1,1,1,1,2,2,1,0,1,1,5,2,2,---,3,1,1,3,0,0,1,1,2,2,3,2,2,1,1,0,0,1
Mallorca    ,0,1,1,4,0,0,0,1,1,2,2,1,0,0,2,1,2,0,1,2,1,0,---,0,0,3,1,3,1,2,0,1,3,2,2,0,0,1,0
La Coruna   ,2,0,1,1,1,2,1,2,2,0,3,2,1,0,2,5,1,0,0,0,0,0,1,0,---,1,0,0,0,0,1,0,2,0,1,2,0,1,0
Osasuna     ,1,4,0,0,0,0,1,1,1,4,2,2,1,2,1,1,0,2,0,1,0,2,3,0,4,1,---,2,1,5,1,1,1,0,1,2,0,2,0
Levante     ,1,4,1,1,2,4,4,2,0,2,0,0,0,3,2,1,1,1,2,0,0,0,0,1,2,0,1,4,---,1,1,0,0,1,1,2,0,2,0
Betis       ,0,1,1,1,0,0,2,1,3,3,1,1,0,1,0,0,0,2,1,1,1,1,0,1,1,1,0,5,2,1,---,3,0,1,0,0,1,1,1
Bilbao      ,1,4,1,3,1,3,1,0,0,1,0,0,1,4,4,2,2,0,0,0,2,1,1,0,1,1,0,3,2,0,1,2,---,0,1,1,1,0,2
Vigo        ,1,2,2,3,1,2,3,2,1,1,1,1,1,3,1,2,2,1,2,2,0,2,0,3,1,0,0,2,1,2,2,1,1,1,---,0,0,1,1
Sociedad    ,1,2,0,2,1,3,0,1,0,1,1,3,2,0,2,3,0,0,0,0,1,1,3,1,0,1,2,1,1,0,0,0,0,2,3,1,---,3,2
Tarragona   ,1,3,1,5,1,0,1,1,0,3,1,0,0,2,1,1,1,3,2,2,4,0,2,3,0,0,2,3,2,1,0,1,2,3,1,2,1,3,---"#;

fn group() -> Group {
    Group::parse_cross_table(
        "PD_2006_07",
        "Primera División 2006/07",
        PD_2006_07,
        RankingStrategy::PrimeraDivision.ranking(),
    )
    .expect("the reference cross-table must parse")
}

#[test]
fn parses_the_expected_number_of_teams_and_matches() {
    let group = group();

    assert_eq!(group.teams().len(), 20);
    // 20 teams, each pair plays home and away.
    assert_eq!(group.matches().len(), 380);
}

#[test]
fn real_madrid_wins_the_title_by_direct_comparison() {
    let group = group();
    let table = group.table();

    let real = table.row_by_id("R. Madrid").expect("Real Madrid row");
    let barca = table.row_by_id("FC Barcelona").expect("Barcelona row");

    assert_eq!(real.points(), 76);
    assert_eq!(barca.points(), 76);
    assert!(
        barca.goals_difference() > real.goals_difference(),
        "Barcelona should have the better overall goal difference"
    );
    assert!(
        real.rank() < barca.rank(),
        "Real Madrid should be ranked above Barcelona"
    );
    assert_eq!(real.rank(), 1);
    assert_eq!(barca.rank(), 2);
}

#[test]
fn espanyol_ranks_above_mallorca_by_direct_comparison() {
    let group = group();
    let table = group.table();

    let espanyol = table.row_by_id("Es Barcelona").expect("Espanyol row");
    let mallorca = table.row_by_id("Mallorca").expect("Mallorca row");

    assert_eq!(espanyol.points(), mallorca.points());
    assert!(
        mallorca.goals_difference() > espanyol.goals_difference(),
        "Mallorca should have the better overall goal difference"
    );
    assert!(
        espanyol.rank() < mallorca.rank(),
        "Espanyol should be ranked above Mallorca"
    );
}
