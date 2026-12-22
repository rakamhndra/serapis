//! Deduplicate `.apk` install requests by normalized path, short TTL, and pending state.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Duplicate requests for the same `.apk` within this window are ignored.
pub const APK_DEDUP_TTL: Duration = Duration::from_secs(5);
/// A pending install that never reported completion expires after this bound.
pub const APK_PENDING_MAX: Duration = Duration::from_secs(300);

/// Tracks recently requested `.apk` paths and installs that are still pending.
#[derive(Debug, Default)]
pub struct ApkDedup {
    recent: HashMap<String, Instant>,
    pending: HashMap<String, Instant>,
}

impl ApkDedup {
    /// Accept a request unless it was accepted within [`APK_DEDUP_TTL`] or is pending.
    pub fn accept(&mut self, path: &Path, now: Instant) -> bool {
        self.prune(now);
        let key = normalize(path);
        if self.pending.contains_key(&key) {
            return false;
        }
        if self
            .recent
            .get(&key)
            .is_some_and(|seen| within_ttl(seen, now, APK_DEDUP_TTL))
        {
            return false;
        }
        self.recent.insert(key, now);
        true
    }

    /// Mark a path as actively installing, resetting its recent timestamp.
    pub fn mark_pending(&mut self, path: &Path, now: Instant) {
        let _ = self.mark_pending_key(path, now);
    }

    /// Mark a path as actively installing and return the exact key to release later.
    pub fn mark_pending_key(&mut self, path: &Path, now: Instant) -> String {
        let key = normalize(path);
        self.recent.insert(key.clone(), now);
        self.pending.insert(key.clone(), now);
        key
    }

    /// Release a finished or failed install and clear its duplicate suppression so an explicit
    /// retry is accepted immediately.
    pub fn release(&mut self, path: &Path) {
        let key = normalize(path);
        self.release_key(&key);
    }

    /// Release a key captured by [`Self::mark_pending_key`] even if the file disappeared.
    pub fn release_key(&mut self, key: &str) {
        self.pending.remove(key);
        self.recent.remove(key);
    }

    fn prune(&mut self, now: Instant) {
        self.recent
            .retain(|_, seen| within_ttl(seen, now, APK_DEDUP_TTL));
        self.pending
            .retain(|_, started| within_ttl(started, now, APK_PENDING_MAX));
    }
}

fn within_ttl(seen: &Instant, now: Instant, window: Duration) -> bool {
    now.checked_duration_since(*seen)
        .is_none_or(|age| age < window)
}

fn normalize(path: &Path) -> String {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical.to_string_lossy().into_owned();
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut normalized = std::path::PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    let raw = normalized.to_string_lossy();
    if cfg!(windows) {
        raw.replace('/', "\\").to_lowercase()
    } else {
        raw.into_owned()
    }
}
