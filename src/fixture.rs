//! Matches (fixtures) and their results.

use std::fmt;
use std::sync::Arc;

use crate::team::{SharedTeam, Team};

/// A calendar date and optional kick-off time.
///
/// Months and days are one-based (`1` = January, `1` = first day of the
/// month), unlike Java's `Calendar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl MatchDate {
    /// Creates a date with a kick-off time.
    pub const fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
        }
    }

    /// Creates a date without caring about the kick-off time.
    pub const fn date(year: i32, month: u8, day: u8) -> Self {
        Self::new(year, month, day, 0, 0)
    }
}

impl fmt::Display for MatchDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

/// The outcome of a match from the point of view of a winner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchResult<'a> {
    /// One of the two teams won the match.
    Winner(&'a Team),
    /// The match ended level and no winner was determined. For table
    /// purposes a match decided by penalties is still recorded as a draw.
    Draw,
    /// The match has no result yet.
    NotPlayed,
}

/// A football match.
///
/// Scores are optional so that scheduled but unplayed fixtures can be stored
/// in a calendar. A match can also carry a penalty shoot-out result for cup
/// and knockout competitions; the regular score is what counts for tables.
#[derive(Debug, Clone)]
pub struct Match {
    date: Option<MatchDate>,
    home_team: Arc<Team>,
    guest_team: Arc<Team>,
    home_score: Option<u8>,
    guest_score: Option<u8>,
    penalties: Option<(u8, u8)>,
}

impl Match {
    /// Creates a match. Pass `None` as the score if the match has not been
    /// played yet, or `Some((home, guest))` if it has.
    pub fn new(
        date: Option<MatchDate>,
        home_team: SharedTeam,
        guest_team: SharedTeam,
        score: Option<(u8, u8)>,
    ) -> Self {
        let (home_score, guest_score) = match score {
            Some((home, guest)) => (Some(home), Some(guest)),
            None => (None, None),
        };

        Self {
            date,
            home_team,
            guest_team,
            home_score,
            guest_score,
            penalties: None,
        }
    }

    /// Creates a played match with a known score.
    pub fn played(
        date: Option<MatchDate>,
        home_team: SharedTeam,
        guest_team: SharedTeam,
        home_score: u8,
        guest_score: u8,
    ) -> Self {
        Self::new(date, home_team, guest_team, Some((home_score, guest_score)))
    }

    /// Creates a match that has not been played yet.
    pub fn unplayed(
        date: Option<MatchDate>,
        home_team: SharedTeam,
        guest_team: SharedTeam,
    ) -> Self {
        Self::new(date, home_team, guest_team, None)
    }

    /// Adds a penalty shoot-out result to this match.
    pub fn with_penalties(mut self, home_penalties: u8, guest_penalties: u8) -> Self {
        self.penalties = Some((home_penalties, guest_penalties));
        self
    }

    /// The scheduled date and time, if known.
    pub fn date(&self) -> Option<MatchDate> {
        self.date
    }

    /// The home team.
    pub fn home_team(&self) -> &Team {
        self.home_team.as_ref()
    }

    /// The guest (away) team.
    pub fn guest_team(&self) -> &Team {
        self.guest_team.as_ref()
    }

    /// The regular-time score as `(home, guest)`, if the match was played.
    pub fn score(&self) -> Option<(u8, u8)> {
        match (self.home_score, self.guest_score) {
            (Some(home), Some(guest)) => Some((home, guest)),
            _ => None,
        }
    }

    /// The penalty shoot-out score as `(home, guest)`, if there was one.
    pub fn penalties(&self) -> Option<(u8, u8)> {
        self.penalties
    }

    /// A stable ID in the form `HOME-GUEST`, e.g. `RMA-BAR`.
    pub fn id(&self) -> String {
        format!("{}-{}", self.home_team.id(), self.guest_team.id())
    }

    /// Whether the regular-time score is known.
    pub fn is_played(&self) -> bool {
        self.home_score.is_some() && self.guest_score.is_some()
    }

    /// Sets the regular-time score, returning the updated match.
    pub fn with_score(mut self, home_score: u8, guest_score: u8) -> Self {
        self.home_score = Some(home_score);
        self.guest_score = Some(guest_score);
        self
    }

    /// Assigns the regular-time score in place. Used by the exact scenario
    /// search, which repeatedly overwrites the remaining fixtures.
    pub(crate) fn assign_score(&mut self, home: u8, guest: u8) {
        self.home_score = Some(home);
        self.guest_score = Some(guest);
    }

    /// The winner of the match.
    ///
    /// A penalty shoot-out is only used to determine a winner when the
    /// regular-time score is a draw. For table purposes a shoot-out is still
    /// a draw.
    pub fn result(&self) -> MatchResult<'_> {
        let Some((home_score, guest_score)) = self.score() else {
            return MatchResult::NotPlayed;
        };

        if home_score > guest_score {
            return MatchResult::Winner(self.home_team.as_ref());
        }
        if home_score < guest_score {
            return MatchResult::Winner(self.guest_team.as_ref());
        }

        match self.penalties {
            Some((home_penalties, guest_penalties)) if home_penalties > guest_penalties => {
                MatchResult::Winner(self.home_team.as_ref())
            }
            Some((home_penalties, guest_penalties)) if home_penalties < guest_penalties => {
                MatchResult::Winner(self.guest_team.as_ref())
            }
            _ => MatchResult::Draw,
        }
    }
}

impl fmt::Display for Match {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.score() {
            Some((home, guest)) => write!(
                f,
                "{}  {} {} : {} {}",
                self.date.map(|date| date.to_string()).unwrap_or_default(),
                self.home_team.name(),
                home,
                guest,
                self.guest_team.name(),
            ),
            None => write!(
                f,
                "{}  {} - {}",
                self.date.map(|date| date.to_string()).unwrap_or_default(),
                self.home_team.name(),
                self.guest_team.name(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn teams() -> (SharedTeam, SharedTeam) {
        (
            Arc::new(Team::new("A", "Team A")),
            Arc::new(Team::new("B", "Team B")),
        )
    }

    #[test]
    fn unplayed_match_has_no_result() {
        let (a, b) = teams();
        let fixture = Match::unplayed(None, a, b);

        assert_eq!(fixture.result(), MatchResult::NotPlayed);
        assert!(!fixture.is_played());
    }

    #[test]
    fn result_uses_regular_time_score() {
        let (a, b) = teams();
        let home_win = Match::played(None, a.clone(), b.clone(), 2, 0);
        let away_win = Match::played(None, a.clone(), b.clone(), 1, 3);
        let draw = Match::played(None, a.clone(), b.clone(), 1, 1);

        assert_eq!(home_win.result(), MatchResult::Winner(a.as_ref()));
        assert_eq!(away_win.result(), MatchResult::Winner(b.as_ref()));
        assert_eq!(draw.result(), MatchResult::Draw);
    }

    #[test]
    fn penalties_only_decide_drawn_matches() {
        let (a, b) = teams();
        let match_with_penalties =
            Match::played(None, a.clone(), b.clone(), 1, 1).with_penalties(4, 3);

        assert_eq!(
            match_with_penalties.result(),
            MatchResult::Winner(a.as_ref())
        );
        assert_eq!(match_with_penalties.score(), Some((1, 1)));
    }

    #[test]
    fn match_id_is_derived_from_team_ids() {
        let (a, b) = teams();
        let fixture = Match::unplayed(None, a, b);

        assert_eq!(fixture.id(), "A-B");
    }
}
