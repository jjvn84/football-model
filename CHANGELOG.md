# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Excluded the GitHub Actions workflow from the published crate package.

### Documentation

- Added crates.io, docs.rs, CI and license badges.
- Added an installation section and documented the minimum Rust version.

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

[Unreleased]: https://github.com/jjvn84/football-model/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/jjvn84/football-model/releases/tag/v0.1.0
