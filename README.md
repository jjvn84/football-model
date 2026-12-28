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
  - points, goal difference and overall away goals (competitions that still
    use away goals).
- **Strategy-string parser** for custom ranking rules.
- **Cross-table parser** for compact historical result data.
- **Qualification slots** with sound assurance from match outcomes that uses
  recorded goal statistics for completed tables, follows the selected ranking
  and applies direct comparison when the ranking uses it, plus best third-placed
  teams.
- **Knockout brackets** that resolve qualification slots and previous-round
  results into concrete fixtures, one or two legs per tie.

## Possible uses

The crate is a rules and calculation engine for results you supply; match
simulation, predictions, user interfaces and storage belong to the calling
application. It can serve as a building block for:

- **Football simulation and career games** that need league tables,
  configurable tie-breakers, qualification rules, best-third rankings and
  knockout brackets with one- or two-legged ties.
- **Live scores, matchday apps and club websites** showing standings, who is
  guaranteed or still able to qualify, and how remaining fixtures can change
  the table.
- **Prediction pools, office leagues and fantasy-competition companion tools**
  that evaluate entries against group tables, qualification rules and bracket
  outcomes. The crate models the competition rules, not the pool's scoring
  system.
- **Sports journalism and analysis tools** for explaining tie-breaks,
  head-to-head results, qualification scenarios and knockout permutations.
- **Tournament administration and custom league software** that assigns
  qualifiers to slots, tracks best third-placed teams and records bracket
  results.
- **Historical or statistical projects** that parse compact cross-table data
  and recompute standings under custom ranking strategies.
- **Teaching and research tools** for experimenting with ranking criteria,
  direct-comparison rules and result-based qualification bounds.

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

Teams can start with a points offset, for example after a disciplinary
deduction. The offset is added to points earned from matches, persists across
refreshes, and is reflected in rankings and qualification:

```rust
use football_model::{Group, Ranking, Team};

let mut group = Group::new("demo", "Demo league", Ranking::goals_difference());
group.add_team(Team::new("A", "Team A"));
group.set_points_offset("A", -3).unwrap();

assert_eq!(group.table().rows()[0].total_points(), -3);
```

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
seed, or any other ordered value. The value survives table refreshes and
simulated outcome scenarios.

A criterion with a child builds a sub-table containing only the teams that are
equal on that criterion. For example, in
`Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor`, teams tied
on points are first compared inside a mini-table made from their mutual
matches. Only if they are still equal does the overall goal difference apply.

`Euro2024` and `PrimeraDivision` both use that direct-comparison tree.
`Bundesliga` ranks by points, then overall goal difference and goals scored
before applying head-to-head rules and overall away goals.
`ChampionsLeagueLeaguePhase` applies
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
use football_model::{Group, Match, QualificationRules, Ranking, SlotId, Team};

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
assert!(qualification[0].is_guaranteed(&SlotId::new("CL")));
```

`TeamQualification` reports best/worst positions, guaranteed slots and
still-possible slots. `qualify` uses the table's selected ranking. Completed
tables use their final standings with all criteria, including the recorded goal
statistics. While matches remain, the calculation accounts for rivals playing
each other and for the modelled part of the ranking (points, wins, away wins
and the manual tie-breaker), stopping at the first goal criterion because a
pending scoreline could change it arbitrarily. Direct comparison is applied
when the ranking uses it. Guarantees are always sound. `bounds` returns the
positions and `bounds_kind` reports how they were obtained (`ExactRanking`,
`ExactPoints`, `ExactPointsWithDirectComparison`, or a `Conservative`
fallback).

### How qualification follows the ranking

Completed tables use the full ranking. While matches remain, the calculation
uses the longest prefix of the ranking that can be decided from win/draw/loss
outcomes. It does not skip an unmodelled criterion:

| Ranking | Modelled prefix |
| --- | --- |
| `Points` | `Points` |
| `Points,Wins,AwayWins` | `Points,Wins,AwayWins` |
| `Points,GoalsDifference,Wins` | `Points` |
| `Points(Points,GoalsDifference),GoalsDifference` | `Points(Points)` |

Without a direct-comparison child, a dynamic program solves the remaining
fixtures jointly, so two rivals cannot both take three points from the same
match. On path/cycle fixture graphs the endpoints are exact; irregular
components fall back to the conservative count. With a direct-comparison child,
the remaining win/draw/loss outcomes are enumerated so the child can be applied
to the correct tie groups; during that enumeration, a tie group whose teams
have all completed their matches is refined with the full selected ranking even
if another match in the table is still pending. If that search is too large,
the child is treated as unresolved and the result is reported as `Conservative`.
The calculation never fails.

For tournaments with best third-placed teams, `BestThirdRules` provides the
corresponding group-spanning status:

```rust
use football_model::{BestThirdRules, Group, Ranking, Team};

let mut group = Group::new("A", "Group A", Ranking::goals_difference());
for id in ["A1", "A2", "A3", "A4"] {
    group.add_team(Team::new(id, id));
}
let tables = [(group.table(), group.matches())];

let rules = BestThirdRules::new(8);
let ranking = Ranking::from_strategy("Points,Wins,AwayWins").unwrap();

let status = rules.status(&tables, "A3", &ranking);
```

`status` uses each table's selected ranking for group positions and the
supplied ranking to compare third-placed teams across groups. Completed groups
use their final goal statistics, while groups with pending matches use the
points-only prefix and enumerate win/draw/loss outcomes, falling back
conservatively when the search is too large. A tie group whose teams have all
completed their matches is refined with the full selected ranking even if
another match in the group is pending. Third-placed teams are compared with the
full ranking when their goal statistics are final, and with goal criteria
unresolved while they have pending matches. Head-to-head children are ignored
when comparing teams from different groups. The result is sound and infallible.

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
maps keyed by `BracketMatchId`; it walks the dependency graph, so matches may
be defined in any order. `Bracket::resolve_leg_results` handles mixed brackets:
it accepts per-leg `LegResult` values keyed by `LegKey` (`LegKey::single` for a
single match, or `LegKey::first` / `LegKey::second` for a two-legged tie) and
applies the same aggregate, away goals and shoot-out rules through `record_legs`.
A two-legged tie passed to `resolve_results` is reported as an error pointing at
`resolve_leg_results`.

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

Contributions are welcome. Run the standard checks with Cargo:

```sh
cargo test --all-targets
cargo test --doc
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

The repository's
[CONTRIBUTING.md](https://github.com/jjvn84/football-model/blob/master/CONTRIBUTING.md)
describes the Nix-based development environment and other contributor
details.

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
