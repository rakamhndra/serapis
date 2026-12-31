use std::time::Duration;

use serapis_shell::hint::{DEFAULT_HOVER_HINT_DELAY, DelayedHover};

#[test]
fn default_delay_is_in_planned_range() {
    assert!(DEFAULT_HOVER_HINT_DELAY >= Duration::from_millis(1200));
    assert!(DEFAULT_HOVER_HINT_DELAY <= Duration::from_millis(1500));
}

#[test]
fn hint_stays_hidden_until_delay_fully_elapses() {
    let delay = Duration::from_millis(1200);
    let mut hover = DelayedHover::new(delay);

    assert_eq!(hover.observe(Some("tab-home"), Duration::ZERO), None);
    assert_eq!(hover.remaining(Duration::ZERO), Some(delay));

    let almost = Duration::from_millis(1199);
    assert_eq!(hover.observe(Some("tab-home"), almost), None);
    assert_eq!(hover.remaining(almost), Some(Duration::from_millis(1)));
}

#[test]
fn hint_shows_at_equal_to_delay_boundary() {
    let delay = Duration::from_millis(1200);
    let mut hover = DelayedHover::new(delay);

    assert_eq!(hover.observe(Some("tab-home"), Duration::ZERO), None);
    assert_eq!(hover.observe(Some("tab-home"), delay), Some("tab-home"));
    assert_eq!(hover.remaining(delay), None);
}

#[test]
fn switching_targets_resets_dwell() {
    let delay = Duration::from_millis(100);
    let mut hover = DelayedHover::new(delay);

    assert_eq!(hover.observe(Some("a"), Duration::ZERO), None);
    assert_eq!(hover.observe(Some("b"), Duration::from_millis(50)), None);
    assert_eq!(hover.remaining(Duration::from_millis(50)), Some(delay));
    assert_eq!(hover.observe(Some("b"), Duration::from_millis(99)), None);
    assert_eq!(
        hover.observe(Some("b"), Duration::from_millis(150)),
        Some("b")
    );
}

#[test]
fn leaving_hides_immediately_and_reentry_restarts_delay() {
    let delay = Duration::from_millis(100);
    let mut hover = DelayedHover::new(delay);

    assert_eq!(hover.observe(Some("a"), Duration::ZERO), None);
    assert_eq!(hover.observe(Some("a"), delay), Some("a"));

    assert_eq!(hover.observe(None, Duration::from_millis(150)), None);
    assert_eq!(hover.remaining(Duration::from_millis(150)), None);

    assert_eq!(hover.observe(Some("a"), Duration::from_millis(150)), None);
    assert_eq!(hover.remaining(Duration::from_millis(150)), Some(delay));
    assert_eq!(hover.observe(Some("a"), Duration::from_millis(249)), None);
    assert_eq!(
        hover.observe(Some("a"), Duration::from_millis(250)),
        Some("a")
    );
}

#[test]
fn staying_on_shown_target_keeps_hint_visible() {
    let delay = Duration::from_millis(50);
    let mut hover = DelayedHover::new(delay);

    assert_eq!(hover.observe(Some("a"), Duration::ZERO), None);
    assert_eq!(hover.observe(Some("a"), delay), Some("a"));
    assert_eq!(hover.observe(Some("a"), Duration::from_secs(10)), Some("a"));
    assert_eq!(hover.remaining(Duration::from_secs(10)), None);
}

#[test]
fn zero_delay_shows_immediately() {
    let mut hover = DelayedHover::new(Duration::ZERO);

    assert_eq!(
        hover.observe(Some("a"), Duration::from_millis(7)),
        Some("a")
    );
    assert_eq!(hover.remaining(Duration::from_millis(7)), None);
}

#[test]
fn empty_target_is_treated_as_no_hover() {
    let delay = Duration::from_millis(100);
    let mut hover = DelayedHover::new(delay);

    assert_eq!(hover.observe(Some(""), Duration::ZERO), None);
    assert_eq!(hover.remaining(Duration::ZERO), None);
    assert_eq!(hover.observe(Some(""), delay), None);

    assert_eq!(hover.observe(Some("a"), Duration::from_secs(1)), None);
    assert_eq!(hover.remaining(Duration::from_secs(1)), Some(delay));
}
