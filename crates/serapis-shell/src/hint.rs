//! Toolkit-neutral delayed hover hint policy.

use std::time::Duration;

/// How long the pointer must dwell on a target before its hover hint appears.
pub const DEFAULT_HOVER_HINT_DELAY: Duration = Duration::from_millis(1200);

/// Tracks which target is hovered and whether its hint has dwelled long enough.
///
/// The caller supplies a monotonic timestamp on every observation, so the policy
/// never reads the clock itself and tests need no sleeps. The timestamp must be
/// non-decreasing across calls.
#[derive(Debug, Clone)]
pub struct DelayedHover {
    delay: Duration,
    target: Option<String>,
    since: Duration,
}

impl DelayedHover {
    /// Create a policy that shows a hint after `delay` of continuous hover.
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            target: None,
            since: Duration::ZERO,
        }
    }

    /// Observe the hovered target key at monotonic time `now`.
    ///
    /// An empty or absent key hides the hint and resets the dwell timer. A new
    /// target restarts the delay; the visible target key is returned once the
    /// delay has elapsed, and `None` while the hint is still hidden.
    pub fn observe(&mut self, target: Option<&str>, now: Duration) -> Option<&str> {
        let Some(target) = target.filter(|key| !key.is_empty()) else {
            self.target = None;
            return None;
        };
        if self.target.as_deref() != Some(target) {
            self.target = Some(target.to_owned());
            self.since = now;
        }
        if now.saturating_sub(self.since) >= self.delay {
            self.target.as_deref()
        } else {
            None
        }
    }

    /// Time remaining before the hovered hint appears, or `None` when no hint
    /// is pending (no hover, already visible, or zero delay).
    pub fn remaining(&self, now: Duration) -> Option<Duration> {
        self.target.as_ref()?;
        let elapsed = now.saturating_sub(self.since);
        if elapsed >= self.delay {
            None
        } else {
            Some(self.delay.saturating_sub(elapsed))
        }
    }
}
