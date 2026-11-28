# football-data

A Rust library for modelling football (soccer) tournaments: teams, matches,
groups/leagues, tables, and configurable ranking criteria.

The project started from the ideas and sample data of
[kriegaex/Soccer-Table](https://github.com/kriegaex/Soccer-Table), a small Java
ranking calculator. This crate is an independent Rust implementation that turns
those concepts into reusable building blocks.

## What is included

- **Teams** with a stable ID and a display name.
- **Matches** with an optional offset-aware date, regular-time score, penalty
  shoot-out, city and stadium name.
- **Groups / leagues** that own their teams, matches and table.
- **Tables** with the usual columns: played, won, drawn, lost, goals for,
  goals against, goal difference, away goals and points.
- **Configurable rankings** with successor and child relations:
  - a *successor* runs when the current criterion is equal (e.g. points equal
    → compare goal difference);
  - a *child* runs on a sub-table of the tied teams only, which implements
    direct comparison / head-to-head rules.
- **Built-in strategies**:
  - direct comparison (Primera División, Euro 2024),
  - direct comparison with head-to-head away goals (competitions that still use
    away goals),
  - overall goal difference with Bundesliga head-to-head rules (Bundesliga),
  - Champions League league phase (points, goal difference, goals scored,
    away goals, wins and away wins),
  - pure away goals (competitions that still use them).
- **Strategy-string parser** for custom ranking rules.
- **Cross-table parser** for compact historical result data.
- **Qualification slots** with conservative assured/possible calculations,
  best third-placed teams, and bounded exact scenario searches for both
  qualification and best-third places.

## Quick start

```rust
use football_data::{Group, Match, Ranking, Team};

let mut group = Group::new("demo", "Demo league", Ranking::goals_difference());

let a = group.add_team(Team::new("A", "Team A"));
let b = group.add_team(Team::new("B", "Team B"));

group
    .add_match(Match::played(None, a, b, 2, 0))
    .unwrap();

println!("{}", group.render());

let leader = &group.table().rows()[0];
assert_eq!(leader.team().id(), "A");
assert_eq!(leader.points(), 3);
assert_eq!(leader.goals_difference(), 2);
```

Matches can also carry an explicit kick-off time with a UTC offset, venue
metadata, and a ranking selected by named strategy:

```rust
use football_data::{Group, Match, MatchDate, RankingStrategy, Team};

let mut group = Group::new("A", "Group A", RankingStrategy::Euro2024.ranking());
let ger = group.add_team(Team::new("GER", "Germany"));
let sco = group.add_team(Team::new("SCO", "Scotland"));

let kick_off = MatchDate::with_utc_offset(2024, 6, 14, 21, 0, 120);

group
    .add_match(
        Match::played(Some(kick_off), ger, sco, 5, 1)
            .with_city("Munich")
            .with_stadium("Allianz Arena"),
    )
    .unwrap();

assert_eq!(kick_off.to_utc().hour(), 19);
assert_eq!(kick_off.to_offset(-300).hour(), 14);
```

`MatchDate` keeps the venue's wall-clock time and an optional UTC offset. Dates
are ordered chronologically by UTC instant, and `to_utc()` / `to_offset()`
convert the same instant to another zone. When the offset is unknown, it is
treated as UTC for ordering and conversion. The offset is fixed for the
kick-off; the library does not model IANA timezone names or daylight-saving
transitions. An app that lets users choose a named zone should resolve that
zone to an offset before constructing or converting the date.

## Ranking strategies

Strategies can be selected by name:

```rust
use football_data::RankingStrategy;

let ranking = RankingStrategy::PrimeraDivision.ranking();
```

Or written directly with the compact syntax from the Java project:

```rust
use football_data::Ranking;

let ranking = Ranking::from_strategy(
    "Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor",
)
.unwrap();
```

The grammar is:

```text
strategy := term ("," strategy)?
term     := NAME ("(" strategy ")")?
NAME     := "Points" | "GoalsDifference" | "GoalsFor" | "GoalsAway"
          | "Wins" | "AwayWins"
```

A criterion with a child builds a sub-table containing only the teams that are
equal on that criterion. For example, in
`Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor`, teams tied
on points are first compared inside a mini-table made from their mutual
matches. Only if they are still equal does the overall goal difference apply.

`Euro2024` and `PrimeraDivision` both use that direct-comparison tree.
`Bundesliga` compares overall goal difference and goals scored before applying
head-to-head rules and overall away goals. `ChampionsLeagueLeaguePhase` applies
the league-phase criteria that can be computed from a table: points, goal
difference, goals scored, away goals, wins and away wins. Criteria that need
data outside a table—such as opponent records, disciplinary points and club
coefficients—are left to the caller.

## Cross-tables

The cross-table format from the Java project is supported:

```rust
use football_data::{Group, RankingStrategy};

let raw_data = "\
Team A,---,3,0,2,1
Team B,1,2,---,2,2
Team C,0,1,2,3,---";

let group = Group::parse_cross_table(
    "test",
    "Test group",
    raw_data,
    RankingStrategy::DirectComparison.ranking(),
)
.unwrap();

assert_eq!(group.matches().len(), 6);
```

## Qualification places

Tables can be annotated with qualification slots. Positions are ordinal
(`1..=n`) and separate from shared ranks, so a fixed number of teams can be
allocated to each destination:

```rust
use football_data::{Group, Match, QualificationRules, Ranking, Team};

let mut league = Group::new("demo", "Demo league", Ranking::goals_difference());
let a = league.add_team(Team::new("A", "Team A"));
let b = league.add_team(Team::new("B", "Team B"));

league
    .add_match(Match::played(None, a, b, 2, 0))
    .unwrap();

let rules = QualificationRules::new()
    .slot("CL", "Champions League", 1..=1)
    .slot("REL", "Relegation", 2..=2);

println!("{}", league.render_with_qualification(&rules));

let qualification = league.qualify(&rules);
assert!(qualification[0].is_guaranteed("CL"));
```

`TeamQualification` reports conservative best/worst positions, guaranteed
slots and still-possible slots. The calculation is points-only: it assumes a
team loses every remaining match and every rival wins every remaining match,
so it never claims a team is assured when it is not. For tournaments with best
third-placed teams, `BestThirdRules` provides the corresponding group-spanning
status.

### Exact scenarios

For small competitions, the remaining matches can be enumerated exactly within
configured limits:

```rust
use football_data::ExactOptions;

let options = ExactOptions::default()
    .with_max_remaining_matches(4)
    .with_max_goals_per_team(4)
    .with_max_scenarios(1_000_000);

let exact = league.qualify_exact(&rules, options).unwrap();
```

The search enumerates every scoreline in `0..=max_goals_per_team` for each
remaining match, applies it to a copy of the table and records the positions
actually reached. It is exact within that goal cap and returns
`ExactError::TooManyRemainingMatches` or `ExactError::TooManyScenarios` when
the configured limits would be exceeded. A scenario count that does not fit in
a `u128` is reported as `ExactError::ScenarioCountOverflow`.

### Exact best-third scenarios

The best-third route can also be searched exactly across groups:

```rust
use football_data::{BestThirdRules, ExactOptions};

let rules = BestThirdRules::new(1);
let status = rules
    .status_in_groups_exact(&groups, "A3", ExactOptions::default())
    .unwrap();
```

By default, third-placed teams are ranked by points, goal difference and goals
scored. Use `status_in_groups_exact_with_ranking` to supply another `Ranking`.
Ties that the ranking cannot break are ordered by team ID, so competitions
that use a playoff for unresolved ties must model it explicitly. The same
`ExactOptions` limits and goal cap apply across all groups; tables with fewer
than three teams cannot contribute a third-placed team and are ignored.

## Development

The project has a Nix flake with Rust, rustfmt, clippy and rust-analyzer:

```sh
nix develop --command cargo test
nix develop --command cargo clippy --all-targets -- -D warnings
nix develop --command cargo fmt --all -- --check
```

The test suite includes the Euro 2012 groups and the 2006/07 Primera División
cross-table from the Java project's sample data, including the cases where
direct comparison overrides overall goal difference.

## Implementation status

The ranking engine, group/table model, match model, cross-table parser and
strategy parser are implemented in Rust based on the concepts of the Java
project. The Java project's optional debug output for every generated sub-table
is not part of this crate; the ranking behaviour itself is equivalent.

## Acknowledgements

The design of the ranking engine and the overall model were inspired by
[Soccer-Table](https://github.com/kriegaex/Soccer-Table), an independent Java
project by Alexander Kriegisch (kriegaex). This crate is an independent Rust
implementation; it does not include source code from that project. Some
real-world test fixtures are based on its sample data.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Attribution notices are recorded in [NOTICE](NOTICE).
