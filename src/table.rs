//! League/group tables and their rows.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt;

use crate::fixture::Match;
use crate::qualification::{ExactError, ExactOptions, QualificationRules, TeamQualification};
use crate::ranking::Ranking;
use crate::team::{SharedTeam, Team};

/// A single row in a table.
///
/// Rows are recalculated by [`Table::refresh`]. The Java reference
/// implementation exposes the same statistics with slightly shorter names:
/// `Pld`, `W`, `D`, `L`, `GF`, `GA`, `GD`, `GW`, `Pts`. Away wins are an
/// additional statistic used by the Champions League league-phase ranking.
#[derive(Debug, Clone)]
pub struct TableRow {
    team: SharedTeam,
    position: usize,
    rank: usize,
    played: u32,
    won: u32,
    drawn: u32,
    lost: u32,
    goals_for: u32,
    goals_against: u32,
    goals_difference: i32,
    goals_away: u32,
    wins_away: u32,
    points: u32,
    /// A manually entered tie-breaker value. Higher is better.
    ///
    /// This can represent conduct deductions (FIFA publishes negative values
    /// such as `-5`), an inverted FIFA ranking, a seed, or any other ordered
    /// value a competition wants to apply after calculated criteria.
    tiebreak: i32,
}

impl TableRow {
    fn new(team: SharedTeam) -> Self {
        Self {
            team,
            position: 0,
            rank: 0,
            played: 0,
            won: 0,
            drawn: 0,
            lost: 0,
            goals_for: 0,
            goals_against: 0,
            goals_difference: 0,
            goals_away: 0,
            wins_away: 0,
            points: 0,
            tiebreak: 0,
        }
    }

    fn refresh(&mut self, matches: &[Match]) {
        self.position = 0;
        self.rank = 0;
        self.played = 0;
        self.won = 0;
        self.drawn = 0;
        self.lost = 0;
        self.goals_for = 0;
        self.goals_against = 0;
        self.goals_difference = 0;
        self.goals_away = 0;
        self.wins_away = 0;
        self.points = 0;

        for fixture in matches {
            let Some((home_score, guest_score)) = fixture.score() else {
                continue;
            };

            let is_home = fixture.home_team().id() == self.team.id();
            let is_guest = fixture.guest_team().id() == self.team.id();

            if !is_home && !is_guest {
                continue;
            }

            self.played += 1;

            if is_home {
                self.goals_for += home_score as u32;
                self.goals_against += guest_score as u32;

                match home_score.cmp(&guest_score) {
                    Ordering::Greater => {
                        self.won += 1;
                        self.points += 3;
                    }
                    Ordering::Equal => {
                        self.drawn += 1;
                        self.points += 1;
                    }
                    Ordering::Less => {
                        self.lost += 1;
                    }
                }
            } else {
                self.goals_for += guest_score as u32;
                self.goals_against += home_score as u32;
                self.goals_away += guest_score as u32;

                match guest_score.cmp(&home_score) {
                    Ordering::Greater => {
                        self.won += 1;
                        self.wins_away += 1;
                        self.points += 3;
                    }
                    Ordering::Equal => {
                        self.drawn += 1;
                        self.points += 1;
                    }
                    Ordering::Less => {
                        self.lost += 1;
                    }
                }
            }
        }

        self.goals_difference = self.goals_for as i32 - self.goals_against as i32;
    }

    /// The team this row belongs to.
    pub fn team(&self) -> &Team {
        self.team.as_ref()
    }

    /// The shared team reference used internally.
    pub fn team_shared(&self) -> &SharedTeam {
        &self.team
    }

    /// The ordinal position in the table (`1..=n`).
    ///
    /// Unlike [`rank`](TableRow::rank), which can be shared by teams with
    /// equal records (e.g. `1, 1, 3`), positions are always unique. This is
    /// the value used for qualification zones.
    ///
    /// Ties that the ranking cannot break are ordered by team ID. If a
    /// competition uses a playoff for unresolved ties, model it explicitly
    /// rather than relying on this order.
    pub fn position(&self) -> usize {
        self.position
    }

    /// The current rank. Teams with mathematically equal records share a rank,
    /// e.g. `1, 1, 3`.
    pub fn rank(&self) -> usize {
        self.rank
    }

    /// Matches played.
    pub fn played(&self) -> u32 {
        self.played
    }

    /// Matches won.
    pub fn won(&self) -> u32 {
        self.won
    }

    /// Matches won away from home.
    pub fn wins_away(&self) -> u32 {
        self.wins_away
    }

    /// Matches drawn.
    pub fn drawn(&self) -> u32 {
        self.drawn
    }

    /// Matches lost.
    pub fn lost(&self) -> u32 {
        self.lost
    }

    /// Goals scored.
    pub fn goals_for(&self) -> u32 {
        self.goals_for
    }

    /// Goals conceded.
    pub fn goals_against(&self) -> u32 {
        self.goals_against
    }

    /// Goal difference (`goals_for - goals_against`).
    pub fn goals_difference(&self) -> i32 {
        self.goals_difference
    }

    /// Goals scored in away matches.
    pub fn goals_away(&self) -> u32 {
        self.goals_away
    }

    /// Points, using the usual 3-1-0 scheme.
    pub fn points(&self) -> u32 {
        self.points
    }

    /// The manually entered tie-breaker value for this team.
    ///
    /// Higher is better. The value is preserved when the table is refreshed,
    /// so it survives result edits and exact-search scenarios.
    pub fn tiebreak(&self) -> i32 {
        self.tiebreak
    }
}

/// A table of teams ranked by a [`Ranking`].
///
/// Add teams and matches, then call [`refresh`](Table::refresh) (or
/// [`render`](Table::render), which refreshes automatically) to calculate the
/// statistics and ranks.
#[derive(Debug, Clone)]
pub struct Table {
    rows: Vec<TableRow>,
    matches: Vec<Match>,
    ranking: Ranking,
}

impl Table {
    /// Creates an empty table with the given ranking strategy.
    pub fn new(ranking: Ranking) -> Self {
        Self {
            rows: Vec::new(),
            matches: Vec::new(),
            ranking,
        }
    }

    /// Creates a table from teams and matches and immediately calculates it.
    pub fn from_parts(
        teams: impl IntoIterator<Item = SharedTeam>,
        matches: impl IntoIterator<Item = Match>,
        ranking: Ranking,
    ) -> Result<Self, TableError> {
        let mut table = Self::new(ranking);

        for team in teams {
            table.add_team(team);
        }

        for fixture in matches {
            table.add_match(fixture)?;
        }

        table.refresh();
        Ok(table)
    }

    /// The ranking strategy used by this table.
    pub fn ranking(&self) -> &Ranking {
        &self.ranking
    }

    /// Adds a team. Duplicate IDs are ignored.
    pub fn add_team(&mut self, team: SharedTeam) {
        if self.rows.iter().all(|row| row.team.id() != team.id()) {
            self.rows.push(TableRow::new(team));
        }
    }

    /// Adds a match. Both teams must already be present in the table.
    pub fn add_match(&mut self, fixture: Match) -> Result<(), TableError> {
        if !self.contains_team(fixture.home_team()) {
            return Err(TableError::HomeTeamNotFound(
                fixture.home_team().id().to_owned(),
            ));
        }
        if !self.contains_team(fixture.guest_team()) {
            return Err(TableError::GuestTeamNotFound(
                fixture.guest_team().id().to_owned(),
            ));
        }

        self.matches.push(fixture);
        Ok(())
    }

    /// Overwrites the score of a match by index. Used by the exact scenario
    /// search.
    pub(crate) fn assign_match_score(&mut self, index: usize, home: u8, guest: u8) {
        if let Some(fixture) = self.matches.get_mut(index) {
            fixture.assign_score(home, guest);
        }
    }

    /// Sets or clears the score of the match at `index`, without refreshing.
    pub(crate) fn set_match_score(&mut self, index: usize, score: Option<(u8, u8)>) {
        if let Some(fixture) = self.matches.get_mut(index) {
            match score {
                Some((home, guest)) => fixture.set_score(home, guest),
                None => fixture.clear_score(),
            }
        }
    }

    /// Whether a team with the same ID is part of this table.
    pub fn contains_team(&self, team: &Team) -> bool {
        self.rows.iter().any(|row| row.team.id() == team.id())
    }

    /// Looks up a row by team.
    pub fn row(&self, team: &Team) -> Option<&TableRow> {
        self.row_by_id(team.id())
    }

    /// Looks up a row by team ID.
    pub fn row_by_id(&self, team_id: &str) -> Option<&TableRow> {
        self.rows.iter().find(|row| row.team.id() == team_id)
    }

    /// Sets a team's manual tie-breaker value and re-sorts the table.
    ///
    /// Higher values rank ahead. Use negative values for conduct deductions
    /// (for example `-5`) or for an inverted ranking/seed.
    pub fn set_tiebreak(&mut self, team_id: &str, value: i32) -> Result<(), TableError> {
        let row = self
            .rows
            .iter_mut()
            .find(|row| row.team.id() == team_id)
            .ok_or_else(|| TableError::TeamNotFound(team_id.to_owned()))?;
        row.tiebreak = value;
        self.refresh();
        Ok(())
    }

    /// The rows in their current order.
    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }

    /// The matches used to calculate the table.
    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    /// Recalculates all statistics and ranks.
    pub fn refresh(&mut self) {
        for row in &mut self.rows {
            row.refresh(&self.matches);
        }

        let sorted_rows = {
            let rows = &self.rows;
            let matches = &self.matches;
            let ranking = &self.ranking;

            let mut order: Vec<usize> = (0..rows.len()).collect();
            order.sort_by(|&left, &right| {
                ranking
                    .compare_rows(rows, matches, &rows[left], &rows[right])
                    .then_with(|| rows[left].team.id().cmp(rows[right].team.id()))
            });

            order
                .into_iter()
                .map(|index| rows[index].clone())
                .collect::<Vec<_>>()
        };
        self.rows = sorted_rows;

        let ranks = {
            let rows = &self.rows;
            let matches = &self.matches;
            let ranking = &self.ranking;

            let mut ranks = vec![0usize; rows.len()];
            let mut current_rank = 0usize;
            let mut next_rank = 0usize;

            for index in 0..rows.len() {
                next_rank += 1;

                let equal_to_previous = index > 0
                    && ranking.compare_rows(rows, matches, &rows[index - 1], &rows[index])
                        == Ordering::Equal;

                if !equal_to_previous {
                    current_rank = next_rank;
                }

                ranks[index] = current_rank;
            }

            ranks
        };

        for (index, (row, rank)) in self.rows.iter_mut().zip(ranks).enumerate() {
            row.position = index + 1;
            row.rank = rank;
        }
    }

    /// Refreshes the table and returns it as a printable string.
    pub fn render(&mut self) -> String {
        self.refresh();
        self.to_string()
    }

    /// Refreshes the table and returns qualification status using the default
    /// [`crate::QualificationModel::ExactPoints`] model.
    ///
    /// See [`QualificationRules::qualify_table`] for the model.
    pub fn qualify(&mut self, rules: &QualificationRules) -> Vec<TeamQualification> {
        self.refresh();
        rules.qualify_table(self)
    }

    /// Refreshes the table and returns exact qualification status by
    /// enumerating the remaining matches within the configured limits.
    pub fn qualify_exact(
        &mut self,
        rules: &QualificationRules,
        options: ExactOptions,
    ) -> Result<Vec<TeamQualification>, ExactError> {
        self.refresh();
        rules.qualify_table_exact(self, options)
    }

    /// Refreshes the table and renders it with a qualification-zone column.
    pub fn render_with_qualification(&mut self, rules: &QualificationRules) -> String {
        rules.render_table(self)
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let team_width = self
            .rows
            .iter()
            .map(|row| row.team.name().chars().count())
            .max()
            .unwrap_or(4)
            .max(12);

        writeln!(
            f,
            "Pos  {:<team_width$}  Pld    W    D    L   GF   GA   GD   GW  Pts",
            "Team"
        )?;
        writeln!(
            f,
            "---  {}  ---  ---  ---  ---  ---  ---  ---  ---  ---",
            "-".repeat(team_width)
        )?;

        for row in &self.rows {
            writeln!(
                f,
                "{:>3}  {:<team_width$}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}  {:>3}",
                row.position,
                row.team.name(),
                row.played,
                row.won,
                row.drawn,
                row.lost,
                row.goals_for,
                row.goals_against,
                row.goals_difference,
                row.goals_away,
                row.points,
            )?;
        }

        Ok(())
    }
}

/// Error returned when a match refers to a team that is not in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// The home team of a match is not registered in the table.
    HomeTeamNotFound(String),
    /// The away team of a match is not registered in the table.
    GuestTeamNotFound(String),
    /// No fixture between the two teams exists.
    MatchNotFound {
        /// The requested home team.
        home: String,
        /// The requested away team.
        guest: String,
    },
    /// A team is not registered in the table.
    TeamNotFound(String),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HomeTeamNotFound(team_id) => {
                write!(f, "home team \"{team_id}\" is not in the table")
            }
            Self::GuestTeamNotFound(team_id) => {
                write!(f, "guest team \"{team_id}\" is not in the table")
            }
            Self::MatchNotFound { home, guest } => {
                write!(f, "no fixture between \"{home}\" and \"{guest}\"")
            }
            Self::TeamNotFound(team_id) => write!(f, "team \"{team_id}\" is not in the table"),
        }
    }
}

impl Error for TableError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ranking::Ranking;
    use std::sync::Arc;

    fn team(id: &str) -> SharedTeam {
        Arc::new(Team::new(id, id))
    }

    #[test]
    fn calculates_basic_statistics() {
        let a = team("A");
        let b = team("B");

        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());
        table.add_team(b.clone());
        table
            .add_match(Match::played(None, a.clone(), b.clone(), 2, 1))
            .unwrap();
        table.refresh();

        let row_a = table.row_by_id("A").unwrap();
        let row_b = table.row_by_id("B").unwrap();

        assert_eq!(row_a.played(), 1);
        assert_eq!(row_a.won(), 1);
        assert_eq!(row_a.goals_for(), 2);
        assert_eq!(row_a.goals_against(), 1);
        assert_eq!(row_a.goals_difference(), 1);
        assert_eq!(row_a.points(), 3);

        assert_eq!(row_b.played(), 1);
        assert_eq!(row_b.lost(), 1);
        assert_eq!(row_b.goals_for(), 1);
        assert_eq!(row_b.goals_against(), 2);
        assert_eq!(row_b.goals_difference(), -1);
        assert_eq!(row_b.points(), 0);

        assert_eq!(row_a.rank(), 1);
        assert_eq!(row_b.rank(), 2);
    }

    #[test]
    fn counts_away_wins() {
        let a = team("A");
        let b = team("B");

        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());
        table.add_team(b.clone());
        table
            .add_match(Match::played(None, a.clone(), b.clone(), 0, 1))
            .unwrap();
        table
            .add_match(Match::played(None, b.clone(), a.clone(), 2, 1))
            .unwrap();
        table.refresh();

        assert_eq!(table.row_by_id("A").unwrap().wins_away(), 0);
        assert_eq!(table.row_by_id("B").unwrap().wins_away(), 1);
        assert_eq!(table.row_by_id("B").unwrap().won(), 2);
    }

    #[test]
    fn champions_league_league_phase_uses_wins_after_away_goals() {
        let a = team("A");
        let b = team("B");
        let c = team("C");
        let d = team("D");

        let mut table = Table::new(Ranking::champions_league_league_phase());
        for team in [a.clone(), b.clone(), c.clone(), d.clone()] {
            table.add_team(team);
        }

        for (home, guest, home_score, guest_score) in [
            (a.clone(), c.clone(), 2, 0),
            (d.clone(), a.clone(), 0, 1),
            (a.clone(), d.clone(), 0, 1),
            (c.clone(), a.clone(), 1, 0),
            (b.clone(), c.clone(), 1, 0),
            (d.clone(), b.clone(), 0, 0),
            (b.clone(), d.clone(), 1, 1),
            (c.clone(), b.clone(), 1, 1),
        ] {
            table
                .add_match(Match::played(None, home, guest, home_score, guest_score))
                .unwrap();
        }
        table.refresh();

        let row_a = table.row_by_id("A").unwrap();
        let row_b = table.row_by_id("B").unwrap();

        assert_eq!(row_a.points(), row_b.points());
        assert_eq!(row_a.goals_difference(), row_b.goals_difference());
        assert_eq!(row_a.goals_for(), row_b.goals_for());
        assert_eq!(row_a.goals_away(), row_b.goals_away());
        assert!(row_a.won() > row_b.won());
        assert!(
            row_a.rank() < row_b.rank(),
            "the team with more wins must rank higher once the earlier criteria are equal"
        );
    }

    #[test]
    fn direct_comparison_beats_overall_goal_difference() {
        let a = team("A");
        let b = team("B");
        let c = team("C");
        let d = team("D");

        let matches = vec![
            // A beats B twice: head-to-head is clearly A's.
            Match::played(None, a.clone(), b.clone(), 1, 0),
            Match::played(None, b.clone(), a.clone(), 0, 1),
            // B gets 9 points and a huge goal difference from C and D.
            Match::played(None, b.clone(), c.clone(), 5, 0),
            Match::played(None, c.clone(), b.clone(), 0, 5),
            Match::played(None, b.clone(), d.clone(), 5, 0),
            Match::played(None, d.clone(), b.clone(), 1, 0),
            // A only gets 3 points from C and loses twice to D.
            Match::played(None, a.clone(), c.clone(), 1, 0),
            Match::played(None, c.clone(), a.clone(), 1, 0),
            Match::played(None, a.clone(), d.clone(), 0, 3),
            Match::played(None, d.clone(), a.clone(), 3, 0),
            // C and D split their matches.
            Match::played(None, c.clone(), d.clone(), 1, 0),
            Match::played(None, d.clone(), c.clone(), 1, 0),
        ];

        let mut table = Table::new(Ranking::direct_comparison());
        for team in [a, b, c, d] {
            table.add_team(team);
        }
        for fixture in matches {
            table.add_match(fixture).unwrap();
        }
        table.refresh();

        let row_a = table.row_by_id("A").unwrap();
        let row_b = table.row_by_id("B").unwrap();

        assert_eq!(row_a.points(), 9);
        assert_eq!(row_b.points(), 9);
        assert!(row_b.goals_difference() > row_a.goals_difference());
        assert!(
            row_a.rank() < row_b.rank(),
            "A must win the direct comparison against B"
        );
    }

    #[test]
    fn equal_rows_share_a_rank() {
        let a = team("A");
        let b = team("B");
        let c = team("C");

        let mut table = Table::new(Ranking::goals_difference());
        for team in [a.clone(), b.clone(), c.clone()] {
            table.add_team(team);
        }

        table
            .add_match(Match::played(None, a.clone(), b.clone(), 1, 1))
            .unwrap();
        table
            .add_match(Match::played(None, b, c.clone(), 1, 1))
            .unwrap();
        table.add_match(Match::played(None, c, a, 1, 1)).unwrap();
        table.refresh();

        assert!(table.rows().iter().all(|row| row.rank() == 1));

        let mut positions: Vec<_> = table.rows().iter().map(|row| row.position()).collect();
        positions.sort_unstable();
        assert_eq!(positions, vec![1, 2, 3]);
    }

    #[test]
    fn rejects_matches_with_unknown_teams() {
        let a = team("A");
        let b = team("B");

        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());

        let error = table
            .add_match(Match::played(None, a, b, 1, 0))
            .unwrap_err();

        assert_eq!(error, TableError::GuestTeamNotFound("B".to_owned()));
    }

    #[test]
    fn tiebreak_survives_refresh_and_orders_equal_teams() {
        let a = team("A");
        let b = team("B");
        let mut table =
            Table::new(Ranking::from_strategy("Points,Tiebreak").expect("valid strategy"));
        table.add_team(a.clone());
        table.add_team(b.clone());
        table
            .add_match(Match::played(None, a.clone(), b.clone(), 1, 1))
            .unwrap();

        table.set_tiebreak("A", -5).unwrap();
        assert_eq!(table.rows()[0].team().id(), "B");

        table.refresh();
        assert_eq!(table.row_by_id("A").unwrap().tiebreak(), -5);
        assert_eq!(table.rows()[0].team().id(), "B");

        table.set_tiebreak("A", 2).unwrap();
        assert_eq!(table.rows()[0].team().id(), "A");
    }
}
