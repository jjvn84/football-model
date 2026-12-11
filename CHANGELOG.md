# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-11

### Added

- `QualificationModel` with `ExactPoints` and `Certified { goal_cap }`, and
  `QualificationRules::qualify_table_with` for selecting the assurance model.
- `BestThirdModel` with `Bounded` and `Fallback`, and
  `BestThirdRules::status_with` for selecting the best-third model.
- `BestThirdRules::DEFAULT_GOAL_CAP`, the default per-team goal cap used by
  `status`.
- `TeamQualification::bounds_kind` and `BoundsKind::{ExactPoints, Certified,
  Conservative, Scenarios}` so callers can tell how a team's bounds were
  obtained.
- `Ranking::uses_direct_comparison` to detect head-to-head rankings that
  cannot be summarised by independent per-team bounds.

### Changed

- `QualificationRules::qualify_table` now uses
  `QualificationModel::ExactPoints` instead of the per-team conservative
  formula. It is never less precise, needs no goal cap, and falls back to the
  conservative count for irregular remaining-fixture components.
- `BestThirdRules::status` now uses `BestThirdModel::Bounded` with the default
  ranking and `BestThirdRules::DEFAULT_GOAL_CAP` instead of the points-only
  calculation. It is never less precise and costs about the same.
- `BoundsKind`, `QualificationModel` and `BestThirdModel` are
  `#[non_exhaustive]` so new variants can be added without a breaking change.
- The exact best-third search now factors independent groups and combines
  their counts instead of enumerating every group's remaining matches
  jointly.
- `ExactOptions::max_scenarios` now limits the total number of per-group
  scenarios actually enumerated by the best-third search.
- `PositionBounds` is now a plain value type. Its calculation methods moved
  behind the qualification and best-third models, so
  `qualify_table_with(...)` plus `TeamQualification::bounds` /
  `bounds_kind` is the only public way to obtain bounds.
- Excluded the GitHub Actions workflow from the published crate package.

### Removed

- `QualificationRules::qualify_table_exact_points`; use
  `qualify_table_with(table, QualificationModel::ExactPoints)`.
- `QualificationRules::qualify_table_certified`; use
  `qualify_table_with(table, QualificationModel::Certified { goal_cap })`.
- `Table::qualify_exact_points`, `Table::qualify_certified`,
  `Group::qualify_exact_points` and `Group::qualify_certified`; use the
  `QualificationRules` model methods directly.
- `BestThirdRules::status_with_ranking`; use
  `status_with(tables, team_id, BestThirdModel::Bounded { ranking, goal_cap })`.
- `BestThirdRules::status_with_fallback`; use
  `status_with(tables, team_id, BestThirdModel::Fallback { ranking, options })`.
- `BestThirdRules::status_in_groups_with_fallback`.

### Documentation

- Added crates.io, docs.rs, CI and license badges.
- Added an installation section and documented the minimum Rust version.
- Documented the precision, cost and assumptions of each qualification and
  best-third model.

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

[Unreleased]: https://github.com/jjvn84/football-model/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/jjvn84/football-model/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/jjvn84/football-model/releases/tag/v0.1.0
