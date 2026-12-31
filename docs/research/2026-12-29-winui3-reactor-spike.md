# Spike S1: windows-reactor 0.101 self-contained WinUI 3 launcher on Windows 10

- **Date:** 2026-12-29
- **Status:** Research spike result; no product code changed
- **Question:** can `windows-reactor` 0.101.0 serve as the Serapis Windows launcher UI on this host with a self-contained Windows App SDK runtime?
- **Prototype:** throwaway project under `<temp-dir>/spike-winui3` (not part of the repository).

## Verdict

`windows-reactor` 0.101.0 works on Windows 10 22H2 (build 19045.2965) when the Windows App SDK 2.6.4 runtime is bundled self-contained and the binary delay-loads `api-ms-win-appmodel-runtime-l1-1-5.dll`.
The prototype created a dark WinUI window with fixed 400x500 DIP client size, no maximize box, a working `NotifyIcon` tray declaration, a timer-based delayed hover hint, drag-and-drop declarations, the `windows-pickers` reactor integration, and raw HWND access through `ComponentContext::run_window`.
The main risks are the preview API surface, the self-contained runtime download/build cost, and the extra linker arguments required on Windows 10.

## Sources followed

- `windows-reactor` 0.101.0 crate metadata and README: <https://crates.io/crates/windows-reactor>, <https://docs.rs/windows-reactor/0.101.0/windows_reactor/>
- `windows-reactor-setup` 0.101.0 self-contained build instructions: <https://docs.rs/windows-reactor-setup/0.101.0/windows_reactor_setup/>
- Official reactor samples (`counter`, `window`, `notifyicon`, `drag-drop`, `window-theme`, pickers reactor): <https://github.com/microsoft/windows-rs/tree/master/crates/samples/reactor>
- Windows App SDK runtime package: <https://www.nuget.org/api/v2/package/Microsoft.WindowsAppSDK.Runtime/2.6.4>
- MSVC `/DELAYLOAD` linker option: <https://learn.microsoft.com/en-us/cpp/build/reference/delayload-delay-load-import>
- `ShowWindow` states used by the probe: <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-showwindow>

## Prototype shape

- `Cargo.toml`: `windows-reactor = "0.101.0"`, `windows-pickers = { version = "0.101.0", default-features = false, features = ["reactor"] }`, build-dependency `windows-reactor-setup = "0.101.0"`, edition 2024.
- `build.rs`: calls `windows_reactor_setup::as_self_contained()` and emits `cargo:rustc-link-arg-bins=/DELAYLOAD:api-ms-win-appmodel-runtime-l1-1-5.dll` plus `cargo:rustc-link-arg-bins=delayimp.lib`.
- `src/main.rs`: `Application` with `.window::<Launcher>("main", ())` and `.notify_icon("tray", NotifyIcon::new("serapis.ico").tooltip(...).on_activate(...).menu(Menu::new([...])))`; `create` calls `context.show_window("main")`.
- Launcher component: `WindowVisuals::new().theme(WindowTheme::Dark).client_size(400.0, 500.0).maximizable(false).minimizable(true).constraints(WindowConstraints { min_width: Some(320.0), min_height: Some(400.0), max_width: Some(400.0), max_height: Some(500.0) })`.
- Launcher body: pointer enter/exit messages schedule `ComponentTimer` via `context.set_timeout(Duration::from_millis(600), Message::HintDue)`; a `DragDropPolicy` + `on_drag_enter`/`on_drag_leave`/`on_drop` border; an `OpenFilePicker` button; `context.run_window(|handle| Message::Hwnd(handle.as_raw().addr()))` captures the raw HWND value.
- A second bin `counter.rs` uses `App::run_component::<Counter>(())` with the same build script as a minimal window-rendering control.

## Measured results

### Build and runtime staging

- Toolchain: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0`; crate metadata declares Rust 1.95 minimum, so the installed toolchain satisfies it, while the Serapis workspace currently declares `rust-version = "1.85"`.
- `windows-reactor-setup` downloads NuGet packages into `%LOCALAPPDATA%\windows-reactor-setup\temp\v1` and copies the runtime beside the executable.
- Runtime downloads: `Microsoft.WindowsAppSDK.Runtime 2.6.4` package 171,931,540 bytes and `Microsoft.Web.WebView2 1.0.4078.44` package 9,258,495 bytes.
- The build script uses `curl.exe --fail --silent --show-error --location --output` without retry or resume; the first build failed with `curl: (18) transfer closed with 38274656 bytes remaining to read`.
- Prefilling the expected cache directories with a resumable retry loop (`curl --continue-at -`) let the build proceed; the runtime staging expects `<v1>/Microsoft.WindowsAppSDK.Runtime-2.6.4/MSIX/win10-x64/Microsoft.WindowsAppRuntime.2.msix` plus extracted `.msix_extract-x64`, and `<v1>/Microsoft.Web.WebView2-1.0.4078.44/win-x64/native_uap/Microsoft.Web.WebView2.Core.dll`.
- After the cache was present, a full debug build succeeded; the rebuild after editing the prototype took 5.77 s including the build script and link, and the second bin build completed in 0.15 s.
- Debug output next to `spike-winui3.exe` (102,609,992 bytes): 39 top-level runtime files totalling 132,764,595 bytes plus 87 locale/resource directories with 174 files totalling 3,566,607 bytes, about 136.3 MB staged in total excluding the exe and cargo build directories.
- Release optimization size was not measured.

### Windows 10 startup blocker and fix

- On Windows 10 22H2 the first build with the exact same configuration failed to start with a loader dialog: `The procedure entry point TryCreatePackageDependency could not be located in the dynamic link library ... spike-winui3.exe`.
- `windows-reactor` 0.101.0 links `TryCreatePackageDependency` from `api-ms-win-appmodel-runtime-l1-1-5.dll` in `src/native/bindings.rs`; the self-contained manifest marker makes `bootstrap_runtime()` skip the dependency API call, but the static import still resolves at process load time on Windows 10, where that export is absent.
- Adding `/DELAYLOAD:api-ms-win-appmodel-runtime-l1-1-5.dll` and `delayimp.lib` as bin link arguments fixed startup on this host; no runtime error dialog appeared afterwards and `App::run_application` stayed alive.
- The same delay-load arguments are therefore a mandatory part of the real Serapis Windows build unless the project drops Windows 10 support.

### Window, tray, and interaction checks

- Process stayed alive after launch (`hasExited: False`) and `EnumWindows` for its PID returned four top-level windows.
- Visible launcher window: class `WinUIDesktopWin32WindowClass`, title `Serapis Spike S1 (prototype)`, `IsWindowVisible = true`, outer rect `414x507` at `128,128` on a 100% DPI desktop, which matches the 400x500 DIP `client_size` plus window chrome.
- Window style showed `WS_MAXIMIZEBOX` absent (`maxBox=False`), `WS_MINIMIZEBOX` present (`minBox=True`), and `WS_THICKFRAME` present.
- Programmatic maximize attempts (`ShowWindow(SW_MAXIMIZE)` and `PostMessage(WM_SYSCOMMAND, SC_MAXIMIZE)`) did not change the window size: it stayed `414x507` because the equal min/max constraints clamp it, while the window position moved to `-7,-7` after the maximize command; Win+Up and Aero Snap were not exercised interactively.
- Tray declaration created a hidden top-level window of class `windows-window.Window.0.101.0` with title `windows-notifyicon` (`visible=False`); the visible launcher window is independent of that tray window.
- A minimal `App::run_component::<Counter>(())` binary also stayed alive after the delay-load fix; before the fix its console process stayed alive only because the loader error dialog blocked startup.
- `ComponentContext::run_window` compiled and accepted a callback returning the raw HWND converted to `usize`; the API path is confirmed to compile and link, while the displayed value was not inspected at runtime.
- `windows-pickers` with the `reactor` feature compiled and the `OpenFilePicker::new().title(...).filter_all().request(context, Message::Picked)` call type-checked; the dialog was not opened because there is no interactive desktop driver in the probe.
- Drag-and-drop code compiled; no real drop was performed.
- `WindowTheme::Dark` compiled and was passed to `window_visuals`; a pixel-level dark-theme screenshot was not captured.
- Delayed hints are not a WinUI tooltip delay exposed by reactor: `Border::tooltip`/`TooltipExt::tooltip` attaches a native tooltip, so the prototype used pointer enter/exit callbacks plus `ComponentTimer` to show its own hint after a configurable delay. For Serapis, the delayed explanation mechanism needs this custom timer pattern or `Tooltip` properties if available.

### API details observed against the pinned crate

- In the published 0.101.0 crate source the builder methods are `WindowVisuals::maximizable(bool)` and `minimizable(bool)` (not `is_maximizable`/`is_minimizable` as shown in some newer docs); the prototype uses the published names.
- `TooltipExt::tooltip` returns an erased `View`; apply it after all typed builder methods such as `content`, `on_pointer_entered`, and `on_pointer_exited`.
- `ApplicationView::window` declaration alone does not open a window; the prototype requested opening with `ApplicationContext::show_window("main")` and the window appeared after the first declaration commit.
- `Application` exits when no user windows and declared notification icons remain; a tray-only startup path is supported by declaring a notification icon and only calling `show_window` on tray activation.

## Verified versus uncertain

**Verified by build, run, and source inspection on this host**

- `windows-reactor` 0.101.0 compiles on Rust 1.100.0 with edition 2024 and `windows-pickers` 0.101.0 reactor feature.
- Self-contained runtime staging works with the expected cache layout; the Windows App SDK 2.6.4 runtime and WebView2 1.0.4078.44 files are staged beside the exe.
- Windows 10 22H2 requires the delay-load linker arguments; without them the process fails at load time with the `TryCreatePackageDependency` entry-point dialog.
- With self-contained staging and delay-load, an unpackaged WinUI 3 window and `NotifyIcon` tray declaration run on Windows 10 22H2.
- Dark theme, fixed client size, non-maximizable style, timer-delayed hover state, picker compilation, drag-drop compilation, and raw HWND access are all available in the pinned crate.

**Not verified or still uncertain**

- WinUI dark-theme pixels, visual quality, and DPI scaling above 100% were not observed.
- Interactive Win+Up, snap layouts, touch, IME, keyboard navigation, and accessibility (UIA) were not driven automatically.
- `maximizable(false)` plus equal constraints kept programmatic maximize size fixed but the position moved to `-7,-7`; a production window may need an `on_window_placement`/`on_window_size` observer to restore its position or reject maximize placement.
- Release build size, CI build time with a cold NuGet cache, and behavior on Windows 11 were not measured.
- Picker dialog behavior, drag-drop behavior, and tray menu click handling were not exercised with a real mouse/keyboard.
- Whether any future windows-reactor release removes the Windows 10 delay-load requirement is unknown; pin the exact version and keep the linker arguments covered by a startup smoke test.
- The repo's `unsafe_code = "deny"` and AGENTS rules still apply to Serapis code; this prototype's `run_window` callback did not add an `unsafe` block, but adding the two `cargo:rustc-link-arg-bins` lines belongs in `serapis-shell/build.rs` or the workspace build configuration as part of the approved Phase 2 change.

## Recommendation for Phase 2

- Approve and pin `windows-reactor = "0.101.0"`, `windows-reactor-setup = "0.101.0"` (build dependency), and `windows-pickers = { version = "0.101.0", default-features = false, features = ["reactor"] }`, add their `docs/reference/dependencies.md` rows, and bump workspace `rust-version` to 1.95.
- Add the Windows 10 delay-load linker arguments to the real build script and a startup smoke check in CI/package tests.
- Keep the launcher tray-first with a declared window that opens on tray activation or first run, use `WindowTheme::Dark`, fixed 4:5 client size with equal min/max constraints and `maximizable(false)`, plus a placement/size observer for maximize edge cases.
- Implement delayed explanations with the pointer-enter/leave plus `ComponentTimer` pattern and a 1.2-1.5 s delay, not a native tooltip alone.
- Treat NuGet first-build download as a packaging/CI concern: document the cache and add retry/resume or pre-seeded runtime assets so clean builds do not fail on flaky networks.
- Keep per-app Android task windows as Win32 host windows in `serapis-vmm-control`; the prototype confirmed raw HWND access exists but did not attempt child-HWND embedding.
