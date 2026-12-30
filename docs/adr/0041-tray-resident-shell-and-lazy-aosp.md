# 0041 - Tray-resident shell and lazy AOSP start

- **Date:** 2026-12-30
- **Status:** Accepted
- **Decides:** the tray-resident shell lifecycle, `--tray` autostart, lazy AOSP start on first app or shortcut, headless scanout hiding, delayed hints and copy, and honest boot readiness
- **Related:** [0026](0026-per-user-nsis-windows-installer.md), [0033](0033-shell-console-logs-single-instance.md), [0036](0036-shortcut-ownership-and-cleanup.md), [0039](0039-windows-winui3-shell.md), [0042](0042-two-option-installer-and-runtime-payload.md), and [Spike S3](../research/2026-12-29-headless-scanout-spike.md)

## Context

The v0.6.0-alpha shell is a WinUI 3 application with a tray icon and a launcher window.
Starting the full AOSP guest during sign-in would make every login pay for a cold boot before the user asks for an app.
Keeping the shell alive only while the launcher window is open would lose tray access, single-instance forwarding, and pinned shortcut launches.
Android's `sys.boot_completed` property alone can report completion before the framework and package manager can list and launch apps, so an early ready state would offer buttons that fail.

## Decision

1. The shell lives in the tray independently of the launcher window.
   Minimizing the launcher window from its title bar hides it to the tray, while closing the launcher window stops the session and exits the process.
   The `--tray` flag starts the resident shell with the launcher window hidden.
2. The installer registers `serapis-shell.exe --tray` as a per-user sign-in autostart entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` named `Serapis` ([ADR-0042](0042-two-option-installer-and-runtime-payload.md)).
3. AOSP starts lazily on the first app or shortcut launch instead of when the tray shell starts.
   Cached shortcuts from the last sync are shown immediately, and launching one starts AOSP and queues the requested app launch.
   Pending launches wait for readiness, and repeated requests forward to the single resident instance through the existing loopback IPC.
4. Guest scanouts stay hidden while the guest runs headlessly behind the tray shell.
   The shell reveals a scanout only when an app needs a window and returns hidden scanouts without creating visible windows.
5. Hover hints and explanatory copy are delayed until the user dwells on a control or a state settles, so the tray and launcher do not flash dense text on first show.
   The delay policy stays toolkit-neutral and testable, while the Windows adapter supplies the timer.
6. Readiness remains tied to the guest agent's `sys.boot_completed` signal, but that signal is reported only after the framework and package manager are ready.
   The shell and supervisor do not treat an earlier property poll or a running crosvm process as ready.

## Alternatives

- **Start AOSP at sign-in with the tray shell.**
  Rejected because login would wait for a full guest boot and hold guest memory and disk even when the user never opens an app or uses My Phone.
- **Keep the shell alive only while the launcher window is open.**
  Rejected because closing the window would drop tray access and pinned shortcut launches and make every reopen a cold start.
- **Poll `sys.boot_completed` directly from the host as the readiness contract.**
  Rejected because the raw property can be true before apps can be listed or launched, so the UI would claim readiness it cannot back.
- **Create every scanout window at start and hide them afterwards.**
  Rejected because it flashes windows, complicates focus and taskbar ownership, and wastes presenter work for a headless guest.
- **Show hints and explanatory copy immediately.**
  Rejected because it adds visual noise to a compact tray-first launcher; delayed hints keep the interface quiet until asked.

## Consequences

- Sign-in stays light and the first AOSP app launch waits for a cold boot once; cached shortcuts keep the launcher useful while the guest starts.
- The installer owns one per-user Run value, and uninstall removes only that value.
- Delayed hints add small timer state in the Windows adapter and remain verifiable through the toolkit-neutral hint policy.
- Honest readiness delays the ready state compared with the raw property, avoiding failed launch actions and misleading status.
- Live sign-in and scanout timing stay host-dependent; policy behavior is covered by unit tests and the Windows path remains covered by shell tests.
