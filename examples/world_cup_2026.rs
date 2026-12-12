//! The 2026 FIFA World Cup: from group tables to the final.
//!
//! Data source: <https://en.wikipedia.org/wiki/2026_FIFA_World_Cup>
//! (group results, standings, third-place ranking and knockout bracket).
//!
//! The example deliberately keeps the group-to-knockout hand-off explicit:
//! `QualificationRules` turns group positions into slot IDs, the eight best
//! third-place teams are assigned to slots by the tournament (fair play and
//! FIFA ranking decided two ties and are outside this crate), and `Bracket`
//! resolves those slots into the 32-team knockout stage.

use std::collections::HashMap;

use football_model::{
    Bracket, BracketMatch, BracketMatchId, BracketResults, Group, Match, Participant,
    QualificationRules, RankingStrategy, SharedTeam, SlotAssignments, Team,
};

struct GroupData {
    id: &'static str,
    teams: [&'static str; 4],
    matches: [(&'static str, u8, u8, &'static str); 6],
    standings: [&'static str; 4],
}

const GROUPS: [GroupData; 12] = [
    GroupData {
        id: "A",
        teams: ["MEX", "RSA", "KOR", "CZE"],
        matches: [
            ("MEX", 2, 0, "RSA"),
            ("KOR", 2, 1, "CZE"),
            ("CZE", 1, 1, "RSA"),
            ("MEX", 1, 0, "KOR"),
            ("CZE", 0, 3, "MEX"),
            ("RSA", 1, 0, "KOR"),
        ],
        standings: ["MEX", "RSA", "KOR", "CZE"],
    },
    GroupData {
        id: "B",
        teams: ["SUI", "CAN", "BIH", "QAT"],
        matches: [
            ("CAN", 1, 1, "BIH"),
            ("QAT", 1, 1, "SUI"),
            ("SUI", 4, 1, "BIH"),
            ("CAN", 6, 0, "QAT"),
            ("SUI", 2, 1, "CAN"),
            ("BIH", 3, 1, "QAT"),
        ],
        standings: ["SUI", "CAN", "BIH", "QAT"],
    },
    GroupData {
        id: "C",
        teams: ["BRA", "MAR", "SCO", "HAI"],
        matches: [
            ("BRA", 1, 1, "MAR"),
            ("HAI", 0, 1, "SCO"),
            ("SCO", 0, 1, "MAR"),
            ("BRA", 3, 0, "HAI"),
            ("SCO", 0, 3, "BRA"),
            ("MAR", 4, 2, "HAI"),
        ],
        standings: ["BRA", "MAR", "SCO", "HAI"],
    },
    GroupData {
        id: "D",
        teams: ["USA", "AUS", "PAR", "TUR"],
        matches: [
            ("USA", 4, 1, "PAR"),
            ("AUS", 2, 0, "TUR"),
            ("USA", 2, 0, "AUS"),
            ("TUR", 0, 1, "PAR"),
            ("TUR", 3, 2, "USA"),
            ("PAR", 0, 0, "AUS"),
        ],
        standings: ["USA", "AUS", "PAR", "TUR"],
    },
    GroupData {
        id: "E",
        teams: ["GER", "CIV", "ECU", "CUW"],
        matches: [
            ("GER", 7, 1, "CUW"),
            ("CIV", 1, 0, "ECU"),
            ("GER", 2, 1, "CIV"),
            ("ECU", 0, 0, "CUW"),
            ("CUW", 0, 2, "CIV"),
            ("ECU", 2, 1, "GER"),
        ],
        standings: ["GER", "CIV", "ECU", "CUW"],
    },
    GroupData {
        id: "F",
        teams: ["NED", "JPN", "SWE", "TUN"],
        matches: [
            ("NED", 2, 2, "JPN"),
            ("SWE", 5, 1, "TUN"),
            ("NED", 5, 1, "SWE"),
            ("TUN", 0, 4, "JPN"),
            ("JPN", 1, 1, "SWE"),
            ("TUN", 1, 3, "NED"),
        ],
        standings: ["NED", "JPN", "SWE", "TUN"],
    },
    GroupData {
        id: "G",
        teams: ["BEL", "EGY", "IRN", "NZL"],
        matches: [
            ("BEL", 1, 1, "EGY"),
            ("IRN", 2, 2, "NZL"),
            ("BEL", 0, 0, "IRN"),
            ("NZL", 1, 3, "EGY"),
            ("EGY", 1, 1, "IRN"),
            ("NZL", 1, 5, "BEL"),
        ],
        standings: ["BEL", "EGY", "IRN", "NZL"],
    },
    GroupData {
        id: "H",
        teams: ["ESP", "CPV", "URU", "KSA"],
        matches: [
            ("ESP", 0, 0, "CPV"),
            ("KSA", 1, 1, "URU"),
            ("ESP", 4, 0, "KSA"),
            ("URU", 2, 2, "CPV"),
            ("CPV", 0, 0, "KSA"),
            ("URU", 0, 1, "ESP"),
        ],
        standings: ["ESP", "CPV", "URU", "KSA"],
    },
    GroupData {
        id: "I",
        teams: ["FRA", "NOR", "SEN", "IRQ"],
        matches: [
            ("FRA", 3, 1, "SEN"),
            ("IRQ", 1, 4, "NOR"),
            ("FRA", 3, 0, "IRQ"),
            ("NOR", 3, 2, "SEN"),
            ("NOR", 1, 4, "FRA"),
            ("SEN", 5, 0, "IRQ"),
        ],
        standings: ["FRA", "NOR", "SEN", "IRQ"],
    },
    GroupData {
        id: "J",
        teams: ["ARG", "AUT", "ALG", "JOR"],
        matches: [
            ("ARG", 3, 0, "ALG"),
            ("AUT", 3, 1, "JOR"),
            ("ARG", 2, 0, "AUT"),
            ("JOR", 1, 2, "ALG"),
            ("ALG", 3, 3, "AUT"),
            ("JOR", 1, 3, "ARG"),
        ],
        standings: ["ARG", "AUT", "ALG", "JOR"],
    },
    GroupData {
        id: "K",
        teams: ["COL", "POR", "COD", "UZB"],
        matches: [
            ("POR", 1, 1, "COD"),
            ("UZB", 1, 3, "COL"),
            ("POR", 5, 0, "UZB"),
            ("COL", 1, 0, "COD"),
            ("COL", 0, 0, "POR"),
            ("COD", 3, 1, "UZB"),
        ],
        standings: ["COL", "POR", "COD", "UZB"],
    },
    GroupData {
        id: "L",
        teams: ["ENG", "CRO", "GHA", "PAN"],
        matches: [
            ("ENG", 4, 2, "CRO"),
            ("GHA", 1, 0, "PAN"),
            ("ENG", 0, 0, "GHA"),
            ("PAN", 0, 1, "CRO"),
            ("PAN", 0, 2, "ENG"),
            ("CRO", 2, 1, "GHA"),
        ],
        standings: ["ENG", "CRO", "GHA", "PAN"],
    },
];

/// Groups whose third-placed team was among the eight best and advanced.
const QUALIFYING_THIRDS: [&str; 8] = ["B", "D", "E", "F", "I", "J", "K", "L"];

/// `(match id, home, home goals, away goals, away, penalties)`.
type KnockoutResult = (
    &'static str,
    &'static str,
    u8,
    u8,
    &'static str,
    Option<(u8, u8)>,
);

/// Penalties are recorded only for draws; extra-time winners are already
/// reflected in the score.
const RESULTS: [KnockoutResult; 32] = [
    ("M73", "RSA", 0, 1, "CAN", None),
    ("M74", "GER", 1, 1, "PAR", Some((3, 4))),
    ("M75", "NED", 1, 1, "MAR", Some((2, 3))),
    ("M76", "BRA", 2, 1, "JPN", None),
    ("M77", "FRA", 3, 0, "SWE", None),
    ("M78", "CIV", 1, 2, "NOR", None),
    ("M79", "MEX", 2, 0, "ECU", None),
    ("M80", "ENG", 2, 1, "COD", None),
    ("M81", "USA", 2, 0, "BIH", None),
    ("M82", "BEL", 3, 2, "SEN", None),
    ("M83", "POR", 2, 1, "CRO", None),
    ("M84", "ESP", 3, 0, "AUT", None),
    ("M85", "SUI", 2, 0, "ALG", None),
    ("M86", "ARG", 3, 2, "CPV", None),
    ("M87", "COL", 1, 0, "GHA", None),
    ("M88", "AUS", 1, 1, "EGY", Some((2, 4))),
    ("R16-1", "PAR", 0, 1, "FRA", None),
    ("R16-2", "CAN", 0, 3, "MAR", None),
    ("R16-3", "POR", 0, 1, "ESP", None),
    ("R16-4", "USA", 1, 4, "BEL", None),
    ("R16-5", "BRA", 1, 2, "NOR", None),
    ("R16-6", "MEX", 2, 3, "ENG", None),
    ("R16-7", "ARG", 3, 2, "EGY", None),
    ("R16-8", "SUI", 0, 0, "COL", Some((4, 3))),
    ("QF1", "FRA", 2, 0, "MAR", None),
    ("QF2", "ESP", 2, 1, "BEL", None),
    ("QF3", "NOR", 1, 2, "ENG", None),
    ("QF4", "ARG", 3, 1, "SUI", None),
    ("SF1", "FRA", 0, 2, "ESP", None),
    ("SF2", "ENG", 1, 2, "ARG", None),
    ("FINAL", "ESP", 1, 0, "ARG", None),
    ("THIRD", "FRA", 4, 6, "ENG", None),
];

const STAGES: [&str; 6] = [
    "Round of 32",
    "Round of 16",
    "Quarterfinals",
    "Semifinals",
    "Final",
    "Third place",
];

fn team_name(id: &str) -> &str {
    match id {
        "ALG" => "Algeria",
        "ARG" => "Argentina",
        "AUS" => "Australia",
        "AUT" => "Austria",
        "BEL" => "Belgium",
        "BIH" => "Bosnia and Herzegovina",
        "BRA" => "Brazil",
        "CAN" => "Canada",
        "CIV" => "Ivory Coast",
        "COD" => "DR Congo",
        "COL" => "Colombia",
        "CPV" => "Cape Verde",
        "CRO" => "Croatia",
        "CZE" => "Czech Republic",
        "ECU" => "Ecuador",
        "EGY" => "Egypt",
        "ENG" => "England",
        "ESP" => "Spain",
        "FRA" => "France",
        "GER" => "Germany",
        "GHA" => "Ghana",
        "HAI" => "Haiti",
        "IRN" => "Iran",
        "IRQ" => "Iraq",
        "JOR" => "Jordan",
        "JPN" => "Japan",
        "KOR" => "South Korea",
        "KSA" => "Saudi Arabia",
        "MAR" => "Morocco",
        "MEX" => "Mexico",
        "NED" => "Netherlands",
        "NZL" => "New Zealand",
        "NOR" => "Norway",
        "PAN" => "Panama",
        "PAR" => "Paraguay",
        "POR" => "Portugal",
        "QAT" => "Qatar",
        "RSA" => "South Africa",
        "SCO" => "Scotland",
        "SEN" => "Senegal",
        "SUI" => "Switzerland",
        "SWE" => "Sweden",
        "TUN" => "Tunisia",
        "TUR" => "Turkey",
        "UZB" => "Uzbekistan",
        "URU" => "Uruguay",
        _ => id,
    }
}

fn match_def(id: &str, stage: &str, home: Participant, away: Participant) -> BracketMatch {
    BracketMatch::new(id, home, away).with_stage(stage)
}

fn build_bracket() -> Bracket {
    let r32 = "Round of 32";
    let r16 = "Round of 16";
    let qf = "Quarterfinals";
    let sf = "Semifinals";
    let final_stage = "Final";

    let mut bracket = Bracket::new();
    for definition in [
        match_def("M73", r32, Participant::slot("A2"), Participant::slot("B2")),
        match_def("M74", r32, Participant::slot("E1"), Participant::slot("D3")),
        match_def("M75", r32, Participant::slot("F1"), Participant::slot("C2")),
        match_def("M76", r32, Participant::slot("C1"), Participant::slot("F2")),
        match_def("M77", r32, Participant::slot("I1"), Participant::slot("F3")),
        match_def("M78", r32, Participant::slot("E2"), Participant::slot("I2")),
        match_def("M79", r32, Participant::slot("A1"), Participant::slot("E3")),
        match_def("M80", r32, Participant::slot("L1"), Participant::slot("K3")),
        match_def("M81", r32, Participant::slot("D1"), Participant::slot("B3")),
        match_def("M82", r32, Participant::slot("G1"), Participant::slot("I3")),
        match_def("M83", r32, Participant::slot("K2"), Participant::slot("L2")),
        match_def("M84", r32, Participant::slot("H1"), Participant::slot("J2")),
        match_def("M85", r32, Participant::slot("B1"), Participant::slot("J3")),
        match_def("M86", r32, Participant::slot("J1"), Participant::slot("H2")),
        match_def("M87", r32, Participant::slot("K1"), Participant::slot("L3")),
        match_def("M88", r32, Participant::slot("D2"), Participant::slot("G2")),
        match_def(
            "R16-1",
            r16,
            Participant::winner("M74"),
            Participant::winner("M77"),
        ),
        match_def(
            "R16-2",
            r16,
            Participant::winner("M73"),
            Participant::winner("M75"),
        ),
        match_def(
            "R16-3",
            r16,
            Participant::winner("M83"),
            Participant::winner("M84"),
        ),
        match_def(
            "R16-4",
            r16,
            Participant::winner("M81"),
            Participant::winner("M82"),
        ),
        match_def(
            "R16-5",
            r16,
            Participant::winner("M76"),
            Participant::winner("M78"),
        ),
        match_def(
            "R16-6",
            r16,
            Participant::winner("M79"),
            Participant::winner("M80"),
        ),
        match_def(
            "R16-7",
            r16,
            Participant::winner("M86"),
            Participant::winner("M88"),
        ),
        match_def(
            "R16-8",
            r16,
            Participant::winner("M85"),
            Participant::winner("M87"),
        ),
        match_def(
            "QF1",
            qf,
            Participant::winner("R16-1"),
            Participant::winner("R16-2"),
        ),
        match_def(
            "QF2",
            qf,
            Participant::winner("R16-3"),
            Participant::winner("R16-4"),
        ),
        match_def(
            "QF3",
            qf,
            Participant::winner("R16-5"),
            Participant::winner("R16-6"),
        ),
        match_def(
            "QF4",
            qf,
            Participant::winner("R16-7"),
            Participant::winner("R16-8"),
        ),
        match_def(
            "SF1",
            sf,
            Participant::winner("QF1"),
            Participant::winner("QF2"),
        ),
        match_def(
            "SF2",
            sf,
            Participant::winner("QF3"),
            Participant::winner("QF4"),
        ),
        match_def(
            "FINAL",
            final_stage,
            Participant::winner("SF1"),
            Participant::winner("SF2"),
        ),
        match_def(
            "THIRD",
            "Third place",
            Participant::loser("SF1"),
            Participant::loser("SF2"),
        ),
    ] {
        bracket.add_match(definition);
    }
    bracket
}

fn main() {
    let mut groups = Vec::new();
    let mut teams: HashMap<&'static str, SharedTeam> = HashMap::new();

    for data in &GROUPS {
        let mut group = Group::new(
            data.id,
            format!("Group {}", data.id),
            RankingStrategy::DirectComparison.ranking(),
        );

        let mut handles = HashMap::new();
        for &id in &data.teams {
            handles.insert(id, group.add_team(Team::new(id, team_name(id))));
        }
        for (home, home_goals, away_goals, away) in data.matches {
            group
                .add_match(Match::played(
                    None,
                    handles[home].clone(),
                    handles[away].clone(),
                    home_goals,
                    away_goals,
                ))
                .unwrap();
        }

        // Direct comparison reproduces the published group order: points
        // earned in mutual matches come before overall goal difference.
        for (row, expected) in group
            .table()
            .rows()
            .iter()
            .zip(data.standings.iter().copied())
        {
            assert_eq!(row.team().id(), expected, "Group {} standings", data.id);
        }

        for &id in &data.teams {
            teams.insert(id, group.team_shared(id).expect("team was added"));
        }
        groups.push(group);
    }

    let mut slots = SlotAssignments::new();
    for (group, data) in groups.iter().zip(&GROUPS) {
        let third_slot = format!("{}3", data.id);
        let mut rules = QualificationRules::new();
        for position in 1..=3 {
            rules = rules.slot(
                format!("{}{}", data.id, position),
                "Knockout stage",
                position..=position,
            );
        }

        // Every group match has been played, so the current ordinal position
        // is final. The conservative bounds can still be inconclusive for
        // teams level on points, so use the position directly here.
        for qualification in rules.qualify_table(group.table(), group.matches()) {
            let Some(slot) = rules.slot_at(qualification.position()) else {
                continue;
            };
            if slot.id().as_str() == third_slot.as_str() && !QUALIFYING_THIRDS.contains(&data.id) {
                continue;
            }
            slots.insert(slot.id().clone(), teams[qualification.team_id()].clone());
        }
    }
    assert_eq!(slots.len(), 32);

    // Group A's third-place team was not among the eight best; the published
    // ranking also used fair play and FIFA ranking, which this crate does not
    // model. The allocation above follows FIFA's published decision.
    let bracket = build_bracket();
    let early = bracket.resolve(&slots, &BracketResults::new()).unwrap();
    assert_eq!(early.fixtures().len(), 16);
    assert_eq!(early.unresolved().len(), 16);

    let mut results = BracketResults::new();
    for (id, home, home_goals, away_goals, away, penalties) in RESULTS {
        let mut fixture = Match::played(
            None,
            teams[home].clone(),
            teams[away].clone(),
            home_goals,
            away_goals,
        );
        if let Some((home_penalties, away_penalties)) = penalties {
            fixture = fixture.with_penalties(home_penalties, away_penalties);
        }
        results.record(id, &fixture).unwrap();
    }

    let resolution = bracket.resolve(&slots, &results).unwrap();
    assert!(resolution.is_complete());
    assert_eq!(resolution.fixtures().len(), 32);

    // A recorded result does not have to come from the resolved fixture, so
    // check that every pairing in the bracket matches the official one.
    for (id, home, _, _, away, _) in RESULTS {
        let fixture = resolution
            .fixtures()
            .iter()
            .find(|fixture| fixture.id().as_str() == id)
            .unwrap();
        assert_eq!(fixture.home().id(), home, "fixture {id} home team");
        assert_eq!(fixture.away().id(), away, "fixture {id} away team");
    }

    for stage in STAGES {
        println!("\n{stage}");
        for fixture in resolution
            .fixtures()
            .iter()
            .filter(|fixture| fixture.stage() == Some(stage))
        {
            println!(
                "  {}: {} vs {}",
                fixture.id(),
                team_name(fixture.home().id()),
                team_name(fixture.away().id())
            );
        }
    }

    println!("\nResults");
    for (id, home, home_goals, away_goals, away, penalties) in RESULTS {
        match penalties {
            Some((home_penalties, away_penalties)) => println!(
                "  {id}: {home} {home_goals}-{away_goals} {away} ({home_penalties}-{away_penalties} pens)"
            ),
            None => println!("  {id}: {home} {home_goals}-{away_goals} {away}"),
        }
    }

    let champion = results.get(&BracketMatchId::new("FINAL")).unwrap();
    let third_place = results.get(&BracketMatchId::new("THIRD")).unwrap();
    assert_eq!(champion.winner().id(), "ESP");
    assert_eq!(third_place.winner().id(), "ENG");
    println!("\nChampion: {}", team_name(champion.winner().id()));
    println!("Third place: {}", team_name(third_place.winner().id()));
}
