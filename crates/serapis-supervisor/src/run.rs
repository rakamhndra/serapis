//! The running supervisor: boot, then heartbeats and the driver timer.
//!
//! The event stream is read on its own task, so the 500 ms timer cannot cancel a half-read
//! frame. The caller owns the process and the transport; this function owns the decisions.

use std::time::Duration;

use serapis_agent_protocol::Kind;
use serapis_core::state::State;
use serapis_vmm_control::VmmControl;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::UnboundedSender;

use crate::control::ControlError;
use crate::driver::{Driver, DriverConfig, Step};
use crate::link::{LinkError, read_frame};
use crate::session::{SessionError, boot};

/// How often the driver runs its timer.
pub const TICK: Duration = Duration::from_millis(500);

/// The longest a single control call may hold the loop. `control-api.md` forbids an unbounded
/// call; this is the supervisor-side backstop so a stuck client cannot freeze the heartbeat loop.
const CONTROL_DEADLINE: Duration = Duration::from_secs(35);

/// What the caller should do when the loop ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Restart crosvm and run again.
    Restart,
    /// Stop the VM.
    Shutdown,
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Boot(#[from] SessionError),
    #[error(transparent)]
    Link(#[from] LinkError),
    #[error("the guest did not finish booting in time")]
    BootTimeout,
    #[error("a control call exceeded the deadline; the hvc3 stream is desynchronised")]
    ControlDesync,
}

/// The boot and timing budget for one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunConfig {
    pub token: u64,
    pub handshake_timeout: Duration,
    pub handshake_attempts: u32,
    pub boot_timeout: Duration,
    pub driver: DriverConfig,
}

impl RunConfig {
    pub fn new(token: u64) -> Self {
        Self {
            token,
            handshake_timeout: Duration::from_secs(2),
            handshake_attempts: 3,
            boot_timeout: Duration::from_secs(90),
            driver: DriverConfig::default(),
        }
    }
}

pub async fn run<R, E, C, L>(
    rpc: &mut R,
    events: E,
    control: C,
    clients: &mut tokio::sync::mpsc::Receiver<L>,
    config: RunConfig,
) -> Result<Outcome, RunError>
where
    R: AsyncRead + AsyncWrite + Unpin,
    E: AsyncRead + Unpin + Send + 'static,
    C: VmmControl,
    L: AsyncRead + AsyncWrite + Unpin,
{
    run_with_states(rpc, events, control, clients, config, None).await
}

/// As [`run`], but reports each state transition to `states`, so the supervisor can write the
/// session state file (`serapis_core::session`).
pub async fn run_with_states<R, E, C, L>(
    rpc: &mut R,
    mut events: E,
    control: C,
    clients: &mut tokio::sync::mpsc::Receiver<L>,
    config: RunConfig,
    states: Option<UnboundedSender<State>>,
) -> Result<Outcome, RunError>
where
    R: AsyncRead + AsyncWrite + Unpin,
    E: AsyncRead + Unpin + Send + 'static,
    C: VmmControl,
    L: AsyncRead + AsyncWrite + Unpin,
{
    let emit = |state: State| {
        if let Some(sender) = &states {
            let _ = sender.send(state);
        }
    };

    let mut driver = Driver::new(control, config.driver);
    driver.on_provisioned();
    driver.on_spawned();
    emit(State::Booting);

    let booted = tokio::time::timeout(
        config.boot_timeout,
        boot(
            rpc,
            &mut events,
            config.token,
            config.handshake_timeout,
            config.handshake_attempts,
        ),
    )
    .await;
    match booted {
        Ok(result) => result?,
        Err(_) => return Err(RunError::BootTimeout),
    }
    driver.on_boot_completed();
    emit(State::Ready);
    println!("handshake complete; the guest reported boot_completed");

    // Read the event stream on its own task: a timeout around `read_frame` would cancel it
    // halfway through a frame and desynchronise the stream.
    let (sender, mut receiver) = tokio::sync::mpsc::channel(16);
    let reader = tokio::spawn(async move {
        loop {
            match read_frame(&mut events).await {
                Ok(frame) => {
                    if sender.send(Ok(frame)).await.is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = sender.send(Err(error)).await;
                    break;
                }
            }
        }
    });

    let outcome = loop {
        // A control client is served without waiting for the tick. A bad client is logged and
        // dropped; it must not stop the guest.
        match clients.try_recv() {
            Ok(mut client) => {
                // Reading the client's request touches only the client, so a timeout here is
                // safe: the client is dropped and the guest stream is untouched.
                match tokio::time::timeout(
                    CONTROL_DEADLINE,
                    crate::control::read_request(&mut client),
                )
                .await
                {
                    Ok(Ok(request)) => {
                        // A reserved supervisor-level method is answered here and never forwarded
                        // to the guest: `session.stop` ends the run cleanly.
                        if let Some(id) = crate::control::supervisor_stop_id(&request) {
                            let response = crate::control::stop_response(id);
                            let _ = tokio::time::timeout(
                                CONTROL_DEADLINE,
                                crate::control::write_response(&mut client, &response),
                            )
                            .await;
                            break Ok(Outcome::Shutdown);
                        }
                        // This touches the shared `hvc3` stream, so a timeout can leave a
                        // half-written frame; a deadline overrun ends the run instead of
                        // continuing on a desynchronised stream.
                        let response = match tokio::time::timeout(
                            CONTROL_DEADLINE,
                            crate::control::guest_roundtrip(rpc, &request),
                        )
                        .await
                        {
                            Ok(Ok(response)) => response,
                            // Only `NotResponse` leaves the frame boundary intact: the guest
                            // sent a whole frame that is simply the wrong kind. Any `Link`
                            // error (a partial write, or a read cancelled by the deadline) may
                            // have left `hvc3` desynchronised, so the next read would misparse
                            // it; end the run as the deadline branch below does.
                            Ok(Err(error @ ControlError::NotResponse(_))) => {
                                eprintln!("control guest error: {error}");
                                continue;
                            }
                            Ok(Err(error)) => {
                                eprintln!("control guest error: {error}");
                                break Err(RunError::ControlDesync);
                            }
                            Err(_) => break Err(RunError::ControlDesync),
                        };
                        // Writing to the client cannot desync the guest, so a slow client is only
                        // dropped, not fatal.
                        match tokio::time::timeout(
                            CONTROL_DEADLINE,
                            crate::control::write_response(&mut client, &response),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) => eprintln!("control client error: {error}"),
                            Err(_) => {
                                eprintln!("control client did not read the response in time");
                            }
                        }
                    }
                    Ok(Err(error)) => eprintln!("control client error: {error}"),
                    Err(_) => eprintln!("control client sent no request before the deadline"),
                }
                continue;
            }
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {}
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {}
        }

        match tokio::time::timeout(TICK, receiver.recv()).await {
            Ok(Some(Ok(frame))) => {
                if frame.kind == Kind::Heartbeat {
                    driver.on_heartbeat();
                }
            }
            Ok(Some(Err(error))) => break Err(RunError::Link(error)),
            Ok(None) => break Err(RunError::Link(LinkError::Closed)),
            // No frame this tick; fall through to the timer.
            Err(_) => {}
        }

        match driver.tick() {
            Step::Restart => break Ok(Outcome::Restart),
            Step::Shutdown => break Ok(Outcome::Shutdown),
            Step::None => {}
        }
    };

    reader.abort();
    emit(match &outcome {
        Ok(Outcome::Restart) => State::Restarting,
        Ok(Outcome::Shutdown) => State::ShuttingDown,
        Err(_) => State::Failed,
    });
    outcome
}
