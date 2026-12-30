use serapis_agent_protocol::rpc::{
    Method, Request, Response, decode_request, encode_request, parse_app_label,
    parse_launch_task_id,
};
use serapis_agent_protocol::stats::{MAX_MEM_AVAIL_KB, MAX_SURFACE_LAYERS, parse_runtime_stats};
use serapis_agent_protocol::{Frame, Kind, encode};

#[test]
fn a_request_round_trips_with_its_id_and_method() {
    let request = Request {
        id: 7,
        method: Method::LaunchApp,
        params: r#"{"package":"org.example"}"#.to_owned(),
        deadline_ms: 30_000,
    };

    let bytes = encode_request(&request).unwrap();
    let decoded = decode_request(&bytes).unwrap();
    assert_eq!(decoded, request);
}

#[test]
fn the_stop_app_method_serializes_to_stop_app_and_round_trips() {
    let request = Request {
        id: 8,
        method: Method::StopApp,
        params: r#"{"package_name":"org.example"}"#.to_owned(),
        deadline_ms: 5_000,
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["method"], "stop_app");

    let bytes = encode_request(&request).unwrap();
    assert_eq!(decode_request(&bytes).unwrap(), request);
}

#[test]
fn the_resize_task_method_serializes_to_resize_task_and_round_trips() {
    let request = Request {
        id: 9,
        method: Method::ResizeTask,
        params: r#"{"task_id":14,"width":335,"height":1200,"dpi":160}"#.to_owned(),
        deadline_ms: 5_000,
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["method"], "resize_task");

    let bytes = encode_request(&request).unwrap();
    assert_eq!(decode_request(&bytes).unwrap(), request);
}

#[test]
fn the_close_task_method_serializes_to_close_task_and_round_trips() {
    let request = Request {
        id: 10,
        method: Method::CloseTask,
        params: r#"{"task_id":14}"#.to_owned(),
        deadline_ms: 5_000,
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["method"], "close_task");

    let bytes = encode_request(&request).unwrap();
    assert_eq!(decode_request(&bytes).unwrap(), request);
}

#[test]
fn the_get_app_icon_method_serializes_to_get_app_icon_and_round_trips() {
    let request = Request {
        id: 11,
        method: Method::GetAppIcon,
        params: r#"{"package_name":"com.android.settings"}"#.to_owned(),
        deadline_ms: 5_000,
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["method"], "get_app_icon");

    let bytes = encode_request(&request).unwrap();
    assert_eq!(decode_request(&bytes).unwrap(), request);
}

#[test]
fn the_get_runtime_stats_method_serializes_to_get_runtime_stats_and_round_trips() {
    let request = Request {
        id: 12,
        method: Method::GetRuntimeStats,
        params: "{}".to_owned(),
        deadline_ms: 5_000,
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["method"], "get_runtime_stats");

    let bytes = encode_request(&request).unwrap();
    assert_eq!(decode_request(&bytes).unwrap(), request);
}

#[test]
fn the_get_app_label_method_serializes_to_get_app_label_and_round_trips() {
    let request = Request {
        id: 13,
        method: Method::GetAppLabel,
        params: r#"{"package_name":"com.android.settings"}"#.to_owned(),
        deadline_ms: 5_000,
    };

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["method"], "get_app_label");

    let bytes = encode_request(&request).unwrap();
    assert_eq!(decode_request(&bytes).unwrap(), request);
}

#[test]
fn app_label_parses_both_wire_shapes_and_rejects_missing_or_blank_fields() {
    let expected = serapis_agent_protocol::rpc::AppLabel {
        package_name: "com.android.settings".to_owned(),
        label: "Settings".to_owned(),
    };
    let raw = r#"{"package_name":"com.android.settings","label":"Settings"}"#;
    assert_eq!(parse_app_label(Some(raw)).unwrap(), expected);
    let quoted = serde_json::to_string(raw).unwrap();
    assert_eq!(parse_app_label(Some(&quoted)).unwrap(), expected);

    for case in [
        r#"{"package_name":"com.android.settings"}"#,
        r#"{"label":"Settings"}"#,
        r#"{"package_name":"","label":"Settings"}"#,
        r#"{"package_name":"com.android.settings","label":"  "}"#,
        r#"{"package_name":1,"label":"Settings"}"#,
        "{}",
        "not json",
    ] {
        assert!(parse_app_label(Some(case)).is_err(), "must reject {case}");
    }
    assert!(parse_app_label(None).is_err());
}

#[test]
fn runtime_stats_parse_both_wire_shapes_and_reject_out_of_range_values() {
    let expected = serapis_agent_protocol::stats::RuntimeStats {
        surface_layers: 128,
        mem_avail_kb: 1_234_567,
    };
    let raw = r#"{"surface_layers":128,"mem_avail_kb":1234567}"#;
    assert_eq!(parse_runtime_stats(Some(raw)).unwrap(), expected);
    let quoted = serde_json::to_string(raw).unwrap();
    assert_eq!(parse_runtime_stats(Some(&quoted)).unwrap(), expected);

    let bad = [
        r#"{"surface_layers":0,"mem_avail_kb":1}"#.to_owned(),
        format!(
            r#"{{"surface_layers":{},"mem_avail_kb":1}}"#,
            MAX_SURFACE_LAYERS + 1
        ),
        r#"{"surface_layers":1,"mem_avail_kb":0}"#.to_owned(),
        format!(
            r#"{{"surface_layers":1,"mem_avail_kb":{}}}"#,
            MAX_MEM_AVAIL_KB + 1
        ),
        r#"{"surface_layers":1}"#.to_owned(),
        r#"{"mem_avail_kb":1}"#.to_owned(),
        r#"{"surface_layers":-1,"mem_avail_kb":1}"#.to_owned(),
        r#"{"surface_layers":"1","mem_avail_kb":1}"#.to_owned(),
        "{}".to_owned(),
    ];
    for case in &bad {
        assert!(
            parse_runtime_stats(Some(case)).is_err(),
            "must reject {case}"
        );
    }
    assert!(parse_runtime_stats(None).is_err());
}

#[test]
fn a_response_carries_the_same_id_it_answered() {
    let response = Response {
        id: 7,
        ok: false,
        error: Some("package not found".to_owned()),
        result: None,
    };
    let bytes = serapis_agent_protocol::rpc::encode_response(&response).unwrap();
    let decoded = serapis_agent_protocol::rpc::decode_response(&bytes).unwrap();

    assert_eq!(decoded.id, 7);
    assert!(!decoded.ok);
}

#[test]
fn a_consistent_success_response_decodes() {
    let response = Response {
        id: 3,
        ok: true,
        error: None,
        result: Some("\"ready\"".to_owned()),
    };
    let bytes = serapis_agent_protocol::rpc::encode_response(&response).unwrap();
    assert_eq!(
        serapis_agent_protocol::rpc::decode_response(&bytes).unwrap(),
        response
    );
}

#[test]
fn a_legacy_launch_result_is_still_accepted_without_a_task_id() {
    assert_eq!(parse_launch_task_id(Some("\"ok\"")).unwrap(), None);
    assert_eq!(parse_launch_task_id(Some("\"done\"")).unwrap(), None);
}

#[test]
fn a_launch_result_carries_an_optional_task_id_in_either_json_shape() {
    assert_eq!(
        parse_launch_task_id(Some("\"{\\\"task_id\\\":42}\"")).unwrap(),
        Some(42)
    );
    assert_eq!(
        parse_launch_task_id(Some("{\"task_id\":42}")).unwrap(),
        Some(42)
    );
    assert_eq!(
        parse_launch_task_id(Some("\"{\\\"task_id\\\":0}\"")).unwrap(),
        None
    );
}

#[test]
fn a_malformed_launch_task_id_is_rejected() {
    assert!(parse_launch_task_id(Some("\"{\\\"task_id\\\":-1}\"")).is_err());
    assert!(parse_launch_task_id(Some("\"{\\\"task_id\\\":\\\"bad\\\"}\"")).is_err());
}

#[test]
fn a_self_inconsistent_response_is_rejected() {
    for payload in [
        serde_json::json!({"id": 1, "ok": true, "error": "boom"}),
        serde_json::json!({"id": 1, "ok": false}),
        serde_json::json!({"id": 1, "ok": false, "result": "\"x\""}),
    ] {
        let bytes = encode(&Frame::new(
            Kind::RpcResponse,
            serde_json::to_vec(&payload).unwrap(),
        ))
        .unwrap();
        assert!(
            serapis_agent_protocol::rpc::decode_response(&bytes).is_err(),
            "must reject {payload}"
        );
    }
}
