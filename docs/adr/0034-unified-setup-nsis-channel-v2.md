# 0034 - Slim branded NSIS installer, unified setup modes, channel v2 provenance, and safe image deletion

- **Date:** 2026-12-22
- **Status:** Accepted
- **Amended by:** [ADR-0038](0038-aosp-ci-mirror-vendor-zip-channel.md) accepts `aosp-ci-mirror` provenance and maps 403/404 to unavailable labels; `self-built-aosp` and Range resume rules stay unchanged.
- **Amended by:** [ADR-0042](0042-two-option-installer-and-runtime-payload.md) adds a custom setup-mode page between `Welcome` and `InstFiles`, first-launch `--setup --setup-mode $SetupMode` arguments, the per-user tray `Run` autostart value, and the self-contained Windows App SDK runtime payload; the three-page and plain `--setup` baseline in Decision item 1 is historical.
- **Decides:** interactive installer pages, shared setup mode persistence, channel v2 manifest and resume rules, and the Settings image deletion boundary
- **Related:** [0023](0023-launcher-gui-egui-shell.md), [0024](0024-diagnostics-bundle-contract.md), [0026](0026-per-user-nsis-windows-installer.md), [0028](0028-windows-audio-transport.md), [0033](0033-shell-console-logs-single-instance.md), and `DESIGN.md`

## Context

The v0.3 installer uses four interactive pages and exposes component selection that most users do not need for a single per-user payload.
The launcher also needs a first-run mode choice that can later change in Settings without reinstalling, while keeping the Windows x64 custom AOSP path and a future phone mode honest about unfinished ADB and scrcpy support.
Image downloads need resumable HTTP Range behavior and a strict `self-built-aosp` provenance gate so the official channel cannot silently accept untrusted builds.
Deleting an image from Settings must free the real amount of disk space without risking user files, configuration, or data outside the Serapis image allowlist.

## Decision

1. The interactive NSIS installer uses three pages: `Welcome`, `InstFiles`, and `Finish`.
   `MUI_ICON`, `MUI_UNICON`, `Icon`, and `UninstallIcon` all use `assets/brand/serapis.ico`, while the Start Menu and Desktop shortcuts target `$INSTDIR\serapis-shell.exe` and its branded icon.
   The `Finish` page checkbox is checked by default on interactive installs and launches `$INSTDIR\serapis-shell.exe --setup`; the launch function also guards against `${Silent}`, so `/S` installs never start Setup.
   The per-user HKCU opt-in `.apk` section, the `Serapis.Launcher` AppUserModelID wiring, and the data-preserving uninstall checkbox stay intact, and installer page copy stays within the `DESIGN.md` 1 to 4 word rule.
   Interactive installs ask one concise `Associate .apk files?` prompt that defaults to No, while silent installs leave the association unchanged.
2. Setup and Settings share one persisted mode value, `custom_aosp` or `my_phone`, stored in `<data-dir>/launcher-settings.json`.
   `serapis-shell --setup` opens the Setup view and forwards via the single-instance `SERAPIS_IPC_V1 SETUP` command when another shell is already running.
   Setup shows a 32 px hero `Custom AOSP` card and a 16 px `My Phone` card with the honest `ADB/scrcpy pending` status, and `Continue` persists the choice and returns to the launcher.
   `My Phone` shows `Phone mode active` and `ADB setup pending` with no fake Connect button; ADB pairing, scrcpy 5.1, and Start Menu shortcut generation remain future work.
3. Channel v2 manifests are validated JSON objects with `schema_version == 2`, `provenance.origin == "self-built-aosp"`, an HTTPS download URL, a 64 character hexadecimal `sha256`, and `size > 0`.
   Missing or unknown provenance, non-HTTPS URLs, bad digests, and zero size are rejected with named errors.
   The manifest is unsigned metadata, so provenance validation checks the declared origin field and does not replace a cryptographic signature; official distribution still relies on a trusted manifest source.
   The shell reads the manifest from the built-in `DEFAULT_CHANNEL_V2_MANIFEST_URL` constant (`https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json`); no environment override or local file is used. Selecting `Custom AOSP` without a local image triggers a background check, download, safe extraction, and assembly.
   Download transport invokes the system `curl` executable with argv only and never shell string interpolation; a `.part` file supplies its existing length, `bytes=<offset>-` requests a Range, `206 Partial Content` appends, `200 OK` restarts cleanly, and final byte size plus SHA-256 are verified before the atomic rename into the target path.
4. Settings computes exact bytes for only the allowlisted custom AOSP image files directly under the data root: `kernel.bin`, `initramfs.img`, `bootconfig.txt`, `super.raw`, and `gpt.raw`.
   The same allowlist also covers direct `<data-dir>/images/<64-hex>.zip` channel v2 archives, so downloaded archives appear in the freed total and can be deleted while unrelated files under `images/` stay untouched.
   Non-allowlisted names, paths outside the data root, and symlinks are refused, while `session.json`, user `vendor` files, and other data stay untouched.
   The UI hides the action when no image exists, shows the freed size in decimal units such as `12.0 GB` or `0 B`, requires a two-step `Delete image` then `Confirm delete` or `Cancel` flow, and records the result in the bounded in-app Logs ring buffer.
5. This change adds no new Rust crates, no `unsafe`, and no changes to the supplied SVG or PNG brand artwork.

## Alternatives

- **Keep the four-page component installer.**
  Rejected because the single per-user payload does not need a component page and the beta flow benefits from a shorter install path.
- **Store mode only in memory or the session config.**
  Rejected because `--setup` and Settings must agree before a session exists and the choice must survive restarts.
- **Use a new HTTP client crate for Range downloads.**
  Rejected because the existing workspace already relies on the system `curl` command and the invariant is to avoid adding networking stacks.
- **Delete the whole data directory when clearing an image.**
  Rejected because it would destroy `session.json`, user-provided vendor files, and diagnostics; an allowlist keeps deletion bounded to generated image files.

## Consequences

- The installer has fewer pages and branded icons, desktop and Start Menu shortcuts share the shell icon, and silent installs do not launch any GUI.
- Setup state is testable without a GPU through pure settings parsing and persistence tests, and interactions with an existing shell use loopback IPC without new crates.
- Channel v2 validation and Range planning are pure cross-platform tests; transport remains system `curl` with safe argv.
- Image deletion frees only allowlisted files and always reports exact formatted size; user data remains preserved.
- No dependency, `unsafe`, RPC, or brand artwork changes are introduced.
