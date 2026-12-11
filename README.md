# football-model

[![Crates.io](https://img.shields.io/crates/v/football-model.svg)](https://crates.io/crates/football-model)
[![Docs.rs](https://docs.rs/football-model/badge.svg)](https://docs.rs/football-model)
[![CI](https://github.com/jjvn84/football-model/actions/workflows/ci.yml/badge.svg)](https://github.com/jjvn84/football-model/actions/workflows/ci.yml)
[![License](https://img.shields.io/crates/l/football-model.svg)](#license)

A Rust library for modelling football (soccer) tournaments: teams, matches,
groups/leagues, tables, and configurable ranking criteria.

The project started from the ideas and sample data of
[kriegaex/Soccer-Table](https://github.com/kriegaex/Soccer-Table), a small Java
ranking calculator. This crate is an independent Rust implementation that turns
those concepts into reusable building blocks.

## Installation

Add the crate to your `Cargo.toml`:

```toml
[dependencies]
football-model = "0.2"
```

Or let Cargo add it for you:

```sh
cargo add football-model
```

The crate requires Rust 1.88 or newer.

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
- **Qualification slots** with sound exact-points and tie-break-aware
  assurance models, best third-placed teams, and bounded exact scenario
  searches for both qualification and best-third places.
- **Knockout brackets** that resolve qualification slots and previous-round
  results into concrete fixtures, one or two legs per tie.

## Quick start

```rust
use football_model::{Group, Match, Ranking, Team};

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

Each match has an ID. By default it is derived from the teams (`A-B`), available
as `pairing_id()`. A competition can set its own schedule ID with
`.with_id("M73")` or `.with_match_number(73)`; `id()` then returns that ID and
`custom_id()` reports it explicitly.

Matches can also carry an explicit kick-off time with a UTC offset, venue
metadata, and a ranking selected by named strategy:

```rust
use football_model::{Group, Match, MatchDate, RankingStrategy, Team};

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
use football_model::RankingStrategy;

let ranking = RankingStrategy::PrimeraDivision.ranking();
```

Or written directly with the compact syntax from the Java project:

```rust
use football_model::Ranking;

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
          | "Wins" | "AwayWins" | "Tiebreak" | "FairPlay"
```

`Tiebreak` (also spelled `FairPlay`) compares a manually entered per-team
value set with `Table::set_tiebreak` or `Group::set_tiebreak`. Higher values
rank ahead, so it can hold fair-play deductions, an inverted FIFA ranking, a
seed, or any other ordered value. The value survives table refreshes and exact
scenario searches.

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
use football_model::{Group, RankingStrategy};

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
use football_model::{Group, Match, QualificationRules, Ranking, Team};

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

`TeamQualification` reports best/worst positions, guaranteed slots and
still-possible slots. `qualify` uses the default `QualificationModel::ExactPoints`
model: points-only, but it accounts for rivals playing each other, which is
never less precise than the classic per-team conservative formula. Guarantees
are always sound. `bounds` returns the positions and `bounds_kind` reports how
they were obtained (`ExactPoints`, `Certified`, a `Conservative` fallback, or
`Scenarios` for the exact search).

### Choosing a qualification model

```rust
use football_model::{QualificationModel, QualificationRules};

let rules = QualificationRules::new()
    .slot("CL", "Champions League", 1..=4)
    .slot("EL", "Europa League", 5..=6);

// Default: exact points-only bounds.
let exact_points = rules.qualify_table_with(league.table(), QualificationModel::ExactPoints);

// Optional: add tie-break bounds within a per-team goal cap.
let certified = rules.qualify_table_with(
    league.table(),
    QualificationModel::Certified { goal_cap: 8 },
);
```

`ExactPoints` solves the remaining fixtures jointly, so two rivals cannot both
take three points from the same match. On path/cycle fixture graphs the
endpoints are exact; irregular components fall back to the conservative count.
It needs no goal cap and never fails. `Certified` starts from those bounds and
uses per-criterion bounds to discard rivals that cannot outrank the target on
goal difference, goals scored, wins or the other non-head-to-head criteria. The
result is always sound, but it assumes no team scores more than `goal_cap` goals
in a remaining match. Rankings with a head-to-head child are not refined,
because a direct comparison depends on the tied teams' mutual matches.

For tournaments with best third-placed teams, `BestThirdRules` provides the
corresponding group-spanning status:

```rust
use football_model::{BestThirdModel, BestThirdRules};

let rules = BestThirdRules::new(8);

// Default: bounded comparison with the default ranking and goal cap.
let status = rules.status(&tables, "A3");

// Or choose a model explicitly.
let bounded = rules.status_with(
    &tables,
    "A3",
    BestThirdModel::Bounded { ranking: &ranking, goal_cap: 8 },
);
let fallback = rules.status_with(
    &tables,
    "A3",
    BestThirdModel::Fallback { ranking: &ranking, options },
);
```

`Bounded` computes the maximum points each other group's third-placed team can
reach from win/draw/loss outcomes, then uses criterion bounds to discard rivals
that are provably behind. `Fallback` runs that bounded step first and only runs
the exact search when the result is still undecided; if the exact limits are
exceeded, it returns the bounded answer. Both are sound and infallible. Use
`status_exact` when you want the exact search to report its limits as an
`ExactError` instead of falling back.

### Exact scenarios

For small competitions, the remaining matches can be enumerated exactly within
configured limits:

```rust
use football_model::ExactOptions;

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
use football_model::{BestThirdRules, ExactOptions};

let rules = BestThirdRules::new(1);
let status = rules
    .status_in_groups_exact(&groups, "A3", ExactOptions::default())
    .unwrap();
```

By default, third-placed teams are ranked by points, goal difference and goals
scored. Use `status_in_groups_exact_with_ranking` to supply another `Ranking`.
Ties that the ranking cannot break are ordered by team ID, so competitions
that use a playoff for unresolved ties must model it explicitly.

Groups are independent, so the exact search enumerates each group separately
and combines the counts instead of enumerating the Cartesian product of every
group's remaining matches. A 12-group table with six matches left per group
therefore costs twelve searches of `25^6` scenarios rather than one search of
`25^72`. The `max_remaining_matches` and `max_scenarios` limits apply to the
total work across groups; tables with fewer than three teams cannot contribute
a third-placed team and are ignored.

## Knockout brackets

Qualification slots are the hand-off point between group tables and a knockout
stage. A `Bracket` defines the ties and how earlier matches feed later ones;
`SlotAssignments` maps slot IDs to teams (typically taken from group
qualification and best-third selection), and `BracketResults` records winners
and losers as ties are played:

```rust
use football_model::{
    Bracket, BracketMatch, BracketResults, Participant, SlotAssignments, Team,
};

let mut bracket = Bracket::new();
bracket
    .add_match(BracketMatch::new(
        "SF1",
        Participant::slot("A1"),
        Participant::slot("B2"),
    ))
    .add_match(BracketMatch::new(
        "FINAL",
        Participant::winner("SF1"),
        Participant::slot("C1"),
    ));

let slots = SlotAssignments::new()
    .with_slot("A1", Team::new("GER", "Germany"))
    .with_slot("B2", Team::new("FRA", "France"))
    .with_slot("C1", Team::new("ESP", "Spain"));

let resolution = bracket.resolve(&slots, &BracketResults::new()).unwrap();
assert_eq!(resolution.fixtures().len(), 1);
assert_eq!(resolution.unresolved()[0].as_str(), "FINAL");
```

A match stays unresolved while a slot is missing or a feeder match has no
recorded result. Duplicate IDs, references to unknown matches, dependency
cycles and the same team on both sides are reported as `BracketError`.

Two-legged ties are opt-in: `.with_two_legs()` configures home/away order and
`LegFormat::two_legged().with_away_goals(true)` enables the away-goals rule.
`BracketFixture::to_legs` produces the two unplayed matches in the right order,
and `BracketResults::record_legs` derives the winner from aggregate score, then
away goals, then a penalty shoot-out on the second leg. It inserts a normal
`BracketOutcome`, so later rounds resolve exactly as for single-match ties.
`TieLegs::aggregate` reports the aggregate score, and `TieDecision` formats its
own explanation via `Display`.

`Bracket::resolve_results` rebuilds single-match outcomes from score and penalty
maps; it walks the dependency graph, so matches may be defined in any order.
`Bracket::resolve_leg_results` handles mixed brackets: it accepts per-leg
`LegResult` values keyed by `"{match_id}:{leg}"` (and bare match IDs for single
matches) and applies the same aggregate, away goals and shoot-out rules through
`record_legs`. A two-legged tie passed to `resolve_results` is reported as an
error pointing at `resolve_leg_results`.

For a live or editable tie, `TieProgress` accepts one leg at a time before the
tie is complete. `status()` reports `NotStarted`, `AwaitingSecondLeg`,
`AwaitingPenalties` or `Decided(TieDecision)`; `aggregate()` and `away_goals()`
return running totals; `winner()` stays `None` until the tie is decided; and
`record_into` writes the finished tie into `BracketResults`.

Bracket routing deliberately lives outside `Group`: a group only says which
destination each position reaches, while the bracket decides which two
destinations meet. Best-third allocation is also tournament-level, because it
depends on the set of groups that qualify.

`examples/world_cup_2026.rs` applies the whole model to the real 2026 World Cup:
all twelve group tables, the eight best third-place teams, the 32-team bracket
and every knockout result through Spain's 1–0 final win over Argentina:

```sh
cargo run --example world_cup_2026
```

The example asserts that the calculated group standings and every resolved
pairing match the published data. Fair play and FIFA ranking, which decided
some ties in the official third-place ranking, are outside the crate and are
supplied from the published allocation.

## Development

The project has a Nix flake with Rust, rustfmt, clippy and rust-analyzer for
Linux and macOS (x86_64 and aarch64). It also exposes a package build and a
`nix fmt` formatter:

```sh
nix develop --command cargo test
nix develop --command cargo clippy --all-targets -- -D warnings
nix develop --command cargo fmt --all -- --check
nix build
nix fmt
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
