//! Host-side mapping from Android task ids to one shell window each.

use std::collections::BTreeMap;

/// The largest scanout pool crosvm creates on Windows.
pub const MAX_TASK_SLOTS: usize = serapis_cli::cli::MAX_DISPLAYS as usize;

/// One guest scanout that can hold at most one task window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSlot {
    pub scanout: usize,
    pub display_id: u32,
    pub occupant: Option<u64>,
}

/// Where a task's host window is in its attachment lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    Pending,
    Attached,
    Detached,
}

/// Neutral task window title shown until the real app label is known.
pub const NEUTRAL_TASK_TITLE: &str = "Android app";

/// The host window title for one task: the real app label, or a neutral text while it is unknown.
pub fn task_window_title(label: Option<&str>) -> String {
    label
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .unwrap_or(NEUTRAL_TASK_TITLE)
        .to_owned()
}

/// One registered task and the host/guest handles for its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskEntry {
    pub task_id: u64,
    pub package: String,
    pub scanout: usize,
    pub display_id: u32,
    pub title: String,
    pub host_window: Option<isize>,
    pub guest_window: Option<isize>,
    pub state: WindowState,
}

/// Registry errors are explicit so the UI can release a failed launch without guessing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    ZeroTask,
    EmptyPackage,
    EmptyTitle,
    DuplicateTask(u64),
    UnknownTask(u64),
    UnknownDisplay(u32),
    DisplayBusy(u32),
    ZeroHandle,
    SameHandle,
    NotAttached(u64),
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroTask => formatter.write_str("task id must be positive"),
            Self::EmptyPackage => formatter.write_str("package must not be empty"),
            Self::EmptyTitle => formatter.write_str("task title must not be empty"),
            Self::DuplicateTask(task) => write!(formatter, "task {task} is already registered"),
            Self::UnknownTask(task) => write!(formatter, "task {task} is not registered"),
            Self::UnknownDisplay(display) => {
                write!(formatter, "display {display} is not in the pool")
            }
            Self::DisplayBusy(display) => write!(formatter, "display {display} already has a task"),
            Self::ZeroHandle => formatter.write_str("window handles must be non-zero"),
            Self::SameHandle => formatter.write_str("host and guest window handles must differ"),
            Self::NotAttached(task) => write!(formatter, "task {task} has no attached window"),
        }
    }
}

impl std::error::Error for RegistryError {}

/// A shell action produced by focus synchronization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusAction {
    SendFocus(u64),
    ActivateHost(u64),
}

/// Tracks the host and guest focus so activation and polling do not echo forever.
#[derive(Debug, Clone, Default)]
pub struct FocusCoordinator {
    host_task: Option<u64>,
    guest_task: Option<u64>,
}

impl FocusCoordinator {
    pub fn host_task(&self) -> Option<u64> {
        self.host_task
    }

    pub fn guest_task(&self) -> Option<u64> {
        self.guest_task
    }

    /// A Win32 foreground change requests one guest focus only when it names a different task.
    pub fn foreground_changed(&mut self, task: u64) -> Option<FocusAction> {
        if self.host_task == Some(task) {
            return None;
        }
        self.host_task = Some(task);
        Some(FocusAction::SendFocus(task))
    }

    /// A confirmed focus response activates the host window if the guest chose another task.
    pub fn focus_confirmed(&mut self, task: u64) -> Option<FocusAction> {
        self.guest_task = Some(task);
        if self.host_task == Some(task) {
            None
        } else {
            self.host_task = Some(task);
            Some(FocusAction::ActivateHost(task))
        }
    }

    /// Removes a closed task's focus memory so the next foreground change is dispatched.
    pub fn forget(&mut self, task_id: u64) {
        if self.host_task == Some(task_id) {
            self.host_task = None;
        }
        if self.guest_task == Some(task_id) {
            self.guest_task = None;
        }
    }

    /// A polled guest focus change activates its host window without sending focus back.
    pub fn guest_reported(&mut self, task: u64, host_changed: bool) -> Option<FocusAction> {
        if self.guest_task == Some(task) {
            return None;
        }
        self.guest_task = Some(task);
        if host_changed {
            self.host_task = Some(task);
            Some(FocusAction::ActivateHost(task))
        } else {
            None
        }
    }
}

/// Base Android density matching the pinned image's `androidboot.lcd_density=320`.
pub const BASE_DPI: u32 = 320;
/// Smallest guest display dimension the resize policy sends.
pub const MIN_RESIZE_SIZE: u32 = 160;
/// Largest guest display dimension the resize policy sends.
pub const MAX_RESIZE_SIZE: u32 = 4096;
/// Lowest guest density the resize policy sends.
pub const MIN_RESIZE_DPI: u32 = 120;
/// Highest guest density the resize policy sends.
pub const MAX_RESIZE_DPI: u32 = 640;
/// How long a host size change settles before `resizeTask` is dispatched.
pub const RESIZE_DEBOUNCE_MS: u64 = 150;

/// One guest display size and density computed by the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeTarget {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
}

/// Clamps a host client size and scales density proportionally to keep dp width constant.
pub fn compute_resize_target(
    base_width: u32,
    base_dpi: u32,
    width: u32,
    height: u32,
) -> ResizeTarget {
    let width = width.clamp(MIN_RESIZE_SIZE, MAX_RESIZE_SIZE);
    let height = height.clamp(MIN_RESIZE_SIZE, MAX_RESIZE_SIZE);
    let dpi = if base_width == 0 {
        base_dpi
    } else {
        let base_width = u64::from(base_width);
        let scaled = (u64::from(base_dpi) * u64::from(width) + base_width / 2) / base_width;
        u32::try_from(scaled).unwrap_or(u32::MAX)
    };
    ResizeTarget {
        width,
        height,
        dpi: dpi.clamp(MIN_RESIZE_DPI, MAX_RESIZE_DPI),
    }
}

#[derive(Debug, Clone)]
struct TaskResizeState {
    base: ResizeTarget,
    desired: ResizeTarget,
    last_sent: Option<ResizeTarget>,
    changed_at_ms: u64,
}

/// Per-task resize policy with debounce and coalescing to the latest desired size.
#[derive(Debug, Clone, Default)]
pub struct ResizeTracker {
    tasks: BTreeMap<u64, TaskResizeState>,
}

impl ResizeTracker {
    pub fn register(
        &mut self,
        task_id: u64,
        base_width: u32,
        base_height: u32,
        base_dpi: u32,
        now_ms: u64,
    ) -> Option<ResizeTarget> {
        if task_id == 0 || base_width == 0 || base_height == 0 {
            return None;
        }
        let base = compute_resize_target(base_width, base_dpi, base_width, base_height);
        self.tasks.insert(
            task_id,
            TaskResizeState {
                base,
                desired: base,
                last_sent: None,
                changed_at_ms: now_ms,
            },
        );
        Some(base)
    }

    pub fn remove(&mut self, task_id: u64) {
        self.tasks.remove(&task_id);
    }

    pub fn clear(&mut self) {
        self.tasks.clear();
    }

    pub fn desired(&self, task_id: u64) -> Option<ResizeTarget> {
        self.tasks.get(&task_id).map(|state| state.desired)
    }

    /// Records a host client size and returns the clamped target when it changed.
    pub fn observe(
        &mut self,
        task_id: u64,
        width: u32,
        height: u32,
        now_ms: u64,
    ) -> Option<ResizeTarget> {
        let state = self.tasks.get_mut(&task_id)?;
        let target = compute_resize_target(state.base.width, state.base.dpi, width, height);
        if target != state.desired {
            state.desired = target;
            state.changed_at_ms = now_ms;
        }
        Some(target)
    }

    /// Resets a task to its attached baseline target.
    pub fn restore(&mut self, task_id: u64, now_ms: u64) -> Option<ResizeTarget> {
        let state = self.tasks.get_mut(&task_id)?;
        if state.desired != state.base {
            state.desired = state.base;
            state.changed_at_ms = now_ms;
        }
        Some(state.base)
    }

    /// Returns the tasks whose latest desired target is no longer staged as sent.
    pub fn due(&self, now_ms: u64) -> Vec<(u64, ResizeTarget)> {
        self.tasks
            .iter()
            .filter(|(_, state)| {
                state.last_sent != Some(state.desired)
                    && now_ms.saturating_sub(state.changed_at_ms) >= RESIZE_DEBOUNCE_MS
            })
            .map(|(task_id, state)| (*task_id, state.desired))
            .collect()
    }

    pub fn mark_sent(&mut self, task_id: u64, target: ResizeTarget) {
        if let Some(state) = self.tasks.get_mut(&task_id) {
            state.last_sent = Some(target);
        }
    }

    /// Makes the task's current target due again after a dead worker dropped its job.
    pub fn requeue(&mut self, task_id: u64, now_ms: u64) {
        if let Some(state) = self.tasks.get_mut(&task_id) {
            state.last_sent = None;
            state.changed_at_ms = now_ms;
        }
    }

    pub fn pending(&self) -> bool {
        self.tasks
            .values()
            .any(|state| state.last_sent != Some(state.desired))
    }
}

/// In-memory task-to-window map; it never destroys a crosvm-owned window by itself.
#[derive(Debug, Clone)]
pub struct TaskRegistry {
    slots: Vec<TaskSlot>,
    tasks: BTreeMap<u64, TaskEntry>,
}

impl Default for TaskRegistry {
    fn default() -> Self {
        Self::with_displays(default_display_ids())
    }
}

/// The pinned image assigns logical display 0 to scanout 0 and scanout + 1 above it.
pub fn default_display_ids() -> Vec<u32> {
    let mut ids = vec![0];
    ids.extend(2..=MAX_TASK_SLOTS as u32);
    ids
}

impl TaskRegistry {
    pub fn with_displays(display_ids: Vec<u32>) -> Self {
        let slots = display_ids
            .into_iter()
            .take(MAX_TASK_SLOTS)
            .enumerate()
            .map(|(scanout, display_id)| TaskSlot {
                scanout,
                display_id,
                occupant: None,
            })
            .collect();
        Self {
            slots,
            tasks: BTreeMap::new(),
        }
    }

    pub fn slots(&self) -> &[TaskSlot] {
        &self.slots
    }

    pub fn tasks(&self) -> impl Iterator<Item = &TaskEntry> {
        self.tasks.values()
    }

    pub fn task(&self, task_id: u64) -> Option<&TaskEntry> {
        self.tasks.get(&task_id)
    }

    pub fn next_free_slot(&self) -> Option<&TaskSlot> {
        self.next_free_slot_within(self.slots.len())
    }

    /// Returns the first free slot inside the VM's actual scanout pool, not the full shell pool.
    pub fn next_free_slot_within(&self, scanout_limit: usize) -> Option<&TaskSlot> {
        self.slots
            .iter()
            .take(scanout_limit)
            .find(|slot| slot.occupant.is_none())
    }

    pub fn register(
        &mut self,
        task_id: u64,
        package: &str,
        display_id: u32,
    ) -> Result<&TaskEntry, RegistryError> {
        if task_id == 0 {
            return Err(RegistryError::ZeroTask);
        }
        if package.trim().is_empty() {
            return Err(RegistryError::EmptyPackage);
        }
        if self.tasks.contains_key(&task_id) {
            return Err(RegistryError::DuplicateTask(task_id));
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.display_id == display_id)
            .ok_or(RegistryError::UnknownDisplay(display_id))?;
        if slot.occupant.is_some() {
            return Err(RegistryError::DisplayBusy(display_id));
        }
        let scanout = slot.scanout;
        slot.occupant = Some(task_id);
        let entry = TaskEntry {
            task_id,
            package: package.to_owned(),
            scanout,
            display_id,
            title: task_window_title(None),
            host_window: None,
            guest_window: None,
            state: WindowState::Pending,
        };
        Ok(self.tasks.entry(task_id).or_insert(entry))
    }

    /// Replaces a task's window title; returns whether it changed.
    pub fn set_title(&mut self, task_id: u64, title: &str) -> Result<bool, RegistryError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(RegistryError::EmptyTitle);
        }
        let entry = self
            .tasks
            .get_mut(&task_id)
            .ok_or(RegistryError::UnknownTask(task_id))?;
        if entry.title == title {
            return Ok(false);
        }
        entry.title = title.to_owned();
        Ok(true)
    }

    pub fn set_attached(
        &mut self,
        task_id: u64,
        host_window: isize,
        guest_window: isize,
    ) -> Result<(), RegistryError> {
        if host_window == 0 || guest_window == 0 {
            return Err(RegistryError::ZeroHandle);
        }
        if host_window == guest_window {
            return Err(RegistryError::SameHandle);
        }
        let entry = self
            .tasks
            .get_mut(&task_id)
            .ok_or(RegistryError::UnknownTask(task_id))?;
        entry.host_window = Some(host_window);
        entry.guest_window = Some(guest_window);
        entry.state = WindowState::Attached;
        Ok(())
    }

    /// Whether a task is registered and currently has an attached window.
    pub fn is_attached(&self, task_id: u64) -> bool {
        self.tasks
            .get(&task_id)
            .is_some_and(|entry| entry.state == WindowState::Attached)
    }

    /// A vanished host or guest window marks the entry detached but keeps its task slot.
    pub fn mark_detached(&mut self, task_id: u64) -> Result<(), RegistryError> {
        let entry = self
            .tasks
            .get_mut(&task_id)
            .ok_or(RegistryError::UnknownTask(task_id))?;
        entry.host_window = None;
        entry.guest_window = None;
        entry.state = WindowState::Detached;
        Ok(())
    }

    /// Removes one task and frees its display slot; callers detach the guest window first.
    pub fn remove(&mut self, task_id: u64) -> Option<TaskEntry> {
        let entry = self.tasks.remove(&task_id)?;
        if let Some(slot) = self.slots.get_mut(entry.scanout)
            && slot.occupant == Some(task_id)
        {
            slot.occupant = None;
        }
        Some(entry)
    }

    /// Clears every task on session stop and returns entries whose windows need detaching.
    pub fn clear(&mut self) -> Vec<TaskEntry> {
        let entries: Vec<TaskEntry> = self.tasks.values().cloned().collect();
        for entry in &entries {
            if let Some(slot) = self.slots.get_mut(entry.scanout)
                && slot.occupant == Some(entry.task_id)
            {
                slot.occupant = None;
            }
        }
        self.tasks.clear();
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> TaskRegistry {
        TaskRegistry::with_displays(vec![0, 2, 3, 4])
    }

    #[test]
    fn task_title_starts_neutral_and_switches_to_the_real_app_label() {
        let mut registry = registry();
        let first = registry
            .register(10, "org.videolan.vlc", 0)
            .unwrap()
            .clone();
        assert_eq!(first.title, task_window_title(None));
        assert!(!first.title.contains("org.videolan.vlc"));
        assert_eq!(task_window_title(Some("VLC")), "VLC");
        assert_eq!(task_window_title(Some("  Firefox  ")), "Firefox");
        assert_eq!(task_window_title(Some("   ")), task_window_title(None));
        assert!(registry.set_title(10, "VLC").unwrap());
        assert_eq!(registry.task(10).unwrap().title, "VLC");
        assert!(!registry.set_title(10, "VLC").unwrap());
        assert!(registry.set_title(99, "Ghost").is_err());
    }

    #[test]
    fn three_tasks_get_three_distinct_displays_and_neutral_titles() {
        let mut registry = registry();
        let first = registry.register(10, "com.example.one", 0).unwrap().clone();
        let second = registry.register(11, "com.example.two", 2).unwrap().clone();
        let third = registry
            .register(12, "com.example.three", 3)
            .unwrap()
            .clone();

        assert_ne!(first.display_id, second.display_id);
        assert_ne!(second.display_id, third.display_id);
        assert_eq!(first.title, NEUTRAL_TASK_TITLE);
        assert_eq!(second.title, NEUTRAL_TASK_TITLE);
        assert!(registry.next_free_slot().is_some());
        assert_eq!(registry.tasks().count(), 3);
    }

    #[test]
    fn focus_sync_does_not_echo_the_same_task() {
        let mut focus = FocusCoordinator::default();
        assert_eq!(
            focus.foreground_changed(10),
            Some(FocusAction::SendFocus(10))
        );
        assert_eq!(focus.foreground_changed(10), None);
        assert_eq!(focus.focus_confirmed(10), None);
        assert_eq!(focus.guest_reported(10, true), None);
        assert_eq!(
            focus.guest_reported(11, true),
            Some(FocusAction::ActivateHost(11))
        );
    }

    #[test]
    fn a_guest_focus_change_activates_without_a_host_echo() {
        let mut focus = FocusCoordinator::default();
        focus.foreground_changed(10);
        focus.focus_confirmed(10);
        assert_eq!(
            focus.focus_confirmed(12),
            Some(FocusAction::ActivateHost(12))
        );
        assert_eq!(focus.guest_reported(12, true), None);
    }

    #[test]
    fn forgetting_a_closed_task_clears_its_focus_only() {
        let mut focus = FocusCoordinator::default();
        focus.foreground_changed(14);
        focus.focus_confirmed(14);
        focus.foreground_changed(15);
        focus.focus_confirmed(15);

        focus.forget(15);

        assert_eq!(focus.host_task(), None);
        assert_eq!(focus.guest_task(), None);
        assert_eq!(
            focus.guest_reported(13, true),
            Some(FocusAction::ActivateHost(13))
        );
    }

    #[test]
    fn forgetting_another_task_keeps_the_current_focus() {
        let mut focus = FocusCoordinator::default();
        focus.foreground_changed(14);
        focus.focus_confirmed(14);

        focus.forget(15);

        assert_eq!(focus.host_task(), Some(14));
        assert_eq!(focus.guest_task(), Some(14));
        assert_eq!(focus.foreground_changed(14), None);
    }

    #[test]
    fn only_an_attached_registered_task_counts_as_attached() {
        let mut registry = registry();
        assert!(!registry.is_attached(10));
        registry.register(10, "com.example.one", 0).unwrap();
        assert!(!registry.is_attached(10));
        registry.set_attached(10, 100, 200).unwrap();
        assert!(registry.is_attached(10));
        registry.mark_detached(10).unwrap();
        assert!(!registry.is_attached(10));
        registry.remove(10);
        assert!(!registry.is_attached(10));
    }

    #[test]
    fn a_single_scanout_session_has_no_second_free_slot() {
        let mut registry = registry();
        registry.register(10, "com.example.one", 0).unwrap();
        assert!(registry.next_free_slot().is_some());
        assert!(registry.next_free_slot_within(1).is_none());
    }

    #[test]
    fn duplicate_task_ids_and_busy_displays_are_rejected() {
        let mut registry = registry();
        registry.register(10, "com.example.one", 0).unwrap();
        assert_eq!(
            registry.register(10, "com.example.two", 2),
            Err(RegistryError::DuplicateTask(10))
        );
        assert_eq!(
            registry.register(11, "com.example.two", 0),
            Err(RegistryError::DisplayBusy(0))
        );
        assert_eq!(registry.tasks().count(), 1);
    }

    #[test]
    fn a_lost_window_marks_the_task_detached_without_destroying_its_slot() {
        let mut registry = registry();
        registry.register(10, "com.example.one", 0).unwrap();
        registry.set_attached(10, 100, 200).unwrap();
        registry.mark_detached(10).unwrap();

        let entry = registry.task(10).unwrap();
        assert_eq!(entry.state, WindowState::Detached);
        assert_eq!(entry.host_window, None);
        assert_eq!(entry.guest_window, None);
        assert_eq!(registry.slots()[0].occupant, Some(10));
    }

    #[test]
    fn removing_a_task_frees_only_its_display_and_clear_reports_every_entry() {
        let mut registry = registry();
        registry.register(10, "com.example.one", 0).unwrap();
        registry.register(11, "com.example.two", 2).unwrap();

        let removed = registry.remove(10).unwrap();
        assert_eq!(removed.task_id, 10);
        assert_eq!(registry.slots()[0].occupant, None);
        assert_eq!(registry.slots()[1].occupant, Some(11));

        let entries = registry.clear();
        assert_eq!(entries.len(), 1);
        assert!(registry.tasks().next().is_none());
        assert!(registry.slots().iter().all(|slot| slot.occupant.is_none()));
    }

    #[test]
    fn zero_handles_and_identical_handles_are_rejected() {
        let mut registry = registry();
        registry.register(10, "com.example.one", 0).unwrap();
        assert_eq!(
            registry.set_attached(10, 0, 200),
            Err(RegistryError::ZeroHandle)
        );
        assert_eq!(
            registry.set_attached(10, 100, 100),
            Err(RegistryError::SameHandle)
        );
    }

    #[test]
    fn resize_scales_density_to_keep_dp_width_constant() {
        let mut tracker = ResizeTracker::default();
        let base = tracker.register(14, 670, 1200, BASE_DPI, 0).unwrap();
        assert_eq!(
            base,
            ResizeTarget {
                width: 670,
                height: 1200,
                dpi: BASE_DPI,
            }
        );
        let half = tracker.observe(14, 335, 1200, 10).unwrap();
        assert_eq!(
            half,
            ResizeTarget {
                width: 335,
                height: 1200,
                dpi: 160,
            }
        );
        let base_dp_width = 670.0 * 160.0 / 320.0;
        let half_dp_width = f64::from(half.width) * 160.0 / f64::from(half.dpi);
        assert!((base_dp_width - half_dp_width).abs() < 0.001);
        let wider = tracker.observe(14, 900, 1200, 20).unwrap();
        assert_eq!(wider.dpi, 430);
    }

    #[test]
    fn resize_clamps_size_and_density_to_safe_bounds() {
        let mut tracker = ResizeTracker::default();
        tracker.register(14, 670, 1200, BASE_DPI, 0).unwrap();
        let tiny = tracker.observe(14, 10, 10, 10).unwrap();
        assert_eq!(
            tiny,
            ResizeTarget {
                width: MIN_RESIZE_SIZE,
                height: MIN_RESIZE_SIZE,
                dpi: MIN_RESIZE_DPI,
            }
        );
        let huge = tracker.observe(14, 100_000, 100_000, 20).unwrap();
        assert_eq!(
            huge,
            ResizeTarget {
                width: MAX_RESIZE_SIZE,
                height: MAX_RESIZE_SIZE,
                dpi: MAX_RESIZE_DPI,
            }
        );
    }

    #[test]
    fn restore_returns_a_task_to_its_baseline_target() {
        let mut tracker = ResizeTracker::default();
        let base = tracker.register(14, 670, 1200, BASE_DPI, 0).unwrap();
        tracker.observe(14, 335, 1200, 10).unwrap();
        assert_eq!(
            tracker.desired(14),
            Some(ResizeTarget {
                width: 335,
                height: 1200,
                dpi: 160,
            })
        );
        assert_eq!(tracker.restore(14, 20), Some(base));
        assert_eq!(tracker.desired(14), Some(base));
        assert_eq!(tracker.restore(99, 20), None);
    }

    #[test]
    fn resize_state_is_independent_for_each_task() {
        let mut tracker = ResizeTracker::default();
        let base = tracker.register(14, 670, 1200, BASE_DPI, 0).unwrap();
        tracker.register(15, 670, 1200, BASE_DPI, 0).unwrap();
        let half = tracker.observe(14, 335, 1200, 10).unwrap();
        assert_ne!(half, base);
        assert_eq!(tracker.desired(14), Some(half));
        assert_eq!(tracker.desired(15), Some(base));
        tracker.remove(14);
        assert_eq!(tracker.desired(14), None);
        assert_eq!(tracker.desired(15), Some(base));
    }

    #[test]
    fn a_requeued_resize_becomes_due_again() {
        let mut tracker = ResizeTracker::default();
        let base = tracker.register(14, 670, 1200, BASE_DPI, 0).unwrap();
        assert_eq!(tracker.due(RESIZE_DEBOUNCE_MS), vec![(14, base)]);
        tracker.mark_sent(14, base);
        assert!(tracker.due(RESIZE_DEBOUNCE_MS * 2).is_empty());
        tracker.requeue(14, RESIZE_DEBOUNCE_MS * 2);
        assert!(tracker.due(RESIZE_DEBOUNCE_MS * 3 - 1).is_empty());
        assert_eq!(tracker.due(RESIZE_DEBOUNCE_MS * 3), vec![(14, base)]);
    }

    #[test]
    fn resize_debounce_coalesces_to_the_latest_desired_size() {
        let mut tracker = ResizeTracker::default();
        let base = tracker.register(14, 670, 1200, BASE_DPI, 0).unwrap();
        assert!(tracker.due(RESIZE_DEBOUNCE_MS - 1).is_empty());
        assert_eq!(tracker.due(RESIZE_DEBOUNCE_MS), vec![(14, base)]);
        tracker.mark_sent(14, base);

        tracker.observe(14, 600, 1200, 200);
        tracker.observe(14, 500, 1200, 250);
        let latest = tracker.observe(14, 335, 1200, 300).unwrap();
        assert!(tracker.due(300 + RESIZE_DEBOUNCE_MS - 1).is_empty());
        assert_eq!(tracker.due(300 + RESIZE_DEBOUNCE_MS), vec![(14, latest)]);
        tracker.mark_sent(14, latest);
        assert!(tracker.due(10_000).is_empty());
        assert!(!tracker.pending());
    }
}
