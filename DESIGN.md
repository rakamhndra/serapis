# Serapis Design Direction

This file is the design contract for every host surface: launcher, settings, setup, and installer views.
It is toolkit-neutral and applies to the native Windows WinUI 3 surfaces in [ADR-0039](docs/adr/0039-windows-winui3-shell.md) and the future Linux Adwaita/relm4 shell in [ADR-0040](docs/adr/0040-linux-relm4-gtk4-ui.md).
The Windows shell ships in v0.6.0-alpha; the Linux shell is planned and not yet accepted.
It is the identity and filter contract for `anti-slop`: `DESIGN.md` supplies identity, and the anti-slop rules supply the delivery gate.

## Design Read

**Design Read:** native desktop host utility: calm charcoal surfaces, emerald/mint accent for action and selection, one clear next action per view.

- **One focal point per screen:** the current session status and its primary action are the loudest elements.
- **Quiet surface hierarchy:** use the native toolkit's surface steps and spacing; emerald/mint carries action, selection, and focus.
- **Native controls first:** Fluent controls on Windows and Adwaita controls on Linux later carry standard behavior, accessibility, and motion.
- **No endless decoration:** motion and accents exist only to explain state or clarify action.

## Host Surfaces And Layout

- Windows uses WinUI 3 with Fluent controls and styles; Linux will use relm4, GTK4, and libadwaita with Adwaita controls and styles.
- Use native semantic controls and the platform's own typography, spacing, shape, elevation, and motion; do not add custom spring animations, painters, icon fonts, or bundled typefaces.
- Dark is the default theme on every platform, using the native dark theme and window visuals.
- Light theme remains supported when the native toolkit or OS provides it later; every surface and control must remain usable in both themes.
- Use the Serapis emerald/mint accent only where it clarifies an action or selection; let native control styling carry the rest.
- Keep one clear focal point per screen: the current session status and its primary action.

### Launcher window

- The launcher is window-only: fixed 4:3 aspect ratio, non-maximizable, no fullscreen, and a native title bar with the standard Windows minimize and close buttons.
- The launcher header and content never duplicate the Minimize or Close window buttons; those controls live only in the native title bar.
- The resident core is tray-first and lives independent of the launcher window.
- The title-bar Minimize button hides the launcher to the tray and leaves the resident core and tray icon running.
- The title-bar Close button, Alt+F4, or the tray Quit stops Serapis and exits the process.
- The system tray menu is the always-available surface and exposes open launcher, one dynamic start or stop action, and quit.
- Per-app Android task windows remain native Win32 host windows implemented in `serapis-vmm-control` and are not hosted inside the launcher.
- App loading, setup, settings, diagnostics, and error feedback stay inside the launcher or native dialogs, not in tray-only messages.

## Minimal Copy Rule

- Every visible label and button is 1 to 4 words in sentence case: `Start Serapis`, `Stop`, `Install APK`, `Collect Diagnostics`.
- Use no explanatory paragraphs, no uppercase tracking, and no em dash in UI copy.
- Explanations and hints appear only after the pointer rests on an item for about 1.2 seconds, through `hint::DelayedHover` with `DEFAULT_HOVER_HINT_DELAY` in [hint.rs](crates/serapis-shell/src/hint.rs).
- An error shows one short cause line plus one action; logs or details stay behind a real control.
- Button labels name the action, not a generic promise: `Refresh apps`, `Install APK`, `Open Data Folder`, `Delete image`.
- If a feature is unavailable, say the real blocker in one short phrase; never ship a control that only shows a toast.
- Show transient success and status through native status text or controls, not explanatory prose.

## Colour Roles

The emerald/mint charcoal palette is the brand accent reference for every host surface.
[palette.rs](crates/serapis-shell/src/palette.rs) defines `LIGHT` and `DARK` as the source of truth; UI code uses the role names there and never raw hex values.
This table summarizes the main roles; the full role set, including the remaining surface-container, variant, and container roles and their paired `on_*` roles, lives in palette.rs.

| Role | Light | Dark | Use |
|---|---|---|---|
| `primary` | `#006D3B` | `#5DF2A5` | Primary action, selection, and focus |
| `on_primary` | `#FFFFFF` | `#00391C` | Text and icons on primary |
| `primary_container` | `#8CF8B9` | `#064E2B` | Tonal action and selected fill |
| `secondary` | `#2B6A48` | `#8CD7A8` | Secondary accent and progress |
| `surface` | `#F5FAF7` | `#070B09` | Page ground |
| `on_surface` | `#111A15` | `#F0F6F2` | Primary text and icons |
| `on_surface_variant` | `#3B4A42` | `#B4C5BC` | Muted text and icons |
| `surface_container` | `#E8F1EC` | `#121A16` | Standard card or group |
| `surface_container_high` | `#E0EBE5` | `#19241E` | Raised card or inner tile |
| `outline` | `#55665D` | `#7A8E83` | Essential borders and focus |
| `outline_variant` | `#BCCAC2` | `#2B3B33` | Decorative dividers only |
| `error` | `#BA1A1A` | `#FFB4AB` | Error state and action |
| `on_error` | `#FFFFFF` | `#690005` | Text and icons on error |

Text and icons use the paired `on_*` role over their parent fill.
`outline_variant` is decorative only and never carries text, focus, or the only state indication.
`error` is the only red and is never decorative.
WCAG 2.x contrast is computed by `palette::contrast_ratio`.
[tests/palette.rs](crates/serapis-shell/tests/palette.rs) verifies the palette role values and asserts every intended text pair meets or exceeds 4.5:1 in both schemes.
Essential UI graphics and large text must meet at least 3:1.

## Accessibility

- Prefer native semantic controls: WinUI controls with UI Automation names on Windows, and Adwaita widgets with AT-SPI on Linux later.
- Every interactive control is keyboard reachable with a logical Tab order, visible focus, and a programmatic accessible name.
- Enter or Space activates controls, and Escape dismisses dialogs or returns from setup.
- Visible focus uses the toolkit's native focus ring or a stroke at least 2 px wide.
- Text contrast is at least 4.5:1, and large text and essential UI graphics are at least 3:1.
- Never make an affordance hover-only: anything a hint explains must also be reachable by keyboard and named for assistive technology.
- Keep pointer targets at least 32 by 32 px and touch targets at least 44 by 44 px, or use the native control's larger minimum.
- Use the platform dialog and control patterns; do not ship web-specific CSS or browser-style dialog behavior.

## States And Feedback

- Every data surface (apps list, setup, settings) defines empty, loading, error, disabled, and selected states.
- State text names the real condition in 1 to 4 words: `Loading apps`, `No apps`, `Session required`, `Image needed`, `Image check failed`.
- Disabled controls stay visible only when their reason is clear, or are omitted when no real action exists.
- Show progress only when work is actually running and never show a fake percentage.
- Show errors in a native alert, InfoBar, or dialog with one short cause line and one next action.
- Selected states use the native selected styling plus the brand accent where selection needs extra clarity.

## Typography, Shape, And Motion

- Use the native toolkit's typography, spacing, corner radius, elevation, and motion: Fluent on Windows and Adwaita on Linux later.
- Do not bundle fonts or icon fonts; use native icons or platform glyphs where an icon clarifies an action.
- Motion uses the toolkit's built-in transitions and explains a state change; never loop decoration.
- Indeterminate progress is the only repeating indicator.
- Do not add custom spring solvers, painted custom shapes, or bespoke animation curves to the host UI.

## Brand Assets Rule

- `assets/brand/serapis-symbol-background.svg` is the primary repository and app mark.
- `assets/brand/serapis-lockup-background.svg` is the primary horizontal lockup.
- `assets/brand/serapis-symbol.svg` and `assets/brand/serapis-lockup.svg` are the transparent foreground variants.
- The four SVG masters are supplied brand artwork; never alter, recolor, trace, or redesign their geometry in code or docs.
- `assets/brand/serapis.ico` and `assets/brand/serapis-icon-64.rgba` are generated only by `tools/brand/generate_brand_assets.py` from the primary background symbol.
- Any new icon size or platform asset must be derived from the same source files and documented in `assets/brand/README.md`.
- The launcher window UI never renders the Serapis mark inside its header or panels; the brand assets are used for the OS window icon, taskbar identity, and installer artwork only.

## Anti-Slop Rules For Serapis

- **No Nested Boxes:** one container layer per region; use native spacing and surface hierarchy, never a card inside a card or a triple border stack for one label.
- **No Placebo Controls:** every enabled control performs its promised action; a control that cannot act is disabled with a real reason, or omitted.
- **No decorative controls:** no fake search, fake notifications, fake sync, fake phone apps, or placeholder settings.
- **Native shell, not template dashboard:** the launcher exposes real session, apps, APK, setup, diagnostics, and settings actions; do not turn it into a generic feature-card collage, gradient text, glowing orbs, or emoji decoration.
- **Purpose before technique:** accents, elevation, icons, and motion need a one-line reason tied to hierarchy, identity, or feedback.
- **Icons must be relevant:** use an icon only when it clarifies the action; if none fits, use text.
- **Real content only:** no invented numbers, fake progress percentages, fake testimonials, or unverified security or performance claims.
- **Both themes work:** every surface and control must work in dark and in light when the toolkit provides light; dark remains the default.

## Anti-Slop Delivery Gate

Complete this table on every UI pull request. Any FAIL blocks delivery until fixed and re-run.

| Check | PASS/FAIL | Required evidence |
|---|---|---|
| WCAG contrast | PASS/FAIL | Named foreground/background pairs verified by [tests/palette.rs](crates/serapis-shell/tests/palette.rs); text at least 4.5:1, large text and essential UI graphics at least 3:1 |
| Keyboard and accessible names | PASS/FAIL | Logical Tab order, Enter/Space activation, Escape dismissal, visible focus, and an accessible name on every control through UIA on Windows and AT-SPI on Linux later |
| Copy length | PASS/FAIL | Visible labels are 1 to 4 words in sentence case; zero explanatory paragraphs and no em dash; specific action labels |
| Delayed hints | PASS/FAIL | Explanations appear only through `hint::DelayedHover` after about 1.2 s and are never the only path to an affordance |
| Dark default | PASS/FAIL | Launcher requests dark native window visuals; light theme remains usable when the toolkit or OS provides it |
| Brand mark integrity | PASS/FAIL | Supplied SVG hashes unchanged; icon assets regenerated by the documented generator only; launcher does not redraw the mark in its header or panels |
| Platform-native controls | PASS/FAIL | Fluent/WinUI 3 on Windows and Adwaita on Linux later; no custom springs, painters, bundled fonts, or web CSS |
| Empty, loading, error, and disabled states | PASS/FAIL | Each data surface covers every state with concise real-condition text and one next action |
| Anti-slop controls | PASS/FAIL | No nested boxes, placebo or decorative controls, fake numbers, or emoji decoration |
| Design Read declared | PASS/FAIL | The PR states the Design Read and the reason for any accent or motion treatment |

A passing gate records evidence in the PR, not only a checked box.
