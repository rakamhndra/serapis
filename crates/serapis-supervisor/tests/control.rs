//! The supervisor proxies one RPC request from a local client to the guest over `hvc3`.
//!
//! These tests use in-memory duplex streams, so they prove the proxy without a VM.

use serapis_agent_protocol::Kind;
use serapis_agent_protocol::encode;
use serapis_agent_protocol::rpc::{
    Method, Request, Response, decode_request, decode_response, encode_request, encode_response,
};
use serapis_supervisor::control::{ControlError, guest_roundtrip, read_request, write_response};
use serapis_supervisor::link::read_frame;
use tokio::io::AsyncWriteExt;

fn status_request() -> Request {
    Request {
        id: 7,
        method: Method::GetStatus,
        params: "{}".to_owned(),
        deadline_ms: 5_000,
    }
}

#[tokio::test]
async fn forwards_the_request_and_returns_the_response() {
    let (mut guest_host, mut guest_agent) = tokio::io::duplex(4096);
    let (mut client_host, mut client_cli) = tokio::io::duplex(4096);

    let response = Response {
        id: 7,
        ok: true,
        error: None,
        result: Some("\"ready\"".to_owned()),
    };
    let agent_response = response.clone();

    let agent = tokio::spawn(async move {
        let frame = read_frame(&mut guest_agent).await.unwrap();
        assert_eq!(frame.kind, Kind::RpcRequest);
        let request = decode_request(&encode(&frame).unwrap()).unwrap();
        assert_eq!(request.id, 7);
        assert_eq!(request.method, Method::GetStatus);

        guest_agent
            .write_all(&encode_response(&agent_response).unwrap())
            .await
            .unwrap();
    });

    client_cli
        .write_all(&encode_request(&status_request()).unwrap())
        .await
        .unwrap();

    let request = read_request(&mut client_host).await.unwrap();
    let reply = guest_roundtrip(&mut guest_host, &request).await.unwrap();
    write_response(&mut client_host, &reply).await.unwrap();

    let frame = read_frame(&mut client_cli).await.unwrap();
    assert_eq!(frame.kind, Kind::RpcResponse);
    assert_eq!(decode_response(&encode(&frame).unwrap()).unwrap(), response);

    agent.await.unwrap();
}

#[tokio::test]
async fn forwards_a_stop_app_request_and_returns_ok() {
    let (mut guest_host, mut guest_agent) = tokio::io::duplex(4096);
    let (mut client_host, mut client_cli) = tokio::io::duplex(4096);

    let agent = tokio::spawn(async move {
        let frame = read_frame(&mut guest_agent).await.unwrap();
        assert_eq!(frame.kind, Kind::RpcRequest);
        let request = decode_request(&encode(&frame).unwrap()).unwrap();
        assert_eq!(request.id, 9);
        assert_eq!(request.method, Method::StopApp);

        let response = Response {
            id: 9,
            ok: true,
            error: None,
            result: Some("\"ok\"".to_owned()),
        };
        guest_agent
            .write_all(&encode_response(&response).unwrap())
            .await
            .unwrap();
    });

    let stop = Request {
        id: 9,
        method: Method::StopApp,
        params: r#"{"package_name":"com.android.settings","package":"com.android.settings"}"#
            .to_owned(),
        deadline_ms: 5_000,
    };
    client_cli
        .write_all(&encode_request(&stop).unwrap())
        .await
        .unwrap();

    let request = read_request(&mut client_host).await.unwrap();
    let reply = guest_roundtrip(&mut guest_host, &request).await.unwrap();
    write_response(&mut client_host, &reply).await.unwrap();

    let frame = read_frame(&mut client_cli).await.unwrap();
    assert_eq!(frame.kind, Kind::RpcResponse);
    let response = decode_response(&encode(&frame).unwrap()).unwrap();
    assert_eq!(response.id, 9);
    assert!(response.ok);
    assert_eq!(response.result.as_deref(), Some("\"ok\""));

    agent.await.unwrap();
}

#[tokio::test]
async fn a_non_request_from_the_client_is_rejected() {
    let (_guest_host, _guest_agent) = tokio::io::duplex(4096);
    let (mut client_host, mut client_cli) = tokio::io::duplex(4096);

    client_cli
        .write_all(
            &encode(&serapis_agent_protocol::Frame::new(
                Kind::RpcResponse,
                b"{}".to_vec(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();

    let error = read_request(&mut client_host).await.unwrap_err();

    assert!(matches!(error, ControlError::NotRequest(Kind::RpcResponse)));
}

#[tokio::test]
async fn a_non_response_from_the_agent_is_rejected() {
    let (mut guest_host, mut guest_agent) = tokio::io::duplex(4096);
    let (mut client_host, mut client_cli) = tokio::io::duplex(4096);

    let agent = tokio::spawn(async move {
        let frame = read_frame(&mut guest_agent).await.unwrap();
        assert_eq!(frame.kind, Kind::RpcRequest);
        guest_agent
            .write_all(
                &encode(&serapis_agent_protocol::Frame::new(
                    Kind::Event,
                    b"surprise".to_vec(),
                ))
                .unwrap(),
            )
            .await
            .unwrap();
    });

    client_cli
        .write_all(&encode_request(&status_request()).unwrap())
        .await
        .unwrap();

    let request = read_request(&mut client_host).await.unwrap();
    let error = guest_roundtrip(&mut guest_host, &request)
        .await
        .unwrap_err();

    assert!(matches!(error, ControlError::NotResponse(Kind::Event)));
    agent.await.unwrap();
}
