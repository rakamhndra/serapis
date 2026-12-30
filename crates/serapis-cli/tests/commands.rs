use base64::Engine;
use serapis_agent_protocol::rpc::{Method, Response};
use serapis_cli::commands::{
    INSTALL_CHUNK, app_icon_request, app_label_request, decode_screenshot, install_begin_request,
    install_chunk_request, install_commit_request, launch_request, list_packages_request,
    runtime_stats_request, screenshot_request, status_request, stop_request,
};

#[test]
fn a_status_request_asks_for_get_status() {
    let request = status_request(1);
    assert_eq!(request.id, 1);
    assert_eq!(request.method, Method::GetStatus);
    assert_eq!(request.params, "{}");
    assert!(request.deadline_ms > 0);
}

#[test]
fn a_launch_request_carries_the_package_under_both_names() {
    let request = launch_request(2, "com.example.app", None);
    assert_eq!(request.method, Method::LaunchApp);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    // `package_name` is the control-api field; `package` keeps images built before it working.
    assert_eq!(params["package_name"], "com.example.app");
    assert_eq!(params["package"], "com.example.app");
    assert!(params.get("display_id").is_none(), "{params}");
}

#[test]
fn a_launch_request_carries_display_id_only_when_given() {
    let plain = launch_request(2, "com.example.app", None);
    let params: serde_json::Value = serde_json::from_str(&plain.params).unwrap();
    assert!(params.get("display_id").is_none(), "{params}");

    let targeted = launch_request(2, "com.example.app", Some(1));
    assert_eq!(targeted.method, Method::LaunchApp);
    let params: serde_json::Value = serde_json::from_str(&targeted.params).unwrap();
    assert_eq!(params["package_name"], "com.example.app");
    assert_eq!(params["display_id"], 1);
}

#[test]
fn a_stop_request_asks_to_stop_the_package() {
    let request = stop_request(5, "com.example.app");
    assert_eq!(request.id, 5);
    assert_eq!(request.method, Method::StopApp);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(params["package_name"], "com.example.app");
    assert_eq!(params["package"], "com.example.app");
    assert_eq!(request.deadline_ms, 5_000);
}

#[test]
fn a_list_request_asks_for_list_packages() {
    let request = list_packages_request(4);
    assert_eq!(request.id, 4);
    assert_eq!(request.method, Method::ListPackages);
    assert_eq!(request.params, "{}");
}

#[test]
fn a_screenshot_request_asks_for_the_screenshot() {
    let request = screenshot_request(3, "com.example.app");
    assert_eq!(request.method, Method::GetScreenshot);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(params["package"], "com.example.app");
}

#[test]
fn a_runtime_stats_request_asks_for_get_runtime_stats() {
    let request = runtime_stats_request(12);
    assert_eq!(request.id, 12);
    assert_eq!(request.method, Method::GetRuntimeStats);
    assert_eq!(request.params, "{}");
    assert_eq!(request.deadline_ms, 5_000);
}

#[test]
fn an_app_icon_request_asks_for_the_named_package() {
    let request = app_icon_request(13, "com.android.settings").unwrap();
    assert_eq!(request.id, 13);
    assert_eq!(request.method, Method::GetAppIcon);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(
        params,
        serde_json::json!({ "package_name": "com.android.settings" })
    );
    assert!(app_icon_request(13, "   ").is_err());
}

#[test]
fn an_app_label_request_asks_for_the_named_package() {
    let request = app_label_request(13, "com.android.settings").unwrap();
    assert_eq!(request.id, 13);
    assert_eq!(request.method, Method::GetAppLabel);
    assert_eq!(request.deadline_ms, 5_000);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(
        params,
        serde_json::json!({
            "package_name": "com.android.settings",
            "package": "com.android.settings",
        })
    );
    assert!(app_label_request(13, "   ").is_err());
}

#[test]
fn a_screenshot_response_is_base64_decoded() {
    let png = b"\x89PNG\r\n\x1a\n".to_vec();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    let response = Response {
        id: 3,
        ok: true,
        error: None,
        result: Some(encoded),
    };

    assert_eq!(decode_screenshot(&response).unwrap(), png);
}

#[test]
fn an_error_response_is_reported_instead_of_decoded() {
    let response = Response {
        id: 3,
        ok: false,
        error: Some("boom".to_owned()),
        result: None,
    };

    assert_eq!(decode_screenshot(&response).unwrap_err(), "boom");
}

#[test]
fn an_install_begin_request_carries_the_size_and_name() {
    let request = install_begin_request(10, "app.apk", 2_360_517, true);
    assert_eq!(request.method, Method::InstallPackage);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(params["mode"], "begin");
    assert_eq!(params["name"], "app.apk");
    assert_eq!(params["size"], 2_360_517);
    assert_eq!(params["reinstall"], true);
}

#[test]
fn an_install_chunk_round_trips_the_bytes() {
    let raw = vec![0xAB, 0xCD, 0xEF, 0x00, 0xFF];
    let request = install_chunk_request(11, &raw);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(params["mode"], "chunk");
    let encoded = params["data"].as_str().unwrap();
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap(),
        raw
    );
}

#[test]
fn a_full_install_chunk_stays_under_the_frame_cap() {
    let chunk = vec![0u8; INSTALL_CHUNK];
    let request = install_chunk_request(11, &chunk);
    let bytes = serapis_agent_protocol::rpc::encode_request(&request).unwrap();
    assert!(
        bytes.len() <= serapis_agent_protocol::MAX_FRAME_BYTES,
        "encoded chunk is {} bytes",
        bytes.len()
    );
}

#[test]
fn an_install_commit_asks_to_commit() {
    let request = install_commit_request(12);
    let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
    assert_eq!(params["mode"], "commit");
}
