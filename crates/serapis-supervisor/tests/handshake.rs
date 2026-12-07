use std::time::Duration;

use serapis_agent_protocol::{Frame, Kind, encode};
use serapis_supervisor::handshake::{HandshakeError, handshake};
use serapis_supervisor::link::{read_frame, write_frame};
use tokio::io::AsyncWriteExt;

/// Keeps the guest end open until the runtime is dropped.
///
/// A fake that returns right after writing closes its end of the duplex, which can discard the
/// reply before the client reads it. The real agent stays connected, so the fake does too.
async fn park() {
    std::future::pending::<()>().await;
}

#[tokio::test]
async fn a_correct_echo_passes() {
    let (mut host, mut agent) = tokio::io::duplex(1024);
    tokio::spawn(async move {
        let frame = read_frame(&mut agent).await.unwrap();
        write_frame(&mut agent, &Frame::new(Kind::Event, frame.payload))
            .await
            .unwrap();
        park().await;
    });

    handshake(&mut host, 0x1234_5678, Duration::from_secs(2), 3)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_wrong_echo_is_rejected_at_once() {
    let (mut host, mut agent) = tokio::io::duplex(1024);
    tokio::spawn(async move {
        let _ = read_frame(&mut agent).await.unwrap();
        write_frame(
            &mut agent,
            &Frame::new(Kind::Event, 0u64.to_le_bytes().to_vec()),
        )
        .await
        .unwrap();
        park().await;
    });

    let error = handshake(&mut host, 42, Duration::from_secs(2), 3)
        .await
        .unwrap_err();

    assert!(matches!(error, HandshakeError::Rejected), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_silent_agent_is_retried_and_then_gives_up() {
    let (mut host, _agent) = tokio::io::duplex(1024);

    let error = handshake(&mut host, 42, Duration::from_secs(2), 3)
        .await
        .unwrap_err();

    assert!(matches!(error, HandshakeError::Attempts(3)), "{error}");
}

/// A reply that reaches the host in two pieces, separated by more than one attempt timeout, must
/// still be read as a single frame: a timeout that fires mid-frame must keep the bytes already
/// read instead of losing them and reinterpreting the payload as a length header.
#[tokio::test(start_paused = true)]
async fn a_reply_split_across_a_timeout_is_still_read() {
    let (mut host, mut agent) = tokio::io::duplex(1024);
    tokio::spawn(async move {
        let token = read_frame(&mut agent).await.unwrap();
        let reply = encode(&Frame::new(Kind::Event, token.payload)).unwrap();
        // The 4-byte header plus 2 payload bytes; the rest arrives after the first timeout.
        let (first, rest) = reply.split_at(6);
        agent.write_all(first).await.unwrap();
        agent.flush().await.unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        agent.write_all(rest).await.unwrap();
        agent.flush().await.unwrap();
        park().await;
    });

    handshake(&mut host, 0x1234_5678, Duration::from_secs(2), 3)
        .await
        .unwrap();
}
