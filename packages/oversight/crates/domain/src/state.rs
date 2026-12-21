//! A node's state (§6.7). A dependency that is down never degrades who
//! depends on it: it is reported apart.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Running,
    Starting,
    Stopped,
    Blocked,
    Degraded,
    Missing,
    Unknown,
}

/// A workload's state from what its platform says: whether it exists, its
/// replicas (desired, ready), whether one is starting and whether a
/// requirement (a device) is missing.
pub fn aggregate(exists: bool, desired: u32, ready: u32, starting: bool, blocked: bool) -> State {
    if blocked {
        return State::Blocked;
    }
    if !exists {
        return State::Missing;
    }
    if desired == 0 {
        return State::Stopped;
    }
    if ready >= desired {
        return State::Running;
    }
    if starting {
        return State::Starting;
    }
    if ready == 0 {
        State::Stopped
    } else {
        State::Degraded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates() {
        assert_eq!(aggregate(true, 2, 2, false, false), State::Running);
        assert_eq!(aggregate(true, 2, 1, false, false), State::Degraded);
        assert_eq!(aggregate(true, 1, 0, true, false), State::Starting);
        assert_eq!(aggregate(true, 0, 0, false, false), State::Stopped);
        assert_eq!(aggregate(false, 1, 0, false, false), State::Missing);
        assert_eq!(aggregate(true, 1, 1, false, true), State::Blocked);
    }
}
