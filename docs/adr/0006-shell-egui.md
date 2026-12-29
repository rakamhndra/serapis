# 0006 - The shell uses egui, not Tauri

- **Date:** 2026-12-01
- **Status:** Accepted
- **Superseded by:** [0039](0039-windows-winui3-shell.md) and [0040](0040-linux-relm4-gtk4-ui.md)
- **Decides:** the toolkit for component 1 (Shell) in design document §1

## Context

The design document says "Rust + egui/Tauri" without choosing. That choice cannot be
deferred until M1 because it determines how the host window is created, how the
gfxstream surface is attached, and which dependencies the installer must carry on two
operating systems.

The Shell's actual needs are narrow:

| Requirement | Nature |
|---|---|
| One large window containing the guest surface (M1) | texture blit + input |
| App list, settings, failure screen | ordinary UI |
| Per-app window (M3) | many windows, one per task |
| No local server, no port | security constraint §5 |
| One binary, two OSes | M5 distribution |

## Decision

The Shell uses **egui through `eframe`**.

## Reasons

1. **The guest surface is not a web page.** The frame path ends in gfxstream shared
   memory. The Shell must be able to do one of two things: embed the child window owned
   by crosvm in its frame, or receive a texture from shared memory. `eframe` can do both
   because it holds the native window handle; Tauri must go through WebView, which means
   one extra copy and one extra GPU context on the hottest path. Which one is used is
   decided in M1 ([ADR-0007](0007-window-ownership.md)).
2. **No extra runtime on the user's OS.** Tauri needs WebView2 on Windows and
   `webkit2gtk` on Linux. Both add a security update surface this project does not have,
   and `webkit2gtk` adds package weight on distros.
3. **Many native windows are easy in `eframe`.** M3 needs one host window per Android
   task; creating additional windows with their own viewport is an existing API.
4. **No JS layer.** All code running on the host is Rust, so `unsafe` stays concentrated
   in FFI crates and there is no new IPC boundary to test.

## Rejected alternatives

**Tauri.** Rejected for the two reasons above, not for its quality: for an app made of
forms and text, WebView is a good choice. Serapis blits a frame 60 times per second;
that is the wrong case for WebView.

**Slint.** Technically viable, but it adds a declarative language and its own build
toolchain for a UI with fewer than ten screens. The learning cost is not paid back.

**Raw Win32/Cocoa.** Two implementations, two bug sets, no comparable advantage.

## Consequences

- `eframe` becomes a dependency of the `serapis-shell` crate; it does not enter
  `serapis-supervisor` or `serapis-hypervisor`, so the supervisor stays testable
  headless in CI.
- Guest window ownership (child window vs texture) is not decided here; it is measured
  and decided through [ADR-0007](0007-window-ownership.md) at the start of M1. This ADR
  decides the toolkit only, not how the surface is attached.
- Theme and layout are written by hand; there is no stylesheet and no web font. This is
  an accepted consequence, not a hidden one.
- Accessibility follows what `accesskit` provides inside `eframe`. If M3 finds a gap
  that blocks full keyboard use, it is recorded as a limitation, not solved by swapping
  the toolkit mid-project.
- M5 distribution does not need to ship WebView2 or `webkit2gtk`.
