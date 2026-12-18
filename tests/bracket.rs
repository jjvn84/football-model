use std::collections::HashMap;

use football_model::{
    Bracket, BracketMatch, BracketMatchId, BracketOutcome, BracketResults, Group, Match,
    Participant, QualificationRules, Ranking, SharedTeam, SlotAssignments, SlotId, Team,
};

fn two_team_group(id: &str, first: &str, second: &str) -> Group {
    let mut group = Group::new(id, id, Ranking::goals_difference());
    let a = group.add_team(Team::new(first, first));
    let b = group.add_team(Team::new(second, second));
    group.add_match(Match::played(None, a, b, 2, 0)).unwrap();
    group
}

fn teams_by_id(groups: &[&Group]) -> HashMap<String, SharedTeam> {
    groups
        .iter()
        .flat_map(|group| group.teams().iter().cloned())
        .map(|team| (team.id().to_owned(), team))
        .collect()
}

#[test]
fn routes_group_qualifiers_into_a_knockout_bracket() {
    let group_a = two_team_group("A", "A1T", "A2T");
    let group_b = two_team_group("B", "B1T", "B2T");

    let rules = QualificationRules::new()
        .slot("A1", "A winner", 1..=1)
        .slot("A2", "A runner-up", 2..=2)
        .slot("B1", "B winner", 1..=1)
        .slot("B2", "B runner-up", 2..=2);

    let teams = teams_by_id(&[&group_a, &group_b]);
    let mut slots = SlotAssignments::new();
    for (group, prefix) in [(&group_a, "A"), (&group_b, "B")] {
        let qualification = rules.qualify_table(group.table(), group.matches());
        for (position, team) in qualification.iter().enumerate() {
            let slot = SlotId::new(format!("{prefix}{}", position + 1));
            if team.is_guaranteed(&slot) {
                let shared = teams
                    .get(team.team_id())
                    .expect("qualification only references teams in the groups")
                    .clone();
                slots.insert(slot, shared);
            }
        }
    }

    let bracket = Bracket::new()
        .with_match(BracketMatch::new(
            "SF1",
            Participant::slot("A1"),
            Participant::slot("B2"),
        ))
        .with_match(BracketMatch::new(
            "SF2",
            Participant::slot("B1"),
            Participant::slot("A2"),
        ))
        .with_match(BracketMatch::new(
            "FINAL",
            Participant::winner("SF1"),
            Participant::winner("SF2"),
        ));

    let resolution = bracket.resolve(&slots, &BracketResults::new()).unwrap();
    assert_eq!(resolution.fixtures().len(), 2);
    assert_eq!(resolution.unresolved(), &[BracketMatchId::new("FINAL")]);

    let sf1 = &resolution.fixtures()[0];
    assert_eq!(sf1.home().id(), "A1T");
    assert_eq!(sf1.away().id(), "B2T");

    let mut results = BracketResults::new();
    results.insert(
        "SF1",
        BracketOutcome::new(
            teams.get("A1T").unwrap().clone(),
            teams.get("B2T").unwrap().clone(),
        ),
    );
    results.insert(
        "SF2",
        BracketOutcome::new(
            teams.get("B1T").unwrap().clone(),
            teams.get("A2T").unwrap().clone(),
        ),
    );

    let resolution = bracket.resolve(&slots, &results).unwrap();
    assert!(resolution.is_complete());
    let final_fixture = resolution
        .fixtures()
        .iter()
        .find(|fixture| fixture.id().as_str() == "FINAL")
        .unwrap();
    assert_eq!(final_fixture.home().id(), "A1T");
    assert_eq!(final_fixture.away().id(), "B1T");
}
