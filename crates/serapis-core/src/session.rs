//! The session config and the session state file.
//!
//! The supervisor stays flag-driven; this config is what the CLI reads to build the supervisor
//! command line, so both sides agree on one file. The supervisor writes a small state record on
//! every transition so `serapis status` and the shell can report the VM lifecycle without the
//! guest agent.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::profile::GpuMode;
use crate::state::State;

/// The session config file, under the data dir.
pub const SESSION_CONFIG_FILE: &str = "session.json";
/// The state file, under the data dir (the supervisor's `--root`).
pub const STATE_FILE: &str = "state.json";

/// What `session start` needs to build the supervisor command line.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SessionConfig {
    pub profile: String,
    pub memory_mb: u32,
    /// The `--gpu` mode: `guest` (the 2D backend) for the alpha.
    pub gpu_mode: GpuMode,
    /// The named-pipe and endpoint session name.
    pub session: String,
    /// The extracted image directory (kernel, initramfs).
    pub image_dir: PathBuf,
    /// The GPT disk image.
    pub disk: PathBuf,
}

/// The session state record the supervisor writes and the CLI and shell read.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SessionRecord {
    pub state: State,
    pub pid: u32,
    pub updated_ms: u64,
}

impl SessionRecord {
    pub fn now(state: State, pid: u32) -> Self {
        Self {
            state,
            pid,
            updated_ms: unix_millis(),
        }
    }

    /// Write atomically: a temporary file then a rename, so a reader never sees a partial file.
    pub fn write(&self, path: &Path) -> Result<(), SessionFileError> {
        write_json(path, self)
    }

    pub fn read(path: &Path) -> Result<Self, SessionFileError> {
        read_json(path)
    }
}

impl SessionConfig {
    pub fn write(&self, path: &Path) -> Result<(), SessionFileError> {
        write_json(path, self)
    }

    pub fn read(path: &Path) -> Result<Self, SessionFileError> {
        read_json(path)
    }
}

/// The config path for a data dir.
pub fn config_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SESSION_CONFIG_FILE)
}

/// The state path for a data dir.
pub fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join(STATE_FILE)
}

#[derive(Debug, thiserror::Error)]
pub enum SessionFileError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot encode {path}: {source}")]
    Encode {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{path} is malformed: {source}")]
    Decode {
        path: String,
        #[source]
        source: serde_json::Error,
    },
}

fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), SessionFileError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| SessionFileError::Write {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|source| SessionFileError::Encode {
        path: path.display().to_string(),
        source,
    })?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes).map_err(|source| SessionFileError::Write {
        path: temp.display().to_string(),
        source,
    })?;
    // std::fs::rename replaces the destination on both Unix and Windows.
    std::fs::rename(&temp, path).map_err(|source| SessionFileError::Write {
        path: path.display().to_string(),
        source,
    })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, SessionFileError> {
    let bytes = std::fs::read(path).map_err(|source| SessionFileError::Read {
        path: path.display().to_string(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| SessionFileError::Decode {
        path: path.display().to_string(),
        source,
    })
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("serapis-session-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_session_config_round_trips() {
        let dir = temp_dir("config");
        let path = config_path(&dir);
        let config = SessionConfig {
            profile: "phone".to_owned(),
            memory_mb: 3072,
            gpu_mode: GpuMode::Guest,
            session: "serapis".to_owned(),
            image_dir: PathBuf::from(r"C:\serapis\image"),
            disk: PathBuf::from(r"C:\serapis\disk\gpt.raw"),
        };
        config.write(&path).unwrap();
        assert_eq!(SessionConfig::read(&path).unwrap(), config);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_record_round_trips_and_creates_the_run_dir() {
        let dir = temp_dir("state");
        let path = state_path(&dir);
        let record = SessionRecord::now(State::Ready, 4242);
        record.write(&path).unwrap();
        assert!(path.exists(), "the run directory is created on write");
        let read = SessionRecord::read(&path).unwrap();
        assert_eq!(read.state, State::Ready);
        assert_eq!(read.pid, 4242);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_state_file_is_a_read_error() {
        let dir = temp_dir("missing");
        let path = state_path(&dir);
        assert!(matches!(
            SessionRecord::read(&path),
            Err(SessionFileError::Read { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_state_writes_are_atomic_leaving_no_temp_file() {
        let dir = temp_dir("atomic");
        let path = state_path(&dir);
        SessionRecord::now(State::Booting, 1).write(&path).unwrap();
        SessionRecord::now(State::Ready, 1).write(&path).unwrap();
        assert!(!path.with_extension("json.tmp").exists());
        assert_eq!(SessionRecord::read(&path).unwrap().state, State::Ready);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
