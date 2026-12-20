//! Matches (fixtures) and their results.

use std::cmp::Ordering;
use std::fmt;

use crate::team::{SharedTeam, Team};

const MINUTES_PER_DAY: i64 = 24 * 60;

/// A local wall-clock date and kick-off time with an optional UTC offset.
///
/// Months and days are one-based (`1` = January, `1` = first day of the
/// month), unlike Java's `Calendar`.
///
/// A date created with [`MatchDate::new`] is a civil time: it records what the
/// clock at the venue showed, but not which instant that was. Use
/// [`MatchDate::with_utc_offset`] when the kick-off instant must be
/// unambiguous.
///
/// Dates are ordered chronologically by UTC instant. When the offset is
/// unknown, it is treated as UTC (`+00:00`) for ordering and conversion.
/// Dates that represent the same instant are ordered by their local
/// representation as a deterministic tie-breaker.
///
/// The offset is fixed for the kick-off. This type does not model IANA
/// timezone rules or daylight-saving transitions; an application that lets
/// users choose a named zone should resolve that zone to an offset before
/// constructing or converting the date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MatchDate {
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    utc_offset_minutes: Option<i16>,
}

impl MatchDate {
    /// Creates a local date and kick-off time without a known UTC offset.
    pub const fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
            utc_offset_minutes: None,
        }
    }

    /// Creates a date and kick-off time with a known UTC offset in minutes.
    ///
    /// For example, `120` is `UTC+02:00` and `-300` is `UTC-05:00`.
    pub const fn with_utc_offset(
        year: i32,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        offset_minutes: i16,
    ) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
            utc_offset_minutes: Some(offset_minutes),
        }
    }

    /// Creates a date without caring about the kick-off time.
    pub const fn date(year: i32, month: u8, day: u8) -> Self {
        Self::new(year, month, day, 0, 0)
    }

    /// The calendar year.
    pub const fn year(&self) -> i32 {
        self.year
    }

    /// The month, one-based (`1` = January).
    pub const fn month(&self) -> u8 {
        self.month
    }

    /// The day of the month, one-based.
    pub const fn day(&self) -> u8 {
        self.day
    }

    /// The hour of the kick-off time.
    pub const fn hour(&self) -> u8 {
        self.hour
    }

    /// The minute of the kick-off time.
    pub const fn minute(&self) -> u8 {
        self.minute
    }

    /// The UTC offset in minutes, if known.
    pub const fn utc_offset_minutes(&self) -> Option<i16> {
        self.utc_offset_minutes
    }

    /// Returns the same instant expressed in UTC.
    ///
    /// A date without a known offset is assumed to already be in UTC.
    pub fn to_utc(self) -> Self {
        self.to_offset(0)
    }

    /// Returns the same instant expressed at `offset_minutes` from UTC.
    ///
    /// A date without a known offset is assumed to already be in UTC.
    pub fn to_offset(self, offset_minutes: i16) -> Self {
        let local_minutes = self.utc_minutes() + i64::from(offset_minutes);
        Self::from_total_minutes(local_minutes, Some(offset_minutes))
    }

    fn local_minutes(self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * MINUTES_PER_DAY
            + i64::from(self.hour) * 60
            + i64::from(self.minute)
    }

    fn utc_minutes(self) -> i64 {
        self.local_minutes() - i64::from(self.utc_offset_minutes.unwrap_or(0))
    }

    fn from_total_minutes(total_minutes: i64, utc_offset_minutes: Option<i16>) -> Self {
        let days = total_minutes.div_euclid(MINUTES_PER_DAY);
        let minute_of_day = total_minutes.rem_euclid(MINUTES_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        let hour = (minute_of_day / 60) as u8;
        let minute = (minute_of_day % 60) as u8;

        Self {
            year,
            month,
            day,
            hour,
            minute,
            utc_offset_minutes,
        }
    }
}

impl Ord for MatchDate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.utc_minutes()
            .cmp(&other.utc_minutes())
            .then_with(|| self.year.cmp(&other.year))
            .then_with(|| self.month.cmp(&other.month))
            .then_with(|| self.day.cmp(&other.day))
            .then_with(|| self.hour.cmp(&other.hour))
            .then_with(|| self.minute.cmp(&other.minute))
            .then_with(|| self.utc_offset_minutes.cmp(&other.utc_offset_minutes))
    }
}

impl PartialOrd for MatchDate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for MatchDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )?;

        if let Some(offset_minutes) = self.utc_offset_minutes {
            let sign = if offset_minutes < 0 { '-' } else { '+' };
            let absolute = offset_minutes.unsigned_abs();
            write!(f, " UTC{sign}{:02}:{:02}", absolute / 60, absolute % 60)?;
        }

        Ok(())
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
///
/// Based on Howard Hinnant's `days_from_civil` algorithm.
fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day = i64::from(day);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;

    era * 146_097 + day_of_era - 719_468
}

/// The inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };

    (year as i32, month as u8, day as u8)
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

/// One side of a match: the home side or the away side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The home side.
    Home,
    /// The away side.
    Away,
}

impl Side {
    /// The zero-based index of this side in a `(home, away)` pair.
    pub const fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Away => 1,
        }
    }

    /// The opposite side.
    pub const fn flip(self) -> Self {
        match self {
            Self::Home => Self::Away,
            Self::Away => Self::Home,
        }
    }

    /// Reorders a `(home, away)` pair so that this side comes first.
    ///
    /// [`Side::Home`] returns the pair unchanged; [`Side::Away`] swaps it.
    pub fn orient<T>(self, pair: (T, T)) -> (T, T) {
        match self {
            Self::Home => pair,
            Self::Away => (pair.1, pair.0),
        }
    }
}

/// A football match.
///
/// Scores are optional so that scheduled but unplayed fixtures can be stored
/// in a calendar. A match can also carry a penalty shoot-out result for cup
/// and knockout competitions; the regular score is what counts for tables.
///
/// Venue metadata (city and stadium) is optional and can be added with the
/// builder methods [`Match::with_city`] and [`Match::with_stadium`].
#[derive(Debug, Clone)]
pub struct Match {
    date: Option<MatchDate>,
    home_team: SharedTeam,
    away_team: SharedTeam,
    home_score: Option<u8>,
    away_score: Option<u8>,
    penalties: Option<(u8, u8)>,
    city: Option<String>,
    stadium: Option<String>,
    custom_id: Option<String>,
}

impl Match {
    /// Creates a match. Pass `None` as the score if the match has not been
    /// played yet, or `Some((home, away))` if it has.
    pub fn new(
        date: Option<MatchDate>,
        home_team: SharedTeam,
        away_team: SharedTeam,
        score: Option<(u8, u8)>,
    ) -> Self {
        let (home_score, away_score) = match score {
            Some((home, away)) => (Some(home), Some(away)),
            None => (None, None),
        };

        Self {
            date,
            home_team,
            away_team,
            home_score,
            away_score,
            penalties: None,
            city: None,
            stadium: None,
            custom_id: None,
        }
    }

    /// Creates a played match with a known score.
    pub fn played(
        date: Option<MatchDate>,
        home_team: SharedTeam,
        away_team: SharedTeam,
        home_score: u8,
        away_score: u8,
    ) -> Self {
        Self::new(date, home_team, away_team, Some((home_score, away_score)))
    }

    /// Creates a match that has not been played yet.
    pub fn unplayed(date: Option<MatchDate>, home_team: SharedTeam, away_team: SharedTeam) -> Self {
        Self::new(date, home_team, away_team, None)
    }

    /// Adds a penalty shoot-out result to this match.
    pub fn with_penalties(mut self, home_penalties: u8, away_penalties: u8) -> Self {
        self.penalties = Some((home_penalties, away_penalties));
        self
    }

    /// Sets the city where the match is played.
    pub fn with_city(mut self, city: impl Into<String>) -> Self {
        self.city = Some(city.into());
        self
    }

    /// Sets the stadium where the match is played.
    pub fn with_stadium(mut self, stadium: impl Into<String>) -> Self {
        self.stadium = Some(stadium.into());
        self
    }

    /// The scheduled date and time, if known.
    pub fn date(&self) -> Option<MatchDate> {
        self.date
    }

    /// The team playing on `side`.
    pub fn team(&self, side: Side) -> &Team {
        match side {
            Side::Home => self.home_team.as_ref(),
            Side::Away => self.away_team.as_ref(),
        }
    }

    /// The team playing on `side`, as a shared handle.
    pub fn team_shared(&self, side: Side) -> &SharedTeam {
        match side {
            Side::Home => &self.home_team,
            Side::Away => &self.away_team,
        }
    }

    /// The home team.
    pub fn home_team(&self) -> &Team {
        self.team(Side::Home)
    }

    /// The home team as a shared handle.
    pub fn home_team_shared(&self) -> &SharedTeam {
        self.team_shared(Side::Home)
    }

    /// The away team.
    pub fn away_team(&self) -> &Team {
        self.team(Side::Away)
    }

    /// The away team as a shared handle.
    pub fn away_team_shared(&self) -> &SharedTeam {
        self.team_shared(Side::Away)
    }

    /// The regular-time score as `(home, away)`, if the match was played.
    pub fn score(&self) -> Option<(u8, u8)> {
        match (self.home_score, self.away_score) {
            (Some(home), Some(away)) => Some((home, away)),
            _ => None,
        }
    }

    /// The regular-time goals scored by `side`, if the match was played.
    pub fn score_for(&self, side: Side) -> Option<u8> {
        match side {
            Side::Home => self.home_score,
            Side::Away => self.away_score,
        }
    }

    /// The penalty shoot-out score as `(home, away)`, if there was one.
    pub fn penalties(&self) -> Option<(u8, u8)> {
        self.penalties
    }

    /// The number of penalties scored by `side`, if there was a shoot-out.
    pub fn penalties_for(&self, side: Side) -> Option<u8> {
        self.penalties.map(|penalties| match side {
            Side::Home => penalties.0,
            Side::Away => penalties.1,
        })
    }

    /// The city where the match is played, if known.
    pub fn city(&self) -> Option<&str> {
        self.city.as_deref()
    }

    /// The stadium where the match is played, if known.
    pub fn stadium(&self) -> Option<&str> {
        self.stadium.as_deref()
    }

    /// The ID of this match in its competition schedule, when one was set.
    ///
    /// Use [`with_id`](Self::with_id) or [`with_match_number`](Self::with_match_number)
    /// to set it. When no custom ID is set, [`id`](Self::id) falls back to the
    /// pairing ID.
    pub fn custom_id(&self) -> Option<&str> {
        self.custom_id.as_deref()
    }

    /// Sets the competition's ID for this match, such as `A1`, `M73` or `FINAL`.
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.custom_id = Some(id.into());
        self
    }

    /// Sets a numeric match number as the competition ID.
    pub fn with_match_number(self, number: u32) -> Self {
        self.with_id(number.to_string())
    }

    /// The match ID: the custom competition ID if set, otherwise the pairing ID.
    pub fn id(&self) -> String {
        self.custom_id.clone().unwrap_or_else(|| self.pairing_id())
    }

    /// A short ID derived from the team IDs, in the form `HOME-AWAY`, e.g.
    /// `RMA-BAR`.
    ///
    /// This remains available even when a custom competition ID is set.
    pub fn pairing_id(&self) -> String {
        format!("{}-{}", self.home_team.id(), self.away_team.id())
    }

    /// Whether the regular-time score is known.
    pub fn is_played(&self) -> bool {
        self.home_score.is_some() && self.away_score.is_some()
    }

    /// Sets the regular-time score, returning the updated match.
    pub fn with_score(mut self, home_score: u8, away_score: u8) -> Self {
        self.home_score = Some(home_score);
        self.away_score = Some(away_score);
        self
    }

    /// Sets the regular-time score in place.
    ///
    /// A [`Group`](crate::Group) that contains this match must be refreshed
    /// afterwards; use [`Group::set_result`](crate::Group::set_result) to do
    /// both in one step.
    pub fn set_score(&mut self, home_score: u8, away_score: u8) {
        self.home_score = Some(home_score);
        self.away_score = Some(away_score);
    }

    /// Removes the regular-time score, returning the match to "not played".
    pub fn clear_score(&mut self) {
        self.home_score = None;
        self.away_score = None;
    }

    /// Increments one side of an optional score by one goal, returning the next
    /// score.
    ///
    /// `side` selects the home or away score. A match without a result starts
    /// at 0–0, so incrementing an unplayed match marks it as played. The score
    /// saturates at `u8::MAX`.
    pub fn increment_score(score: Option<(u8, u8)>, side: Side) -> Option<(u8, u8)> {
        let (home, away) = score.unwrap_or((0, 0));
        let mut values = [home, away];
        let index = side.index();
        values[index] = values[index].saturating_add(1);
        Some((values[0], values[1]))
    }

    /// Decrements one side of an optional score by one goal, returning the next
    /// score.
    ///
    /// Decrementing a side that is already at zero clears the whole result, so
    /// an edited match can return to "not played" instead of becoming a 0–0
    /// draw. An unplayed match stays unplayed.
    pub fn decrement_score(score: Option<(u8, u8)>, side: Side) -> Option<(u8, u8)> {
        let (home, away) = score?;
        let mut values = [home, away];
        let index = side.index();
        if values[index] == 0 {
            return None;
        }
        values[index] -= 1;
        Some((values[0], values[1]))
    }

    /// Sets or removes the penalty shoot-out score.
    pub fn set_penalties(&mut self, penalties: Option<(u8, u8)>) {
        self.penalties = penalties;
    }

    /// The winner of the match.
    ///
    /// A penalty shoot-out is only used to determine a winner when the
    /// regular-time score is a draw. For table purposes a shoot-out is still
    /// a draw.
    pub fn result(&self) -> MatchResult<'_> {
        let Some((home_score, away_score)) = self.score() else {
            return MatchResult::NotPlayed;
        };

        if home_score > away_score {
            return MatchResult::Winner(self.home_team.as_ref());
        }
        if home_score < away_score {
            return MatchResult::Winner(self.away_team.as_ref());
        }

        match self.penalties {
            Some((home_penalties, away_penalties)) if home_penalties > away_penalties => {
                MatchResult::Winner(self.home_team.as_ref())
            }
            Some((home_penalties, away_penalties)) if home_penalties < away_penalties => {
                MatchResult::Winner(self.away_team.as_ref())
            }
            _ => MatchResult::Draw,
        }
    }

    /// The side that won the match, if it has a winner.
    ///
    /// This uses the same rules as [`result`](Self::result): a shoot-out only
    /// breaks a regular-time draw.
    pub fn winner_side(&self) -> Option<Side> {
        match self.result() {
            MatchResult::Winner(winner) if winner.id() == self.home_team.id() => Some(Side::Home),
            MatchResult::Winner(_) => Some(Side::Away),
            MatchResult::Draw | MatchResult::NotPlayed => None,
        }
    }
}

impl fmt::Display for Match {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.score() {
            Some((home, away)) => write!(
                f,
                "{}  {} {} : {} {}",
                self.date.map(|date| date.to_string()).unwrap_or_default(),
                self.home_team.name(),
                home,
                away,
                self.away_team.name(),
            ),
            None => write!(
                f,
                "{}  {} - {}",
                self.date.map(|date| date.to_string()).unwrap_or_default(),
                self.home_team.name(),
                self.away_team.name(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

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
    fn pairing_id_is_derived_from_team_ids() {
        let (a, b) = teams();
        let fixture = Match::unplayed(None, a, b);

        assert_eq!(fixture.pairing_id(), "A-B");
        assert_eq!(fixture.id(), "A-B");
        assert_eq!(fixture.custom_id(), None);
    }

    #[test]
    fn custom_id_overrides_the_pairing_id() {
        let (a, b) = teams();
        let fixture = Match::unplayed(None, a, b).with_id("M73");

        assert_eq!(fixture.custom_id(), Some("M73"));
        assert_eq!(fixture.id(), "M73");
        assert_eq!(fixture.pairing_id(), "A-B");
    }

    #[test]
    fn match_number_becomes_the_custom_id() {
        let (a, b) = teams();
        let fixture = Match::unplayed(None, a, b).with_match_number(73);

        assert_eq!(fixture.id(), "73");
        assert_eq!(fixture.pairing_id(), "A-B");
    }

    #[test]
    fn increment_score_starts_at_zero_and_saturates() {
        assert_eq!(Match::increment_score(None, Side::Home), Some((1, 0)));
        assert_eq!(Match::increment_score(None, Side::Away), Some((0, 1)));
        assert_eq!(
            Match::increment_score(Some((2, 1)), Side::Home),
            Some((3, 1))
        );
        assert_eq!(
            Match::increment_score(Some((u8::MAX, 0)), Side::Home),
            Some((u8::MAX, 0))
        );
    }

    #[test]
    fn decrement_score_clears_a_result_at_zero() {
        assert_eq!(Match::decrement_score(None, Side::Home), None);
        assert_eq!(
            Match::decrement_score(Some((1, 0)), Side::Home),
            Some((0, 0))
        );
        assert_eq!(Match::decrement_score(Some((0, 0)), Side::Away), None);
        assert_eq!(
            Match::decrement_score(Some((2, 1)), Side::Away),
            Some((2, 0))
        );
    }

    #[test]
    fn side_reports_orientation_and_flip() {
        assert_eq!(Side::Home.index(), 0);
        assert_eq!(Side::Away.index(), 1);
        assert_eq!(Side::Home.flip(), Side::Away);
        assert_eq!(Side::Away.flip(), Side::Home);
        assert_eq!(Side::Home.orient((1, 2)), (1, 2));
        assert_eq!(Side::Away.orient((1, 2)), (2, 1));
    }

    #[test]
    fn winner_side_follows_the_result() {
        let (a, b) = teams();
        assert_eq!(
            Match::played(None, a.clone(), b.clone(), 2, 0).winner_side(),
            Some(Side::Home)
        );
        assert_eq!(
            Match::played(None, a.clone(), b.clone(), 0, 2).winner_side(),
            Some(Side::Away)
        );
        assert_eq!(
            Match::played(None, a.clone(), b.clone(), 1, 1).winner_side(),
            None
        );
        assert_eq!(
            Match::played(None, a, b, 1, 1)
                .with_penalties(4, 3)
                .winner_side(),
            Some(Side::Home)
        );
    }

    #[test]
    fn match_date_converts_to_utc() {
        let venue = MatchDate::with_utc_offset(2012, 6, 16, 20, 45, 120);
        let utc = venue.to_utc();

        assert_eq!(utc.year(), 2012);
        assert_eq!(utc.month(), 6);
        assert_eq!(utc.day(), 16);
        assert_eq!(utc.hour(), 18);
        assert_eq!(utc.minute(), 45);
        assert_eq!(utc.utc_offset_minutes(), Some(0));
    }

    #[test]
    fn match_date_converts_between_offsets_across_midnight() {
        let venue = MatchDate::with_utc_offset(2012, 6, 16, 0, 30, 120);
        let utc = venue.to_utc();
        let user = venue.to_offset(-300);

        assert_eq!((utc.year(), utc.month(), utc.day()), (2012, 6, 15));
        assert_eq!((utc.hour(), utc.minute()), (22, 30));
        assert_eq!((user.year(), user.month(), user.day()), (2012, 6, 15));
        assert_eq!((user.hour(), user.minute()), (17, 30));
        assert_eq!(user.utc_offset_minutes(), Some(-300));
    }

    #[test]
    fn match_date_conversion_handles_leap_days_and_year_boundaries() {
        let leap_day = MatchDate::with_utc_offset(2012, 2, 29, 0, 0, 0).to_offset(-300);
        assert_eq!(
            (leap_day.year(), leap_day.month(), leap_day.day()),
            (2012, 2, 28)
        );
        assert_eq!((leap_day.hour(), leap_day.minute()), (19, 0));

        let new_year = MatchDate::with_utc_offset(2011, 12, 31, 23, 30, 0).to_offset(60);
        assert_eq!(
            (new_year.year(), new_year.month(), new_year.day()),
            (2012, 1, 1)
        );
        assert_eq!((new_year.hour(), new_year.minute()), (0, 30));

        // 1900 was not a leap year.
        let non_leap_century = MatchDate::with_utc_offset(1900, 3, 1, 0, 0, 0).to_offset(-60);
        assert_eq!(
            (
                non_leap_century.year(),
                non_leap_century.month(),
                non_leap_century.day()
            ),
            (1900, 2, 28)
        );
    }

    #[test]
    fn match_date_without_offset_is_treated_as_utc_for_conversion() {
        let local = MatchDate::new(2012, 6, 16, 20, 45);
        let user = local.to_offset(120);

        assert_eq!(user.hour(), 22);
        assert_eq!(user.minute(), 45);
        assert_eq!(user.utc_offset_minutes(), Some(120));
    }

    #[test]
    fn match_dates_order_by_utc_instant() {
        let earlier = MatchDate::with_utc_offset(2012, 6, 16, 20, 45, 120);
        let later = MatchDate::with_utc_offset(2012, 6, 16, 19, 0, 0);

        assert!(earlier < later);
    }

    #[test]
    fn match_date_display_includes_known_offset() {
        assert_eq!(
            MatchDate::with_utc_offset(2012, 6, 16, 20, 45, 120).to_string(),
            "2012-06-16 20:45 UTC+02:00"
        );
        assert_eq!(
            MatchDate::with_utc_offset(2012, 6, 16, 20, 45, -300).to_string(),
            "2012-06-16 20:45 UTC-05:00"
        );
        assert_eq!(
            MatchDate::new(2012, 6, 16, 20, 45).to_string(),
            "2012-06-16 20:45"
        );
    }

    #[test]
    fn match_carries_optional_venue_metadata() {
        let (a, b) = teams();
        let fixture = Match::played(None, a, b, 1, 0)
            .with_city("Wrocław")
            .with_stadium("Stadion Miejski");

        assert_eq!(fixture.city(), Some("Wrocław"));
        assert_eq!(fixture.stadium(), Some("Stadion Miejski"));
    }

    #[test]
    fn match_venue_metadata_is_optional() {
        let (a, b) = teams();
        let fixture = Match::unplayed(None, a, b);

        assert_eq!(fixture.city(), None);
        assert_eq!(fixture.stadium(), None);
    }
}
