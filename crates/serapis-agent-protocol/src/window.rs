//! Window focus commands shared by the host shell and the guest agent.

use serde::{Deserialize, Serialize};

/// The focused guest task and display reported by the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusState {
    pub task_id: u64,
    pub display_id: u32,
}

/// A host-issued focus operation. Omitting `task_id` queries the current focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowCommand {
    Focus { task_id: Option<u64> },
}

impl WindowCommand {
    pub fn params(self) -> Result<String, serde_json::Error> {
        match self {
            Self::Focus { task_id: None } => serde_json::to_string(&serde_json::json!({})),
            Self::Focus {
                task_id: Some(task_id),
            } => serde_json::to_string(&serde_json::json!({ "task_id": task_id })),
        }
    }
}

/// Parses the agent's focus result, accepting the legacy JSON-string envelope or an object.
pub fn parse_focus_state(result: Option<&str>) -> Result<FocusState, String> {
    let raw = result.ok_or_else(|| "the agent returned no focus state".to_owned())?;
    let outer: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid focus result: {error}"))?;
    let value = match outer {
        serde_json::Value::String(inner) => serde_json::from_str::<serde_json::Value>(&inner)
            .map_err(|error| format!("invalid focus JSON: {error}"))?,
        other => other,
    };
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
}
