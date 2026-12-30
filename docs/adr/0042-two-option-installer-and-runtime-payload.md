# 0042 - Two-option installer and self-contained Windows App SDK runtime payload

- **Date:** 2026-12-30
- **Status:** Accepted
- **Decides:** the installer setup-mode page and first-launch arguments, the `SetupMode` registry value, silent-install defaults, tray autostart, and xtask packaging of the self-contained Windows App SDK runtime
- **Related:** [0026](0026-per-user-nsis-windows-installer.md), [0034](0034-unified-setup-nsis-channel-v2.md), [0039](0039-windows-winui3-shell.md), [0041](0041-tray-resident-shell-and-lazy-aosp.md), and [Spike S1](../research/2026-12-29-winui3-reactor-spike.md)

## Context

The v0.3 installer had three pages and launched `serapis-shell.exe --setup` without a mode.
The v0.6.0-alpha shell is a WinUI 3 application that offers an AOSP VM and an ADB-scrcpy phone mode, and it needs to be usable right after installation instead of asking for the same choice again on first run.
The shell also needs the self-contained Windows App SDK runtime staged beside `serapis-shell.exe` by `windows-reactor-setup`, because a framework-dependent runtime is not present on a clean Windows 10 host.

## Decision

1. The interactive NSIS installer keeps `Welcome`, `InstFiles`, and `Finish`, and inserts a custom `nsDialogs` page after `Welcome` and before `InstFiles`.
   The page offers two radio buttons labeled `AOSP (recommended)`, checked by default, and `ADB-scrcpy`.
   The choice is stored in `$SetupMode` as `custom_aosp` or `my_phone` and written to `HKCU\Software\Serapis` value `SetupMode` in the main section.
2. The `Finish` page launch function runs `"$INSTDIR\serapis-shell.exe" --setup --setup-mode $SetupMode` only when the installer is not silent, so the first launch opens Setup with the chosen mode.
   `.onInit` initializes `$SetupMode` to `custom_aosp`, so silent `/S` installs write the AOSP default and launch no GUI.
   The existing Start Menu and Desktop shortcuts, `Serapis.Launcher` AppUserModelID wiring, optional unchecked-by-default `.apk` association section and prompt, and data-preserving uninstall checkbox keep their behavior.
   The installer stays per-user with no HKLM writes or elevation.
3. The main section writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `Serapis` as `"$INSTDIR\serapis-shell.exe" --tray` so the shell starts in the tray at sign-in.
   Uninstall deletes only that `Serapis` value and never deletes the whole `Run` key.
4. `cargo xtask package` and `cargo xtask installer` copy the self-contained Windows App SDK runtime staged in the release directory into the shared stage.
   The selection filter copies release-root `.dll` and `.pri` files except the crosvm runtime DLLs copied explicitly from `SERAPIS_CROSVM` (`libslirp-0.dll` and `r8Brain.dll`), plus the `Microsoft.UI.Xaml` directory and locale resource directories whose names match BCP-47 language tags.
   Cargo profile directories (`build`, `deps`, `examples`, `incremental`, and `doc`), hidden lock files, `.d` files, `.pdb` files, `.rlib` files, and other executables are excluded.
5. The required package manifest includes `Microsoft.WindowsAppRuntime.dll`, `Microsoft.ui.xaml.dll`, and `Microsoft.Web.WebView2.Core.dll`, so staging fails before producing `dist/` output when the runtime is missing.
6. The Windows preflight checks for the runtime beside `serapis-shell.exe` when the script runs from an installed or extracted package, and prints `WARN` when it runs from a source checkout without a packaged shell beside it.
   The packaged README and alpha docs name both setup choices and the tray autostart.

## Alternatives

- **Ask for the setup mode only inside the app on first run.**
  Rejected because the installer already has the user's attention, and a launcher that is usable right after install should not need a second mandatory mode question.
- **Ship separate AOSP and ADB-scrcpy installers.**
  Rejected because they would duplicate the same per-user payload, shortcuts, and uninstall path while the mode remains changeable in Settings.
- **Ask the mode prompt during silent installs.**
  Rejected because `/S` must stay non-interactive and deterministic; AOSP is the documented default.
- **Start the launcher window from silent installs.**
  Rejected because scripted installs must not open a GUI or block on a window.
- **Copy the whole release directory into the stage.**
  Rejected because it would ship cargo build artifacts, PDBs, dependency folders, and the other binaries already handled explicitly.
- **Rely on a framework-dependent Windows App SDK runtime.**
  Rejected because clean Windows 10 hosts lack the runtime and the delay-load path in [ADR-0039](0039-windows-winui3-shell.md) requires self-contained staging.
- **Register autostart through a service, scheduled task, or HKLM.**
  Rejected because it needs elevation and breaks the per-user installer boundary; a single HKCU `Run` value is removable by the same per-user uninstall.

## Consequences

- Interactive installs gain one concise page and launch Setup with the chosen mode; silent installs stay AOSP and launch nothing.
- The installer and portable zip grow by the self-contained Windows App SDK runtime files and locale resource directories.
- Uninstall removes the per-user `Serapis` autostart value while leaving other Run entries and user data untouched.
- The runtime copy filter is pure and covered by xtask tests, including exclusion of cargo directories and explicit crosvm DLLs; the NSIS script is checked by literal tests because `makensis` may be absent on a developer host.
- The preflight adds one runtime row that fails for an incomplete packaged copy and warns only for a source checkout.
