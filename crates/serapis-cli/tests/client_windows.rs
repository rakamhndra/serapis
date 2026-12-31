#![cfg(windows)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serapis_agent_protocol::rpc::{Method, Request, Response, encode_response};
use serapis_cli::client::{ClientError, call, call_named};
use serapis_core::control::{CONTROL_ENDPOINT_FILE, ControlEndpoint};

const TOKEN: u64 = 0x0123_4567_89ab_cdef;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

fn unique_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "serapis-cli-win-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn request() -> Request {
    Request {
        id: 7,
        method: Method::GetStatus,
        params: "{}".to_owned(),
        deadline_ms: 5_000,
    }
}

#[test]
fn call_sends_the_token_then_the_request_over_tcp() {
    let dir = unique_dir();
    let endpoint_path = dir.join(CONTROL_ENDPOINT_FILE);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    ControlEndpoint::loopback(port, TOKEN)
        .write(&endpoint_path)
        .unwrap();

    let expected = Response {
        id: 7,
        ok: true,
        error: None,
        result: Some("\"ready\"".to_owned()),
    };
    let server_response = expected.clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        // The token is the first 8 bytes, before any frame (ADR-0014).
        let mut token = [0u8; 8];
        stream.read_exact(&mut token).unwrap();
        assert_eq!(u64::from_le_bytes(token), TOKEN);

        let mut header = [0u8; 4];
        stream.read_exact(&mut header).unwrap();
        let length = u32::from_le_bytes(header) as usize;
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).unwrap();
        stream
            .write_all(&encode_response(&server_response).unwrap())
            .unwrap();
    });

    assert_eq!(call(&endpoint_path, &request()).unwrap(), expected);
    server.join().unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn call_named_sends_a_supervisor_method_by_name() {
    let dir = unique_dir();
    let endpoint_path = dir.join(CONTROL_ENDPOINT_FILE);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    ControlEndpoint::loopback(port, TOKEN)
        .write(&endpoint_path)
        .unwrap();

    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut token = [0u8; 8];
        stream.read_exact(&mut token).unwrap();
        assert_eq!(u64::from_le_bytes(token), TOKEN);

        let mut header = [0u8; 4];
        stream.read_exact(&mut header).unwrap();
        let length = u32::from_le_bytes(header) as usize;
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).unwrap();
        // The body is `[kind u8][JSON]`; the request carries the method by name.
        let request: serde_json::Value = serde_json::from_slice(&body[1..]).unwrap();
        assert_eq!(request["method"], "session.stop");

        let response = Response {
            id: 1,
            ok: true,
            error: None,
            result: Some("\"stopping\"".to_owned()),
        };
        stream
            .write_all(&encode_response(&response).unwrap())
            .unwrap();
    });

    let response = call_named(&endpoint_path, 1, "session.stop", "{}", 5_000).unwrap();
    assert!(response.ok, "{response:?}");
    server.join().unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_endpoint_is_a_prerequisite_error() {
    let dir = unique_dir();
    let missing = dir.join(CONTROL_ENDPOINT_FILE);

    assert!(matches!(
        call(&missing, &request()),
        Err(ClientError::Endpoint { .. })
    ));

    let _ = std::fs::remove_dir_all(&dir);
}
