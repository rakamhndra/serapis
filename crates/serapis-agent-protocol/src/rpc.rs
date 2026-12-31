//! The RPC envelope that rides inside a frame.
//!
//! The method names follow `docs/reference/control-api.md` §2. `params` and `result` are raw
//! JSON on purpose: the envelope does not interpret their shape, so adding a field to one
//! method does not change the envelope version.

use serde::{Deserialize, Serialize};

use crate::{Frame, Kind, decode, encode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    GetStatus,
    GetProperties,
    ListPackages,
    InstallPackage,
    LaunchApp,
    StopApp,
    FocusTask,
    ResizeTask,
    CloseTask,
    GetAppIcon,
    GetAppLabel,
    GetRuntimeStats,
    GetScreenshot,
    SendTouch,
    SendKey,
    GetClipboard,
    SetClipboard,
    SetClipboardSync,
    StreamLogcat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub method: Method,
    /// Raw JSON; the protocol does not interpret its shape.
    pub params: String,
    pub deadline_ms: u64,
}

/// The response envelope.
///
/// Invariant: `ok` is true exactly when `error` is `None`, and `result` is set only when `ok`.
/// A producer must not set `error` and `result` together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
}

/// The installed application's label returned by `getAppLabel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLabel {
    pub package_name: String,
    pub label: String,
}

/// Parses the agent's app label result, accepting either the JSON-string envelope or an object.
///
/// The guest is untrusted input, so both fields must be present and non-blank.
pub fn parse_app_label(result: Option<&str>) -> Result<AppLabel, String> {
    let raw = result.ok_or_else(|| "the agent returned no app label".to_owned())?;
    let outer: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid app label result: {error}"))?;
    let value = match outer {
        serde_json::Value::String(inner) => serde_json::from_str::<serde_json::Value>(&inner)
            .map_err(|error| format!("invalid app label JSON: {error}"))?,
        other => other,
    };
    let package_name = value
        .get("package_name")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| "app label result has no package_name".to_owned())?;
    let label = value
        .get("label")
        .and_then(serde_json::Value::as_str)
        .filter(|label| !label.trim().is_empty())
        .ok_or_else(|| "app label result has no label".to_owned())?;
    Ok(AppLabel {
        package_name: package_name.to_owned(),
        label: label.to_owned(),
    })
}

/// Reads the optional `task_id` returned by `launchApp`.
///
/// The guest returns `result` as a JSON string that may contain either the legacy `ok` value or a
/// JSON object with `task_id`; the supervisor path may also expose that object directly. A legacy
/// value maps to `None`, while a malformed numeric field is an error so callers do not silently
/// lose a task identity.
pub fn parse_launch_task_id(result: Option<&str>) -> Result<Option<u64>, String> {
    let Some(raw) = result else {
        return Ok(None);
    };
    let outer: serde_json::Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid launch result: {error}"))?;
    let object = match outer {
        serde_json::Value::Object(map) => Some(map),
        serde_json::Value::String(inner) => match serde_json::from_str::<serde_json::Value>(&inner)
        {
            Ok(serde_json::Value::Object(map)) => Some(map),
            _ => None,
        },
        _ => None,
    };
    let Some(map) = object else {
        return Ok(None);
    };
    match map.get("task_id") {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => match value.as_u64() {
            Some(0) => Ok(None),
            Some(task_id) => Ok(Some(task_id)),
            None => Err("launch result task_id must be a positive integer".to_owned()),
        },
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("invalid frame: {0}")]
    Frame(#[from] crate::DecodeError),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("wrong frame kind: {0}")]
    WrongKind(Kind),
    #[error("inconsistent response: {0}")]
    Inconsistent(&'static str),
    #[error(transparent)]
    Encode(#[from] crate::EncodeError),
    #[error("{0} trailing bytes after the frame")]
    TrailingBytes(usize),
}

impl Response {
    /// Enforce the envelope invariant at the trust boundary.
    ///
    /// A guest is untrusted input, so a self-inconsistent response (`ok` with an `error`, no
    /// `ok` without one, or a `result` on a failure) is rejected here rather than trusted via
    /// [`Response::ok`] downstream.
    fn check(&self) -> Result<(), RpcError> {
        if self.ok == self.error.is_some() {
            return Err(RpcError::Inconsistent(
                "ok must be true exactly when error is absent",
            ));
        }
        if !self.ok && self.result.is_some() {
            return Err(RpcError::Inconsistent(
                "a failed response must not carry a result",
            ));
        }
        Ok(())
    }
}

pub fn encode_request(request: &Request) -> Result<Vec<u8>, RpcError> {
    let json = serde_json::to_vec(request)?;
    Ok(encode(&Frame::new(Kind::RpcRequest, json))?)
}

pub fn decode_request(bytes: &[u8]) -> Result<Request, RpcError> {
    let (frame, used) = decode(bytes)?;
    // A buffer that holds more than one frame would silently lose the rest; reject it instead.
    if used != bytes.len() {
        return Err(RpcError::TrailingBytes(bytes.len() - used));
    }
    if frame.kind != Kind::RpcRequest {
        return Err(RpcError::WrongKind(frame.kind));
    }
    Ok(serde_json::from_slice(&frame.payload)?)
}

pub fn encode_response(response: &Response) -> Result<Vec<u8>, RpcError> {
    let json = serde_json::to_vec(response)?;
    Ok(encode(&Frame::new(Kind::RpcResponse, json))?)
}

pub fn decode_response(bytes: &[u8]) -> Result<Response, RpcError> {
    let (frame, used) = decode(bytes)?;
    if used != bytes.len() {
        return Err(RpcError::TrailingBytes(bytes.len() - used));
    }
    if frame.kind != Kind::RpcResponse {
        return Err(RpcError::WrongKind(frame.kind));
    }
    let response: Response = serde_json::from_slice(&frame.payload)?;
    response.check()?;
    Ok(response)
}
