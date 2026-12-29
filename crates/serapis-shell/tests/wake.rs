#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serapis_shell::wake::{Wake, WakeSink};

#[derive(Default)]
struct CountingSink {
    wakes: AtomicUsize,
    delays: Mutex<Vec<Duration>>,
}

impl CountingSink {
    fn wakes(&self) -> usize {
        self.wakes.load(Ordering::SeqCst)
    }

    fn delays(&self) -> Vec<Duration> {
        self.delays.lock().unwrap().clone()
    }
}

impl WakeSink for CountingSink {
    fn wake(&self) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }

    fn wake_after(&self, delay: Duration) {
        self.delays.lock().unwrap().push(delay);
    }
}

#[test]
fn deferred_wake_is_a_noop_before_attach() {
    let wake = Wake::deferred();
    wake.wake();
    wake.wake_after(Duration::from_millis(10));
}

#[test]
fn attached_sink_receives_wake_and_wake_after() {
    let wake = Wake::deferred();
    let sink = Arc::new(CountingSink::default());
    assert!(wake.attach(sink.clone()));
    wake.wake();
    wake.wake_after(Duration::from_millis(25));
    assert_eq!(sink.wakes(), 1);
    assert_eq!(sink.delays(), vec![Duration::from_millis(25)]);
}

#[test]
fn second_attach_is_rejected_and_first_sink_stays_active() {
    let wake = Wake::deferred();
    let first = Arc::new(CountingSink::default());
    let second = Arc::new(CountingSink::default());
    assert!(wake.attach(first.clone()));
    assert!(!wake.attach(second.clone()));
    wake.wake();
    assert_eq!(first.wakes(), 1);
    assert_eq!(second.wakes(), 0);
}

#[test]
fn clones_share_the_attached_sink() {
    let wake = Wake::deferred();
    let clone = wake.clone();
    let sink = Arc::new(CountingSink::default());
    assert!(clone.attach(sink.clone()));
    wake.wake();
    clone.wake_after(Duration::from_millis(5));
    assert_eq!(sink.wakes(), 1);
    assert_eq!(sink.delays(), vec![Duration::from_millis(5)]);
}
