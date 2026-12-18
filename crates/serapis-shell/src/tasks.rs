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
            title: format!("Serapis task {task_id}"),
            host_window: None,
            guest_window: None,
            state: WindowState::Pending,
        };
        Ok(self.tasks.entry(task_id).or_insert(entry))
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
        if let Some(slot) = self.slots.get_mut(entry.scanout) {
            if slot.occupant == Some(task_id) {
                slot.occupant = None;
            }
        }
        Some(entry)
    }

    /// Clears every task on session stop and returns entries whose windows need detaching.
    pub fn clear(&mut self) -> Vec<TaskEntry> {
        let entries: Vec<TaskEntry> = self.tasks.values().cloned().collect();
        for entry in &entries {
            if let Some(slot) = self.slots.get_mut(entry.scanout) {
                if slot.occupant == Some(entry.task_id) {
                    slot.occupant = None;
                }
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
    fn three_tasks_get_three_distinct_displays_and_titles() {
        let mut registry = registry();
        let first = registry.register(10, "com.example.one", 0).unwrap().clone();
        let second = registry.register(11, "com.example.two", 2).unwrap().clone();
        let third = registry
            .register(12, "com.example.three", 3)
            .unwrap()
            .clone();

        assert_ne!(first.display_id, second.display_id);
        assert_ne!(second.display_id, third.display_id);
        assert_ne!(first.title, second.title);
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
}
