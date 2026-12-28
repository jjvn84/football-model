//! League/group tables and their rows.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt;

use crate::fixture::{Match, Side};
use crate::qualification::{QualificationRules, TeamQualification};
use crate::ranking::{Ranking, group_tied_rows};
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
    /// An adjustment added to the points earned from matches. Negative values
    /// represent disciplinary or other external deductions.
    points_offset: i32,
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
            points_offset: 0,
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
            let Some((home_score, away_score)) = fixture.score() else {
                continue;
            };

            let side = if fixture.home_team().id() == self.team.id() {
                Side::Home
            } else if fixture.away_team().id() == self.team.id() {
                Side::Away
            } else {
                continue;
            };

            self.played += 1;

            let (goals_for, goals_against) = side.orient((home_score, away_score));
            self.goals_for += u32::from(goals_for);
            self.goals_against += u32::from(goals_against);

            if side == Side::Away {
                self.goals_away += u32::from(goals_for);
            }

            match goals_for.cmp(&goals_against) {
                Ordering::Greater => {
                    self.won += 1;
                    if side == Side::Away {
                        self.wins_away += 1;
                    }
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

    /// Points earned from matches, using the usual 3-1-0 scheme, excluding any
    /// [`points_offset`](Self::points_offset).
    pub fn points(&self) -> u32 {
        self.points
    }

    /// Total points after applying the team's
    /// [`points_offset`](Self::points_offset).
    ///
    /// This is the value used for ranking, rendering and qualification. The
    /// total can be negative when a deduction exceeds earned points.
    pub fn total_points(&self) -> i32 {
        self.points as i32 + self.points_offset
    }

    /// The adjustment added to points earned from matches.
    ///
    /// Negative values represent deductions, for example `-3` to start a team
    /// three points below zero. The offset persists across refreshes and is
    /// applied to overall standings and qualification calculations. It is not
    /// applied inside head-to-head sub-tables built for direct-comparison
    /// rankings.
    pub fn points_offset(&self) -> i32 {
        self.points_offset
    }

    /// The manually entered tie-breaker value for this team.
    ///
    /// Higher is better. The value is preserved when the table is refreshed,
    /// so it survives result edits and simulated outcome scenarios.
    pub fn tiebreak(&self) -> i32 {
        self.tiebreak
    }
}

/// A table of teams ranked by a [`Ranking`].
///
/// A table is a calculation over a roster of teams and a slice of matches; it
/// does not own the matches. Call [`refresh`](Table::refresh) (or
/// [`render`](Table::render), which refreshes automatically) with the matches
/// to calculate the statistics and ranks. [`Group`](crate::Group) owns the
/// matches and keeps its table refreshed for you.
#[derive(Debug, Clone)]
pub struct Table {
    rows: Vec<TableRow>,
    ranking: Ranking,
}

impl Table {
    /// Creates an empty table with the given ranking strategy.
    pub fn new(ranking: Ranking) -> Self {
        Self {
            rows: Vec::new(),
            ranking,
        }
    }

    /// Creates a table from teams and matches and immediately calculates it.
    ///
    /// The matches are only used for the initial calculation; the table does
    /// not store them. Pass the same slice to later [`refresh`](Table::refresh)
    /// calls.
    pub fn from_parts(
        teams: impl IntoIterator<Item = SharedTeam>,
        matches: &[Match],
        ranking: Ranking,
    ) -> Self {
        let mut table = Self::new(ranking);

        for team in teams {
            table.add_team(team);
        }

        table.refresh(matches);
        table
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

    /// Sets a team's points offset.
    ///
    /// The offset is added to points earned from matches; use negative values
    /// for deductions. It persists across refreshes and is reflected in
    /// [`TableRow::total_points`] and qualification calculations. Head-to-head
    /// sub-tables built for direct-comparison rankings do not inherit the
    /// offset. The table is not re-sorted until the next
    /// [`refresh`](Table::refresh).
    pub fn set_points_offset(&mut self, team_id: &str, offset: i32) -> Result<(), TableError> {
        let row = self
            .rows
            .iter_mut()
            .find(|row| row.team.id() == team_id)
            .ok_or_else(|| TableError::TeamNotFound(team_id.to_owned()))?;
        row.points_offset = offset;
        Ok(())
    }

    /// Sets a team's manual tie-breaker value.
    ///
    /// Higher values rank ahead. Use negative values for conduct deductions
    /// (for example `-5`) or for an inverted ranking/seed. The table is not
    /// re-sorted until the next [`refresh`](Table::refresh).
    pub fn set_tiebreak(&mut self, team_id: &str, value: i32) -> Result<(), TableError> {
        let row = self
            .rows
            .iter_mut()
            .find(|row| row.team.id() == team_id)
            .ok_or_else(|| TableError::TeamNotFound(team_id.to_owned()))?;
        row.tiebreak = value;
        Ok(())
    }

    /// The rows in their current order.
    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }

    /// Recalculates all statistics and ranks from `matches`.
    ///
    /// A match contributes to every row whose team is one of its participants.
    /// Matches where neither team is in the table have no effect. This lets a
    /// table represent a subset of a larger competition, such as a best-third
    /// table containing only the third-placed teams.
    pub fn refresh(&mut self, matches: &[Match]) {
        for row in &mut self.rows {
            row.refresh(matches);
        }

        let groups = group_tied_rows(
            &self.ranking,
            &self.rows,
            matches,
            (0..self.rows.len()).collect(),
        );

        let mut sorted = Vec::with_capacity(self.rows.len());
        let mut position = 1;
        for group in groups {
            let rank = position;
            for index in group {
                let mut row = self.rows[index].clone();
                row.position = position;
                row.rank = rank;
                sorted.push(row);
                position += 1;
            }
        }
        self.rows = sorted;
    }

    /// Refreshes the table from `matches` and returns it as a printable string.
    pub fn render(&mut self, matches: &[Match]) -> String {
        self.refresh(matches);
        self.to_string()
    }

    /// Refreshes the table and returns qualification status using the table's
    /// selected ranking.
    ///
    /// See [`QualificationRules::qualify_table`] for the calculation.
    pub fn qualify(
        &mut self,
        matches: &[Match],
        rules: &QualificationRules,
    ) -> Vec<TeamQualification> {
        self.refresh(matches);
        rules.qualify_table(self, matches)
    }

    /// Refreshes the table and renders it with a qualification-zone column.
    pub fn render_with_qualification(
        &mut self,
        matches: &[Match],
        rules: &QualificationRules,
    ) -> String {
        rules.render_table(self, matches)
    }
}

impl Table {
    fn team_width(&self) -> usize {
        self.rows
            .iter()
            .map(|row| row.team.name().chars().count())
            .max()
            .unwrap_or(4)
            .max(12)
    }

    fn write_header<W: fmt::Write>(
        out: &mut W,
        team_width: usize,
        zone_width: Option<usize>,
    ) -> fmt::Result {
        write!(
            out,
            "Pos  {:<team_width$}  Pld    W    D    L   GF   GA   GD   GW  Pts",
            "Team"
        )?;
        if let Some(zone_width) = zone_width {
            write!(out, "  {:<zone_width$}", "Zone")?;
        }
        writeln!(out)?;

        write!(
            out,
            "---  {}  ---  ---  ---  ---  ---  ---  ---  ---  ---",
            "-".repeat(team_width)
        )?;
        if let Some(zone_width) = zone_width {
            write!(out, "  {}", "-".repeat(zone_width))?;
        }
        writeln!(out)
    }

    fn write_row<W: fmt::Write>(
        out: &mut W,
        row: &TableRow,
        team_width: usize,
        zone: Option<(usize, &str)>,
    ) -> fmt::Result {
        write!(
            out,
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
            row.total_points(),
        )?;

        if let Some((zone_width, zone)) = zone {
            write!(out, "  {:<zone_width$}", zone)?;
        }

        writeln!(out)
    }

    fn write_table<W: fmt::Write>(
        &self,
        out: &mut W,
        zone_width: Option<usize>,
        mut zone_for: impl FnMut(&TableRow) -> String,
    ) -> fmt::Result {
        let team_width = self.team_width();
        Self::write_header(out, team_width, zone_width)?;

        for row in &self.rows {
            match zone_width {
                Some(zone_width) => {
                    let zone = zone_for(row);
                    Self::write_row(out, row, team_width, Some((zone_width, &zone)))?;
                }
                None => Self::write_row(out, row, team_width, None)?,
            }
        }

        Ok(())
    }

    /// Renders an already-refreshed table with an extra zone column.
    pub(crate) fn render_with_zone_column(
        &self,
        zone_width: usize,
        zone_for: impl FnMut(&TableRow) -> String,
    ) -> String {
        let mut output = String::new();
        self.write_table(&mut output, Some(zone_width), zone_for)
            .expect("writing to a String cannot fail");
        output
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_table(f, None, |_| String::new())
    }
}

/// Error returned when a match refers to a team that is not in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// The home team of a match is not registered in the table.
    HomeTeamNotFound(String),
    /// The away team of a match is not registered in the table.
    AwayTeamNotFound(String),
    /// No fixture between the two teams exists.
    MatchNotFound {
        /// The requested home team.
        home: String,
        /// The requested away team.
        away: String,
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
            Self::AwayTeamNotFound(team_id) => {
                write!(f, "away team \"{team_id}\" is not in the table")
            }
            Self::MatchNotFound { home, away } => {
                write!(f, "no fixture between \"{home}\" and \"{away}\"")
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
        let matches = [Match::played(None, a, b, 2, 1)];
        table.refresh(&matches);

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
    fn counts_matches_against_teams_outside_the_table() {
        let a = team("A");
        let outsider = team("OUT");

        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());
        let matches = [Match::played(None, a, outsider, 2, 1)];
        table.refresh(&matches);

        let row = table.row_by_id("A").unwrap();
        assert_eq!(row.played(), 1);
        assert_eq!(row.won(), 1);
        assert_eq!(row.goals_for(), 2);
        assert_eq!(row.goals_against(), 1);
        assert_eq!(row.points(), 3);
    }

    #[test]
    fn ignores_matches_where_neither_team_is_in_the_table() {
        let a = team("A");
        let outsider_one = team("X");
        let outsider_two = team("Y");

        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a);
        let matches = [Match::played(None, outsider_one, outsider_two, 5, 0)];
        table.refresh(&matches);

        let row = table.row_by_id("A").unwrap();
        assert_eq!(row.played(), 0);
        assert_eq!(row.won(), 0);
        assert_eq!(row.points(), 0);
    }

    #[test]
    fn counts_away_wins() {
        let a = team("A");
        let b = team("B");

        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());
        table.add_team(b.clone());
        let matches = [
            Match::played(None, a.clone(), b.clone(), 0, 1),
            Match::played(None, b, a, 2, 1),
        ];
        table.refresh(&matches);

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

        let matches: Vec<_> = [
            (a.clone(), c.clone(), 2, 0),
            (d.clone(), a.clone(), 0, 1),
            (a.clone(), d.clone(), 0, 1),
            (c.clone(), a.clone(), 1, 0),
            (b.clone(), c.clone(), 1, 0),
            (d.clone(), b.clone(), 0, 0),
            (b.clone(), d.clone(), 1, 1),
            (c.clone(), b.clone(), 1, 1),
        ]
        .into_iter()
        .map(|(home, away, home_score, away_score)| {
            Match::played(None, home, away, home_score, away_score)
        })
        .collect();
        table.refresh(&matches);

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
        table.refresh(&matches);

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

        let matches = [
            Match::played(None, a.clone(), b.clone(), 1, 1),
            Match::played(None, b, c.clone(), 1, 1),
            Match::played(None, c, a, 1, 1),
        ];
        table.refresh(&matches);

        assert!(table.rows().iter().all(|row| row.rank() == 1));

        let mut positions: Vec<_> = table.rows().iter().map(|row| row.position()).collect();
        positions.sort_unstable();
        assert_eq!(positions, vec![1, 2, 3]);
    }

    #[test]
    fn points_offset_adjusts_total_and_survives_refresh() {
        let a = team("A");
        let b = team("B");
        let mut table = Table::new(Ranking::goals_difference());
        table.add_team(a.clone());
        table.add_team(b.clone());
        let matches = [Match::played(None, a, b, 1, 0)];
        table.refresh(&matches);

        table.set_points_offset("A", -6).unwrap();
        table.refresh(&matches);

        let row_a = table.row_by_id("A").unwrap();
        let row_b = table.row_by_id("B").unwrap();
        assert_eq!(row_a.points(), 3);
        assert_eq!(row_a.total_points(), -3);
        assert_eq!(row_a.points_offset(), -6);
        assert_eq!(row_b.points(), 0);
        assert_eq!(row_b.total_points(), 0);
        assert_eq!(row_b.points_offset(), 0);
        assert_eq!(table.rows()[0].team().id(), "B");

        let rendered = table.render(&matches);
        assert!(rendered.contains("-3"));
        assert_eq!(table.row_by_id("A").unwrap().total_points(), -3);
        assert_eq!(table.row_by_id("A").unwrap().points_offset(), -6);

        table.set_points_offset("A", 0).unwrap();
        table.refresh(&matches);
        assert_eq!(table.row_by_id("A").unwrap().total_points(), 3);
        assert_eq!(table.row_by_id("A").unwrap().points(), 3);
        assert_eq!(
            table.set_points_offset("missing", -3).unwrap_err(),
            TableError::TeamNotFound("missing".to_owned())
        );
    }

    #[test]
    fn points_offset_is_not_applied_inside_head_to_head_subtables() {
        let a = team("A");
        let b = team("B");
        let mut table = Table::new(Ranking::direct_comparison());
        table.add_team(a.clone());
        table.add_team(b.clone());
        let matches = [Match::played(None, a, b, 1, 0)];
        table.refresh(&matches);

        table.set_points_offset("A", -3).unwrap();
        table.refresh(&matches);

        let row_a = table.row_by_id("A").unwrap();
        let row_b = table.row_by_id("B").unwrap();
        assert_eq!(row_a.points(), 3);
        assert_eq!(row_a.total_points(), 0);
        assert_eq!(row_b.points(), 0);
        assert_eq!(row_b.total_points(), 0);
        assert_eq!(row_a.position(), 1);
        assert_eq!(row_b.position(), 2);
    }

    #[test]
    fn tiebreak_survives_refresh_and_orders_equal_teams() {
        let a = team("A");
        let b = team("B");
        let mut table =
            Table::new(Ranking::from_strategy("Points,Tiebreak").expect("valid strategy"));
        table.add_team(a.clone());
        table.add_team(b.clone());
        let matches = [Match::played(None, a, b, 1, 1)];
        table.refresh(&matches);

        table.set_tiebreak("A", -5).unwrap();
        table.refresh(&matches);
        assert_eq!(table.rows()[0].team().id(), "B");

        table.refresh(&matches);
        assert_eq!(table.row_by_id("A").unwrap().tiebreak(), -5);
        assert_eq!(table.rows()[0].team().id(), "B");

        table.set_tiebreak("A", 2).unwrap();
        table.refresh(&matches);
        assert_eq!(table.rows()[0].team().id(), "A");
    }
}
