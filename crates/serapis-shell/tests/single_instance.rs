use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serapis_shell::single_instance::{
    InstanceClaim, IpcCommand, IpcError, MAX_LINE_BYTES, claim_or_bind, forward, handle_connection,
    spawn_listener,
};
use serapis_shell::wake::{Wake, WakeSink};

fn listener_wake() -> Wake {
    Wake::deferred()
}

struct ChannelSink(mpsc::Sender<()>);

impl WakeSink for ChannelSink {
    fn wake(&self) {
        let _ = self.0.send(());
    }

    fn wake_after(&self, _delay: Duration) {}
}

#[test]
fn focus_command_round_trips_over_ephemeral_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = spawn_listener(listener, listener_wake());
    assert_eq!(
        forward([port], &IpcCommand::Focus, Duration::from_millis(250)).unwrap(),
        Some(port)
    );
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        IpcCommand::Focus
    );
}

#[test]
fn focus_command_wakes_the_listener() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let wake = Wake::deferred();
    let (woke_sender, woke) = mpsc::channel();
    assert!(wake.attach(Arc::new(ChannelSink(woke_sender))));
    let received = spawn_listener(listener, wake);
    assert_eq!(
        forward([port], &IpcCommand::Focus, Duration::from_millis(250)).unwrap(),
        Some(port)
    );
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        IpcCommand::Focus
    );
    woke.recv_timeout(Duration::from_secs(2)).unwrap();
}

#[test]
fn install_apk_command_round_trips_over_ephemeral_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = spawn_listener(listener, listener_wake());
    let apk = PathBuf::from("samples/demo.apk");
    let expected = std::fs::canonicalize(&apk)
        .or_else(|_| std::path::absolute(&apk))
        .unwrap();
    assert_eq!(
        forward(
            [port],
            &IpcCommand::InstallApk(apk),
            Duration::from_millis(250)
        )
        .unwrap(),
        Some(port)
    );
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        IpcCommand::InstallApk(expected)
    );
}

#[test]
fn launch_app_command_round_trips_over_ephemeral_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = spawn_listener(listener, listener_wake());
    let command = IpcCommand::LaunchApp {
        package: "com.example.app".to_owned(),
    };
    assert_eq!(
        forward([port], &command, Duration::from_millis(250)).unwrap(),
        Some(port)
    );
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        command
    );
}

#[test]
fn launch_app_rejects_invalid_packages_on_encode() {
    for package in ["", "nodot", "../evil", "com..bad"] {
        let command = IpcCommand::LaunchApp {
            package: package.to_owned(),
        };
        assert_eq!(
            forward([], &command, Duration::from_millis(250)),
            Err(IpcError::InvalidCommand),
            "package {package:?} must be rejected"
        );
    }
}

#[test]
fn launch_app_invalid_line_is_rejected_by_handler() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = TcpStream::connect(addr).unwrap();
    let (server, _) = listener.accept().unwrap();
    let handle = std::thread::spawn(move || handle_connection(server, Duration::from_millis(250)));
    client
        .write_all(b"SERAPIS_IPC_V1 LAUNCH_APP\t../evil\n")
        .unwrap();
    assert_eq!(handle.join().unwrap(), Err(IpcError::InvalidCommand));
}

#[test]
fn launch_app_empty_package_is_rejected_by_handler() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = TcpStream::connect(addr).unwrap();
    let (server, _) = listener.accept().unwrap();
    let handle = std::thread::spawn(move || handle_connection(server, Duration::from_millis(250)));
    client.write_all(b"SERAPIS_IPC_V1 LAUNCH_APP\t\n").unwrap();
    assert_eq!(handle.join().unwrap(), Err(IpcError::InvalidCommand));
}

#[test]
fn foreign_protocol_reply_is_not_treated_as_serapis() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
        }
    });
    assert_eq!(
        forward([port], &IpcCommand::Focus, Duration::from_millis(250)).unwrap(),
        None
    );
}

#[test]
fn bogus_command_prefix_is_rejected_without_panicking() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = TcpStream::connect(addr).unwrap();
    let (server, _) = listener.accept().unwrap();
    let handle = std::thread::spawn(move || handle_connection(server, Duration::from_millis(250)));
    client.write_all(b"NOT_SERAPIS FOCUS\n").unwrap();
    assert!(handle.join().unwrap().is_err());
}

#[test]
fn non_utf8_line_is_rejected_without_panicking() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = TcpStream::connect(addr).unwrap();
    let (server, _) = listener.accept().unwrap();
    let handle = std::thread::spawn(move || handle_connection(server, Duration::from_millis(250)));
    client
        .write_all(b"SERAPIS_IPC_V1 INSTALL_APK\t\xff\xfe\n")
        .unwrap();
    assert!(handle.join().unwrap().is_err());
}

#[test]
fn setup_command_round_trips_over_ipc() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = spawn_listener(listener, listener_wake());
    assert_eq!(
        forward([port], &IpcCommand::Setup, Duration::from_millis(250)).unwrap(),
        Some(port)
    );
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        IpcCommand::Setup
    );
}

#[test]
fn bind_race_probes_the_winner_once_before_moving_on() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = spawn_listener(listener, listener_wake());
    let claim = claim_or_bind([port], &IpcCommand::Focus, Duration::from_millis(250)).unwrap();
    assert_eq!(claim, InstanceClaim::Forwarded(port));
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        IpcCommand::Focus
    );
}

#[test]
fn a_slow_peer_does_not_block_the_accept_loop() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = spawn_listener(listener, listener_wake());
    let _slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
    assert_eq!(
        forward([port], &IpcCommand::Focus, Duration::from_millis(150)).unwrap(),
        Some(port)
    );
    assert_eq!(
        received.recv_timeout(Duration::from_secs(2)).unwrap(),
        IpcCommand::Focus
    );
}

#[test]
fn oversized_payload_is_rejected_cleanly() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = TcpStream::connect(addr).unwrap();
    let (server, _) = listener.accept().unwrap();
    let handle = std::thread::spawn(move || handle_connection(server, Duration::from_millis(250)));
    let mut payload = b"SERAPIS_IPC_V1 INSTALL_APK\t".to_vec();
    payload.extend(std::iter::repeat_n(b'a', MAX_LINE_BYTES + 64));
    payload.push(b'\n');
    client.write_all(&payload).unwrap();
    assert!(handle.join().unwrap().is_err());
}
