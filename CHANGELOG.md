# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.1] - 2026-12-30

### Added

- `Table::set_points_offset`, `Group::set_points_offset`,
  `TableRow::points_offset` and `TableRow::total_points` for persistent points
  adjustments such as disciplinary deductions. Offsets are included in
  standings, ranking and qualification calculations, but not in
  direct-comparison head-to-head sub-tables.

## [0.2.0] - 2026-12-20

### Added

- `Ranking::points_only_projection`, which returns the prefix of a ranking that
  can be decided without exact goals (points, wins, away wins and the manual
  tie-breaker).
- `TeamQualification::bounds_kind` and `BoundsKind::{ExactPoints,
  ExactPointsWithDirectComparison, ExactRanking, Conservative}` so callers can
  tell how a team's bounds were obtained.
- `Ranking::uses_direct_comparison` to detect head-to-head rankings that cannot
  be summarised by independent per-team bounds.
- `Match::increment_score` and `Match::decrement_score` for adjusting one side
  of an optional score by one goal.

### Changed

- `QualificationRules::qualify_table` and `QualificationRules::render_table`
  now take `matches: &[Match]` alongside the table.
- `QualificationRules::qualify_table` now follows the table's selected ranking.
  Completed tables use the full ranking with their recorded goal statistics.
  While matches remain, it models the points-only prefix in its original order
  and truncates at the first goal criterion, so an unmodelled criterion is never
  skipped. When the ranking uses direct comparison, win/draw/loss outcomes are
  enumerated; during that enumeration, a tie group whose teams have all
  completed their matches is refined with the full selected ranking even if
  another match in the table is still pending.
- `BestThirdRules::status` now takes `(table, matches)` pairs and a `Ranking`,
  using each table's selected ranking for group positions and the supplied
  ranking for comparing third-placed teams across groups. Completed tables and
  tie groups whose teams have all played their matches use the full ranking;
  pending matches never speculate about goal margins.
- `BoundsKind` is `#[non_exhaustive]` so new variants can be added without a
  breaking change.
- `BracketResults` now stores each outcome together with its optional
  two-legged details; replacing a result with `insert` or `record` clears any
  previously recorded legs.
- `Bracket::resolve_results` now takes score and penalty maps keyed by
  `BracketMatchId`, and `Bracket::resolve_leg_results` takes a map keyed by the
  new `LegKey` instead of composite `"{match_id}:{leg}"` strings.
- `TeamQualification::is_guaranteed` and `is_possible` now take `&SlotId`
  instead of `&str`.
- `PositionBounds` is now a plain value type; `PositionBounds::calculate` is no
  longer public. Use `QualificationRules::qualify_table` (or
  `BestThirdRules::status`) and `TeamQualification::bounds` /
  `bounds_kind`.
- Excluded the GitHub Actions workflow from the published crate package.
- `Bracket::resolve_results` now propagates structural resolution errors such as
  `BracketError::SameTeam` instead of silently skipping affected matches.
- `BracketError::AmbiguousPenalties` is renamed to
  `BracketError::PenaltiesOnFirstLeg`; its documentation and display message
  now describe a shoot-out attached to the first leg.
- `BestThirdRules::rank_thirds_with_ranking` computes each group's third-place
  summary once instead of re-running the outcome search for every team.

### Fixed

- `BestThirdRules::status` now uses the group's own ranking, not the cross-group
  ranking, in its conservative fallback when the outcome search is too large.
- `Group::parse_cross_table` rejects duplicate team rows with
  `CrossTableError::DuplicateTeamName` instead of panicking with an
  out-of-bounds index.
- `Group::parse_cross_table` reports original input line numbers (including
  blank lines) in cross-table errors and the actual comma-separated field
  number for `CrossTableError::InvalidScore`.
- Two-legged leg validation now rejects a leg that names the same team on both
  sides.

### Removed

- `Match::bump_score`; use `Match::increment_score` or
  `Match::decrement_score` instead.
- `BestThirdRules::status_with_ranking` and
  `BestThirdRules::status_with_fallback`.
- `BestThirdRules::status_in_groups` and
  `BestThirdRules::status_in_groups_with_fallback`; use
  `BestThirdRules::status(tables, team_id, &ranking)`.
- The exact-scoreline exploratory backend: `ExactOptions`, `ExactError`,
  `QualificationRules::qualify_table_exact`, `Table::qualify_exact`,
  `Group::qualify_exact`, and the `BestThirdRules` exact search methods
  (`status_exact`, `status_exact_with_ranking`,
  `status_in_groups_exact`, `status_in_groups_exact_with_ranking`).
- `QualificationStatus`; derive an outcome from `TeamQualification`'s
  `guaranteed` / `possible` slots and `BestThirdRules::status` instead.

### Documentation

- Added crates.io, docs.rs, CI and license badges.
- Added an installation section and documented the minimum Rust version.
- Documented how qualification and best-third calculations follow the selected
  ranking and their soundness assumptions.
- Listed `Tiebreak` and its `FairPlay` alias in the ranking strategy grammar and
  clarified that `BracketFixture::to_match` uses the fixture's home/away order
  rather than a two-legged tie's first-leg host.
- Made the `BestThirdRules` README example self-contained by defining its
  `tables` input and added a "Possible uses" section to the README.
- Moved Nix development setup instructions to the repository-only
  `CONTRIBUTING.md` and kept the README's development checks Cargo-based.
- Synchronised ranking-strategy, qualification, position-bound, and bracket
  leg-validation documentation with the implemented behaviour.

## [0.1.0]

### Added

- Teams, matches, dates, venues and penalty shoot-outs.
- Group tables with configurable ranking criteria, including head-to-head
  comparisons and fair-play tiebreaks.
- Qualification zones, conservative position bounds and exact qualification
  searches for league and best-third formats.
- Knockout brackets with slot allocation, winner and loser routing, and
  validation for duplicate IDs, unknown matches, cycles and same-team ties.
- Two-legged ties with configurable first-leg host, away goals, aggregate
  scoring, penalty shoot-outs, `TieProgress` live tracking and
  `Bracket::resolve_leg_results` rebuilding.
- Examples for Euro 2012 and the 2026 FIFA World Cup.

[0.2.1]: https://github.com/jjvn84/football-model/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/jjvn84/football-model/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/jjvn84/football-model/releases/tag/v0.1.0
