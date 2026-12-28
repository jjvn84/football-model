//! Configurable table-ranking criteria.
//!
//! This is a Rust implementation of the ranking concepts from
//! [kriegaex/Soccer-Table](https://github.com/kriegaex/Soccer-Table).
//!
//! A ranking is a tree of criteria. Each criterion has an optional *child*
//! and an optional *successor*:
//!
//! * A **successor** is consulted when two rows are still equal after the
//!   current criterion. Example: points are equal, so compare goal difference.
//! * A **child** is consulted on a *sub-table* containing only the teams that
//!   are equal according to the current criterion. This is how direct
//!   comparison ("head-to-head") works: when two teams have the same points,
//!   build a mini-table from only their matches and rank them inside it.
//! * If a criterion has both a child and a successor, the child runs first and
//!   the successor runs only if the child also reports equality.
//!
//! Rankings can be written as a compact strategy string:
//!
//! ```
//! use football_model::Ranking;
//!
//! let ranking = Ranking::from_strategy(
//!     "Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor",
//! )
//! .unwrap();
//! ```
//!
//! The syntax is the same as in the Java reference implementation:
//!
//! ```text
//! strategy  := term ("," strategy)?
//! term      := NAME ("(" strategy ")")?
//! NAME      := "Points" | "GoalsDifference" | "GoalsFor" | "GoalsAway"
//!            | "Wins" | "AwayWins" | "Tiebreak" | "FairPlay"
//! ```
//!
//! The built-in strategies cover the criteria that the ranking engine can
//! compute from table rows. Competition-specific criteria such as disciplinary
//! points, opponent records, club coefficients or playoffs are not modelled;
//! apply those externally after ranking with the supported criteria.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt;
use std::str::FromStr;

use crate::fixture::Match;
use crate::table::{Table, TableRow};

/// The direct-comparison strategy used by e.g. the Spanish Primera División
/// and the UEFA Euro 2024 group stage.
///
/// Teams tied on points are compared in a sub-table of their mutual matches
/// (points, goal difference, goals scored). Overall goal difference and goals
/// scored follow. The sub-table contains every team tied on the parent
/// criterion; re-applying the head-to-head criteria to a smaller subset (as
/// Euro 2024 does when a three-way tie is only partially broken) is not
/// modelled separately. Competitions that only apply direct comparison after
/// all mutual matches have been played must ensure those matches are present.
pub const DIRECT_COMPARISON_STRATEGY: &str =
    "Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor";

/// Like [`DIRECT_COMPARISON_STRATEGY`], but away goals are used in the
/// head-to-head sub-table instead of goals for.
///
/// UEFA abolished away goals in its club competitions from 2021–22, but some
/// CAF and CONCACAF competitions still use them.
pub const DIRECT_COMPARISON_WITH_GOALS_AWAY_STRATEGY: &str =
    "Points(Points,GoalsDifference,GoalsAway),GoalsDifference,GoalsFor";

/// The German Bundesliga strategy: points, overall goal difference, goals
/// scored, head-to-head aggregate (points, goal difference, goals scored and
/// away goals), then overall away goals.
///
/// The head-to-head criteria apply only once all home-and-away matches between
/// the tied teams have been played; ensure those matches are present.
pub const GOALS_DIFFERENCE_STRATEGY: &str =
    "Points,GoalsDifference,GoalsFor(Points,GoalsDifference,GoalsFor,GoalsAway),GoalsAway";

/// A pure away-goals strategy.
///
/// UEFA abolished away goals in its club competitions from 2021–22, but some
/// competitions still use them.
pub const GOALS_AWAY_STRATEGY: &str = "Points,GoalsDifference,GoalsAway";

/// The supported part of the UEFA Champions League league-phase ranking:
/// points, goal difference, goals scored, away goals, wins and away wins.
///
/// These are also the criteria used while the league phase is in progress.
/// After the final matchday, UEFA then uses opponent points, opponent goal
/// difference, opponent goals scored, disciplinary points and the club
/// coefficient. Those criteria need data that is not part of a [`Table`].
pub const CHAMPIONS_LEAGUE_LEAGUE_PHASE_STRATEGY: &str =
    "Points,GoalsDifference,GoalsFor,GoalsAway,Wins,AwayWins";

/// A single ranking criterion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Criterion {
    /// Three points for a win, one for a draw.
    Points,
    /// Goals scored minus goals conceded.
    GoalsDifference,
    /// Goals scored in all matches.
    GoalsFor,
    /// Goals scored in away matches.
    GoalsAway,
    /// Number of matches won.
    Wins,
    /// Number of away matches won.
    AwayWins,
    /// A manually entered tie-breaker value; higher ranks ahead.
    ///
    /// This can hold fair-play deductions (negative values), an inverted FIFA
    /// ranking, a seed, or any other ordered value supplied by the caller.
    Tiebreak,
}

impl Criterion {
    /// Whether this criterion can be modelled without tracking exact goals.
    ///
    /// Points, wins, away wins and the manual tie-breaker all change only with
    /// a win, draw or loss. Goal criteria need the actual scoreline.
    pub(crate) const fn is_points_modelled(self) -> bool {
        matches!(
            self,
            Self::Points | Self::Wins | Self::AwayWins | Self::Tiebreak
        )
    }

    /// Parses a criterion name as used in strategy strings.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Points" => Some(Self::Points),
            "GoalsDifference" => Some(Self::GoalsDifference),
            "GoalsFor" => Some(Self::GoalsFor),
            "GoalsAway" => Some(Self::GoalsAway),
            "Wins" => Some(Self::Wins),
            "AwayWins" => Some(Self::AwayWins),
            "Tiebreak" | "FairPlay" => Some(Self::Tiebreak),
            _ => None,
        }
    }

    /// The name used in strategy strings.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Points => "Points",
            Self::GoalsDifference => "GoalsDifference",
            Self::GoalsFor => "GoalsFor",
            Self::GoalsAway => "GoalsAway",
            Self::Wins => "Wins",
            Self::AwayWins => "AwayWins",
            Self::Tiebreak => "Tiebreak",
        }
    }
}

impl fmt::Display for Criterion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A snapshot of the criterion values of a table row.
///
/// This is the single place that maps a [`Criterion`] to the corresponding
/// table statistic. Goal statistics are available only when they are final;
/// while a match is still pending, a goal criterion has no settled value and
/// maps to [`None`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CriterionStats {
    points: i64,
    won: i64,
    wins_away: i64,
    tiebreak: i64,
    goals_difference: i64,
    goals_for: i64,
    goals_away: i64,
    goals_final: bool,
}

impl CriterionStats {
    pub(crate) fn from_row(row: &TableRow, goals_final: bool) -> Self {
        Self {
            points: i64::from(row.total_points()),
            won: i64::from(row.won()),
            wins_away: i64::from(row.wins_away()),
            tiebreak: i64::from(row.tiebreak()),
            goals_difference: i64::from(row.goals_difference()),
            goals_for: i64::from(row.goals_for()),
            goals_away: i64::from(row.goals_away()),
            goals_final,
        }
    }

    /// The value of `criterion`, or [`None`] when it depends on pending goals.
    pub(crate) fn value(self, criterion: Criterion) -> Option<i64> {
        match criterion {
            Criterion::Points => Some(self.points),
            Criterion::Wins => Some(self.won),
            Criterion::AwayWins => Some(self.wins_away),
            Criterion::Tiebreak => Some(self.tiebreak),
            Criterion::GoalsDifference => self.goals_final.then_some(self.goals_difference),
            Criterion::GoalsFor => self.goals_final.then_some(self.goals_for),
            Criterion::GoalsAway => self.goals_final.then_some(self.goals_away),
        }
    }

    /// The value of a points-modelled criterion.
    ///
    /// Returns [`None`] for goal criteria even when their statistics are
    /// final, because they cannot be part of a points-only score.
    pub(crate) fn points_value(self, criterion: Criterion) -> Option<i64> {
        if criterion.is_points_modelled() {
            self.value(criterion)
        } else {
            None
        }
    }
}

/// Orders two table rows by `ranking`, breaking unresolved ties by team ID.
pub(crate) fn compare_table_rows(
    ranking: &Ranking,
    rows: &[TableRow],
    matches: &[Match],
    left: &TableRow,
    right: &TableRow,
) -> Ordering {
    ranking
        .compare_rows(rows, matches, left, right)
        .then_with(|| left.team().id().cmp(right.team().id()))
}

/// Sorts `order` with `ranking` and groups consecutive rows that remain tied.
///
/// The sort breaks unresolved ties by team ID so the result is deterministic;
/// each group contains only teams that `ranking` considers equal.
pub(crate) fn group_tied_rows(
    ranking: &Ranking,
    rows: &[TableRow],
    matches: &[Match],
    mut order: Vec<usize>,
) -> Vec<Vec<usize>> {
    order.sort_by(|&left, &right| {
        compare_table_rows(ranking, rows, matches, &rows[left], &rows[right])
    });

    let mut groups = Vec::new();
    let mut start = 0;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len()
            && ranking.compare_rows(rows, matches, &rows[order[end - 1]], &rows[order[end]])
                == Ordering::Equal
        {
            end += 1;
        }
        groups.push(order[start..end].to_vec());
        start = end;
    }
    groups
}

/// A ranking tree: one criterion plus optional child and successor rankings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranking {
    criterion: Criterion,
    child: Option<Box<Ranking>>,
    successor: Option<Box<Ranking>>,
}

impl Ranking {
    /// Creates a ranking with a single criterion.
    pub fn new(criterion: Criterion) -> Self {
        Self {
            criterion,
            child: None,
            successor: None,
        }
    }

    /// The criterion applied at this node.
    pub fn criterion(&self) -> Criterion {
        self.criterion
    }

    /// The child ranking used for direct comparison sub-tables.
    pub fn child(&self) -> Option<&Ranking> {
        self.child.as_deref()
    }

    /// The ranking consulted when this criterion reports equality.
    pub fn successor(&self) -> Option<&Ranking> {
        self.successor.as_deref()
    }

    /// Whether this ranking uses a direct-comparison (head-to-head) child
    /// anywhere in its tree.
    ///
    /// A head-to-head result depends on which teams are tied and on the
    /// mutual matches between them. It cannot be summarised by independent
    /// per-team bounds, so callers that use bounds should treat this ranking
    /// conservatively unless the relevant mutual matches are already fixed.
    pub fn uses_direct_comparison(&self) -> bool {
        self.child.is_some()
            || self
                .successor()
                .is_some_and(Ranking::uses_direct_comparison)
    }

    /// The points-only prefix of this ranking.
    ///
    /// Qualification and elimination are calculated without using goal
    /// counts. This method returns the part of the ranking that can be decided
    /// from wins, draws, losses and the manual tie-breaker, in the same priority
    /// order as the original ranking.
    ///
    /// The projection stops at the first criterion it cannot model. It does
    /// **not** skip that criterion and continue with later ones, because doing
    /// so would change which criterion has priority. For example,
    /// `Points,GoalsDifference,Wins` projects to `Points`, not to
    /// `Points,Wins`.
    ///
    /// Direct-comparison children are projected recursively. If a child has an
    /// unmodelled criterion after its modelled prefix, the successor of the
    /// parent is dropped as well: the real ranking would still consult the
    /// child's goal criteria before the parent's successor.
    ///
    /// Returns [`None`] when even the first criterion needs exact goals. In
    /// that case a points-only calculation cannot prove anything about the
    /// actual order.
    pub fn points_only_projection(&self) -> Option<Ranking> {
        if !self.criterion.is_points_modelled() {
            return None;
        }

        let mut projected = Ranking::new(self.criterion);

        if let Some(child) = &self.child {
            match child.points_only_projection() {
                Some(projected_child) => {
                    let child_is_complete = child.is_fully_points_modelled();
                    projected.child = Some(Box::new(projected_child));

                    // An unmodelled tail in the child may still decide the
                    // comparison before the parent successor is consulted.
                    if !child_is_complete {
                        return Some(projected);
                    }
                }
                None => {
                    // The child starts with an unmodelled criterion. Keep the
                    // parent criterion, but do not fall through to a successor
                    // that the real child could contradict.
                    return Some(projected);
                }
            }
        }

        if let Some(successor) = &self.successor
            && let Some(projected_successor) = successor.points_only_projection()
        {
            projected.successor = Some(Box::new(projected_successor));
        }

        Some(projected)
    }

    /// Whether every criterion in this ranking tree is points-modelled.
    fn is_fully_points_modelled(&self) -> bool {
        self.criterion.is_points_modelled()
            && self
                .child
                .as_deref()
                .is_none_or(Ranking::is_fully_points_modelled)
            && self
                .successor
                .as_deref()
                .is_none_or(Ranking::is_fully_points_modelled)
    }

    /// The criteria of a ranking without children, in priority order.
    ///
    /// Returns [`None`] if the ranking contains a direct-comparison child.
    pub(crate) fn linear_criteria(&self) -> Option<Vec<Criterion>> {
        let mut criteria = Vec::new();
        let mut current = Some(self);

        while let Some(ranking) = current {
            if ranking.child.is_some() {
                return None;
            }
            criteria.push(ranking.criterion);
            current = ranking.successor.as_deref();
        }

        Some(criteria)
    }

    /// This ranking with the direct-comparison child and everything after it
    /// removed.
    ///
    /// This is the sound fallback when a direct-comparison search is too large:
    /// ties that the child would have decided are left unresolved instead of
    /// being handed to a later criterion that has lower priority in the real
    /// ranking.
    pub(crate) fn without_direct_comparison(&self) -> Ranking {
        let mut truncated = Ranking::new(self.criterion);

        if self.child.is_some() {
            return truncated;
        }

        if let Some(successor) = &self.successor {
            truncated.successor = Some(Box::new(successor.without_direct_comparison()));
        }

        truncated
    }

    /// Adds/ replaces the child ranking.
    pub fn with_child(mut self, child: Ranking) -> Self {
        self.child = Some(Box::new(child));
        self
    }

    /// Adds/ replaces the successor ranking.
    pub fn with_successor(mut self, successor: Ranking) -> Self {
        self.successor = Some(Box::new(successor));
        self
    }

    /// Parses a strategy string such as
    /// `"Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor"`.
    pub fn from_strategy(strategy: &str) -> Result<Self, RankingParseError> {
        let compact: String = strategy.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.is_empty() {
            return Err(RankingParseError::new("ranking strategy is empty", 0));
        }

        let mut parser = StrategyParser {
            input: compact.as_bytes(),
            position: 0,
        };
        let ranking = parser.parse_strategy()?;
        if parser.position != parser.input.len() {
            return Err(RankingParseError::new(
                format!("unexpected trailing input at byte {}", parser.position),
                parser.position,
            ));
        }
        Ok(ranking)
    }

    /// The default "direct comparison" strategy.
    pub fn direct_comparison() -> Self {
        Self::from_strategy(DIRECT_COMPARISON_STRATEGY)
            .expect("built-in DIRECT_COMPARISON_STRATEGY must be valid")
    }

    /// Direct comparison in which head-to-head away goals break ties.
    pub fn direct_comparison_with_goals_away() -> Self {
        Self::from_strategy(DIRECT_COMPARISON_WITH_GOALS_AWAY_STRATEGY)
            .expect("built-in DIRECT_COMPARISON_WITH_GOALS_AWAY_STRATEGY must be valid")
    }

    /// The Bundesliga strategy: points, overall goal difference, goals
    /// scored, head-to-head results, then overall away goals.
    pub fn goals_difference() -> Self {
        Self::from_strategy(GOALS_DIFFERENCE_STRATEGY)
            .expect("built-in GOALS_DIFFERENCE_STRATEGY must be valid")
    }

    /// The away-goals strategy: points, overall goal difference, then overall
    /// away goals.
    pub fn goals_away() -> Self {
        Self::from_strategy(GOALS_AWAY_STRATEGY)
            .expect("built-in GOALS_AWAY_STRATEGY must be valid")
    }

    /// The supported part of the Champions League league-phase strategy.
    pub fn champions_league_league_phase() -> Self {
        Self::from_strategy(CHAMPIONS_LEAGUE_LEAGUE_PHASE_STRATEGY)
            .expect("built-in CHAMPIONS_LEAGUE_LEAGUE_PHASE_STRATEGY must be valid")
    }

    /// Compares two table rows using this ranking.
    ///
    /// The `rows` and `matches` arguments describe the table the rows belong
    /// to. They are needed because a child criterion may construct a
    /// sub-table from the matches between tied teams.
    pub fn compare_rows(
        &self,
        rows: &[TableRow],
        matches: &[Match],
        row1: &TableRow,
        row2: &TableRow,
    ) -> Ordering {
        let value1 = self.comparison_value(row1);
        let value2 = self.comparison_value(row2);

        match value1.cmp(&value2) {
            Ordering::Equal => {}
            ordering => return ordering,
        }

        if let Some(child) = &self.child {
            let mut sub_table = Table::new(child.as_ref().clone());

            for row in rows
                .iter()
                .filter(|row| self.comparison_value(row) == value1)
            {
                sub_table.add_team(row.team_shared().clone());
            }

            let sub_matches: Vec<Match> = matches
                .iter()
                .filter(|fixture| {
                    sub_table.contains_team(fixture.home_team())
                        && sub_table.contains_team(fixture.away_team())
                })
                .cloned()
                .collect();

            sub_table.refresh(&sub_matches);

            if let (Some(sub_row1), Some(sub_row2)) = (
                sub_table.row_by_id(row1.team().id()),
                sub_table.row_by_id(row2.team().id()),
            ) {
                let result = child.compare_rows(sub_table.rows(), &sub_matches, sub_row1, sub_row2);
                if result != Ordering::Equal {
                    return result;
                }
            }
        }

        if let Some(successor) = &self.successor {
            return successor.compare_rows(rows, matches, row1, row2);
        }

        Ordering::Equal
    }

    /// The Java implementation returns negative values so that a smaller value
    /// means a higher rank. We keep that convention to make the mapping from
    /// the reference implementation obvious.
    fn comparison_value(&self, row: &TableRow) -> i64 {
        let stats = CriterionStats::from_row(row, true);
        -stats
            .value(self.criterion)
            .expect("table rows always have final goal statistics")
    }
}

impl FromStr for Ranking {
    type Err = RankingParseError;

    fn from_str(strategy: &str) -> Result<Self, Self::Err> {
        Self::from_strategy(strategy)
    }
}

/// A named ranking strategy for a competition or a generic rule set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RankingStrategy {
    /// Points, then head-to-head points, goal difference and goals scored,
    /// then overall goal difference and goals scored.
    DirectComparison,
    /// Points, then head-to-head points, goal difference and away goals, then
    /// overall goal difference and goals scored.
    DirectComparisonWithGoalsAway,
    /// Points, overall goal difference, goals scored with a head-to-head
    /// fallback (points, goal difference, goals scored and away goals), then
    /// overall away goals.
    GoalsDifference,
    /// Points, overall goal difference, then overall away goals.
    GoalsAway,
    /// UEFA Euro 2024 group stage; the same tree as
    /// [`DirectComparison`](Self::DirectComparison).
    Euro2024,
    /// Spanish Primera División; the same tree as
    /// [`DirectComparison`](Self::DirectComparison).
    PrimeraDivision,
    /// German Bundesliga; the same tree as
    /// [`GoalsDifference`](Self::GoalsDifference).
    Bundesliga,
    /// The supported part of the UEFA Champions League league phase.
    ChampionsLeagueLeaguePhase,
}

impl RankingStrategy {
    /// Builds a fresh [`Ranking`] for this strategy.
    pub fn ranking(self) -> Ranking {
        match self {
            Self::DirectComparison | Self::Euro2024 | Self::PrimeraDivision => {
                Ranking::direct_comparison()
            }
            Self::DirectComparisonWithGoalsAway => Ranking::direct_comparison_with_goals_away(),
            Self::GoalsDifference | Self::Bundesliga => Ranking::goals_difference(),
            Self::GoalsAway => Ranking::goals_away(),
            Self::ChampionsLeagueLeaguePhase => Ranking::champions_league_league_phase(),
        }
    }
}

impl FromStr for RankingStrategy {
    type Err = RankingParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "direct_comparison" | "directcomparison" => Ok(Self::DirectComparison),
            "direct_comparison_with_goals_away" | "directcomparisonwithgoalsaway" => {
                Ok(Self::DirectComparisonWithGoalsAway)
            }
            "goals_difference" | "goalsdifference" => Ok(Self::GoalsDifference),
            "goals_away" | "goalsaway" => Ok(Self::GoalsAway),
            "euro_2024" | "euro2024" => Ok(Self::Euro2024),
            "primera_division" | "primeradivision" => Ok(Self::PrimeraDivision),
            "bundesliga" => Ok(Self::Bundesliga),
            "champions_league_league_phase"
            | "championsleagueleaguephase"
            | "champions_league"
            | "championsleague" => Ok(Self::ChampionsLeagueLeaguePhase),
            _ => Err(RankingParseError::new(
                format!("unknown ranking strategy \"{value}\""),
                0,
            )),
        }
    }
}

impl fmt::Display for RankingStrategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::DirectComparison => "DIRECT_COMPARISON",
            Self::DirectComparisonWithGoalsAway => "DIRECT_COMPARISON_WITH_GOALS_AWAY",
            Self::GoalsDifference => "GOALS_DIFFERENCE",
            Self::GoalsAway => "GOALS_AWAY",
            Self::Euro2024 => "EURO_2024",
            Self::PrimeraDivision => "PRIMERA_DIVISION",
            Self::Bundesliga => "BUNDESLIGA",
            Self::ChampionsLeagueLeaguePhase => "CHAMPIONS_LEAGUE_LEAGUE_PHASE",
        };
        f.write_str(name)
    }
}

/// Error produced when a ranking strategy string cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankingParseError {
    message: String,
    position: usize,
}

impl RankingParseError {
    fn new(message: impl Into<String>, position: usize) -> Self {
        Self {
            message: message.into(),
            position,
        }
    }

    /// Byte position in the compacted strategy string where parsing failed.
    pub fn position(&self) -> usize {
        self.position
    }
}

impl fmt::Display for RankingParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at position {})", self.message, self.position)
    }
}

impl Error for RankingParseError {}

struct StrategyParser<'a> {
    input: &'a [u8],
    position: usize,
}

impl<'a> StrategyParser<'a> {
    fn parse_strategy(&mut self) -> Result<Ranking, RankingParseError> {
        let mut ranking = self.parse_term()?;

        if self.consume(b',') {
            let successor = self.parse_strategy()?;
            ranking.successor = Some(Box::new(successor));
        }

        Ok(ranking)
    }

    fn parse_term(&mut self) -> Result<Ranking, RankingParseError> {
        let start = self.position;
        while self.peek().is_some_and(|byte| byte.is_ascii_alphabetic()) {
            self.position += 1;
        }

        if self.position == start {
            return Err(RankingParseError::new(
                "expected a criterion name",
                self.position,
            ));
        }

        let name = std::str::from_utf8(&self.input[start..self.position])
            .expect("parser only consumes ASCII alphabetic bytes");
        let criterion = Criterion::from_name(name).ok_or_else(|| {
            RankingParseError::new(format!("unknown criterion \"{name}\""), start)
        })?;

        let mut ranking = Ranking::new(criterion);

        if self.consume(b'(') {
            let child = self.parse_strategy()?;
            self.expect(b')')?;
            ranking.child = Some(Box::new(child));
        }

        Ok(ranking)
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.position).copied()
    }

    fn consume(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: u8) -> Result<(), RankingParseError> {
        if self.consume(expected) {
            Ok(())
        } else {
            Err(RankingParseError::new(
                format!("expected '{}'", expected as char),
                self.position,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_criterion() {
        let ranking = Ranking::from_strategy("Points").unwrap();

        assert_eq!(ranking.criterion(), Criterion::Points);
        assert!(ranking.child().is_none());
        assert!(ranking.successor().is_none());
    }

    #[test]
    fn parses_successor_chain() {
        let ranking = Ranking::from_strategy("Points,GoalsDifference,GoalsFor").unwrap();

        assert_eq!(ranking.criterion(), Criterion::Points);
        let successor = ranking.successor().unwrap();
        assert_eq!(successor.criterion(), Criterion::GoalsDifference);
        let successor = successor.successor().unwrap();
        assert_eq!(successor.criterion(), Criterion::GoalsFor);
        assert!(successor.successor().is_none());
    }

    #[test]
    fn parses_child_chain() {
        let ranking = Ranking::from_strategy(
            "Points(Points,GoalsDifference,GoalsFor),GoalsDifference,GoalsFor",
        )
        .unwrap();

        assert_eq!(ranking.criterion(), Criterion::Points);

        let child = ranking.child().unwrap();
        assert_eq!(child.criterion(), Criterion::Points);
        assert_eq!(
            child.successor().unwrap().criterion(),
            Criterion::GoalsDifference
        );

        assert_eq!(
            ranking.successor().unwrap().criterion(),
            Criterion::GoalsDifference
        );
    }

    #[test]
    fn can_be_parsed_with_from_str() {
        let ranking: Ranking = "Points,GoalsFor".parse().unwrap();

        assert_eq!(ranking.criterion(), Criterion::Points);
        assert_eq!(
            ranking.successor().unwrap().criterion(),
            Criterion::GoalsFor
        );
    }

    #[test]
    fn ignores_spaces() {
        let ranking =
            Ranking::from_strategy(" Points ( Points, GoalsDifference ), GoalsFor ").unwrap();

        assert_eq!(ranking.criterion(), Criterion::Points);
        assert_eq!(ranking.child().unwrap().criterion(), Criterion::Points);
        assert_eq!(
            ranking.successor().unwrap().criterion(),
            Criterion::GoalsFor
        );
    }

    #[test]
    fn rejects_unknown_criteria() {
        let error = Ranking::from_strategy("Magic").unwrap_err();

        assert!(error.to_string().contains("unknown criterion"));
    }

    #[test]
    fn rejects_missing_closing_parenthesis() {
        let error = Ranking::from_strategy("Points(Points,GoalsFor").unwrap_err();

        assert!(error.to_string().contains("expected ')'"));
    }

    #[test]
    fn parses_win_criteria() {
        let ranking = Ranking::from_strategy("Points,Wins,AwayWins").unwrap();

        assert_eq!(ranking.criterion(), Criterion::Points);
        assert_eq!(ranking.successor().unwrap().criterion(), Criterion::Wins);
        assert_eq!(
            ranking
                .successor()
                .unwrap()
                .successor()
                .unwrap()
                .criterion(),
            Criterion::AwayWins
        );
    }

    #[test]
    fn accepts_fair_play_as_an_alias_for_tiebreak() {
        let fair_play = Ranking::from_strategy("Points,FairPlay").unwrap();
        let tiebreak = Ranking::from_strategy("Points,Tiebreak").unwrap();
        assert_eq!(fair_play, tiebreak);
        assert_eq!(
            fair_play.successor().unwrap().criterion(),
            Criterion::Tiebreak
        );
    }

    #[test]
    fn points_only_projection_stops_at_the_first_goal_criterion() {
        let ranking = Ranking::from_strategy("Points,GoalsDifference,Wins").unwrap();
        let projected = ranking.points_only_projection().unwrap();

        assert_eq!(projected.criterion(), Criterion::Points);
        assert!(projected.successor().is_none());

        let ranking = Ranking::from_strategy("Points,Wins,AwayWins").unwrap();
        let projected = ranking.points_only_projection().unwrap();
        assert_eq!(
            projected.linear_criteria().unwrap(),
            vec![Criterion::Points, Criterion::Wins, Criterion::AwayWins]
        );
    }

    #[test]
    fn points_only_projection_truncates_direct_comparison_children() {
        let ranking =
            Ranking::from_strategy("Points(Points,GoalsDifference),GoalsDifference").unwrap();
        let projected = ranking.points_only_projection().unwrap();

        assert_eq!(projected.criterion(), Criterion::Points);
        let child = projected.child().expect("the points child is modelled");
        assert_eq!(child.criterion(), Criterion::Points);
        assert!(child.successor().is_none());
        assert!(
            projected.successor().is_none(),
            "the parent successor must not run before the child's goal criteria"
        );
    }

    #[test]
    fn points_only_projection_returns_none_when_goals_come_first() {
        assert!(
            Ranking::from_strategy("GoalsDifference,Points")
                .unwrap()
                .points_only_projection()
                .is_none()
        );
    }

    #[test]
    fn named_strategies_map_to_the_expected_trees() {
        assert_eq!(
            RankingStrategy::Euro2024.ranking(),
            Ranking::direct_comparison()
        );
        assert_eq!(
            RankingStrategy::PrimeraDivision.ranking(),
            Ranking::direct_comparison()
        );
        assert_eq!(
            RankingStrategy::Bundesliga.ranking(),
            Ranking::goals_difference()
        );
        assert_eq!(
            RankingStrategy::ChampionsLeagueLeaguePhase.ranking(),
            Ranking::champions_league_league_phase()
        );
        assert_eq!(
            "CHAMPIONS_LEAGUE_LEAGUE_PHASE"
                .parse::<RankingStrategy>()
                .unwrap()
                .ranking(),
            Ranking::champions_league_league_phase()
        );
    }

    #[test]
    fn criterion_stats_map_every_criterion() {
        use crate::team::Team;

        let mut table = Table::new(Ranking::goals_difference());
        let a: crate::team::SharedTeam = Team::new("A", "Team A").into();
        let b: crate::team::SharedTeam = Team::new("B", "Team B").into();
        table.add_team(a.clone());
        table.add_team(b.clone());
        table.refresh(&[Match::played(None, a, b, 2, 1)]);
        let row = table.row_by_id("A").unwrap();
        let stats = CriterionStats::from_row(row, true);

        assert_eq!(
            stats.value(Criterion::Points),
            Some(i64::from(row.total_points()))
        );
        assert_eq!(stats.value(Criterion::Wins), Some(i64::from(row.won())));
        assert_eq!(
            stats.value(Criterion::AwayWins),
            Some(i64::from(row.wins_away()))
        );
        assert_eq!(
            stats.value(Criterion::Tiebreak),
            Some(i64::from(row.tiebreak()))
        );
        assert_eq!(
            stats.value(Criterion::GoalsDifference),
            Some(i64::from(row.goals_difference()))
        );
        assert_eq!(
            stats.value(Criterion::GoalsFor),
            Some(i64::from(row.goals_for()))
        );
        assert_eq!(
            stats.value(Criterion::GoalsAway),
            Some(i64::from(row.goals_away()))
        );

        let pending = CriterionStats::from_row(row, false);
        assert_eq!(
            pending.value(Criterion::Points),
            Some(i64::from(row.total_points()))
        );
        assert_eq!(pending.value(Criterion::GoalsDifference), None);
        assert_eq!(pending.value(Criterion::GoalsFor), None);
        assert_eq!(pending.value(Criterion::GoalsAway), None);

        assert_eq!(
            stats.points_value(Criterion::Points),
            Some(i64::from(row.total_points()))
        );
        assert_eq!(stats.points_value(Criterion::GoalsDifference), None);
    }
}
