//! When to start a crashed server again, and when to stop trying.

use crate::diagnose::is_permanent;
use crate::model::FailureCode;
use std::time::Duration;

const WINDOW_MS: i64 = 10 * 60 * 1000;
const MAX_IN_WINDOW: usize = 3;
const WAITS: [u64; 3] = [5, 20, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    After(Duration),
    /// It crashes again and again.
    GiveUp,
    /// The same thing would happen again.
    Pointless,
}

/// Remembers recent crashes of one server.
#[derive(Debug, Default)]
pub struct CrashHistory(Vec<i64>);

impl CrashHistory {
    /// `was_ready` tells a server that ran from one that never finished starting: the second kind
    /// gets a single new try.
    pub fn crashed(&mut self, now: i64, code: FailureCode, was_ready: bool) -> Decision {
        self.0.retain(|t| now - t < WINDOW_MS);
        self.0.push(now);
        if is_permanent(code) {
            return Decision::Pointless;
        }
        let n = if was_ready { self.0.len() } else { self.0.len() + 1 };
        if n > MAX_IN_WINDOW { Decision::GiveUp } else { Decision::After(Duration::from_secs(WAITS[self.0.len().clamp(1, 3) - 1])) }
    }

    /// The user started or stopped it by hand.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FailureCode::*;

    #[test]
    fn policy() {
        let secs = |s| Decision::After(Duration::from_secs(s));
        let mut h = CrashHistory::default();
        assert_eq!(h.crashed(0, Unknown, true), secs(5));
        assert_eq!(h.crashed(60_000, OutOfMemory, true), secs(20));
        assert_eq!(h.crashed(120_000, Unknown, true), secs(60));
        assert_eq!(h.crashed(180_000, Unknown, true), Decision::GiveUp);
        assert_eq!(h.crashed(180_000 + WINDOW_MS, Unknown, true), secs(5), "old crashes are forgotten");
        h.clear();
        assert_eq!(h.crashed(0, Unknown, false), secs(5));
        assert_eq!(h.crashed(1, Unknown, false), secs(20));
        assert_eq!(h.crashed(2, Unknown, false), Decision::GiveUp, "never came up");
        h.clear();
        for code in [Eula, PortInUse, WrongJava, MissingDependency, WorldTooNew] {
            assert_eq!(h.crashed(0, code, false), Decision::Pointless);
        }
    }
}
