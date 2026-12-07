//! The control endpoint descriptor ([ADR-0014](../../../docs/adr/0014-windows-transport.md)).
//!
//! On Unix the control socket is a filesystem socket, so a client reaches it by path and
//! there is no descriptor. On Windows it is a loopback TCP listener whose port the OS
//! assigns, so the supervisor records the port and the session token in one small file the
//! CLI reads. The token is sent before the first frame; [ADR-0014] makes it Windows-only.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file name the endpoint is written to under the session root.
pub const CONTROL_ENDPOINT_FILE: &str = "control.json";

/// Where the control socket is and the token a client must present first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlEndpoint {
    pub host: String,
    pub port: u16,
    pub token: u64,
}

impl ControlEndpoint {
    /// The listener is always bound to loopback ([ADR-0004](../../../docs/adr/0004-hvc-control-channel.md)).
    pub fn loopback(port: u16, token: u64) -> Self {
        Self {
            host: "127.0.0.1".to_owned(),
            port,
            token,
        }
    }

    pub fn write(&self, path: &Path) -> Result<(), EndpointError> {
        let bytes = serde_json::to_vec(self).map_err(|source| EndpointError::Encode { source })?;
        // A temporary file then a rename, as the session state file does, so a concurrent CLI read
        // never sees a partial file. This file holds the session token, so a torn read would be a
        // decode failure at best and the client would be unable to authenticate.
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, bytes).map_err(|source| EndpointError::Write {
            path: temp.display().to_string(),
            source,
        })?;
        std::fs::rename(&temp, path).map_err(|source| EndpointError::Write {
            path: path.display().to_string(),
            source,
        })
    }

    pub fn read(path: &Path) -> Result<Self, EndpointError> {
        let bytes = std::fs::read(path).map_err(|source| EndpointError::Read {
            path: path.display().to_string(),
            source,
        })?;
        serde_json::from_slice(&bytes).map_err(|source| EndpointError::Decode {
            path: path.display().to_string(),
            source,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    #[error("cannot read the control endpoint {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write the control endpoint {path}: {source}")]
    Write {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot encode the control endpoint: {source}")]
    Encode {
        #[source]
        source: serde_json::Error,
    },
    #[error("the control endpoint {path} is malformed: {source}")]
    Decode {
        path: String,
        #[source]
        source: serde_json::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endpoint_round_trips_through_a_file() {
        let dir = std::env::temp_dir().join(format!(
            "serapis-control-endpoint-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(CONTROL_ENDPOINT_FILE);

        let endpoint = ControlEndpoint::loopback(51234, 0xdead_beef_cafe_f00d);
        endpoint.write(&path).unwrap();
        assert_eq!(ControlEndpoint::read(&path).unwrap(), endpoint);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_is_a_read_error() {
        let path = std::env::temp_dir().join("serapis-control-endpoint-absent.json");
        let _ = std::fs::remove_file(&path);
        assert!(matches!(
            ControlEndpoint::read(&path),
            Err(EndpointError::Read { .. })
        ));
    }

    #[test]
    fn the_write_is_atomic_leaving_no_temp_file() {
        // A per-process directory: two concurrent `cargo test` runs must not share this file.
        let dir = std::env::temp_dir().join(format!(
            "serapis-control-endpoint-atomic-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(CONTROL_ENDPOINT_FILE);

        let endpoint = ControlEndpoint::loopback(1024, 7);
        endpoint.write(&path).unwrap();
        assert!(
            !path.with_extension("json.tmp").exists(),
            "no temp file may be left behind"
        );
        assert_eq!(ControlEndpoint::read(&path).unwrap(), endpoint);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
