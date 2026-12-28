//! Groups and leagues: a set of teams, their matches and the resulting table.
//!
//! The Java reference project calls this concept `Group`. It works equally
//! well for a tournament group and for a league.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use crate::fixture::Match;
use crate::qualification::{QualificationRules, TeamQualification};
use crate::ranking::Ranking;
use crate::table::{Table, TableError};
use crate::team::{SharedTeam, Team};

/// A group or league.
///
/// A group owns its team list and its matches. Its [`Table`] is a derived view
/// that is recalculated from those matches. Adding a match through
/// [`add_match`](Group::add_match) refreshes the table automatically.
#[derive(Debug, Clone)]
pub struct Group {
    id: String,
    name: String,
    teams: Vec<SharedTeam>,
    matches: Vec<Match>,
    table: Table,
}

impl Group {
    /// Creates an empty group/league with a ranking strategy.
    pub fn new(id: impl Into<String>, name: impl Into<String>, ranking: Ranking) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            teams: Vec::new(),
            matches: Vec::new(),
            table: Table::new(ranking),
        }
    }

    /// The unique group/league ID.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Adds a team and returns its shared handle.
    ///
    /// If a team with the same ID already exists, the existing team is
    /// returned and the name is left untouched.
    pub fn add_team<T>(&mut self, team: T) -> SharedTeam
    where
        T: Into<SharedTeam>,
    {
        let team = team.into();

        if let Some(existing) = self
            .teams
            .iter()
            .find(|existing| existing.id() == team.id())
        {
            return existing.clone();
        }

        self.teams.push(team.clone());
        self.table.add_team(team.clone());
        team
    }

    /// Looks up a team by ID and returns a shared handle.
    pub fn team_shared(&self, id: &str) -> Option<SharedTeam> {
        self.teams.iter().find(|team| team.id() == id).cloned()
    }

    /// Looks up a team by ID without cloning the shared handle.
    pub fn team(&self, id: &str) -> Option<&Team> {
        self.teams
            .iter()
            .find(|team| team.id() == id)
            .map(|team| team.as_ref())
    }

    /// All teams in insertion order.
    pub fn teams(&self) -> &[SharedTeam] {
        &self.teams
    }

    /// All matches in insertion order.
    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    /// The current table.
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// Recalculates the table.
    pub fn refresh(&mut self) {
        self.table.refresh(&self.matches);
    }

    /// Adds a match and refreshes the table.
    ///
    /// Both teams must already be part of the group.
    pub fn add_match(&mut self, fixture: Match) -> Result<(), TableError> {
        self.push_match(fixture)?;
        self.table.refresh(&self.matches);
        Ok(())
    }

    /// Sets or clears the result of a fixture and recalculates the table.
    ///
    /// The teams are identified by their stable IDs. The home and away order
    /// must match the scheduled fixture; pass `None` to mark it unplayed.
    pub fn set_result(
        &mut self,
        home_team_id: &str,
        away_team_id: &str,
        score: Option<(u8, u8)>,
    ) -> Result<(), TableError> {
        let index = self
            .matches
            .iter()
            .position(|fixture| {
                fixture.home_team().id() == home_team_id && fixture.away_team().id() == away_team_id
            })
            .ok_or_else(|| TableError::MatchNotFound {
                home: home_team_id.to_owned(),
                away: away_team_id.to_owned(),
            })?;

        match score {
            Some((home, away)) => self.matches[index].set_score(home, away),
            None => self.matches[index].clear_score(),
        }
        self.table.refresh(&self.matches);
        Ok(())
    }

    /// Clears the score and shoot-out of every match in the group and
    /// recalculates the table.
    pub fn clear_results(&mut self) {
        for fixture in &mut self.matches {
            fixture.clear_score();
            fixture.set_penalties(None);
        }
        self.table.refresh(&self.matches);
    }

    /// Sets a team's points offset and recalculates the table.
    ///
    /// The offset is added to points earned from matches; use negative values
    /// for deductions. It persists across result changes and refreshes.
    pub fn set_points_offset(&mut self, team_id: &str, offset: i32) -> Result<(), TableError> {
        self.table.set_points_offset(team_id, offset)?;
        self.table.refresh(&self.matches);
        Ok(())
    }

    /// Sets a team's manual tie-breaker value and recalculates the table.
    pub fn set_tiebreak(&mut self, team_id: &str, value: i32) -> Result<(), TableError> {
        self.table.set_tiebreak(team_id, value)?;
        self.table.refresh(&self.matches);
        Ok(())
    }

    /// Adds a match without recalculating the table. Useful for bulk
    /// operations such as cross-table parsing.
    fn push_match(&mut self, fixture: Match) -> Result<(), TableError> {
        if !self.table.contains_team(fixture.home_team()) {
            return Err(TableError::HomeTeamNotFound(
                fixture.home_team().id().to_owned(),
            ));
        }
        if !self.table.contains_team(fixture.away_team()) {
            return Err(TableError::AwayTeamNotFound(
                fixture.away_team().id().to_owned(),
            ));
        }

        self.matches.push(fixture);
        Ok(())
    }

    /// Parses a cross-table, i.e. one row per team with that team's home
    /// results against every other team.
    ///
    /// The format is the same as in the Java reference implementation:
    ///
    /// ```text
    /// Team A,---,3,0,2,1
    /// Team B,1,2,---,2,2
    /// Team C,0,1,2,3,---
    /// ```
    ///
    /// Each normal cell consists of two numbers: the home team's goals and
    /// the away team's goals. The diagonal is a dummy token such as `---`.
    /// Cross-tables do not contain dates, so the generated matches have no
    /// date.
    pub fn parse_cross_table(
        id: impl Into<String>,
        name: impl Into<String>,
        raw_data: &str,
        ranking: Ranking,
    ) -> Result<Self, CrossTableError> {
        let rows: Vec<(usize, &str)> = raw_data
            .lines()
            .enumerate()
            .map(|(index, line)| (index + 1, line.trim()))
            .filter(|(_, line)| !line.is_empty())
            .collect();

        if rows.is_empty() {
            return Err(CrossTableError::Empty);
        }

        let mut group = Self::new(id, name, ranking);

        // Determine teams from the first column.
        let mut seen_teams = HashSet::new();
        for &(line_number, line) in &rows {
            let team_name = line.split(',').next().unwrap_or("").trim();
            if team_name.is_empty() {
                return Err(CrossTableError::EmptyTeamName { line: line_number });
            }
            if !seen_teams.insert(team_name) {
                return Err(CrossTableError::DuplicateTeamName {
                    line: line_number,
                    team_name: team_name.to_owned(),
                });
            }
            group.add_team(Team::new(team_name, team_name));
        }

        let teams = group.teams.clone();
        let expected_tokens = teams.len() * 2;

        // Parse the match results.
        for (row_index, &(line_number, line)) in rows.iter().enumerate() {
            let tokens: Vec<&str> = line.split(',').map(str::trim).collect();
            if tokens.len() != expected_tokens {
                return Err(CrossTableError::InvalidColumnCount {
                    line: line_number,
                    expected: expected_tokens,
                    found: tokens.len(),
                });
            }

            let home_team = teams[row_index].clone();
            let mut token_index = 1;

            for (column_index, away_team) in teams.iter().enumerate() {
                if row_index == column_index {
                    // Dummy value such as "---"; no team plays itself.
                    token_index += 1;
                    continue;
                }

                let home_score = parse_score(tokens[token_index], line_number, token_index + 1)?;
                let away_score =
                    parse_score(tokens[token_index + 1], line_number, token_index + 2)?;
                token_index += 2;

                group.push_match(Match::played(
                    None,
                    home_team.clone(),
                    away_team.clone(),
                    home_score,
                    away_score,
                ))?;
            }
        }

        group.refresh();
        Ok(group)
    }

    /// Refreshes the table and returns the group name followed by the table.
    pub fn render(&mut self) -> String {
        self.render_with(GroupRenderOptions::default())
    }

    /// Refreshes the table and renders the group with optional teams and
    /// match list.
    pub fn render_with(&mut self, options: GroupRenderOptions) -> String {
        self.table.refresh(&self.matches);
        let mut output = String::new();

        output.push_str(&self.name);
        output.push_str("\n\n");

        if options.show_teams {
            for team in &self.teams {
                output.push_str(&format!("  {} ({})\n", team.name(), team.id()));
            }
            output.push('\n');
        }

        if options.show_matches {
            for fixture in &self.matches {
                match fixture.score() {
                    Some((home_score, away_score)) => {
                        output.push_str(&format!(
                            "  {:<16}  {:<12}  -  {:<12}  {:>2} : {:>2}\n",
                            fixture
                                .date()
                                .map(|date| date.to_string())
                                .unwrap_or_default(),
                            fixture.home_team().name(),
                            fixture.away_team().name(),
                            home_score,
                            away_score,
                        ));
                    }
                    None => {
                        output.push_str(&format!(
                            "  {:<16}  {:<12}  -  {:<12}\n",
                            fixture
                                .date()
                                .map(|date| date.to_string())
                                .unwrap_or_default(),
                            fixture.home_team().name(),
                            fixture.away_team().name(),
                        ));
                    }
                }
            }
            output.push('\n');
        }

        output.push_str(&self.table.to_string());
        output
    }

    /// Recalculates the table and returns qualification status using the
    /// group's selected ranking.
    ///
    /// See [`QualificationRules::qualify_table`] for the calculation.
    pub fn qualify(&mut self, rules: &QualificationRules) -> Vec<TeamQualification> {
        self.table.qualify(&self.matches, rules)
    }

    /// Recalculates the table and renders the group name followed by a table
    /// with a qualification-zone column.
    pub fn render_with_qualification(&mut self, rules: &QualificationRules) -> String {
        let mut output = String::new();
        output.push_str(&self.name);
        output.push_str("\n\n");
        output.push_str(&rules.render_table(&mut self.table, &self.matches));
        output
    }
}

impl fmt::Display for Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.name)?;
        writeln!(f)?;
        write!(f, "{}", self.table)
    }
}

/// Options for [`Group::render_with`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GroupRenderOptions {
    /// Show the team list before the table.
    pub show_teams: bool,
    /// Show all matches before the table.
    pub show_matches: bool,
}

fn parse_score(token: &str, line: usize, column: usize) -> Result<u8, CrossTableError> {
    token
        .parse::<u8>()
        .map_err(|_| CrossTableError::InvalidScore {
            line,
            column,
            value: token.to_owned(),
        })
}

/// Error returned while parsing a cross-table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrossTableError {
    /// The input contains no team rows.
    Empty,
    /// A row has an empty team name.
    EmptyTeamName {
        /// One-based line number in the input. Blank lines are counted.
        line: usize,
    },
    /// Two rows have the same team name.
    DuplicateTeamName {
        /// One-based line number of the repeated row in the input. Blank lines
        /// are counted.
        line: usize,
        /// The repeated team name.
        team_name: String,
    },
    /// A row does not have the expected number of columns.
    InvalidColumnCount {
        /// One-based line number in the input. Blank lines are counted.
        line: usize,
        /// Number of columns required for this table.
        expected: usize,
        /// Number of columns found in the row.
        found: usize,
    },
    /// A score cell is not a valid number.
    InvalidScore {
        /// One-based line number in the input. Blank lines are counted.
        line: usize,
        /// One-based comma-separated field number in the row.
        column: usize,
        /// The text that could not be parsed.
        value: String,
    },
    /// The table built from the cross-table data is invalid.
    Table(TableError),
}

impl fmt::Display for CrossTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("cross-table is empty"),
            Self::EmptyTeamName { line } => {
                write!(f, "line {line}: team name is empty")
            }
            Self::DuplicateTeamName { line, team_name } => {
                write!(f, "line {line}: duplicate team name \"{team_name}\"")
            }
            Self::InvalidColumnCount {
                line,
                expected,
                found,
            } => write!(f, "line {line}: expected {expected} columns, found {found}"),
            Self::InvalidScore {
                line,
                column,
                value,
            } => write!(
                f,
                "line {line}, column {column}: \"{value}\" is not a valid score"
            ),
            Self::Table(error) => error.fmt(f),
        }
    }
}

impl Error for CrossTableError {}

impl From<TableError> for CrossTableError {
    fn from(error: TableError) -> Self {
        Self::Table(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_results_marks_every_match_unplayed() {
        let mut group = Group::new("test", "Test", Ranking::goals_difference());
        let a = group.add_team(Team::new("A", "A"));
        let b = group.add_team(Team::new("B", "B"));
        group
            .add_match(Match::played(None, a, b, 2, 1).with_penalties(4, 3))
            .unwrap();

        group.clear_results();

        assert!(group.matches().iter().all(|fixture| !fixture.is_played()));
        assert!(
            group
                .matches()
                .iter()
                .all(|fixture| fixture.penalties().is_none())
        );
        assert_eq!(group.table().rows()[0].played(), 0);
    }

    #[test]
    fn parses_a_small_cross_table() {
        let raw_data = "\
            Team A,---,3,0,2,1\n\
            Team B,1,2,---,2,2\n\
            Team C,0,1,2,3,---";

        let group =
            Group::parse_cross_table("test", "Test group", raw_data, Ranking::direct_comparison())
                .unwrap();

        assert_eq!(group.teams().len(), 3);
        assert_eq!(group.matches().len(), 6);

        let table = group.table();
        let row_a = table.row_by_id("Team A").unwrap();
        let row_b = table.row_by_id("Team B").unwrap();
        let row_c = table.row_by_id("Team C").unwrap();

        // A wins all four matches: 3-0 and 1-2 against B, 2-1 and 0-1 against C.
        assert_eq!(row_a.points(), 12);
        assert_eq!(row_a.goals_for(), 8);
        assert_eq!(row_a.goals_against(), 2);

        // B: two defeats against A, a draw and a win against C.
        assert_eq!(row_b.points(), 4);

        // C: two defeats against A, a draw and a defeat against B.
        assert_eq!(row_c.points(), 1);
    }

    #[test]
    fn rejects_malformed_cross_tables() {
        let raw_data = "Team A,---,3\nTeam B,1,2";
        let error =
            Group::parse_cross_table("broken", "Broken", raw_data, Ranking::direct_comparison())
                .unwrap_err();

        assert!(matches!(error, CrossTableError::InvalidColumnCount { .. }));
    }

    #[test]
    fn rejects_duplicate_team_rows_in_a_cross_table() {
        let raw_data = "Team A,---\nTeam A,---";
        let error =
            Group::parse_cross_table("broken", "Broken", raw_data, Ranking::direct_comparison())
                .unwrap_err();

        assert_eq!(
            error,
            CrossTableError::DuplicateTeamName {
                line: 2,
                team_name: "Team A".to_owned(),
            }
        );
    }

    #[test]
    fn cross_table_errors_count_blank_input_lines() {
        let raw_data = "\nTeam A,---\n\nTeam A,---";
        let error =
            Group::parse_cross_table("broken", "Broken", raw_data, Ranking::direct_comparison())
                .unwrap_err();

        assert_eq!(
            error,
            CrossTableError::DuplicateTeamName {
                line: 4,
                team_name: "Team A".to_owned(),
            }
        );
    }

    #[test]
    fn cross_table_invalid_score_reports_input_line_and_field() {
        let raw_data = "\nTeam A,---,2,x\nTeam B,1,2,---";
        let error =
            Group::parse_cross_table("broken", "Broken", raw_data, Ranking::direct_comparison())
                .unwrap_err();

        assert_eq!(
            error,
            CrossTableError::InvalidScore {
                line: 2,
                column: 4,
                value: "x".to_owned(),
            }
        );
    }

    #[test]
    fn rejects_matches_with_unknown_teams() {
        let mut group = Group::new("test", "Test", Ranking::goals_difference());
        let a = group.add_team(Team::new("A", "A"));
        let unknown = Team::new("B", "B").into();

        let error = group
            .add_match(Match::played(None, a, unknown, 1, 0))
            .unwrap_err();

        assert_eq!(error, TableError::AwayTeamNotFound("B".to_owned()));
    }

    #[test]
    fn set_points_offset_updates_table_and_survives_result_changes() {
        let mut group = Group::new("test", "Test", Ranking::goals_difference());
        let a = group.add_team(Team::new("A", "A"));
        let b = group.add_team(Team::new("B", "B"));
        group.add_match(Match::unplayed(None, a, b)).unwrap();

        group.set_points_offset("A", -3).unwrap();
        assert_eq!(group.table().row_by_id("A").unwrap().total_points(), -3);

        group.set_result("A", "B", Some((2, 0))).unwrap();
        let row_a = group.table().row_by_id("A").unwrap();
        assert_eq!(row_a.points(), 3);
        assert_eq!(row_a.total_points(), 0);
        assert_eq!(row_a.points_offset(), -3);

        group.clear_results();
        assert_eq!(group.table().row_by_id("A").unwrap().total_points(), -3);

        group.set_points_offset("A", 0).unwrap();
        assert_eq!(group.table().row_by_id("A").unwrap().total_points(), 0);
        assert_eq!(
            group.set_points_offset("C", -3).unwrap_err(),
            TableError::TeamNotFound("C".to_owned())
        );
    }

    #[test]
    fn set_result_updates_the_score_and_the_table() {
        let mut group = Group::new("test", "Test", Ranking::goals_difference());
        let a = group.add_team(Team::new("A", "A"));
        let b = group.add_team(Team::new("B", "B"));
        group.add_match(Match::unplayed(None, a, b)).unwrap();

        group.set_result("A", "B", Some((2, 1))).unwrap();
        assert_eq!(group.matches()[0].score(), Some((2, 1)));
        assert_eq!(group.table().row_by_id("A").unwrap().points(), 3);

        group.set_result("A", "B", None).unwrap();
        assert_eq!(group.matches()[0].score(), None);
        assert_eq!(group.table().row_by_id("A").unwrap().points(), 0);

        assert!(matches!(
            group.set_result("A", "C", Some((1, 0))),
            Err(TableError::MatchNotFound { .. })
        ));
    }
}
