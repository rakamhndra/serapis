use std::sync::{Arc, Mutex};
use std::time::Duration;

use serapis_agent_protocol::rpc::{
    Method, Request, Response, decode_response, encode_request, encode_response,
};
use serapis_agent_protocol::{Frame, Kind, encode};
use serapis_supervisor::link::{read_frame, write_frame};
use serapis_supervisor::run::{Outcome, RunConfig, RunError, run};
use serapis_vmm_control::{ControlError, VmmControl};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Default)]
struct FakeControl {
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl VmmControl for FakeControl {
    fn pause(&self) -> Result<(), ControlError> {
        self.calls.lock().unwrap().push("pause");
        Ok(())
    }

    fn resume(&self) -> Result<(), ControlError> {
        self.calls.lock().unwrap().push("resume");
        Ok(())
    }

    fn inflate(&self, _bytes: u64) -> Result<(), ControlError> {
        Ok(())
    }
}

/// Keeps the fake agent connected after the handshake and the boot event.
async fn park() {
    std::future::pending::<()>().await;
}

/// A control channel with no clients, so the proxy branch stays idle.
fn no_clients() -> mpsc::Receiver<tokio::io::DuplexStream> {
    let (_tx, rx) = mpsc::channel(1);
    rx
}

fn status_request() -> Request {
    Request {
        id: 7,
        method: Method::GetStatus,
        params: "{}".to_owned(),
        deadline_ms: 5_000,
    }
}

#[tokio::test(start_paused = true)]
async fn a_silent_guest_after_boot_asks_for_a_restart() {
    let (mut rpc_host, mut rpc_agent) = tokio::io::duplex(1024);
    let (events_host, mut events_agent) = tokio::io::duplex(1024);

    tokio::spawn(async move {
        write_frame(
            &mut events_agent,
            &Frame::new(Kind::Event, b"sys.boot_completed=1".to_vec()),
        )
        .await
        .unwrap();
        let frame = read_frame(&mut rpc_agent).await.unwrap();
        write_frame(&mut rpc_agent, &Frame::new(Kind::Event, frame.payload))
            .await
            .unwrap();
        park().await;
    });

    let mut clients = no_clients();
    let outcome = run(
        &mut rpc_host,
        events_host,
        FakeControl::default(),
        &mut clients,
        RunConfig::new(7),
    )
    .await
    .unwrap();

    assert_eq!(outcome, Outcome::Restart);
}

#[tokio::test(start_paused = true)]
async fn a_boot_that_never_finishes_is_a_timeout() {
    let (mut rpc_host, _rpc_agent) = tokio::io::duplex(1024);
    let (events_host, _events_agent) = tokio::io::duplex(1024);

    let mut config = RunConfig::new(7);
    config.boot_timeout = Duration::from_millis(100);

    let mut clients = no_clients();
    let error = run(
        &mut rpc_host,
        events_host,
        FakeControl::default(),
        &mut clients,
        config,
    )
    .await
    .unwrap_err();

    assert!(matches!(error, RunError::BootTimeout), "{error}");
}

#[tokio::test]
async fn an_invalid_frame_after_boot_is_an_error() {
    let (mut rpc_host, mut rpc_agent) = tokio::io::duplex(1024);
    let (events_host, mut events_agent) = tokio::io::duplex(1024);

    tokio::spawn(async move {
        write_frame(
            &mut events_agent,
            &Frame::new(Kind::Event, b"sys.boot_completed=1".to_vec()),
        )
        .await
        .unwrap();
        let frame = read_frame(&mut rpc_agent).await.unwrap();
        write_frame(&mut rpc_agent, &Frame::new(Kind::Event, frame.payload))
            .await
            .unwrap();
        // An oversized declared length is rejected from the header alone.
        events_agent
            .write_all(&[0xFF, 0xFF, 0xFF, 0xFF])
            .await
            .unwrap();
        park().await;
    });

    let mut clients = no_clients();
    let error = run(
        &mut rpc_host,
        events_host,
        FakeControl::default(),
        &mut clients,
        RunConfig::new(7),
    )
    .await
    .unwrap_err();

    assert!(matches!(error, RunError::Link(_)), "{error}");
}

#[tokio::test]
async fn a_control_request_is_forwarded_to_the_agent() {
    let (mut rpc_host, mut rpc_agent) = tokio::io::duplex(4096);
    let (events_host, mut events_agent) = tokio::io::duplex(4096);
    let (client_host, mut client_side) = tokio::io::duplex(4096);
    let (tx, mut clients) = mpsc::channel(1);
    tx.send(client_host).await.unwrap();
    drop(tx);

    let response = Response {
        id: 7,
        ok: true,
        error: None,
        result: Some("\"ready\"".to_owned()),
    };
    let agent_response = response.clone();
    tokio::spawn(async move {
        write_frame(
            &mut events_agent,
            &Frame::new(Kind::Event, b"boot_completed".to_vec()),
        )
        .await
        .unwrap();
        let token = read_frame(&mut rpc_agent).await.unwrap();
        write_frame(&mut rpc_agent, &Frame::new(Kind::Event, token.payload))
            .await
            .unwrap();
        let request = read_frame(&mut rpc_agent).await.unwrap();
        assert_eq!(request.kind, Kind::RpcRequest);
        rpc_agent
            .write_all(&encode_response(&agent_response).unwrap())
            .await
            .unwrap();
        park().await;
    });

    client_side
        .write_all(&encode_request(&status_request()).unwrap())
        .await
        .unwrap();

    let handle = tokio::spawn(async move {
        run(
            &mut rpc_host,
            events_host,
            FakeControl::default(),
            &mut clients,
            RunConfig::new(7),
        )
        .await
    });

    let frame = read_frame(&mut client_side).await.unwrap();
    assert_eq!(frame.kind, Kind::RpcResponse);
    assert_eq!(decode_response(&encode(&frame).unwrap()).unwrap(), response);

    handle.abort();
}

#[tokio::test]
async fn a_supervisor_stop_is_answered_locally_and_ends_the_run() {
    let (mut rpc_host, mut rpc_agent) = tokio::io::duplex(4096);
    let (events_host, mut events_agent) = tokio::io::duplex(4096);
    let (client_host, mut client_side) = tokio::io::duplex(4096);
    let (tx, mut clients) = mpsc::channel(1);
    tx.send(client_host).await.unwrap();
    drop(tx);

    tokio::spawn(async move {
        write_frame(
            &mut events_agent,
            &Frame::new(Kind::Event, b"boot_completed".to_vec()),
        )
        .await
        .unwrap();
        let token = read_frame(&mut rpc_agent).await.unwrap();
        write_frame(&mut rpc_agent, &Frame::new(Kind::Event, token.payload))
            .await
            .unwrap();
        // A stop must not reach the guest, so no RpcRequest is written to `rpc_agent`.
        park().await;
    });

    let stop = serde_json::json!({
        "id": 9,
        "method": "session.stop",
        "params": "{}",
        "deadline_ms": 5_000,
    });
    let frame = Frame::new(Kind::RpcRequest, serde_json::to_vec(&stop).unwrap());
    client_side
        .write_all(&encode(&frame).unwrap())
        .await
        .unwrap();

    let handle = tokio::spawn(async move {
        run(
            &mut rpc_host,
            events_host,
            FakeControl::default(),
            &mut clients,
            RunConfig::new(7),
        )
        .await
    });

    let reply = read_frame(&mut client_side).await.unwrap();
    assert_eq!(reply.kind, Kind::RpcResponse);
    let response = decode_response(&encode(&reply).unwrap()).unwrap();
    assert_eq!(response.id, 9);
    assert!(response.ok, "{response:?}");

    assert_eq!(handle.await.unwrap().unwrap(), Outcome::Shutdown);
}

#[tokio::test(start_paused = true)]
async fn a_link_error_during_a_control_call_ends_the_run_as_a_desync() {
    let (mut rpc_host, mut rpc_agent) = tokio::io::duplex(4096);
    let (events_host, mut events_agent) = tokio::io::duplex(4096);
    let (client_host, mut client_side) = tokio::io::duplex(4096);
    let (tx, mut clients) = mpsc::channel(1);
    tx.send(client_host).await.unwrap();
    drop(tx);

    tokio::spawn(async move {
        write_frame(
            &mut events_agent,
            &Frame::new(Kind::Event, b"boot_completed".to_vec()),
        )
        .await
        .unwrap();
        let token = read_frame(&mut rpc_agent).await.unwrap();
        write_frame(&mut rpc_agent, &Frame::new(Kind::Event, token.payload))
            .await
            .unwrap();
        // Read the forwarded request, then close the guest end. The supervisor's read of the
        // response fails with a link error, which leaves `hvc3`'s frame boundary unknown.
        let _ = read_frame(&mut rpc_agent).await.unwrap();
        drop(rpc_agent);
    });

    client_side
        .write_all(&encode_request(&status_request()).unwrap())
        .await
        .unwrap();

    let error = run(
        &mut rpc_host,
        events_host,
        FakeControl::default(),
        &mut clients,
        RunConfig::new(7),
    )
    .await
    .unwrap_err();

    assert!(matches!(error, RunError::ControlDesync), "{error}");
}
