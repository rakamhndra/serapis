# 0037 - Scrcpy 5.1+ multi-window orchestrator and launcher UX contract

- **Date:** 2026-12-24
- **Status:** Accepted; window icon, label source, and child environment amended 2026-12-30 by [0043](0043-app-label-icon-identity.md)
- **Decides:** the unlimited live scrcpy 5.1+ multi-window orchestration contract, single audio and clipboard owner, verified argv, child lifecycle, official M3 Expressive motion tokens, modal error dialog, APK browse button, built-in Channel v2 default endpoint, and searchable app lists
- **Related:** [0032](0032-dual-backend-local-vm-and-adb-phone.md), [0034](0034-unified-setup-nsis-channel-v2.md), [0035](0035-byo-phone-tool-boundary-and-pairing.md), [0036](0036-shortcut-ownership-and-cleanup.md), [0043](0043-app-label-icon-identity.md), and `DESIGN.md`

## Context

My Phone mode already detects tools, pairs over ADB, lists user-installed phone apps, and installs APKs, but it cannot open a real phone app window through scrcpy yet.
ADR-0032 fixes the backend capability contract: unlimited concurrent phone windows and one audio and clipboard owner.
ADR-0035 fixes the verified scrcpy v5.1 virtual-display flag contract and forbids `--window-size-unit=physical`.
The launcher also needs to remove URL hunting, replace the top inline error banner with a real modal error dialog, add a working APK browse button, remove the appearance chip, make app lists searchable, and remove the manual Developer package section without adding crates.
The v0.5 motion story must use the official Material 3 Expressive spring tokens instead of the earlier time-based cubic-bezier curve.

## Decision

1. `crates/serapis-shell/src/scrcpy_runner.rs` owns `ScrcpyOrchestrator` and the pure `ScrcpySession` tracker.
   `ScrcpyOrchestrator` spawns every phone app window, owns every live `std::process::Child`, and exposes the active window list to the launcher.
   There is no maximum window cap: `ScrcpySession` accepts any number of active windows while `active_count()` feeds the live `Active windows` count.
2. One active window is the audio and clipboard owner; there is never more than one.
   The first active window launches without the disabling flags, and every subsequent window adds `--no-audio` and `--no-clipboard-autosync`.
   When the owner closes or exits, ownership is released and the next launch becomes the owner; existing secondary windows stay secondary because they were already started without audio.
   A failed spawn releases its placeholder record and does not consume ownership.
3. `build_scrcpy_args` emits the verified scrcpy v5.1+ argv only:
   - `--serial=<serial>`
   - `--new-display`
   - `--flex-display`
   - `--no-window-aspect-ratio-lock`
   - `--start-app=<package>`
   - `--no-vd-system-decorations` which also avoids the `#7208` Xiaomi HyperOS Android 17 `SecurityException`
   - `--display-ime-policy=local`
   - `--vd-name=<sanitized-name>`
   - `--keep-active`
   - `--window-title=<sanitized-label>`
   - `--no-audio` and `--no-clipboard-autosync` only for non-owner windows
   `--window-size-unit=physical` does not exist in scrcpy v5.1 and is never emitted.
   Display names and window titles strip control characters, collapse whitespace, fall back to `Serapis`, and are bounded in length.
   No `--window-icon` flag is emitted because scrcpy v5.1 and v5.2 have none; the window icon comes from `SCRCPY_ICON_DIR` per [0043](0043-app-label-icon-identity.md).
4. Spawning uses `Command::new(scrcpy_path)` with argv only, null standard streams, the Windows `CREATE_NO_WINDOW` creation flag, and `SCRCPY_ICON_DIR` pointing at the validated per-package icon directory `<data-dir>/app-icons/<package>` or the neutral fallback directory when no real icon exists.
   Label source precedence is the real Android label first, from `get_app_label` on the local VM and from `scrcpy --list-apps` on a phone, then the `display_label` package-tail heuristic when a real label is missing or empty.
   Invalid packages are rejected before spawning, and the orchestrator tests assert the child environment variable and icon directory validation.
   The orchestrator polls children with non-blocking `try_wait`, supports a per-window `Close` that kills and reaps the child, and terminates every tracked child on shell shutdown and on `Drop` so no orphaned `scrcpy.exe` remains.
5. Launcher UX changes packaged with this PR follow the same zero-new-crate and zero-placebo-control boundary:
   - `theme.rs` encodes the official Material 3 Expressive motion scheme springs (see `DESIGN.md` and <https://m3.material.io/styles/motion/overview/how-it-works>) and uses an exact damped-spring interpolator with clamped `dt`; no ad-hoc easing curves remain.
   - Action errors open a centered Material 3 AlertDialog over a subtle scrim with a concise title, scrollable selectable body, `Copy`, `OK`, and Escape dismissal; action errors are also recorded in the shell log buffer, and the launcher renders no transient inline status text such as `Window launched`.
   - Loading, phone tool probing, ADB busy, and audio check states use the indeterminate Material 3 Expressive wavy loading indicator instead of static loading text; the indeterminate phase is frame-time based and the determinate fill uses the slow spatial spring.
   - The `Install APK` card includes a `Browse` button backed by a hidden-console Windows PowerShell `OpenFileDialog` with an argv-only `*.apk` filter and no new crate.
   - Setup and Settings use the single `DEFAULT_CHANNEL_V2_MANIFEST_URL` constant in `crates/serapis-provision/src/channel_v2.rs`; the user-facing manifest URL field and `Channel URL needed` state are removed.
   - Installed apps and phone apps have live case-insensitive search fields on label and package; the manual package field and Developer section are removed because the active backend's app lists are the single launch surface.
     This supersedes the collapsed Developer section recorded in [0023](0023-launcher-gui-egui-shell.md).
6. This PR adds no Rust crates, no `unsafe` code, and no RPC methods.
   Live `.lnk` shortcut creation stays deferred to PR-14, and brand assets, reserved ADRs, and `tools/windows/serapis.nsi` stay untouched.

## Alternatives

- **Cap concurrent scrcpy windows at three.**
  Rejected because ADR-0032 already removed the arbitrary cap; the single media owner protects host audio and clipboard without limiting windows.
- **Share audio and clipboard across every window.**
  Rejected because overlapping audio and clipboard sync loops fight each other; one owner keeps the behavior deterministic.
- **Make every window start with audio and restart the next window when the owner closes.**
  Rejected because restarting a user's window loses state; releasing ownership for the next launch is clean and predictable.
- **Emit `--window-size-unit=physical`.**
  Rejected because scrcpy v5.1 has no such option; physical pixels are already the default per issue `#7122`.
- **Use `--window-size` guesses to avoid `--new-display`.**
  Rejected because virtual displays with flexible sizing are the verified multi-window path and `--no-vd-system-decorations` avoids the known Android 17 crash.
- **Keep the time-based cubic-bezier motion curve.**
  Rejected because the Material 3 Expressive motion scheme defines spatial and effects springs, and the official constants give consistent component motion.
- **Add `rfd` for file picking or an HTTP crate for the default endpoint.**
  Rejected because the workspace stays on `std` plus existing crates and already uses a safe argv-only PowerShell picker and system `curl` transport.
- **Let users type manifest URLs by hand.**
  Rejected because the official image channel has a single repo-owned endpoint and the active backend already provides real app lists to search.

## Consequences

- Phone apps launch unlimited concurrent scrcpy virtual-display windows from the launcher, and the active windows card shows the live count, app label, `Audio` chip on the single owner, and a working `Close` button.
- Closing the owner releases audio and clipboard ownership for the next launch, and closing the shell terminates every tracked child.
- All launcher motion uses official Material 3 Expressive springs with bounded, convergent dialog progress, switch, tab, button, and slider transitions.
- Action failures are readable, selectable, copyable, and dismissible in a modal error dialog without spamming pop-ups for normal status updates.
- AOSP image setup is one click against the built-in Cloudflare R2 Channel v2 endpoint, with local `Import image` unchanged.
- The verification suite covers argv flags, ownership reassignment, motion stability, modal state, search filtering, and the default endpoint URL on Windows and Linux without a phone or installed scrcpy.
- No new dependencies, `unsafe`, brand changes, NSIS changes, or live shortcut creation are introduced here.
