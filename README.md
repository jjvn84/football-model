# football-data

A Rust library for modelling football (soccer) tournaments: teams, matches,
groups/leagues, tables, and configurable ranking criteria.

The project started from the ideas and sample data of
[kriegaex/Soccer-Table](https://github.com/kriegaex/Soccer-Table), a small Java
ranking calculator. This crate is an independent Rust implementation that turns
those concepts into reusable building blocks.

## What is included

- **Teams** with a stable ID and a display name.
- **Matches** with an optional date, regular-time score and penalty shoot-out.
- **Groups / leagues** that own their teams, matches and table.
- **Tables** with the usual columns: played, won, drawn, lost, goals for,
  goals against, goal difference, away goals and points.
- **Configurable rankings** with successor and child relations:
  - a *successor* runs when the current criterion is equal (e.g. points equal
    → compare goal difference);
  - a *child* runs on a sub-table of the tied teams only, which implements
    direct comparison / head-to-head rules.
- **Built-in strategies**:
  - direct comparison (Primera División, Euro 2012),
  - direct comparison with head-to-head away goals (Champions League groups),
  - overall goal difference (Bundesliga),
  - away goals (Champions League knockout ties).
- **Strategy-string parser** for custom ranking rules.
- **Cross-table parser** for compact historical result data.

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

The `Group` API also accepts explicit fixtures:

```rust
use football_data::{Group, Match, MatchDate, RankingStrategy, Team};

let mut group = Group::new("A", "Group A", RankingStrategy::Euro2012.ranking());
let cze = group.add_team(Team::new("CZE", "Czech Republic"));
let pol = group.add_team(Team::new("POL", "Poland"));

group
    .add_match(Match::played(
        Some(MatchDate::new(2012, 6, 16, 20, 45)),
        cze,
        pol,
        1,
        0,
    ))
    .unwrap();
```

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
```

A criterion with a child builds a sub-table containing only the teams that are
equal on that criterion. For example, in
`Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor`, teams tied
on points are first compared inside a mini-table made from their mutual
matches. Only if they are still equal does the overall goal difference apply.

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
