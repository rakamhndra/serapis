# 0021 - M3 taskbar identity and per-app window icons

- **Date:** 2026-12-19
- **Status:** Accepted
- **Decides:** the Task 6 per-window taskbar identity, the guest `getAppIcon` contract and host icon ownership

## Context

Every task viewport belongs to `serapis-shell.exe` with no explicit AppUserModelID, so Windows derives one identity from the executable and groups all tasks under a single taskbar button that shows the default icon.
`winit`'s `set_window_icon` on Windows sets only `ICON_SMALL` for the title bar and does not scale reliably, so the taskbar button never receives the app icon.
The guest already declares `QUERY_ALL_PACKAGES`, so `PackageManager.getApplicationIcon(package)` can render any installed package's icon; it may return `AdaptiveIconDrawable`, `VectorDrawable`, `BitmapDrawable` or `LayerDrawable`, not only a bitmap.
[ADR-0020](0020-m3-close-task.md) left the taskbar icon cleanup to Task 6 on the close path, and Task 7 will run eight windows for thirty minutes, where leaked GDI handles would fail the stress gate.

## Decision

1. `serapis-agent-protocol::rpc` adds `Method::GetAppIcon` (wire name `get_app_icon`).
   `serapis-agent-protocol::window` adds `AppIcon { package_name, width, height, bgra }` and `parse_app_icon`, which accepts the JSON-string envelope or an object and enforces a square edge in `32..=160`, `format == "bgra"`, the exact padded base64 length and the exact decoded byte count under the 128 KiB cap.
2. `serapis app icon <package> -o <file.bmp>` is the CLI counterpart; it writes a 32-bit bottom-up BMP with no new dependency.
3. The guest `AppIcon` renders `pm.getApplicationIcon(package)` at 96x96 `ARGB_8888` through `setBounds(0, 0, 96, 96)` and `Canvas.draw`, so every `Drawable` type takes one path.
   It packs the pixels into top-down BGRA, base64-encodes them without wrapping, caches successes in an access-ordered `LinkedHashMap` capped at 16 entries and 256 KiB, logs `app_icon package=... drawable=<type> bytes=...`, and `Commands` guards the reply with `MAX_FRAME_BYTES` like `getScreenshot`.
4. `serapis-vmm-control::win32_window` adds `task_app_user_model_id`, `set_app_user_model_id`, `set_window_icon` and `OwnedIcon`.
   `set_app_user_model_id` validates `Serapis.App.<package>` (at most 128 characters of `[A-Za-z0-9._-]`), initializes the thread's COM apartment, writes and commits `PKEY_AppUserModel_PreventPinning` = TRUE before writing and committing `PKEY_AppUserModel_ID`, and releases the `IPropertyStore` reference and clears both `PROPVARIANT`s on every path.
5. `set_window_icon` validates a square `32..=256` edge and exact `w*h*4` BGRA bytes, creates a 32-bit top-down DIB section and a zeroed 1-bpp mask, calls `CreateIconIndirect`, immediately deletes both `HBITMAP`s because the call copies them, and sends `WM_SETICON` for `ICON_BIG` and `ICON_SMALL`; success is confirmed with `WM_GETICON` readback because `WM_SETICON` has no failure return.
   `OwnedIcon::clear` removes only the slots that still hold its `HICON`, then destroys the handle once.
6. The shell sets the identity on the attached eframe viewport window, not the crosvm child, and logs one line on failure.
   It fetches the icon on a worker thread, applies it on the UI thread, owns `icons: HashMap<u64, OwnedIcon>` and clears the entry in `finish_close`, `cleanup_tasks` and `App::drop`.
   An extraction or icon failure keeps the default icon and never blocks or closes the window.
7. `profiles/`, `LaunchSpec`, supervisor arguments and crosvm patches are unchanged; crosvm stays on `0001`, `0002` and `0003`.
   No new Rust crate is added: `base64` is already an approved dependency used by `serapis-cli`, and `serapis-agent-protocol` now uses it too.

## Alternatives

Returning PNG from the guest and decoding it on the host with the `png` crate or WIC was rejected for Task 6 because raw 96x96 BGRA is 36,864 bytes and 49,152 base64 characters, well inside the 1 MiB frame, so a decoder would add a crate or a large COM surface for no benefit.
Piggybacking the icon on `launchApp` was rejected because it couples launch latency to rasterizing and bloats every launch reply.
A host-side synthetic icon per package was rejected because it would not show the app's real icon.
Writing `PKEY_AppUserModel_ID` without `PreventPinning` was rejected because an explicit id lets the shell pin or group the window under that identity before the refusal lands.
Destroying the previous `HICON` unconditionally was rejected because the previous handle may be the window class's shared icon.

## Consequences

- `docs/reference/control-api.md` and `docs/reference/cli.md` record `getAppIcon` and `app icon`.
- The guest agent APK, `system_new.img`, `vbmeta_system.img` and `gpt-agent.raw` are rebuilt for the new guest handler; `product_new.img` and `crosvm.exe` stay unchanged.
- Each task window keeps its own taskbar button and icon until it closes; closing all tasks leaves no shell-owned `HICON` behind.
- Task 7 can run the eight-window stress test with this icon ownership in place.
