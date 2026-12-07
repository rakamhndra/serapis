#![cfg(windows)]

//! An end-to-end round trip over the real Windows transport.
//!
//! The named pipes and the loopback TCP control socket are the real ones; only crosvm and the
//! guest are simulated by an in-process fake that speaks the agent protocol. This exercises the
//! transport seam, the reverse start order, the control token, the boot handshake, and the
//! control forwarding, and it is the [ADR-0014](../../../docs/adr/0014-windows-transport.md)
//! one-frame gate over the Windows transport.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serapis_agent_protocol::rpc::{
    Method, Request, Response, decode_response, encode_request, encode_response,
};
use serapis_agent_protocol::{Frame, Kind, checked_frame_len};
use serapis_core::control::{CONTROL_ENDPOINT_FILE, ControlEndpoint};
use serapis_supervisor::link::{read_frame, write_frame};
use serapis_supervisor::run::{RunConfig, run};
use serapis_supervisor::transport::{TransportOpts, Wired, connect, prepare};
use serapis_vmm_control::{ControlError, VmmControl};
use tokio::io::AsyncWriteExt;
use tokio::net::windows::named_pipe::ServerOptions;

const TOKEN: u64 = 0x1122_3344_5566_7788;

struct Noop;

impl VmmControl for Noop {
    fn pause(&self) -> Result<(), ControlError> {
        Ok(())
    }
    fn resume(&self) -> Result<(), ControlError> {
        Ok(())
    }
    fn inflate(&self, _bytes: u64) -> Result<(), ControlError> {
        Ok(())
    }
}

fn unique_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("serapis-w2-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The CLI's Windows path, inline: read the descriptor, send the token, one request/response.
async fn call_status(root: &Path) -> Response {
    use tokio::io::AsyncReadExt;

    let endpoint = ControlEndpoint::read(&root.join(CONTROL_ENDPOINT_FILE)).expect("endpoint");
    let mut stream = tokio::net::TcpStream::connect((endpoint.host.as_str(), endpoint.port))
        .await
        .expect("connect");
    stream
        .write_all(&endpoint.token.to_le_bytes())
        .await
        .expect("token");
    let request = Request {
        id: 1,
        method: Method::GetStatus,
        params: "{}".to_owned(),
        deadline_ms: 5_000,
    };
    stream
        .write_all(&encode_request(&request).unwrap())
        .await
        .expect("request");
    stream.flush().await.unwrap();

    let mut header = [0u8; 4];
    stream
        .read_exact(&mut header)
        .await
        .expect("response header");
    let total = checked_frame_len(u32::from_le_bytes(header)).unwrap();
    let mut frame = vec![0u8; total];
    frame[..4].copy_from_slice(&header);
    stream
        .read_exact(&mut frame[4..])
        .await
        .expect("response body");
    decode_response(&frame).unwrap()
}

#[tokio::test]
async fn a_status_call_round_trips_over_the_windows_transport() {
    let root = unique_root();
    let session = format!("serapis-test-{}", std::process::id());
    let rpc_name = format!(r"\\.\pipe\{session}-hvc3");
    let events_name = format!(r"\\.\pipe\{session}-hvc4");

    // The fake crosvm creates the pipe servers; on Windows crosvm is the server (ADR-0014).
    let rpc_server = ServerOptions::new().create(&rpc_name).unwrap();
    let events_server = ServerOptions::new().create(&events_name).unwrap();

    let opts = TransportOpts {
        root: root.clone(),
        session,
        sensors: false,
        sensors_host: PathBuf::new(),
        token: TOKEN,
        console_input: None,
        transfer_port: None,
        transfer_input: None,
    };

    let prepared = prepare(&opts).await.expect("prepare");
    let wired = connect(prepared).await.expect("connect");
    let Wired {
        rpc,
        events,
        mut clients,
        keepalive,
    } = wired;

    // The fake guest: boot_completed on hvc4, echo the token on hvc3, answer one GetStatus.
    let guest = tokio::spawn(async move {
        rpc_server.connect().await.unwrap();
        events_server.connect().await.unwrap();
        let mut rpc = rpc_server;
        let mut events = events_server;

        write_frame(
            &mut events,
            &Frame::new(Kind::Event, b"boot_completed".to_vec()),
        )
        .await
        .unwrap();

        let hello = read_frame(&mut rpc).await.unwrap();
        assert_eq!(hello.kind, Kind::Event);
        assert_eq!(hello.payload, TOKEN.to_le_bytes());
        write_frame(
            &mut rpc,
            &Frame::new(Kind::Event, TOKEN.to_le_bytes().to_vec()),
        )
        .await
        .unwrap();

        let request = read_frame(&mut rpc).await.unwrap();
        assert_eq!(request.kind, Kind::RpcRequest);
        let response = Response {
            id: 1,
            ok: true,
            error: None,
            result: Some("\"ready\"".to_owned()),
        };
        rpc.write_all(&encode_response(&response).unwrap())
            .await
            .unwrap();
        std::future::pending::<()>().await;
    });

    let supervisor = {
        let mut rpc = rpc;
        tokio::spawn(async move {
            run(&mut rpc, events, Noop, &mut clients, RunConfig::new(TOKEN)).await
        })
    };

    // Boot and the handshake complete on the local pipes almost at once.
    tokio::time::sleep(Duration::from_millis(500)).await;

    let response = tokio::time::timeout(Duration::from_secs(10), call_status(&root))
        .await
        .expect("the status call timed out");
    assert!(response.ok, "{response:?}");
    assert_eq!(response.result.as_deref(), Some("\"ready\""));

    supervisor.abort();
    guest.abort();
    drop(keepalive);
    let _ = std::fs::remove_dir_all(&root);
}
