//! Toolkit-neutral wake handle for forwarding repaint requests once a UI sink exists.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Wake sink that collapses background wakeups into the launcher timer cadence.
#[derive(Clone, Debug)]
pub struct AtomicWake {
    flag: Arc<AtomicBool>,
}

impl AtomicWake {
    #[must_use]
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    #[must_use]
    pub fn wake_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    pub fn take(&self) -> bool {
        self.flag.swap(false, Ordering::Relaxed)
    }
}

impl Default for AtomicWake {
    fn default() -> Self {
        Self::new()
    }
}

impl WakeSink for AtomicWake {
    fn wake(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    fn wake_after(&self, _delay: Duration) {
        self.wake();
    }
}

/// Receives wake requests from background work once the UI is ready.
pub trait WakeSink: Send + Sync {
    /// Schedule an immediate repaint or wake-up.
    fn wake(&self);

    /// Schedule a wake-up after `delay`.
    fn wake_after(&self, delay: Duration);
}

/// A cloneable wake handle that is a no-op until a [`WakeSink`] is attached once.
#[derive(Clone, Default)]
pub struct Wake {
    sink: Arc<OnceLock<Arc<dyn WakeSink>>>,
}

impl Wake {
    /// Create a deferred handle that drops wake requests until [`Wake::attach`] succeeds.
    #[must_use]
    pub fn deferred() -> Self {
        Self::default()
    }

    /// Attach `sink` if none is attached yet; returns `false` and keeps the first sink otherwise.
    #[must_use]
    pub fn attach(&self, sink: Arc<dyn WakeSink>) -> bool {
        self.sink.set(sink).is_ok()
    }

    /// Request a wake-up from the attached sink, if any.
    pub fn wake(&self) {
        if let Some(sink) = self.sink.get() {
            sink.wake();
        }
    }

    /// Request a delayed wake-up from the attached sink, if any.
    pub fn wake_after(&self, delay: Duration) {
        if let Some(sink) = self.sink.get() {
            sink.wake_after(delay);
        }
    }
}

impl fmt::Debug for Wake {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Wake")
            .field("attached", &self.sink.get().is_some())
            .finish()
    }
}
