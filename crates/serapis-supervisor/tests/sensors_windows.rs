#![cfg(windows)]

//! Named-pipe integration tests for the Windows Cuttlefish sensors responder.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serapis_supervisor::sensors::{
    REPLY_COMMAND, SensorsHandle, encode_frame, read_frame, write_frame,
};
use tokio::io::AsyncWriteExt;
use tokio::net::windows::named_pipe::ServerOptions;

fn unique_pipe_pair(tag: &str) -> (PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let pid = std::process::id();
    (
        PathBuf::from(format!(
            r"\\.\pipe\serapis-sensors-test-{tag}-{pid}-{nanos}-control"
        )),
        PathBuf::from(format!(
            r"\\.\pipe\serapis-sensors-test-{tag}-{pid}-{nanos}-data"
        )),
    )
}

#[tokio::test]
async fn delayed_pipes_connect_answer_list_sensors_and_drain_data() {
    let (control_path, data_path) = unique_pipe_pair("roundtrip");
    let handle = SensorsHandle::spawn(control_path.clone(), data_path.clone());

    // Simulate crosvm creating the named-pipe servers slightly after prepare().
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut control_server = ServerOptions::new().create(&control_path).unwrap();
    let mut data_server = ServerOptions::new().create(&data_path).unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::try_join!(control_server.connect(), data_server.connect()).unwrap();
    })
    .await
    .expect("sensors responder should connect to both pipes");

    // Non-matching commands are ignored; `list-sensors` receives mask 0.
    write_frame(&mut control_server, 1, false, b"time:100\0")
        .await
        .unwrap();
    write_frame(&mut control_server, 1, false, b"list-sensors\0")
        .await
        .unwrap();

    // Data frames are drained concurrently without stalling control.
    for index in 0..8u32 {
        data_server
            .write_all(&encode_frame(index, false, b"sample").unwrap())
            .await
            .unwrap();
    }
    data_server.flush().await.unwrap();

    let reply = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut control_server))
        .await
        .expect("timed out waiting for list-sensors reply")
        .expect("read error from control server")
        .expect("control server hit unexpected EOF");
    assert_eq!(reply.command, REPLY_COMMAND);
    assert!(reply.is_response);
    assert_eq!(reply.payload, b"0\n");

    tokio::time::timeout(Duration::from_secs(2), handle.stop())
        .await
        .expect("stop should cancel idle reads promptly");

    // Once stopped, the client handles are dropped so the server observes EOF.
    let eof = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut control_server))
        .await
        .expect("server should observe EOF after responder stops")
        .unwrap();
    assert_eq!(eof, None);
}

#[tokio::test]
async fn stop_cancels_retry_sleep_immediately() {
    let (control_path, data_path) = unique_pipe_pair("cancel-retry");
    let handle = SensorsHandle::spawn(control_path, data_path);

    tokio::time::sleep(Duration::from_millis(50)).await;
    tokio::time::timeout(Duration::from_millis(500), handle.stop())
        .await
        .expect("stop should cancel retry-connect immediately without waiting 120 s");
}

#[tokio::test]
async fn connect_timeout_ends_task_cleanly() {
    let (control_path, data_path) = unique_pipe_pair("timeout");
    let handle =
        SensorsHandle::spawn_with_timeout(control_path, data_path, Duration::from_millis(250));

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !handle.is_finished() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "sensors task did not finish after connect timeout"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn drop_cancels_idle_responder_and_closes_pipes() {
    let (control_path, data_path) = unique_pipe_pair("drop");
    let mut control_server = ServerOptions::new().create(&control_path).unwrap();
    let data_server = ServerOptions::new().create(&data_path).unwrap();
    let handle = SensorsHandle::spawn(control_path, data_path);

    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::try_join!(control_server.connect(), data_server.connect()).unwrap();
    })
    .await
    .expect("responder should connect");

    drop(handle);

    let eof = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut control_server))
        .await
        .expect("dropping handle should close control pipe promptly")
        .unwrap();
    assert_eq!(eof, None);
}

#[tokio::test]
async fn closing_control_channel_stops_data_drain() {
    let (control_path, data_path) = unique_pipe_pair("control-eof");
    let control_server = ServerOptions::new().create(&control_path).unwrap();
    let data_server = ServerOptions::new().create(&data_path).unwrap();
    let handle = SensorsHandle::spawn(control_path, data_path);

    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::try_join!(control_server.connect(), data_server.connect()).unwrap();
    })
    .await
    .expect("responder should connect");

    // Closing only control must also stop the concurrent data drain task.
    drop(control_server);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !handle.is_finished() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "data drain task stayed open after control closed"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn control_serves_without_waiting_for_data_pipe() {
    let (control_path, data_path) = unique_pipe_pair("control-only");
    let mut control_server = ServerOptions::new().create(&control_path).unwrap();
    // Never create `data_path`: control must still answer `list-sensors`.
    let handle = SensorsHandle::spawn(control_path, data_path);

    tokio::time::timeout(Duration::from_secs(5), control_server.connect())
        .await
        .expect("control should connect even while data pipe is absent")
        .unwrap();

    write_frame(&mut control_server, 1, false, b"list-sensors\0")
        .await
        .unwrap();

    let reply = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut control_server))
        .await
        .expect("control should reply without waiting for data pipe")
        .unwrap()
        .unwrap();
    assert_eq!(reply.command, REPLY_COMMAND);
    assert!(reply.is_response);
    assert_eq!(reply.payload, b"0\n");

    tokio::time::timeout(Duration::from_millis(500), handle.stop())
        .await
        .expect("stop should cancel pending data retry immediately");
}
