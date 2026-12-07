//! Supervisor state machine.
//!
//! The state diagram is in the design document (§3.4). Transitions are an explicit table: an
//! unknown pair changes nothing, so a late or duplicated event cannot move the supervisor into a
//! state the diagram does not allow.

/// What the supervisor is doing. Every state has a UI consequence in design §3.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Unprovisioned,
    Provisioning,
    Cold,
    Booting,
    Ready,
    Dozing,
    Restarting,
    ShuttingDown,
    Failed,
}

impl State {
    /// The lowercase name, the same string the state file uses.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Unprovisioned => "unprovisioned",
            State::Provisioning => "provisioning",
            State::Cold => "cold",
            State::Booting => "booting",
            State::Ready => "ready",
            State::Dozing => "dozing",
            State::Restarting => "restarting",
            State::ShuttingDown => "shutting_down",
            State::Failed => "failed",
        }
    }
}

/// Inputs that can move the supervisor. External watches (boot timeout, agent death) are
/// events too, not special cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    ProvisionStart,
    Provisioned,
    Spawned,
    BootCompleted,
    Idle,
    Wake,
    ShutdownRequested,
    BootTimeout,
    AgentDied,
    /// A restart was requested (a missed heartbeat, not a boot timeout).
    Restart,
}

#[derive(Debug)]
pub struct Supervisor {
    state: State,
    restarts: u8,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self {
            state: State::Unprovisioned,
            restarts: 0,
        }
    }
}

impl Supervisor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn restarts(&self) -> u8 {
        self.restarts
    }

    pub fn apply(&mut self, event: Event) {
        self.state = match (self.state, event) {
            (State::Unprovisioned, Event::ProvisionStart) => State::Provisioning,
            (State::Provisioning, Event::Provisioned) => State::Cold,
            (State::Cold, Event::Spawned) => State::Booting,
            (State::Booting, Event::BootCompleted) => State::Ready,
            (State::Booting, Event::BootTimeout) if self.restarts == 0 => {
                self.restarts += 1;
                State::Restarting
            }
            (State::Booting, Event::BootTimeout) => State::Failed,
            (State::Restarting, Event::Spawned) => State::Booting,
            (State::Booting, Event::Restart)
            | (State::Ready, Event::Restart)
            | (State::Dozing, Event::Restart) => State::Restarting,
            (State::Ready, Event::Idle) => State::Dozing,
            (State::Dozing, Event::Wake) => State::Ready,
            (State::Dozing, Event::ShutdownRequested) => State::ShuttingDown,
            (State::ShuttingDown, Event::Provisioned) => State::Cold,
            (State::Ready, Event::AgentDied) | (State::Dozing, Event::AgentDied) => State::Failed,
            (state, _) => state,
        };
    }
}
