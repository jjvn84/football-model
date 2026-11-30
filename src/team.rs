//! Teams participating in a tournament.
//!
//! A [`Team`] is identified by a stable [`id`](Team::id). Two teams are equal
//! when their IDs are equal, regardless of their display name. This mirrors the
//! behaviour of the Java reference implementation and makes it safe to store
//! shared teams in matches, tables and groups.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A football team.
///
/// ```
/// use football_model::Team;
///
/// let team = Team::new("RMA", "Real Madrid");
/// assert_eq!(team.id(), "RMA");
/// assert_eq!(team.name(), "Real Madrid");
/// ```
#[derive(Debug, Clone)]
pub struct Team {
    id: String,
    name: String,
}

impl Team {
    /// Creates a team with a stable ID and a human-readable name.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }

    /// The stable identifier used to reference the team.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The display name shown in tables and match listings.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Changes the display name. The ID is immutable because it is the
    /// identity of the team.
    pub fn rename(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }
}

impl PartialEq for Team {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Team {}

impl Hash for Team {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl PartialOrd for Team {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Team {
    fn cmp(&self, other: &Self) -> Ordering {
        self.id.cmp(&other.id)
    }
}

impl fmt::Display for Team {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// Shared ownership of a [`Team`].
///
/// Teams are stored behind an [`Arc`] so that a match, a table row and a group
/// can all refer to the same team without cloning its name and ID.
pub type SharedTeam = Arc<Team>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_are_equal_by_id() {
        let a = Team::new("RMA", "Real Madrid");
        let b = Team::new("RMA", "Real Madrid CF");

        assert_eq!(a, b);
    }

    #[test]
    fn teams_are_ordered_by_id() {
        let a = Team::new("BAR", "Barcelona");
        let b = Team::new("RMA", "Real Madrid");

        assert!(a < b);
    }
}
