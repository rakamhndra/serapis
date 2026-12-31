# Plan M1: single-window MVP

> **Historical status note:** this Linux x64 M1 plan is a historical record and its Linux start steps and `eframe` references are not current guidance.
> M1 on Linux is paused and the current plan is [2026-12-29-v0.6.0-alpha-native-ui.md](2026-12-29-v0.6.0-alpha-native-ui.md).

> **For the implementer:** M1 is Linux x64 only. Windows 10/11 x64 is v1.5
> ([ADR-0011](../adr/0011-m1-scope-after-m0.md)). Read §0 before any task; the VM tasks wait
> for a non-nested KVM host with a GPU.

**Goal:** an APK installs from the host, shows up in the list, runs, makes sound, and closes,
in one window, on Linux x64. Windows 10/11 x64 follows in v1.5.

**Architecture:** Shell (`eframe`) ↔ Supervisor (tokio) ↔ crosvm. Two control planes:
`crosvm_control` for the VMM, `hvc3` for the Guest Agent. No vsock.

**Tech stack:** Rust 2024 (1.100), tokio, serde, sha2, eframe; Kotlin for the Guest Agent;
the crosvm build from M0.

**Duration:** 8 to 10 weeks, part-time.

---

## 0. Prerequisites

| Item | Requirement |
|---|---|
| M0 gate | M1 is Linux x64 only ([ADR-0011](../adr/0011-m1-scope-after-m0.md)); the Windows backend is v1.5 |
| Measurement host | non-nested KVM host with a GPU exposed to the guest, at least 8 vCPU and 8 GB for the guest |
| `hvc` channels | twenty virtio-console ports ([ADR-0010](../adr/0010-console-port-layout.md)); `hvc0` to `hvc4` keep their ADR-0004 roles, and M1 wires `hvc1`, `hvc3` and `hvc4` |
| v1 networking | ADR-0008 accepted for the Linux `tap-fd` path (`unshare -Urn` + `slirp4netns`); the Windows net path is deferred |
| Windows file sharing | n/a in M1; it returns with v1.5 |
| crosvm binary | verified booting on Linux at pin `80376d9`; the WHPX attempt is recorded and deferred |
| Image | one local image that boots, build ID recorded in the M0 evidence file |

---

## 1. Crate map

| Crate | Responsibility | May depend on the UI? |
|---|---|---|
| `serapis-core` | profiles, configuration, state machine, error taxonomy, data paths | no |
| `serapis-provision` | image channel, SHA-256 verification, pre-install folder | no |
| `serapis-vmm-control` | FFI to `crosvm_control` (the only `unsafe`) | no |
| `serapis-agent-protocol` | `hvc3` frame plus RPC envelope | no |
| `serapis-hypervisor` | launch description, crosvm argv, GPU-failure classifier | no |
| `serapis-supervisor` | crosvm process, handshake, watchdog, doze | no |
| `serapis-shell` | one window, surface blit, input, settings | yes |
| `serapis-cli` | the `serapis` binary | no |
| `guest/agent` | Kotlin system app, `hvc3` server | n/a |

Dependency rule: arrows only point down the table. `serapis-supervisor` must not import
`serapis-shell`, and `serapis-core` must not import anything else in the project.

## 2. Dependency policy

1. Every new third-party crate has to be named in an ADR or under `docs/reference/`.
2. `unsafe` is banned across the workspace except in `serapis-vmm-control`, which uses
   `#![allow(unsafe_code)]` with a comment giving the reason.
3. UI dependencies (`eframe`) live only in `serapis-shell`.
4. No dependency may pull in a new networking stack.

## 3. Task list

| # | Task | Estimate | Done evidence |
|---|---|---|---|
| 1 | `serapis-core`: profile + validation | 3 days | unit tests |
| 2 | `serapis-core`: state machine + timeout | 4 days | property tests |
| 3 | `serapis-provision`: channel + SHA-256 | 4 days | tests with a fake channel |
| 4 | `serapis-vmm-control`: FFI | 3 days | pause and resume on a real VM |
| 5 | Supervisor: spawn + serial + exit | 4 days | a dead VM is detected in < 2 s |
| 6 | Protocol: RPC envelope | 3 days | codec tests |
| 7 | Guest Agent: `getStatus` + `launchApp` + `getScreenshot` | 3 weeks | APK launched from the host |
| 8 | Supervisor: handshake + watchdog + doze | 1 week | doze→ready < 1 s |
| 9 | CLI: core commands + `--json` | 1 week | the CI script uses `--json` |
| 10 | Shell: window + blit + input | 2 weeks | host click = guest tap |
| 11 | Audio, clipboard, file picker | 1.5 weeks | the audio clip is audible |
| 12 | Developer bridge | 1 week | `install --reinstall` with no reboot |
| 13 | CI L1/L2 + nightly L3 | 1 week | the PR turns red when a contract changes |
| 14 | Acceptance test + evidence | 3 days | the M1 evidence file |

Work order: 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → 9 → 10 → 11 → 12 → 13 → 14.

---

## 4. Tasks

### Task 1: `serapis-core`: profile and validation

**Files:**
- Create: `crates/serapis-core/Cargo.toml`
- Create: `crates/serapis-core/src/lib.rs`
- Create: `crates/serapis-core/src/profile.rs`
- Create: `crates/serapis-core/tests/profile.rs`
- Change: `Cargo.toml` (workspace members come in automatically via `crates/*`)

- [x] **Step 1: Write the failing test**

`crates/serapis-core/tests/profile.rs`:

```rust
use std::path::PathBuf;

use serapis_core::profile::Profile;

const PHONE: &str = include_str!("../../../profiles/phone.json");

#[test]
fn the_shipped_phone_profile_parses() {
    let profile = Profile::from_json(PHONE).expect("the shipped profile must be valid");
    assert_eq!(profile.name, "phone");
    assert_eq!(profile.display.width, 1080);
}

#[test]
fn a_name_that_does_not_match_the_file_is_rejected() {
    let broken = PHONE.replace("\"name\": \"phone\"", "\"name\": \"tablet\"");
    let path = fixture("phone.json", &broken);
    let error = Profile::from_file(&path).unwrap_err();
    assert!(error.to_string().contains("tablet"));
    std::fs::remove_file(path).ok();
}

#[test]
fn snapshot_requires_guest_graphics() {
    let broken = PHONE.replace("\"snapshot_ok\": false", "\"snapshot_ok\": true");
    assert!(Profile::from_json(&broken).is_err());
}

fn fixture(name: &str, contents: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("serapis-profile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the fixture directory");
    let path = dir.join(name);
    std::fs::write(&path, contents).expect("write the fixture");
    path
}
```

The file-name rule needs a file name, so it is checked by `from_file`, not `from_json`.

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-core
```

Expected: it fails because the crate and the types do not exist yet.

- [x] **Step 3: Write the types and the loader**

`crates/serapis-core/src/profile.rs`:

```rust
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub refresh: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    pub vcpus: u8,
    pub memory_mb: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub display: Display,
    pub resources: Resources,
    pub gpu_mode: GpuMode,
    pub snapshot_ok: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuMode {
    Host,
    Guest,
    None,
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("invalid profile JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cannot read profile {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("profile named {name:?} breaks a rule: {reason}")]
    Rule { name: String, reason: &'static str },
}

impl Profile {
    pub fn from_json(json: &str) -> Result<Self, ProfileError> {
        let profile: Profile = serde_json::from_str(json)?;
        profile.check()?;
        Ok(profile)
    }

    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, ProfileError> {
        let path = path.as_ref();
        let json = fs::read_to_string(path).map_err(|source| ProfileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let profile: Profile = Self::from_json(&json)?;
        profile.check_file_name(path)?;
        Ok(profile)
    }

    fn check(&self) -> Result<(), ProfileError> {
        if self.name.is_empty() || !self.name.chars().all(|c| c.is_ascii_lowercase()) {
            return Err(ProfileError::Rule {
                name: self.name.clone(),
                reason: "name must be lowercase ASCII",
            });
        }
        if self.snapshot_ok && self.gpu_mode != GpuMode::Guest {
            return Err(ProfileError::Rule {
                name: self.name.clone(),
                reason: "snapshot is valid only with gpu_mode=guest (ADR-0005)",
            });
        }
        if self.resources.vcpus == 0 {
            return Err(ProfileError::Rule {
                name: self.name.clone(),
                reason: "vcpus must not be zero",
            });
        }
        Ok(())
    }

    fn check_file_name(&self, path: &Path) -> Result<(), ProfileError> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if stem == self.name {
            return Ok(());
        }
        Err(ProfileError::Rule {
            name: self.name.clone(),
            reason: "name must match the file name (profiles/README.md rule 1)",
        })
    }

    /// The legal file name for this profile.
    pub fn file_name(&self) -> String {
        format!("{}.json", self.name)
    }
}
```

`deny_unknown_fields` implements `profiles/README.md` rule 3: a profile that stores a host path
is rejected instead of silently ignored.

- [x] **Step 4: Run the tests**

```bash
cargo test -p serapis-core
```

Expected: three tests pass.

- [x] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/serapis-core docs/reference/dependencies.md
git commit -m "feat(core): load and validate device profiles"
```

---

### Task 2: `serapis-core`: state machine and timeouts

**Files:**
- Create: `crates/serapis-core/src/state.rs`
- Create: `crates/serapis-core/tests/state.rs`

- [x] **Step 1: Write the transition tests**

```rust
use serapis_core::state::{Event, State, Supervisor};

fn booting() -> Supervisor {
    let mut supervisor = Supervisor::new();
    supervisor.apply(Event::ProvisionStart);
    supervisor.apply(Event::Provisioned);
    supervisor.apply(Event::Spawned);
    assert_eq!(supervisor.state(), State::Booting);
    supervisor
}

#[test]
fn ready_is_unreachable_without_boot_completed() {
    let mut supervisor = booting();
    supervisor.apply(Event::Idle);
    supervisor.apply(Event::Wake);

    assert_eq!(supervisor.state(), State::Booting);
}

#[test]
fn a_boot_timeout_restarts_exactly_once() {
    let mut supervisor = booting();

    supervisor.apply(Event::BootTimeout);
    assert_eq!(supervisor.state(), State::Restarting);
    assert_eq!(supervisor.restarts(), 1);

    supervisor.apply(Event::Spawned);
    supervisor.apply(Event::BootTimeout);
    assert_eq!(supervisor.state(), State::Failed);
    assert_eq!(supervisor.restarts(), 1);
}

#[test]
fn doze_returns_to_ready_without_restarting_the_vm() {
    let mut supervisor = booting();
    supervisor.apply(Event::BootCompleted);
    assert_eq!(supervisor.state(), State::Ready);

    supervisor.apply(Event::Idle);
    assert_eq!(supervisor.state(), State::Dozing);

    supervisor.apply(Event::Wake);
    assert_eq!(supervisor.state(), State::Ready);
    assert_eq!(supervisor.restarts(), 0);
}
```

The tests start at `State::Unprovisioned`, so they must send `ProvisionStart` before
`Provisioned`; the table accepts `Provisioned` only from `Provisioning`.

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-core state
```

- [x] **Step 3: Write the state machine**

`crates/serapis-core/src/state.rs`, an explicit transition table with no nested `match`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Unprovisioned,
    Provisioning,
    Cold,
    Booting,
    Ready,
    Dozing,
    Restarting,
    ShuttingDown,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    ProvisionStart,
    Provisioned,
    Spawned,
    BootCompleted,
    Idle,
    Wake,
    ShutdownRequested,
    BootTimeout,
    AgentDied,
}

#[derive(Debug)]
pub struct Supervisor {
    state: State,
    restarts: u8,
}

impl Default for Supervisor {
    fn default() -> Self {
        Self { state: State::Unprovisioned, restarts: 0 }
    }
}

impl Supervisor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn restarts(&self) -> u8 {
        self.restarts
    }

    pub fn apply(&mut self, event: Event) {
        self.state = match (self.state, event) {
            (State::Unprovisioned, Event::ProvisionStart) => State::Provisioning,
            (State::Provisioning, Event::Provisioned) => State::Cold,
            (State::Cold, Event::Spawned) => State::Booting,
            (State::Booting, Event::BootCompleted) => State::Ready,
            (State::Booting, Event::BootTimeout) if self.restarts == 0 => {
                self.restarts += 1;
                State::Restarting
            }
            (State::Booting, Event::BootTimeout) => State::Failed,
            (State::Restarting, Event::Spawned) => State::Booting,
            (State::Ready, Event::Idle) => State::Dozing,
            (State::Dozing, Event::Wake) => State::Ready,
            (State::Dozing, Event::ShutdownRequested) => State::ShuttingDown,
            (State::ShuttingDown, Event::Provisioned) => State::Cold,
            (State::Ready, Event::AgentDied) | (State::Dozing, Event::AgentDied) => {
                State::Failed
            }
            (state, _) => state,
        };
    }
}
```

- [x] **Step 4: Add the property test**

Add `proptest = "1"` to `[dev-dependencies]` and a row to
`docs/reference/dependencies.md`, then in `tests/state.rs`:

```rust
use proptest::prelude::*;

proptest! {
    #[test]
    fn ready_is_only_entered_from_booting_or_dozing(events in prop::collection::vec(0u8..9, 0..40)) {
        let mut supervisor = Supervisor::new();
        for code in events {
            let event = match code {
                0 => Event::ProvisionStart,
                1 => Event::Provisioned,
                2 => Event::Spawned,
                3 => Event::BootCompleted,
                4 => Event::Idle,
                5 => Event::Wake,
                6 => Event::ShutdownRequested,
                7 => Event::BootTimeout,
                _ => Event::AgentDied,
            };
            let previous = supervisor.state();
            supervisor.apply(event);

            if supervisor.state() == State::Ready && previous != State::Ready {
                prop_assert!(
                    (event == Event::BootCompleted && previous == State::Booting)
                        || (event == Event::Wake && previous == State::Dozing)
                );
            }
            if event == Event::BootCompleted && previous == State::Booting {
                prop_assert_eq!(supervisor.state(), State::Ready);
            }
            prop_assert!(supervisor.restarts() <= 1);
        }
    }
}
```

`Ready` has two entries in the table: `BootCompleted` from `Booting` and `Wake` from `Dozing`.
The property states both, and that a restart counter never exceeds one.

- [x] **Step 5: Run the whole suite**

```bash
cargo test -p serapis-core
```

- [x] **Step 6: Commit**

```bash
git add Cargo.lock crates/serapis-core docs/reference/dependencies.md
git commit -m "feat(core): add the supervisor state machine"
```

---

### Task 3: `serapis-provision`: image channel and SHA-256

**Files:**
- Create: `crates/serapis-provision/Cargo.toml`
- Create: `crates/serapis-provision/src/lib.rs`
- Create: `crates/serapis-provision/src/channel.rs`
- Create: `crates/serapis-provision/tests/channel.rs`

The channel contract lives in [image and distribution channels](../reference/images.md).

- [x] **Step 1: Write the entry selection tests**

```rust
use serapis_provision::channel::{Channel, Entry};

fn entry(datetime: i64, id: &str) -> Entry {
    Entry {
        datetime,
        id: id.to_owned(),
        url: format!("https://example.invalid/{id}.zip"),
        size: 10,
    }
}

#[test]
fn the_newest_entry_wins_and_equal_datetime_means_no_download() {
    let channel = Channel::from_json(
        r#"{"response":[{"datetime":10,"id":"a","url":"https://x/a.zip","size":1}]}"#,
    )
    .unwrap();
    assert_eq!(channel.newest().map(|e| e.id.as_str()), Some("a"));

    let same = Channel { response: vec![entry(10, "a")] };
    assert!(!same.should_download(Some(&entry(10, "a"))));
    assert!(same.should_download(Some(&entry(9, "b"))));
    assert!(same.should_download(None));
}

#[test]
fn a_non_https_url_is_rejected() {
    let json = r#"{"response":[{"datetime":1,"id":"a","url":"http://x/a.zip","size":1}]}"#;
    assert!(Channel::from_json(json).is_err());
}
```

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-provision
```

- [x] **Step 3: Write the channel and the verification path**

`crates/serapis-provision/src/channel.rs`:

```rust
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub datetime: i64,
    pub id: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Channel {
    pub response: Vec<Entry>,
}

#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    #[error("invalid channel JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("entry {id:?} uses a URL that is not HTTPS: {url:?}")]
    NotHttps { id: String, url: String },
    #[error("the channel has no entries")]
    Empty,
}

impl Channel {
    pub fn from_json(json: &str) -> Result<Self, ChannelError> {
        let channel: Channel = serde_json::from_str(json)?;
        channel.check()?;
        Ok(channel)
    }

    fn check(&self) -> Result<(), ChannelError> {
        if self.response.is_empty() {
            return Err(ChannelError::Empty);
        }
        for entry in &self.response {
            if !entry.url.to_ascii_lowercase().starts_with("https://") {
                return Err(ChannelError::NotHttps {
                    id: entry.id.clone(),
                    url: entry.url.clone(),
                });
            }
        }
        Ok(())
    }

    pub fn newest(&self) -> Option<&Entry> {
        self.response.iter().max_by_key(|entry| entry.datetime)
    }

    pub fn should_download(&self, current: Option<&Entry>) -> bool {
        match (self.newest(), current) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(newest), Some(current)) => newest.datetime > current.datetime,
        }
    }
}
```

`crates/serapis-provision/src/lib.rs`:

```rust
pub mod channel;

use std::io::{self, Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum ProvisionError {
    #[error("size mismatch: expected {expected}, got {actual}")]
    Size { expected: u64, actual: u64 },
    #[error("SHA-256 mismatch for {path}")]
    Digest { path: String },
    #[error("failed to read {path}: {source}")]
    Io { path: String, source: io::Error },
}

/// Copies `reader` into `target` while hashing SHA-256 and counting bytes.
/// A file that fails verification is deleted; nothing is kept under another name.
pub fn verify_to(
    mut reader: impl Read,
    target: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), ProvisionError> {
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut file = std::fs::File::create(target).map_err(|source| ProvisionError::Io {
        path: target.display().to_string(),
        source,
    })?;

    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|source| ProvisionError::Io {
                path: target.display().to_string(),
                source,
            })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|source| ProvisionError::Io {
                path: target.display().to_string(),
                source,
            })?;
        written += read as u64;
    }
    drop(file);

    if written != expected_size {
        let _ = std::fs::remove_file(target);
        return Err(ProvisionError::Size {
            expected: expected_size,
            actual: written,
        });
    }
    let digest = format!("{:x}", hasher.finalize());
    if !digest.eq_ignore_ascii_case(expected_sha256) {
        let _ = std::fs::remove_file(target);
        return Err(ProvisionError::Digest {
            path: target.display().to_string(),
        });
    }
    Ok(())
}
```

- [x] **Step 4: Write the verification tests**

Add these to `tests/channel.rs`:

```rust
#[test]
fn a_corrupt_download_is_deleted_not_kept() {
    let target = temp_target("corrupt");
    let result = verify_to(&b"hello"[..], &target, 5, "deadbeef");

    assert!(result.is_err());
    assert!(
        !target.exists(),
        "a file that fails verification must be deleted"
    );
}

#[test]
fn a_truncated_download_is_deleted() {
    let target = temp_target("truncated");
    let result = verify_to(&b"hell"[..], &target, 5, "deadbeef");

    assert!(result.is_err());
    assert!(!target.exists());
}

#[test]
fn a_valid_download_is_kept() {
    // SHA-256 of "hello".
    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let target = temp_target("valid");

    verify_to(&b"hello"[..], &target, 5, HELLO_SHA256).unwrap();

    assert_eq!(std::fs::read(&target).unwrap(), b"hello");
    std::fs::remove_file(target).ok();
}

fn temp_target(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("serapis-provision-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the fixture directory");
    dir.join(format!("{name}.zip"))
}
```

- [x] **Step 5: Run the tests**

```bash
cargo test -p serapis-provision
```

- [x] **Step 6: Commit**

```bash
git add Cargo.lock crates/serapis-provision docs/reference/dependencies.md
git commit -m "feat(provision): verify image channels and digests"
```

---

### Task 4: `serapis-vmm-control`: FFI to `crosvm_control`

**Files:**
- Create: `crates/serapis-vmm-control/Cargo.toml`
- Create: `crates/serapis-vmm-control/src/lib.rs`
- Create: `crates/serapis-vmm-control/tests/mock.rs`
- Create: `crates/serapis-vmm-control/tests/real_vm.rs`

Symbol names and signatures are the ones recorded in `docs/reference/control-api.md`, read from
the crosvm source at commit `80376d9`. The `crosvm_pause_vm` names that appear in older notes
do not exist; the real names are `crosvm_client_suspend_vm`, `crosvm_client_resume_vm` and
`crosvm_client_balloon_vms`.

The binding needs `libcrosvm_control`, which only exists on the Linux host, so it sits behind
the non-default `crosvm-control` feature. The trait and the error type compile everywhere; the
workspace tests keep running on Windows.

- [x] **Step 1: Write the test with a mock**

```rust
use serapis_vmm_control::{ControlError, VmmControl};

struct Fake {
    paused: std::cell::Cell<bool>,
    fail: bool,
}

impl VmmControl for Fake {
    fn pause(&self) -> Result<(), ControlError> {
        if self.fail {
            return Err(ControlError::Rejected("pause"));
        }
        self.paused.set(true);
        Ok(())
    }

    fn resume(&self) -> Result<(), ControlError> {
        self.paused.set(false);
        Ok(())
    }

    fn inflate(&self, _bytes: u64) -> Result<(), ControlError> {
        Ok(())
    }
}

#[test]
fn pause_and_resume_are_symmetric() {
    let fake = Fake {
        paused: std::cell::Cell::new(false),
        fail: false,
    };
    fake.pause().unwrap();
    assert!(fake.paused.get());
    fake.resume().unwrap();
    assert!(!fake.paused.get());
}

#[test]
fn a_rejected_call_names_the_operation() {
    let fake = Fake {
        paused: std::cell::Cell::new(false),
        fail: true,
    };
    assert!(fake.pause().unwrap_err().to_string().contains("pause"));
}

#[test]
fn the_socket_path_has_one_definition() {
    let path = serapis_vmm_control::socket_path(std::path::Path::new("/data/serapis"));

    assert_eq!(path, std::path::Path::new("/data/serapis/crosvm.sock"));
}
```

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-vmm-control
```

- [x] **Step 3: Write the FFI boundary**

`crates/serapis-vmm-control/src/lib.rs`:

```rust
//! The only place `unsafe` is allowed (M1 dependency policy §2).
//!
//! The C-ABI symbols are the ones recorded in `docs/reference/control-api.md`, read from the
//! crosvm source at commit `80376d9`. They need `libcrosvm_control`, which is built from that
//! source on the Linux host, so the binding lives behind the `crosvm-control` feature. Without
//! the feature the crate still provides the trait and the error type, which is what the
//! supervisor is written against, and the workspace tests on any machine.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error("crosvm rejected the {0} operation")]
    Rejected(&'static str),
    #[error("the socket path contains a NUL byte")]
    PathNul,
    #[error("the socket path is not UTF-8")]
    PathEncoding,
}

pub trait VmmControl {
    fn pause(&self) -> Result<(), ControlError>;
    fn resume(&self) -> Result<(), ControlError>;
    /// Adds guest memory without a reboot; `bytes` is in bytes.
    fn inflate(&self, bytes: u64) -> Result<(), ControlError>;
}

/// The socket path the supervisor uses. One place, so there is no second source of truth.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("crosvm.sock")
}

#[cfg(feature = "crosvm-control")]
mod abi {
    use std::ffi::{CString, c_char};
    use std::path::PathBuf;

    use super::{ControlError, VmmControl};

    #[link(name = "crosvm_control")]
    unsafe extern "C" {
        // Names from docs/reference/control-api.md (crosvm 80376d9). `crosvm_pause_vm` and
        // friends do not exist.
        fn crosvm_client_suspend_vm(socket_path: *const c_char) -> bool;
        fn crosvm_client_resume_vm(socket_path: *const c_char) -> bool;
        fn crosvm_client_balloon_vms(socket_path: *const c_char, num_bytes: u64) -> bool;
    }

    #[derive(Debug, Clone)]
    pub struct CrosvmControl {
        socket: PathBuf,
    }

    impl CrosvmControl {
        pub fn new(socket: impl Into<PathBuf>) -> Self {
            Self {
                socket: socket.into(),
            }
        }

        fn socket_c(&self) -> Result<CString, ControlError> {
            let text = self.socket.to_str().ok_or(ControlError::PathEncoding)?;
            CString::new(text.as_bytes()).map_err(|_| ControlError::PathNul)
        }
    }

    impl VmmControl for CrosvmControl {
        fn pause(&self) -> Result<(), ControlError> {
            let socket = self.socket_c()?;
            // Safe: `socket` lives for the whole call, and crosvm_control does not keep the
            // pointer after it returns.
            if unsafe { crosvm_client_suspend_vm(socket.as_ptr()) } {
                Ok(())
            } else {
                Err(ControlError::Rejected("pause"))
            }
        }

        fn resume(&self) -> Result<(), ControlError> {
            let socket = self.socket_c()?;
            if unsafe { crosvm_client_resume_vm(socket.as_ptr()) } {
                Ok(())
            } else {
                Err(ControlError::Rejected("resume"))
            }
        }

        fn inflate(&self, bytes: u64) -> Result<(), ControlError> {
            let socket = self.socket_c()?;
            if unsafe { crosvm_client_balloon_vms(socket.as_ptr(), bytes) } {
                Ok(())
            } else {
                Err(ControlError::Rejected("inflate"))
            }
        }
    }
}

#[cfg(feature = "crosvm-control")]
pub use abi::CrosvmControl;
```

- [x] **Step 4: Run the tests**

```bash
cargo test -p serapis-vmm-control
```

- [x] **Step 5: Test against a real VM**

Start the M0 VM, then run the ignored test that calls `pause` and `resume` through
`CrosvmControl::new(socket_path)`:

```bash
SERAPIS_CROSVM_SOCKET=~/serapis/run/m0/crosvm.sock \
  cargo test -p serapis-vmm-control --features crosvm-control --test real_vm -- --ignored
```

The test passed on 2026-12-03 against a live crosvm at pin `80376d9`, inside the VirtualBox VM
`serapis-m0-linux` with nested KVM. The host has Hyper-V off, so VirtualBox passes VT-x through
again and `/dev/kvm` is writable. The command, the output and the `/dev/kvm` check are in
[the VMM control evidence](../evidence/2026-12-01-m1-vmm-control.md). The balloon symbol has not
been called against a VM yet.

- [x] **Step 6: Commit**

```bash
git add Cargo.lock crates/serapis-vmm-control
git commit -m "feat(vmm): wrap the crosvm control ABI"
```

---

### Task 5: Supervisor: spawn, serial, and exit detection

**Files:**
- Create: `crates/serapis-supervisor/Cargo.toml`
- Create: `crates/serapis-supervisor/src/lib.rs`
- Create: `crates/serapis-supervisor/src/process.rs`
- Create: `crates/serapis-supervisor/tests/process.rs`

The supervisor depends on `serapis-hypervisor` for `LaunchSpec`. That crate is added to the
crate map in §1; it was missing there even though every launch description comes from it.

- [x] **Step 1: Write the failing test**

```rust
use std::path::Path;

use serapis_hypervisor::{Backend, LaunchSpec};
use serapis_supervisor::process::{ExitReason, command, spawn_and_wait};

#[cfg(windows)]
fn failing_shell() -> std::process::Command {
    let mut command = std::process::Command::new("cmd");
    command.args(["/C", "exit 3"]);
    command
}

#[cfg(not(windows))]
fn failing_shell() -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "exit 3"]);
    command
}

#[test]
fn a_non_zero_exit_is_reported_as_a_crash_with_its_code() {
    let reason = spawn_and_wait(failing_shell()).unwrap();
    assert_eq!(reason, ExitReason::Crashed(Some(3)));
}

// The second test, `the_command_matches_the_launch_spec_argv`, is added in Step 5.
```

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-supervisor
```

- [x] **Step 3: Write the spawner**

`crates/serapis-supervisor/src/lib.rs`:

```rust
//! The supervisor: it owns the crosvm process and the guest lifecycle.

pub mod process;
```

`crates/serapis-supervisor/src/process.rs`:

```rust
use std::path::Path;
use std::process::{Command, ExitStatus};

use serapis_hypervisor::LaunchSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitReason {
    /// The guest asked to stop, or the supervisor did.
    Clean,
    /// crosvm exited without being asked. The exit code is kept for the diagnostic bundle.
    Crashed(Option<i32>),
    /// Killed by a signal (Unix).
    Signalled,
}

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("failed to run crosvm: {0}")]
    Io(#[from] std::io::Error),
}

/// Runs the process to completion. The real supervisor uses the async version; this
/// function is the core that the tests and diagnostic tools use.
pub fn spawn_and_wait(mut command: Command) -> Result<ExitReason, SpawnError> {
    let status = command.status()?;
    Ok(classify(status))
}

pub fn classify(status: ExitStatus) -> ExitReason {
    if status.success() {
        return ExitReason::Clean;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if status.signal().is_some() {
            return ExitReason::Signalled;
        }
    }
    ExitReason::Crashed(status.code())
}

/// The crosvm command for a launch spec, built but not run.
pub fn command(spec: &LaunchSpec, crosvm: &Path) -> Command {
    let mut command = Command::new(crosvm);
    command.args(spec.argv());
    command
}
```

- [x] **Step 4: Run the tests**

```bash
cargo test -p serapis-supervisor
```

- [x] **Step 5: Wire it to `LaunchSpec`**

`command` is in the Step 3 code. The second test in `tests/process.rs` builds the command and
checks two things: the program is the crosvm path, and the arguments are exactly
`spec.argv_display()`.

```rust
#[test]
fn the_command_matches_the_launch_spec_argv() {
    let spec = LaunchSpec::headless_m0(Backend::Kvm, Path::new("/tmp/run"), 3072, "phone");
    let built = command(&spec, Path::new("/usr/bin/crosvm"));

    assert_eq!(built.get_program(), Path::new("/usr/bin/crosvm").as_os_str());
    let args: Vec<String> = built
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args, spec.argv_display());
}
```

- [x] **Step 6: Commit**

```bash
git add Cargo.lock crates/serapis-supervisor docs/plans/2026-12-01-m1-single-window.md
git commit -s -m "feat(supervisor): spawn crosvm and classify its exit"
```

---

### Task 6: Protocol: the RPC envelope

**Files:**
- Change: `crates/serapis-agent-protocol/Cargo.toml` (add `serde`, `serde_json`, `thiserror`)
- Create: `crates/serapis-agent-protocol/src/rpc.rs`
- Create: `crates/serapis-agent-protocol/tests/rpc.rs`

The crate had no dependencies before this task. `thiserror` is needed as well as `serde` and
`serde_json`: the codec at the crate root writes its `Display` by hand, but `RpcError` uses
`#[derive(thiserror::Error)]`. All three are already in
[the dependency register](../reference/dependencies.md).

The `Method` enum lists the methods M1 uses; the rest of
[control-api.md §2](../reference/control-api.md) is added when a task first needs it.

- [x] **Step 1: Write the tests**

```rust
use serapis_agent_protocol::rpc::{Method, Request, Response, decode_request, encode_request};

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
```

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-agent-protocol rpc
```

- [x] **Step 3: Write the envelope**

`crates/serapis-agent-protocol/src/rpc.rs`:

```rust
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
    GetScreenshot,
    SendTouch,
    SendKey,
    GetClipboard,
    SetClipboard,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("invalid frame: {0}")]
    Frame(#[from] crate::DecodeError),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("wrong frame kind: {0}")]
    WrongKind(Kind),
    #[error("payload too large, or it failed to encode")]
    Encode,
}

pub fn encode_request(request: &Request) -> Result<Vec<u8>, RpcError> {
    let json = serde_json::to_vec(request)?;
    encode(&Frame::new(Kind::RpcRequest, json)).map_err(|_| RpcError::Encode)
}

pub fn decode_request(bytes: &[u8]) -> Result<Request, RpcError> {
    let (frame, _) = decode(bytes)?;
    if frame.kind != Kind::RpcRequest {
        return Err(RpcError::WrongKind(frame.kind));
    }
    Ok(serde_json::from_slice(&frame.payload)?)
}

pub fn encode_response(response: &Response) -> Result<Vec<u8>, RpcError> {
    let json = serde_json::to_vec(response)?;
    encode(&Frame::new(Kind::RpcResponse, json)).map_err(|_| RpcError::Encode)
}

pub fn decode_response(bytes: &[u8]) -> Result<Response, RpcError> {
    let (frame, _) = decode(bytes)?;
    if frame.kind != Kind::RpcResponse {
        return Err(RpcError::WrongKind(frame.kind));
    }
    Ok(serde_json::from_slice(&frame.payload)?)
}
```

- [x] **Step 4: Run the tests**

```bash
cargo test -p serapis-agent-protocol
```

- [x] **Step 5: Commit**

```bash
git add Cargo.lock crates/serapis-agent-protocol docs/plans/2026-12-01-m1-single-window.md
git commit -s -m "feat(protocol): add the RPC envelope"
```

---

### Task 7: Guest Agent: `getStatus`, `launchApp`, `getScreenshot`

**Files:**
- Create: `guest/agent/build.gradle.kts`
- Create: `guest/agent/settings.gradle.kts`
- Create: `guest/agent/gradle.properties`
- Create: `guest/agent/.gitignore`
- Create: `guest/agent/README.md`
- Create: `guest/agent/src/main/AndroidManifest.xml`
- Create: `guest/agent/src/main/java/dev/serapis/agent/HvcServer.kt`
- Create: `guest/agent/src/main/java/dev/serapis/agent/Commands.kt`
- Create: `guest/agent/src/main/java/dev/serapis/agent/Json.kt`
- Create: `guest/agent/src/main/java/dev/serapis/agent/Shell.kt`
- Create: `guest/agent/src/main/java/dev/serapis/agent/EventWriter.kt`
- Create: `guest/agent/src/main/java/dev/serapis/agent/AgentService.kt`

The Guest Agent is a system app because it needs `getScreenshot` and access to tasks. In M1
it handles three methods; the rest come after the main flow works.

Three things the plan left implicit are in the delivered code: the handshake frame is answered
in `HvcServer` (the plan's `Commands.dispatch` only handled `RpcRequest`), the agent also writes
the `hvc4` event channel that the supervisor waits on, and the screenshot is base64 inside the
JSON `result` because the envelope carries a string.

- [x] **Step 1: Write the server skeleton**

`HvcServer.kt`, with the same read loop as the Rust codec:

```kotlin
package dev.serapis.agent

import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File

private const val MAX_FRAME = 1024 * 1024

class HvcServer(private val device: File) {
    fun run() {
        DataInputStream(device.inputStream().buffered()).use { input ->
            DataOutputStream(device.outputStream().buffered()).use { output ->
                while (true) {
                    val length = try {
                        // Java reads big-endian; the Rust codec uses little-endian.
                        Integer.reverseBytes(input.readInt())
                    } catch (_: Exception) {
                        return
                    }
                    check(length in 1..MAX_FRAME) { "invalid frame length: $length" }
                    val kind = input.readUnsignedByte()
                    val payload = ByteArray(length - 1).also { input.readFully(it) }
                    val reply = Commands.dispatch(kind, payload) ?: continue
                    output.writeInt(Integer.reverseBytes(reply.size + 1))
                    output.writeByte(2) // RpcResponse
                    output.write(reply)
                    output.flush()
                }
            }
        }
    }
}
```

Note: `input.readInt()` in Java reads big-endian while the Rust codec uses little-endian. This
is a real trap. In Kotlin, use `Integer.reverseBytes(input.readInt())` when reading and
`Integer.reverseBytes(n)` when writing. Fix it in this step, before writing `Commands.kt`.

- [x] **Step 2: Write the dispatcher**

`Commands.kt`, three methods, no reflection:

```kotlin
package dev.serapis.agent

import android.graphics.Bitmap
import java.io.ByteArrayOutputStream

object Commands {
    fun dispatch(kind: Int, payload: ByteArray): ByteArray? {
        if (kind != 1) return null // M1 serves RpcRequest only
        val request = Json.parse(payload) // id, method, params
        return when (request.method) {
            "get_status" -> Json.encode(mapOf(
                "boot_state" to "ready",
                "agent_version" to "0.1.0",
            ))
            "launch_app" -> Shell.launch(request.param("package"))
            "get_screenshot" -> {
                val bitmap = Shell.screenshot()
                val out = ByteArrayOutputStream()
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
                out.toByteArray()
            }
            else -> Json.error(request.id, "unknown method: ${request.method}")
        }
    }
}
```

Note: `Json` is a thin wrapper over `org.json`, which Android already ships. It has three
functions: `parse`, `encode`, and `error`. Create
`guest/agent/src/main/java/dev/serapis/agent/Json.kt` with those three before writing
`Commands.kt`, and do not pull in a new JSON dependency.

Delivered differences: `Json.kt` matches the Rust envelope field for field; `Shell.launch` uses
`monkey` instead of guessing the activity; `Shell.screenshot` runs `screencap -p` and the PNG is
base64-encoded into `result`, because `Response.result` is a JSON string.

- [x] **Step 3: Register it as a system app**

In `AndroidManifest.xml`, declare the `hvc` service and the `android.permission.MANAGE_ACTIVITY_TASKS` permission. Add it to the image build with `PRODUCT_PACKAGES += SerapisAgent` in the local product makefile (not in this repo).

Delivered manifest adds `READ_FRAME_BUFFER`, `android:sharedUserId="android.uid.system"`, and
`android:persistent="true"`. A system-uid app needs the platform key, which this repository does
not hold.

- [ ] **Step 4: Test by hand: APK built, install waits for the image**

The APK builds on the guest (`BUILD SUCCESSFUL`, `serapis-agent-debug.apk`, 2.36 MB) and the
manifest is verified with `aapt2`: package `dev.serapis.agent`, the two permissions, the service,
`sharedUserId`, and `persistent`.

The install is not done: a system-uid app must be platform-signed, and the platform key is not in
this repository. The manual path on a userdebug image is `adb root`, `adb remount`, copy the APK
into `/system/priv-app/SerapisAgent/`, then `pm install`. The image build path is
`PRODUCT_PACKAGES += SerapisAgent`.

Expected after install: `logcat -s SerapisAgent:*` shows "opening /dev/hvc3" and
"opening /dev/hvc4", and the host handshake gets its echo.

- [x] **Step 5: Commit**

```bash
git add guest/agent
git commit -s -m "feat(guest): add the hvc agent skeleton"
```

---

### Task 8: Handshake, watchdog, and doze

**Files:**
- Create: `crates/serapis-supervisor/src/watchdog.rs`
- Create: `crates/serapis-supervisor/tests/watchdog.rs`
- Create: `crates/serapis-supervisor/src/link.rs`
- Create: `crates/serapis-supervisor/src/handshake.rs`
- Create: `crates/serapis-supervisor/tests/handshake.rs`
- Create: `crates/serapis-supervisor/src/session.rs`
- Create: `crates/serapis-supervisor/tests/session.rs`
- Create: `crates/serapis-supervisor/src/driver.rs`
- Create: `crates/serapis-supervisor/tests/driver.rs`
- Create: `crates/serapis-supervisor/src/run.rs`
- Create: `crates/serapis-supervisor/tests/run.rs`
- Create: `crates/serapis-supervisor/src/bin/serapis-supervisor.rs`
- Change: `crates/serapis-supervisor/Cargo.toml` (add `tokio`, `serapis-agent-protocol`, `serapis-core`, `serapis-vmm-control`)
- Change: `crates/serapis-hypervisor/src/lib.rs` (`ConsoleKind`, `blocks`, `vsock_cid`, `no_usb`, `no_smt`)
- Change: `crates/serapis-hypervisor/tests/spec.rs` (composite argv test)
- Change: `crates/serapis-core/src/state.rs` (add `Event::Restart`)

The watchdog uses `tokio::time::Instant`, not `std::time::Instant`. A paused-clock test can only
advance tokio's clock; `Instant::elapsed` on the std clock would never move, so the plan's tests
could not pass as written.

- [x] **Step 1: Write the tests with a fake clock**

```rust
use std::time::Duration;

use serapis_supervisor::watchdog::{Heartbeat, WatchdogAction, WatchdogState};

#[tokio::test(start_paused = true)]
async fn three_missed_heartbeats_restart_the_guest_exactly_once() {
    let mut watchdog = WatchdogState::new(Duration::from_secs(1), 3);

    tokio::time::advance(Duration::from_secs(3)).await;
    assert_eq!(watchdog.poll(), WatchdogAction::None);

    tokio::time::advance(Duration::from_secs(2)).await;
    assert_eq!(watchdog.poll(), WatchdogAction::Restart);
    assert_eq!(watchdog.poll(), WatchdogAction::None);
}

#[tokio::test(start_paused = true)]
async fn a_heartbeat_resets_the_deadline() {
    let mut watchdog = WatchdogState::new(Duration::from_secs(1), 3);

    for _ in 0..10 {
        tokio::time::advance(Duration::from_millis(900)).await;
        watchdog.heartbeat(Heartbeat::now());
    }

    assert_eq!(watchdog.poll(), WatchdogAction::None);
}
```

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-supervisor watchdog
```

- [x] **Step 3: Write the watchdog**

`crates/serapis-supervisor/src/watchdog.rs`:

```rust
//! The guest heartbeat watchdog.
//!
//! The supervisor polls it on a fixed cadence. When the guest goes quiet for longer than
//! `interval * misses_before_restart`, the watchdog asks for exactly one restart; a heartbeat
//! after that arms it again. The clock is `tokio::time::Instant`, not `std::time::Instant`, so
//! the tests can pause and advance it.

use std::time::Duration;

use tokio::time::Instant;

#[derive(Debug, Clone, Copy)]
pub struct Heartbeat {
    at: Instant,
}

impl Heartbeat {
    pub fn now() -> Self {
        Self { at: Instant::now() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogAction {
    None,
    Restart,
}

#[derive(Debug)]
pub struct WatchdogState {
    interval: Duration,
    misses_before_restart: u32,
    last: Instant,
    restarted: bool,
}

impl WatchdogState {
    pub fn new(interval: Duration, misses_before_restart: u32) -> Self {
        Self {
            interval,
            misses_before_restart,
            last: Instant::now(),
            restarted: false,
        }
    }

    pub fn heartbeat(&mut self, beat: Heartbeat) {
        self.last = beat.at;
        self.restarted = false;
    }

    pub fn poll(&mut self) -> WatchdogAction {
        if self.restarted {
            return WatchdogAction::None;
        }
        let silence = self.last.elapsed();
        if silence > self.interval * self.misses_before_restart {
            self.restarted = true;
            return WatchdogAction::Restart;
        }
        WatchdogAction::None
    }
}
```

The first test advances 3 seconds and then 2 seconds: 5 seconds in total > 3 × 1 second, so
the result is `Restart`. Make sure `interval * misses_before_restart` is computed with
`Duration * u32`.

- [x] **Step 4: Run the tests**

```bash
cargo test -p serapis-supervisor
```

- [x] **Step 5: The handshake and the boot loop**

The two pieces the supervisor loop needs are built and unit-tested over in-memory streams; no
VM is required.

| File | Responsibility |
|---|---|
| `src/link.rs` | read or write one frame over an async stream |
| `src/handshake.rs` | send the token on `hvc3`, retry a silent agent, reject a wrong echo |
| `src/session.rs` | wait for `boot_completed` on `hvc4`, then handshake on `hvc3` |

The handshake wire form is provisional and local: one `Kind::Event` frame whose payload is the
8-byte little-endian token, echoed back unchanged. It has to be reconciled with the Kotlin agent
in Task 7 before either side is frozen. A silent agent is retried up to the attempt budget; a
wrong echo is rejected at once (control-api.md §1).

The order is `boot_completed` first, then the handshake. A virtio-console port is a tty that echoes
input until the agent opens it and sets raw mode, so a token sent before the agent is up is echoed
back and breaks the framing. Waiting for the agent's boot event guarantees its ports are open, and
the token is then not buffered beforehand.

- [x] **Step 6: Wire the loop into the running supervisor**

`crates/serapis-supervisor/src/driver.rs` owns the timer. The caller drives it:

| Call | Effect |
|---|---|
| `on_provisioned` / `on_spawned` / `on_boot_completed` | advance the state machine; `on_spawned` arms the watchdog so time before the spawn is not silence |
| `on_heartbeat` | reset the watchdog deadline |
| `on_idle` | `Ready` to `Dozing`, pause the guest through `VmmControl::pause` |
| `on_wake` | `Dozing` to `Ready`, resume the guest through `VmmControl::resume` |
| `tick` every 500 ms | return `Step::Restart`, `Step::Shutdown`, or `Step::None` |

While `Dozing` the watchdog is not polled: the guest is paused on purpose, so its silence is not
a hang. A watchdog restart moves `Booting`/`Ready` to `Restarting` through the new
`Event::Restart`; the caller restarts crosvm and calls `on_spawned` again. Doze shuts down after
7 minutes.

The plan said a restart would resume a dozing guest. It resumes on wake instead: polling the
watchdog while the guest is paused for doze would treat that pause as a hang.

`crates/serapis-supervisor/src/run.rs` composes the pieces: it boots (handshake plus boot event,
behind a boot timeout), then reads heartbeats on a task and ticks the driver every 500 ms. It
returns `Outcome::Restart` or `Outcome::Shutdown`. The event reader is a separate task on
purpose: a timeout around `read_frame` would cancel it halfway through a frame and desynchronise
the stream.

`crates/serapis-supervisor/src/bin/serapis-supervisor.rs` is the running process. It binds a Unix
stream socket for `hvc3` (two-way, `input-unix-stream`) and one for `hvc4` (one-way), spawns
crosvm (which connects to the sockets), accepts both, and calls `run`. Without the guest agent
(Task 7) it ends with a handshake or boot timeout, which still proves the process and the
transport are wired.

`ConsoleKind` emits `type=file` or `type=unix-stream`. The Unix stream is the clean transport:
the socket is async and dropping it closes the channel. A FIFO pair was tried first and
rejected: a cancelled `tokio::fs` read leaves a blocking task, and the runtime waits for it on
shutdown, so the process hung after the handshake error.

`LaunchSpec.blocks` is a list, so the supervisor can boot the M0 composite layout instead of one
raw disk: pass the OS overlay and the persistent composite as two `--block` entries.
`vsock_cid`, `no_usb`, and `no_smt` add `--vsock cid=N`, `--no-usb`, and `--no-smt`, which the
M0 working boot also needs. The supervisor binary takes a repeatable `--block` for this.

`ConsolePort.console` adds `console=true` to `hvc0`, and `LaunchSpec.earlycon` adds
`earlycon=true` to the raw serial. The supervisor wires all twenty console ports, with
`hvc5`-`hvc19` as sinks, so the sensor HAL's `hvc18`/`hvc19` exist and the port order matches the
bootconfig. `--handshake-timeout`, `--handshake-attempts`, and `--boot-timeout` make the handshake
budget configurable, so a run can stay up long enough to observe the boot before the agent exists.

The 2D backend needs the full `--gpu` value, an X display, and `--disable-sandbox`, so
`LaunchSpec` gains `gpu_argument`, `x_display`, and `disable_sandbox`. `--sensors` makes the
supervisor create the `hvc18`/`hvc19` FIFOs and spawn `tools/m0/sensors_host.py`; the M0 evidence
shows `sys.boot_completed` is set only after the responder answers `list-sensors` on `hvc18`.

- [x] **Step 7: Commit**

```bash
git add Cargo.lock crates/serapis-supervisor docs/reference/dependencies.md
git commit -s -m "feat(supervisor): add the handshake and the boot loop"
```

---

### Task 9: CLI: core commands and `--json`

**Files:**
- Create: `crates/serapis-cli/Cargo.toml`
- Create: `crates/serapis-cli/src/lib.rs`
- Create: `crates/serapis-cli/src/cli.rs`
- Create: `crates/serapis-cli/src/main.rs`
- Create: `crates/serapis-cli/src/exit.rs`
- Create: `crates/serapis-cli/tests/parse.rs`
- Change: `crates/serapis-core/src/error.rs` (new `AppError`)
- Change: `crates/serapis-core/src/lib.rs` (export `error`)

The command surface follows [CLI](../reference/cli.md) as written. Do not add a command that
is not in that document without updating it first.

The integration test imports the crate, so the package needs a library target (`src/lib.rs`)
as well as the binary. The plan listed only `main.rs`, which a test cannot import. `exit.rs`
also needs `serapis_core::error::AppError`, which did not exist; the error taxonomy is added
to `serapis-core` where the crate map already puts it.

The plan's surface omitted the `dev adb` command and the `--log-level`, `--no-window`, and
`--gpu` global options that [cli.md](../reference/cli.md) §§2-3 lists. They are added so the
code matches the contract.

- [x] **Step 1: Write the parser tests**

```rust
use clap::Parser;
use serapis_cli::cli::{AppCommand, Cli, Command};
use serapis_cli::exit::Exit;
use serapis_core::error::AppError;

#[test]
fn the_cli_definition_is_internally_consistent() {
    use clap::CommandFactory;
    Cli::command().debug_assert();
}

#[test]
fn app_install_accepts_reinstall_without_a_ui() {
    let cli = Cli::try_parse_from([
        "serapis", "app", "install", "telegram.apk", "--reinstall", "--json",
    ])
    .unwrap();

    match cli.command {
        Command::App { command } => {
            assert!(cli.json);
            assert!(matches!(command, AppCommand::Install { .. }));
        }
        _ => panic!("expected command: app install"),
    }
}

#[test]
fn the_documented_dev_command_and_globals_parse() {
    let cli = Cli::try_parse_from([
        "serapis",
        "dev",
        "adb",
        "--gpu",
        "guest",
        "--log-level",
        "warn",
        "--no-window",
    ])
    .unwrap();

    assert_eq!(cli.gpu, "guest");
    assert_eq!(cli.log_level, "warn");
    assert!(cli.no_window);
    assert!(matches!(cli.command, Command::Dev { .. }));
}

#[test]
fn exit_codes_match_the_documented_table() {
    assert_eq!(Exit::Ok.code(), 0);
    assert_eq!(Exit::General.code(), 1);
    assert_eq!(Exit::Usage.code(), 2);
    assert_eq!(Exit::Prerequisite.code(), 3);
    assert_eq!(Exit::GuestBoot.code(), 4);
    assert_eq!(Exit::Incompatible.code(), 5);

    assert_eq!(Exit::from(AppError::Usage), Exit::Usage);
    assert_eq!(Exit::from(AppError::Prerequisite), Exit::Prerequisite);
    assert_eq!(Exit::from(AppError::GuestBoot), Exit::GuestBoot);
    assert_eq!(Exit::from(AppError::Incompatible), Exit::Incompatible);
    assert_eq!(Exit::from(AppError::General), Exit::General);
}
```

- [x] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-cli
```

- [x] **Step 3: Write the CLI surface**

`crates/serapis-cli/src/lib.rs`:

```rust
//! The `serapis` command line interface.

pub mod cli;
pub mod exit;
```

`crates/serapis-cli/src/cli.rs`:

```rust
use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// The command surface in `docs/reference/cli.md`. Do not add a command here before it is in
/// that document.
#[derive(Debug, Parser)]
#[command(name = "serapis", version, about = "Run an APK as a desktop app")]
pub struct Cli {
    #[arg(long, global = true)]
    pub json: bool,
    #[arg(long, global = true, default_value = "phone")]
    pub profile: String,
    #[arg(long, global = true)]
    pub data_dir: Option<PathBuf>,
    #[arg(
        long,
        global = true,
        default_value = "info",
        value_parser = ["error", "warn", "info", "debug", "trace"]
    )]
    pub log_level: String,
    #[arg(long, global = true)]
    pub no_window: bool,
    #[arg(
        long,
        global = true,
        default_value = "host",
        value_parser = ["host", "guest", "none"]
    )]
    pub gpu: String,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Init {
        #[arg(long)]
        force: bool,
    },
    Status,
    Session {
        #[command(subcommand)]
        command: Lifecycle,
    },
    Container {
        #[command(subcommand)]
        command: Lifecycle,
    },
    App {
        #[command(subcommand)]
        command: AppCommand,
    },
    Log {
        #[arg(long)]
        follow: bool,
        #[arg(long, default_value = "info")]
        level: String,
    },
    Prop {
        keys: Vec<String>,
    },
    Image {
        #[command(subcommand)]
        command: ImageCommand,
    },
    Dev {
        #[command(subcommand)]
        command: DevCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum Lifecycle {
    Start,
    Stop,
    Restart,
}

#[derive(Debug, Subcommand)]
pub enum AppCommand {
    List,
    Install {
        apk: PathBuf,
        #[arg(long)]
        reinstall: bool,
    },
    Uninstall { package: String },
    Launch {
        package: String,
        #[arg(long)]
        wait_ready: bool,
    },
    Stop { package: String },
    Shot {
        package: String,
        #[arg(short, long)]
        output: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum ImageCommand {
    List,
    Verify,
    Prune,
}

#[derive(Debug, Subcommand)]
pub enum DevCommand {
    Adb,
}
```

- [x] **Step 4: Write the exit code mapping**

`crates/serapis-core/src/error.rs` is new; the crate map already gives `serapis-core` the error
taxonomy. Each variant is unit-only because the exit code is the only thing that consumes it now.

```rust
/// A failure that the user can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppError {
    #[error("bad usage")]
    Usage,
    #[error("prerequisite not met")]
    Prerequisite,
    #[error("the guest failed to boot")]
    GuestBoot,
    #[error("the mode is incompatible")]
    Incompatible,
    #[error("general error")]
    General,
}
```

`crates/serapis-cli/src/exit.rs`:

```rust
use serapis_core::error::AppError;

/// Stable exit codes; scripts depend on them (docs/reference/cli.md §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    Ok = 0,
    General = 1,
    Usage = 2,
    Prerequisite = 3,
    GuestBoot = 4,
    Incompatible = 5,
}

impl Exit {
    pub fn code(self) -> u8 {
        self as u8
    }
}

impl From<AppError> for Exit {
    fn from(error: AppError) -> Self {
        match error {
            AppError::Usage => Exit::Usage,
            AppError::Prerequisite => Exit::Prerequisite,
            AppError::GuestBoot => Exit::GuestBoot,
            AppError::Incompatible => Exit::Incompatible,
            AppError::General => Exit::General,
        }
    }
}
```

The plan's version wrote `_ => Exit::General`; the delivered match lists every variant, so
adding a variant to `AppError` is a compile error here instead of a silent fallback.

- [x] **Step 5: Run the tests and the help output**

```bash
cargo test -p serapis-cli
cargo run -p serapis-cli -- --help
```

`main.rs` parses the surface and then exits with code `1` and a "not implemented" message for a
real command; command execution arrives with the supervisor and the shell. `--help` and
`--version` are handled by clap.

- [x] **Step 6: Commit**

```bash
git add Cargo.lock crates/serapis-cli crates/serapis-core docs/reference/dependencies.md
git commit -s -m "feat(cli): expose the documented command surface"
```

---

### Task 10: Shell: window, surface, input

**Files:**
- Create: `crates/serapis-shell/Cargo.toml`
- Create: `crates/serapis-shell/src/main.rs`
- Create: `crates/serapis-shell/src/window.rs`
- Create: `docs/evidence/2026-12-01-m1-window-spike.md`
- Write: `docs/adr/0007-window-ownership.md` (change the status to Accepted)

- [ ] **Step 1: Window ownership spike (3 days)**

Run two experiments, one day each, then measure:

| Experiment | What it does | What gets measured |
|---|---|---|
| A. Reparenting | crosvm opens the window; the Shell calls `SetParent` (Win32) / `XReparentWindow` (X11) | keyboard and IME reach the guest; the window resizes with its parent |
| C. Texture | take the frame from the shared buffer; upload it as an `egui` texture | added p95 latency |

What to expect from A: at least one class of keyboard event goes missing on one of the
OSes, or the window does not resize. If A passes with no losses, stop experiment C and use A.

- [ ] **Step 2: Write the spike evidence**

`docs/evidence/2026-12-01-m1-window-spike.md` records what was tried, what failed, the
measured latency, and the choice. Without this file, ADR-0007 stays in its current status.

- [ ] **Step 3: Change ADR-0007 to Accepted**

Write the decision, the reason, and the consequences. If C wins, add the copy cost to the
latency figures and update §3.3 of the design document.

- [x] **Step 4: Write the minimum window**

`crates/serapis-shell/src/main.rs`:

```rust
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([420.0, 720.0])
            .with_min_inner_size([320.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Serapis",
        options,
        Box::new(|_cc| Ok(Box::<serapis_shell::App>::default())),
    )
}
```

- [x] **Step 5: Map input**

| Host input | Guest event |
|---|---|
| left click | `ACTION_DOWN` pointer 0 |
| release | `ACTION_UP` pointer 0 |
| move while pressed | `ACTION_MOVE` pointer 0 |
| wheel scroll | vertical `sendScroll` |
| typing | `sendText` (one text call instead of a keycode per letter) |

Unit test: the pure function `fn map_pointer(pos: Pos2, rect: Rect) -> (u16, u16)` returns
guest screen coordinates for every corner and for the center. Required case: a position
outside `rect` is rejected rather than clamped silently.

- [ ] **Step 6: Commit**

```bash
git add crates/serapis-shell docs/evidence/2026-12-01-m1-window-spike.md docs/adr/0007-window-ownership.md
git commit -m "feat(shell): host the guest surface and map input"
```

---

### Task 11: Audio, clipboard, and file picker

**Files:**
- Change: `crates/serapis-supervisor/src/process.rs` (device arguments)
- Create: `crates/serapis-shell/src/clipboard.rs`
- Create: `crates/serapis-supervisor/tests/devices.rs`

- [x] **Step 1: Audio**

The audio backend already exists in crosvm. Linux uses CRAS or a file; the Windows `win_audio`
backend (`--virtio-snd backend=winaudio`) returns in v1.5. `--sound` is the VioS server socket
and `--audio` does not exist. All that is left is passing the argument and providing a `null`
sink for CI.

Test: `LaunchSpec::audio(AudioMode::Null)` produces `--virtio-snd backend=null`, and
`AudioMode::Default` produces the Linux default backend (the Linux options were verified in M0
tasks 1 and 2).

- [x] **Step 2: Clipboard sync**

Rule: clipboard sync is off by default. The user turns it on in settings. This follows
scrcpy's `--no-clipboard-autosync` and keeps host clipboard contents from reaching an app that
never asked for them.

Test: `ClipboardSync::default()` is `false`; `set(true)` sends a single `set_clipboard_sync`
RPC per toggle.

- [ ] **Step 3: File picker**

The host file picker uses `rfd`. On Linux, a picked file is opened through `virtio-fs`
(`--shared-dir`) read-only unless the user chooses "allow write". On crosvm pin `80376d9`,
`--shared-dir` does not exist on Windows (`cfg(android, linux)`), so the Windows transfer
mechanism moves to v1.5 ([ADR-0011](../adr/0011-m1-scope-after-m0.md)). Test: a path containing
`..` is rejected before the RPC is sent.

- [ ] **Step 4: Test by hand on Linux**

| Test | Criterion |
|---|---|
| Play a 10-second clip | sound comes out with no gaps |
| Unplug the headphones during playback | no crash, playback moves to another device |
| Copy text on the host | it does not reach the guest while sync is off |
| Pick a 1 GB file | the guest reads it without copying it to the guest disk |

- [ ] **Step 5: Commit**

```bash
git add crates/
git commit -m "feat: wire audio, clipboard and file sharing"
```

---

### Task 12: Developer bridge

**Files:**
- Create: `crates/serapis-supervisor/src/devbridge.rs`
- Create: `crates/serapis-supervisor/tests/devbridge.rs`
- Change: `docs/reference/cli.md` if a new subcommand appears (there should be none)

ADR-0003 says `adb` uses the guest network loopback. That was settled in the M0 Task 4
networking ADR, not `--net slirp`, because that flag does not exist in `80376d9`. There is no
vsock and no snapshot. The work here is connection management: the supervisor opens, watches,
and closes `adb` sessions.

- [x] **Step 1: Write the rescheduling tests**

```rust
use std::time::Duration;

use serapis_supervisor::devbridge::{BridgeAction, DevBridge};

#[test]
fn a_dropped_connection_is_reconnected_at_most_three_times() {
    let mut bridge = DevBridge::new(6520, Duration::from_millis(0), 3);

    assert_eq!(bridge.on_disconnect(), BridgeAction::Reconnect { attempt: 1 });
    assert_eq!(bridge.on_disconnect(), BridgeAction::Reconnect { attempt: 2 });
    assert_eq!(bridge.on_disconnect(), BridgeAction::Reconnect { attempt: 3 });
    assert_eq!(bridge.on_disconnect(), BridgeAction::GiveUp);
}

#[test]
fn a_successful_connection_resets_the_counter() {
    let mut bridge = DevBridge::new(6520, Duration::from_millis(0), 3);
    bridge.on_disconnect();
    bridge.on_disconnect();
    bridge.on_connect();

    assert_eq!(bridge.on_disconnect(), BridgeAction::Reconnect { attempt: 1 });
}
```

- [ ] **Step 2: Run it and watch it fail**

```bash
cargo test -p serapis-supervisor devbridge
```

- [x] **Step 3: Write the connection manager**

`crates/serapis-supervisor/src/devbridge.rs` has no new dependencies. It decides when to run
`adb connect` and leaves the command itself to the supervisor, behind a `trait AdbRunner`, so
the tests do not need `adb` installed.

```rust
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAction {
    Reconnect { attempt: u8 },
    GiveUp,
}

#[derive(Debug)]
pub struct DevBridge {
    port: u16,
    backoff: Duration,
    max_attempts: u8,
    attempts: u8,
}

impl DevBridge {
    pub fn new(port: u16, backoff: Duration, max_attempts: u8) -> Self {
        Self { port, backoff, max_attempts, attempts: 0 }
    }

    pub fn endpoint(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    pub fn backoff(&self) -> Duration {
        self.backoff * u32::from(self.attempts.max(1))
    }

    pub fn on_connect(&mut self) {
        self.attempts = 0;
    }

    pub fn on_disconnect(&mut self) -> BridgeAction {
        if self.attempts >= self.max_attempts {
            return BridgeAction::GiveUp;
        }
        self.attempts += 1;
        BridgeAction::Reconnect { attempt: self.attempts }
    }
}
```

- [x] **Step 4: Run the tests**

```bash
cargo test -p serapis-supervisor
```

- [ ] **Step 5: Test with a real `adb`**

```bash
cargo run -p serapis-cli -- session start
adb connect 127.0.0.1:6520
adb -s 127.0.0.1:6520 install -r app-release.apk
cargo run -p serapis-cli -- app list --json
```

Expected: the package shows up in the list without restarting the session. If `adb connect`
fails, go back to the M0 Task 4 findings and do not patch this path with vsock.

- [ ] **Step 6: Commit**

```bash
git add crates/serapis-supervisor docs/reference/cli.md
git commit -m "feat(supervisor): manage the adb developer bridge"
```

---

### Task 13: CI L1/L2 and nightly L3

**Files:**
- Change: `.github/workflows/ci.yml`
- Create: `.github/workflows/nightly.yml`
- Change: `xtask/src/main.rs`
- Create: `docs/evidence/2026-12-01-m1-ci.md`
- `docs/evidence/README.md` already exists, so it is not recreated

The `contract` job lists `serapis-cli` now that Task 9 created the crate. `vm-test` still needs
command execution, which arrives with the supervisor and the shell; until then it exits `1` at
the first step.

Three levels, per §5 of the design document. Anything that runs without a hypervisor has to
run on every PR; anything that needs a VM runs at night.

| Level | Contents | Trigger | Time limit |
|---|---|---|---|
| L1 | `fmt`, `clippy`, `test`, and the English check; no VM needed | every PR | 10 minutes |
| L2 | contract tests: codec, profiles, CLI, state machine, parsing | every PR | 10 minutes |
| L3 | real VM boot + `launchApp` + `screencap` | nightly + `vm-test` label | 30 minutes |

- [x] **Step 1: Add the contract job to `ci.yml`**

Add a job that runs the contract tests explicitly, so a failure names the contract that broke:

```yaml
  contract:
    name: contract
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7

      - name: Install the toolchain from rust-toolchain.toml
        run: rustup show

      - uses: Swatinem/rust-cache@v2

      - uses: actions/setup-python@v7
        with:
          python-version: "3.12"

      - name: Protocol and profile contract
        run: |
          cargo test -p serapis-agent-protocol
          cargo test -p serapis-core
          cargo test -p serapis-provision
          cargo test -p serapis-cli

      - name: Documentation
        run: python -m tools.check_docs

      - name: English
        run: python -m tools.i18n_audit
```

`actions/setup-python` is added because the job runs the two Python checkers and
`ubuntu-latest` does not guarantee a `python` on `PATH`.

- [x] **Step 2: Write `nightly.yml`**

```yaml
name: nightly

on:
  schedule:
    - cron: "0 18 * * *"
  workflow_dispatch:

permissions:
  contents: read

jobs:
  vm:
    name: L3 / VM
    runs-on: [self-hosted, linux, kvm]
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v7
      - run: rustup show
      - name: Boot and test
        run: cargo xtask vm-test
      - name: Upload evidence
        if: always()
        uses: actions/upload-artifact@v7
        with:
          name: vm-evidence
          path: run/evidence/
          retention-days: 7
```

The `self-hosted` runner with the `kvm` label is deliberate: GitHub-hosted runners have no
`/dev/kvm`, and a test that never runs is worse than no test.

- [x] **Step 3: Add `xtask vm-test`**

`xtask/src/main.rs` gets a `vm-test` subcommand. It runs four CLI steps through
`cargo run -p serapis-cli --`, each with `--json`, and writes stdout to `run/evidence/`:

| File | Command |
|---|---|
| `init.json` | `serapis init --json` |
| `session-start.json` | `serapis session start --json` |
| `app-launch.json` | `serapis app launch org.example --json` |
| `app-shot.json` | `serapis app shot org.example --json --output run/evidence/shot.png` |

The output is written even when a step fails, so the evidence shows what went wrong. The runner
is `cargo run -p serapis-cli` rather than a bare `serapis`, so the nightly job does not depend on
the binary being on `PATH`. `--json` is added to the `app shot` step so every step writes JSON;
the plan listed only the image for that step.

- [x] **Step 4: Prove the PR goes red when a contract changes**

Renaming `Method::LaunchApp` to `Method::LaunchAppX` made `cargo test -p serapis-agent-protocol`
fail with `E0599`, exit `101`. The same rename went to a temporary pull request: the `contract`
job failed in 29 s, and the two `test` jobs failed at `Clippy`. The pull request was closed
without merging and its branch was deleted. Both runs are recorded in
[the M1 CI evidence](../evidence/2026-12-01-m1-ci.md) §3 and §4.

- [x] **Step 5: Commit**

```bash
git add .github/workflows nightly.yml xtask/src/main.rs docs/evidence/2026-12-01-m1-ci.md
git commit -s -m "ci: split contract tests from nightly VM tests"
```

---

### Task 14: Acceptance test and M1 close-out

**Files:**
- Create: `docs/evidence/2026-12-01-m1-acceptance.md`
- Change: `docs/plans/README.md` (M1 status)
- Change: `docs/design/2026-12-01-serapis-design.md` (status)

Run the acceptance test once, on a clean Linux x64 machine without the Android SDK. The Windows
column is v1.5 ([ADR-0011](../adr/0011-m1-scope-after-m0.md)).

| # | Step | Pass criterion |
|---|---|---|
| 1 | Install Serapis from the release archive | no manual step beyond running the installer |
| 2 | `serapis init` | image downloaded, SHA-256 matches, exit 0 |
| 3 | `serapis session start` | window opens, home screen visible in < 15 s (definition of done in design document §2) |
| 4 | `serapis app install <apk>` | package appears in `app list --json` |
| 5 | `serapis app launch <pkg>` | the app shows up in the window |
| 6 | Play 10 seconds of audio | sound comes out with no gaps |
| 7 | `serapis app shot <pkg> -o shot.png` | valid PNG, > 100 KB |
| 8 | `serapis session stop` | the crosvm process is gone from the process list |
| 9 | Force power-off on the host while the session is live | `serapis status --json` reports a recovery instead of a crash |

- [ ] **Step 1: Run the table above on Linux x64**

Record the result per row; do not write "pass" without evidence for that row. The Windows
column is recorded in v1.5.

- [ ] **Step 2: Write the acceptance file**

```markdown
# M1 acceptance

| # | Linux x64 | Evidence |
|---|---|---|
| 1 | | |
| ... | | |

| Item | Value |
|---|---|
| crosvm commit | |
| image build ID | |
| time until the window opens | |
| fps during `launchApp` | |
| p95 input→frame latency | |
```

- [ ] **Step 3: Update the status**

Change the M1 status in `docs/plans/README.md` to **Done** or **Failed: <summary>**, and bump
the design document version if any decision changed. Any accepted failure is written as a
limitation in design document §10.

- [ ] **Step 4: Run the full check and commit**

```bash
cargo xtask ci
git add docs/
git commit -m "docs(m1): record the single-window acceptance run"
```

---

## 5. M1 exit gate

M1 closes only when every row below holds. The numbers are written before they are measured.

| Gate | Requirement | How to measure |
|---|---|---|
| One window | home screen visible in < 15 s after `session start` | stopwatch + screen recording |
| APK install | `app install` succeeds with no reboot | `app list --json` |
| Launch | `app launch` shows the app | `app shot` compared against an emulator capture |
| Audio | the 10-second clip plays whole | host loopback recording |
| Input | p95 input→frame ≤ 100 ms | `tools/m0/latency.py` + host measurement |
| Stability | 2 hours of use with no forced restart | supervisor log, restart count |
| Linux acceptance | every other row holds on Linux x64; the Windows column is deferred to v1.5 | acceptance file plus the ADR-0011 record |

## 6. Plan revision history

| Date | Change | Reason |
|---|---|---|
| 2026-12-01 | Initial version | written alongside the workspace scaffold |
| 2026-12-01 | Prerequisites + Tasks 11 and 12 aligned with the crosvm pin `80376d9` findings (`--virtio-snd`, `--shared-dir` Linux only, no `--net slirp`) | output of `run --help` on Windows and parser tests on the pinned binary |
| 2026-12-03 | M1 is Linux x64 only; prerequisites, measurement host and the two-OS exit row follow ADR-0011 and ADR-0010 | M0 returned fail on boot time, gfxstream fps and Windows; the Windows backend moves to v1.5 |
| 2026-12-03 | Task 1 executed. Its file-name test now calls `Profile::from_file`, the no-op replace in the snapshot test is removed, and `deny_unknown_fields` implements profiles README rule 3 | the test as written could not pass: `from_json` has no file name to compare, so the rule needs a path. Dependencies are registered in `docs/reference/dependencies.md` |
| 2026-12-03 | The Windows v1.5 scope includes Windows 10 22H2+ as well as Windows 11 | the only measured Windows host is Windows 10 build 19045, so it is a valid target instead of an exception |
| 2026-12-03 | Task 2 executed. The transition tests send `ProvisionStart` before `Provisioned`, and the property states both entries into `Ready` | the tests as written stayed in `Unprovisioned`, and the property asserted `Ready` for a `BootCompleted` that the table ignores |
| 2026-12-03 | Task 3 executed. The plan now shows `channel.rs`, and it tests the corrupt, truncated and valid downloads | the plan listed the `Channel` tests but not the type; only the digest failure had a test |
| 2026-12-03 | Task 4 executed, steps 1-4 and 6. The FFI uses the verified `crosvm_client_*` names behind the `crosvm-control` feature; step 5 waits for a KVM host | the plan used `crosvm_pause_vm` and friends, which do not exist in the crosvm source, and `libcrosvm_control` is absent on a machine without the crosvm build |
| 2026-12-03 | Task 4 step 5 now runs an ignored `tests/real_vm.rs` probe, so the only missing piece is a reachable KVM host | the step described a manual call with no artifact to run; the M0 VM is down and refused SSH |
| 2026-12-03 | L1 and the contract job include the English check (`tools.i18n_audit`), and `cargo xtask ci` runs it | the requirement is easy to forget; a gate enforces it instead |
| 2026-12-03 | Task 5 executed. `serapis-hypervisor` added to the crate map as the supervisor's launch-spec dependency | the crate was missing from the map although `command(&LaunchSpec, ...)` needs it; the two unit tests pass, the `< 2 s` dead-VM gate still needs a VM |
| 2026-12-03 | Task 6 executed. `thiserror` added to `serapis-agent-protocol`; the Files list and the code block updated | the plan listed only `serde` and `serde_json`, but `RpcError` uses `#[derive(thiserror::Error)]` and the crate had no dependencies |
| 2026-12-03 | Task 13 executed. The `contract` job and `nightly.yml` are added, `vm-test` is written, `setup-python` is added to the job, and the hosted red run is captured in the evidence | the plan's job ran the Python checkers without setting Python up, and listed a crate that did not exist yet; Task 9 later created it |
| 2026-12-03 | Task 9 executed. `serapis-cli` gains a library target and `serapis-core` gains `AppError`; `dev adb` and the `--log-level`, `--no-window`, `--gpu` globals are added to match cli.md; `cargo test -p serapis-cli` joins the contract job | the plan's integration test cannot import a binary-only crate, `exit.rs` used an `AppError` that did not exist, and the surface omitted commands that cli.md lists |
| 2026-12-03 | Task 8 executed. `tokio` is registered; the watchdog uses `tokio::time::Instant`, and the plan code block is updated; the wiring step waits for the supervisor loop | the plan used `std::time::Instant`, which a paused-clock test cannot advance, so its own tests could not pass; the step lists no artifact and there is no loop yet |
| 2026-12-03 | Task 8 follow-up. `link`, `handshake`, and `session` are added with fake-stream tests; the token echo over `Kind::Event` is recorded as provisional until Task 7; the timer step stays open | the plan's Step 5 named no artifact, and no document specifies the handshake wire form, so it is marked provisional instead of invented as final |
| 2026-12-03 | Task 4 step 5 passed on a live crosvm. Nested KVM works again in `serapis-m0-linux` with Hyper-V off, and the `real_vm` probe returned `ok` | the earlier block was a host configuration, not a code defect |
| 2026-12-03 | Task 8 step 6 executed. `driver` runs the watchdog and doze timer; `Event::Restart` moves `Booting`/`Ready` to `Restarting`; the guest is resumed on wake | the plan's resume-on-restart would treat a paused dozing guest as hung, and the state machine had no event to enter `Restarting` from `Ready` |
| 2026-12-03 | `run` composes `session::boot` and the driver, and reads the event stream on its own task | a timeout around `read_frame` would cancel a half-read frame and desynchronise the stream |
| 2026-12-03 | The supervisor binary and `ConsoleKind` are added; `hvc3` and `hvc4` use Unix stream sockets, `hvc3` two-way | a FIFO pair was tried first: cancelling a `tokio::fs` read left a blocking task and the runtime hung on shutdown. crosvm's `type=unix-stream` is async and closes cleanly |
| 2026-12-03 | The supervisor ran on the guest: crosvm connected to the host-bound sockets, the handshake reported `no handshake reply after 3 attempts`, and the process exited `1` with no crosvm left | the guest agent is Task 7; this run proves the process and the transport ([evidence](../evidence/2026-12-01-m1-supervisor-transport.md)) |
| 2026-12-03 | Task 7 executed. The agent project is written and its APK builds on the guest; the handshake answer, the `hvc4` event writer, and the base64 screenshot are added; install waits for the platform key | the plan's dispatcher ignored the handshake, the envelope's `result` is a string, and no file wrote the `hvc4` channel the supervisor waits on |
| 2026-12-03 | The composite boot is modelled: `LaunchSpec.blocks` is a list, plus `vsock_cid`, `no_usb`, `no_smt`; the supervisor takes a repeatable `--block` | the M0 working boot passes two composite disks and vsock, not one raw disk; the single-disk launch booted recovery |
| 2026-12-03 | The supervisor wires twenty consoles, `console=true` on `hvc0`, `earlycon=true` on the raw serial, and configurable handshake timeouts | the M0 boot needs those flags and the 20-port order; the fixed 6 s handshake killed crosvm before Android booted |
| 2026-12-03 | The 2D GPU flags (`gpu_argument`, `x_display`, `disable_sandbox`) and the sensors responder (`--sensors`) are added to the supervisor | the M0 evidence sets `sys.boot_completed` only in `MODE=2d` after the sensors responder answers on `hvc18` |
| 2026-12-03 | The supervisor boots Android to `sys.boot_completed=1` at 355.5 s with the composite disks, 2D backend, and sensors responder | the M0 layout is reproduced; only the agent handshake is missing ([evidence](../evidence/2026-12-01-m1-supervisor-boot.md)) |
| 2026-12-04 | The session order is `boot_completed` on `hvc4`, then the handshake on `hvc3`, and the agent sets both `hvc` ttys to raw mode before reading | a virtio-console tty echoes input buffered before the agent opens the port, which broke the framed handshake; waiting for the agent's event and setting raw mode keep the stream byte-exact |
| 2026-12-04 | The handshake is verified end to end: the agent holds each hvc fd open in raw mode, so the tty cannot fall back to cooked mode between reads, and the supervisor logs `handshake complete` | closing the fd that set raw mode let the tty cook the next read, so the token frame was corrupted ([evidence](../evidence/2026-12-04-m1-agent-install-handshake.md)) |
| 2026-12-04 | The watchdog clock restarts when `boot_completed` arrives | it was armed at spawn, so a boot longer than `interval * misses` (3 s) restarted the guest on the first tick after a successful handshake ([evidence](../evidence/2026-12-04-m1-agent-install-handshake.md)) |
| 2026-12-04 | The host control plane is wired: the supervisor serves `<root>/control.sock`, forwards RPC on `hvc3`, and the CLI runs `status`, `app launch` and `app shot`; `status` is verified live | `launch` and `shot` reach the agent but fail in the guest because the agent is `appId=10039`, not the system shared uid, despite matching certificates and granted permissions ([evidence](../evidence/2026-12-04-m1-control-plane.md)) |
| 2026-12-04 | `app launch` works through the framework (`getLaunchIntentForPackage` + `startActivity`); `app shot` still fails only for the app uid | `monkey` ran as the app uid and was killed (exit 137); `screencap` produces a PNG as root but fails as the app, so the capture failure is the app capability, not the 2D backend ([evidence](../evidence/2026-12-04-m1-control-plane.md)) |
| 2026-12-04 | `app shot` works: the agent joins `android.uid.system` once `sharedUserId` is on `<manifest>`, and the CLI decodes the base64 `result` directly | the attribute was on `<application>`, where PackageManager ignores it, so `screencap` ran as an unprivileged app uid; the CLI also parsed the base64 as a second JSON string ([evidence](../evidence/2026-12-04-m1-control-plane.md)) |
| 2026-12-04 | `app install` works: the CLI sends the APK in 512 KiB chunks inside the 1 MiB frame cap, and the agent installs it with `pm install -r` as the system uid | a multi-MB APK does not fit one frame, so it is chunked; `pm list packages` shows the installed `dev.serapis.mini` ([evidence](../evidence/2026-12-04-m1-control-plane.md)) |
| 2026-12-05 | Task 10 starts with the VM-free part: `crates/serapis-shell` builds on `eframe` and `window::map_pointer` has corner, center and reject unit tests | the A-vs-C spike measures p95 latency and keyboard loss, which the nested host cannot produce (ADR-0011), so the spike, its evidence and ADR-0007 stay open ([evidence](../evidence/2026-12-01-m1-window-spike.md)) |
| 2026-12-05 | Task 11 code is in: `AudioMode` emits `--virtio-snd backend=null` (CI) or `backend=file` (Linux) and is rejected on WHPX, `ClipboardSync` is off by default with one `set_clipboard_sync` per toggle, and a picked path with `..` is rejected | the plan's in-guest audio test and the `rfd` picker wait for the shell transport and audio hardware ([evidence](../evidence/2026-12-05-m1-devices.md)) |
| 2026-12-05 | Task 12 code is in: `DevBridge` reconnects up to `max_attempts` then gives up, `backoff()` grows with the attempts, and `AdbRunner` keeps `adb` out of the tests | Step 5 (a real `adb` session) waits for `session start` and the guest loopback path (M0 Task 4); ADR-0003 keeps `adb` off vsock ([evidence](../evidence/2026-12-05-m1-devbridge.md)) |
| 2026-12-05 | The reference contracts match the shipped RPC protocol: length-prefixed JSON frames on `hvc3`/`hvc4`, the `boot_completed`-first order, the M1 method subset, and the M1 flags in `crosvm-flags.md` | the re-verification found `control-api.md` and `boot-properties.md` described a different protocol than the code ships, so the drift is corrected under [ADR-0012](../adr/0012-rpc-wire-format.md) ([review](../evidence/2026-12-05-m0-m1-review.md)) |
| 2026-12-05 | The M0-M1 re-verification findings are fixed: the two high ones (the wrong `headless_m0` initrd name, the agent upload path traversal) and the medium and low set, with six reclassified with a reason | OCR and two manual reviewers found real defects beyond the contract drift; the code is fixed in `27d094a`..`ca3b071` ([review](../evidence/2026-12-05-m0-m1-review.md)) |
| 2026-12-05 | The second re-verification round fixed a regression (the CLI ignored the agent's install `success`), the control-timeout scope, the gpu-mode case, the provision rename, the boot receiver's permission and the CI timeout; the CLI `--yes` flag stays inert until `init` exists | OCR re-reviewed the fix diff `f416d05..9694d16` ([review](../evidence/2026-12-05-m0-m1-review.md) second round) |

This plan is revised after the M0 gate is decided. Revisions go into this table before work
starts.
