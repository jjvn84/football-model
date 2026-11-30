//! Prints the final Euro 2012 Group A table.
//!
//! The direct-comparison strategy used here is also the one used by the Euro
//! 2024 group stage.
//!
//! Run with:
//!
//! ```sh
//! cargo run --example euro_2012_group_a
//! ```

use football_model::{Group, Match, MatchDate, RankingStrategy, Team};

fn add_match(
    group: &mut Group,
    date: MatchDate,
    home: &str,
    guest: &str,
    home_score: u8,
    guest_score: u8,
) {
    let home = group.team_shared(home).expect("home team");
    let guest = group.team_shared(guest).expect("guest team");

    group
        .add_match(Match::played(
            Some(date),
            home,
            guest,
            home_score,
            guest_score,
        ))
        .expect("both teams belong to the group");
}

fn main() {
    let mut group = Group::new(
        "A",
        "Euro 2012 - Group A",
        RankingStrategy::DirectComparison.ranking(),
    );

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

    println!("{}", group.render());
}
