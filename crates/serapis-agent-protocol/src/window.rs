//! Window focus commands shared by the host shell and the guest agent.

use base64::Engine;
use serde::{Deserialize, Serialize};

/// The focused guest task and display reported by the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusState {
    pub task_id: u64,
    pub display_id: u32,
}

/// The resized guest task display reported by the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResizeState {
    pub task_id: u64,
    pub display_id: u32,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
}

/// The closed guest task display reported by the agent after display cleanup and the stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseState {
    pub task_id: u64,
    pub display_id: u32,
    pub cleared: bool,
    pub stopped: bool,
}

/// Smallest square icon edge the parser accepts, in pixels.
pub const MIN_APP_ICON_EDGE: u32 = 32;
/// The edge the guest agent renders, in pixels.
pub const APP_ICON_EDGE: u32 = 96;
/// Largest square icon edge whose BGRA bytes fit the decoded payload cap, in pixels.
pub const MAX_APP_ICON_EDGE: u32 = 160;
/// Largest decoded icon payload accepted from the guest, in bytes.
pub const MAX_APP_ICON_BYTES: usize = 128 * 1024;

/// A guest-rendered application icon: square, top-down BGRA rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppIcon {
    pub package_name: String,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// A host-issued focus, resize or close operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowCommand {
    Focus {
        task_id: Option<u64>,
    },
    Resize {
        task_id: u64,
        width: u32,
        height: u32,
        dpi: u32,
    },
    Close {
        task_id: u64,
    },
}

impl WindowCommand {
    pub fn params(self) -> Result<String, serde_json::Error> {
        match self {
            Self::Focus { task_id: None } => serde_json::to_string(&serde_json::json!({})),
            Self::Focus {
                task_id: Some(task_id),
            } => serde_json::to_string(&serde_json::json!({ "task_id": task_id })),
            Self::Resize {
                task_id,
                width,
                height,
                dpi,
            } => serde_json::to_string(&serde_json::json!({
                "task_id": task_id,
                "width": width,
                "height": height,
                "dpi": dpi,
            })),
            Self::Close { task_id } => serde_json::to_string(&serde_json::json!({
                "task_id": task_id,
            })),
        }
    }
}

fn result_object(result: Option<&str>, what: &str) -> Result<serde_json::Value, String> {
    let raw = result.ok_or_else(|| format!("the agent returned no {what} state"))?;
    let outer: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid {what} result: {error}"))?;
    match outer {
        serde_json::Value::String(inner) => serde_json::from_str::<serde_json::Value>(&inner)
            .map_err(|error| format!("invalid {what} JSON: {error}")),
        other => Ok(other),
    }
}

fn positive_u32(value: &serde_json::Value, field: &str, what: &str) -> Result<u32, String> {
    let raw = value
        .get(field)
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| format!("{what} result has no valid {field}"))?;
    if raw == 0 || raw > i64::from(i32::MAX) as u64 {
        return Err(format!("{what} result {field} is out of range"));
    }
    Ok(raw as u32)
}

/// Parses the agent's resize result, accepting the legacy JSON-string envelope or an object.
pub fn parse_resize_state(result: Option<&str>) -> Result<ResizeState, String> {
    let value = result_object(result, "resize")?;
    let task_id = value
        .get("task_id")
        .and_then(serde_json::Value::as_u64)
        .filter(|task_id| *task_id > 0)
        .ok_or_else(|| "resize result has no positive task_id".to_owned())?;
    let display_id = value
        .get("display_id")
        .and_then(serde_json::Value::as_u64)
        .and_then(|display| u32::try_from(display).ok())
        .ok_or_else(|| "resize result has no valid display_id".to_owned())?;
    Ok(ResizeState {
        task_id,
        display_id,
        width: positive_u32(&value, "width", "resize")?,
        height: positive_u32(&value, "height", "resize")?,
        dpi: positive_u32(&value, "dpi", "resize")?,
    })
}

/// Parses the agent's close result, accepting the legacy JSON-string envelope or an object.
pub fn parse_close_state(result: Option<&str>) -> Result<CloseState, String> {
    let value = result_object(result, "close")?;
    let task_id = value
        .get("task_id")
        .and_then(serde_json::Value::as_u64)
        .filter(|task_id| *task_id > 0)
        .ok_or_else(|| "close result has no positive task_id".to_owned())?;
    let display_id = value
        .get("display_id")
        .and_then(serde_json::Value::as_u64)
        .and_then(|display| u32::try_from(display).ok())
        .ok_or_else(|| "close result has no valid display_id".to_owned())?;
    let boolean = |field: &str| {
        value
            .get(field)
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| format!("close result has no valid {field}"))
    };
    Ok(CloseState {
        task_id,
        display_id,
        cleared: boolean("cleared")?,
        stopped: boolean("stopped")?,
    })
}

/// Parses the agent's icon result, accepting the legacy JSON-string envelope or an object.
///
/// The guest is untrusted input, so the geometry, format name, encoded length and decoded byte
/// count are all checked before any bytes reach a Win32 icon.
pub fn parse_app_icon(result: Option<&str>) -> Result<AppIcon, String> {
    let value = result_object(result, "app icon")?;
    let package_name = value
        .get("package_name")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| "app icon result has no package_name".to_owned())?;
    let width = positive_u32(&value, "width", "app icon")?;
    let height = positive_u32(&value, "height", "app icon")?;
    if width != height {
        return Err(format!("app icon must be square, got {width}x{height}"));
    }
    if !(MIN_APP_ICON_EDGE..=MAX_APP_ICON_EDGE).contains(&width) {
        return Err(format!(
            "app icon edge {width} is outside {MIN_APP_ICON_EDGE}..={MAX_APP_ICON_EDGE}"
        ));
    }
    let format = value
        .get("format")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "app icon result has no format".to_owned())?;
    if format != "bgra" {
        return Err(format!("unsupported app icon format: {format}"));
    }
    let data = value
        .get("data")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "app icon result has no data".to_owned())?;
    let expected_bytes = usize::try_from(width)
        .ok()
        .and_then(|edge| edge.checked_mul(edge))
        .and_then(|area| area.checked_mul(4))
        .filter(|bytes| *bytes <= MAX_APP_ICON_BYTES)
        .ok_or_else(|| {
            format!("app icon for edge {width} exceeds {MAX_APP_ICON_BYTES} decoded bytes")
        })?;
    let expected_encoded = expected_bytes.div_ceil(3) * 4;
    if data.len() != expected_encoded {
        return Err(format!(
            "app icon data is {} base64 characters, expected {expected_encoded}",
            data.len()
        ));
    }
    let bgra = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|error| format!("invalid app icon base64: {error}"))?;
    if bgra.len() != expected_bytes {
        return Err(format!(
            "app icon has {} bytes, expected {expected_bytes}",
            bgra.len()
        ));
    }
    Ok(AppIcon {
        package_name: package_name.to_owned(),
        width,
        height,
        bgra,
    })
}

/// Parses the agent's focus result, accepting the legacy JSON-string envelope or an object.
pub fn parse_focus_state(result: Option<&str>) -> Result<FocusState, String> {
    let value = result_object(result, "focus")?;
    let task_id = value
        .get("task_id")
        .and_then(serde_json::Value::as_u64)
        .filter(|task_id| *task_id > 0)
        .ok_or_else(|| "focus result has no positive task_id".to_owned())?;
    let display_id = value
        .get("display_id")
        .and_then(serde_json::Value::as_u64)
        .and_then(|display| u32::try_from(display).ok())
        .ok_or_else(|| "focus result has no valid display_id".to_owned())?;
    Ok(FocusState {
        task_id,
        display_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_command_omits_an_absent_task_id() {
        assert_eq!(
            WindowCommand::Focus { task_id: None }.params().unwrap(),
            "{}"
        );
        assert_eq!(
            WindowCommand::Focus { task_id: Some(42) }.params().unwrap(),
            r#"{"task_id":42}"#
        );
    }

    #[test]
    fn focus_state_parses_both_wire_shapes_and_rejects_bad_values() {
        let expected = FocusState {
            task_id: 42,
            display_id: 2,
        };
        assert_eq!(
            parse_focus_state(Some("\"{\\\"task_id\\\":42,\\\"display_id\\\":2}\"")).unwrap(),
            expected
        );
        assert_eq!(
            parse_focus_state(Some(r#"{"task_id":42,"display_id":2}"#)).unwrap(),
            expected
        );
        assert!(parse_focus_state(Some("\"{}\"")).is_err());
        assert!(parse_focus_state(Some("\"{\\\"task_id\\\":0,\\\"display_id\\\":2}\"")).is_err());
    }

    #[test]
    fn resize_command_encodes_the_task_size_and_density() {
        let params = WindowCommand::Resize {
            task_id: 42,
            width: 335,
            height: 1200,
            dpi: 160,
        }
        .params()
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&params).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "task_id": 42,
                "width": 335,
                "height": 1200,
                "dpi": 160,
            })
        );
    }

    #[test]
    fn close_command_encodes_the_task_id() {
        let params = WindowCommand::Close { task_id: 14 }.params().unwrap();
        let value: serde_json::Value = serde_json::from_str(&params).unwrap();
        assert_eq!(value, serde_json::json!({ "task_id": 14 }));
    }

    #[test]
    fn close_state_parses_both_wire_shapes_and_rejects_bad_values() {
        let expected = CloseState {
            task_id: 14,
            display_id: 2,
            cleared: true,
            stopped: true,
        };
        let inner = r#"{"task_id":14,"display_id":2,"cleared":true,"stopped":true}"#;
        let quoted = serde_json::to_string(inner).unwrap();
        assert_eq!(parse_close_state(Some(&quoted)).unwrap(), expected);
        assert_eq!(parse_close_state(Some(inner)).unwrap(), expected);

        for bad in [
            r#"{"display_id":2,"cleared":true,"stopped":true}"#,
            r#"{"task_id":0,"display_id":2,"cleared":true,"stopped":true}"#,
            r#"{"task_id":14,"display_id":-1,"cleared":true,"stopped":true}"#,
            r#"{"task_id":14,"display_id":2,"cleared":1,"stopped":true}"#,
            r#"{"task_id":14,"display_id":2,"cleared":true}"#,
            r#"{"task_id":14,"display_id":2,"cleared":true,"stopped":"yes"}"#,
        ] {
            assert!(parse_close_state(Some(bad)).is_err(), "must reject {bad}");
        }
        assert!(parse_close_state(None).is_err());
    }

    #[test]
    fn resize_state_parses_both_wire_shapes_and_rejects_bad_values() {
        let expected = ResizeState {
            task_id: 42,
            display_id: 2,
            width: 335,
            height: 1200,
            dpi: 160,
        };
        let inner = r#"{"task_id":42,"display_id":2,"width":335,"height":1200,"dpi":160}"#;
        let quoted = serde_json::to_string(inner).unwrap();
        assert_eq!(parse_resize_state(Some(&quoted)).unwrap(), expected);
        assert_eq!(parse_resize_state(Some(inner)).unwrap(), expected);

        for bad in [
            r#"{"display_id":2,"width":335,"height":1200,"dpi":160}"#,
            r#"{"task_id":0,"display_id":2,"width":335,"height":1200,"dpi":160}"#,
            r#"{"task_id":42,"display_id":2,"width":0,"height":1200,"dpi":160}"#,
            r#"{"task_id":42,"display_id":2,"width":335,"height":-1,"dpi":160}"#,
            r#"{"task_id":42,"display_id":2,"width":335,"height":1200,"dpi":0}"#,
            r#"{"task_id":42,"display_id":2,"width":2147483648,"height":1200,"dpi":160}"#,
            r#"{"task_id":42,"display_id":2,"width":4294967296,"height":1200,"dpi":160}"#,
            r#"{"task_id":42,"display_id":2,"width":"335","height":1200,"dpi":160}"#,
        ] {
            assert!(parse_resize_state(Some(bad)).is_err(), "must reject {bad}");
        }
        assert!(parse_resize_state(None).is_err());
    }

    fn icon_json(width: u32, height: u32, format: &str, bgra: &[u8]) -> String {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bgra);
        serde_json::json!({
            "package_name": "com.android.settings",
            "width": width,
            "height": height,
            "format": format,
            "data": encoded,
        })
        .to_string()
    }

    #[test]
    fn app_icon_parses_both_wire_shapes_and_returns_bgra_bytes() {
        let bgra = vec![7u8; 96 * 96 * 4];
        let expected = AppIcon {
            package_name: "com.android.settings".to_owned(),
            width: 96,
            height: 96,
            bgra: bgra.clone(),
        };
        let raw = icon_json(96, 96, "bgra", &bgra);
        assert_eq!(parse_app_icon(Some(&raw)).unwrap(), expected);
        let quoted = serde_json::to_string(&raw).unwrap();
        assert_eq!(parse_app_icon(Some(&quoted)).unwrap(), expected);
    }

    #[test]
    fn app_icon_accepts_the_square_edge_bounds() {
        for edge in [MIN_APP_ICON_EDGE, APP_ICON_EDGE, MAX_APP_ICON_EDGE] {
            let bgra = vec![0u8; (edge * edge * 4) as usize];
            let raw = icon_json(edge, edge, "bgra", &bgra);
            let icon = parse_app_icon(Some(&raw)).unwrap();
            assert_eq!((icon.width, icon.height), (edge, edge));
            assert_eq!(icon.bgra.len(), (edge * edge * 4) as usize);
        }
    }

    #[test]
    fn app_icon_rejects_bad_geometry_format_and_lengths() {
        let edge = 96u32;
        let bgra = vec![0u8; (edge * edge * 4) as usize];
        let bad = [
            icon_json(96, 64, "bgra", &bgra),
            icon_json(96, 96, "png", &bgra),
            icon_json(32, 32, "bgra", &bgra),
            icon_json(31, 31, "bgra", &vec![0u8; 31 * 31 * 4]),
            icon_json(161, 161, "bgra", &vec![0u8; 161 * 161 * 4]),
            icon_json(edge, edge, "bgra", &bgra[..bgra.len() - 4]),
            icon_json(edge, edge, "bgra", &vec![0u8; bgra.len() + 4]),
            r#"{"width":96,"height":96,"format":"bgra","data":""}"#.to_owned(),
            r#"{"package_name":"  ","width":96,"height":96,"format":"bgra","data":""}"#.to_owned(),
            r#"{"package_name":"com.example","width":96,"height":96,"format":"bgra","data":"%%%"}"#
                .to_owned(),
            "{}".to_owned(),
        ];
        for case in &bad {
            assert!(parse_app_icon(Some(case)).is_err(), "must reject {case}");
        }
        assert!(parse_app_icon(None).is_err());
    }
}
