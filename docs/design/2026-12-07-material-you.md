# Material You for the Serapis host UI

Reference for every frontend surface of the alpha: the shell window, settings, and the launcher
([ADR-0013](../adr/0013-windows-first-v0.1.0-alpha.md)). The UI framework is `egui`
([ADR-0006](../adr/0006-shell-egui.md)), so the Material Design 3 tokens are applied through a
custom `egui` theme, not a Material component library.

## 1. Colour roles

Use the Material 3 role names, not raw hues. The baseline is the Material 3 seed `#6750A4`; the
full tonal palette is generated from a seed colour (section 5).

| Role | Light | Dark |
|---|---|---|
| primary | `#6750A4` | `#D0BCFF` |
| on-primary | `#FFFFFF` | `#381E72` |
| primary-container | `#EADDFF` | `#4F378B` |
| on-primary-container | `#21005D` | `#EADDFF` |
| secondary | `#625B71` | `#CCC2DC` |
| tertiary | `#7D5260` | `#EFB8C8` |
| error | `#B3261E` | `#F2B8B5` |
| surface | `#FEF7FF` | `#141218` |
| surface-variant | `#E7E0EC` | `#49454F` |
| on-surface | `#1D1B20` | `#E6E0E9` |
| on-surface-variant | `#49454F` | `#CAC4D0` |
| outline | `#79747E` | `#938F99` |

Rules:

- Text and icons use an `on-` role over the matching container; never place `on-surface` on
  `primary`.
- `error` is the only red; do not use red for decoration.
- Contrast: body text at least 4.5:1, large text and icons at least 3:1. The Material tonal
  palette already meets this; a custom seed must be checked.

## 2. Type scale

| Style | Size (px) | Line height | Weight |
|---|---|---|---|
| display-large | 57 | 64 | 400 |
| headline-medium | 28 | 36 | 400 |
| title-large | 22 | 28 | 400 |
| title-medium | 16 | 24 | 500 |
| body-large | 16 | 24 | 400 |
| body-medium | 14 | 20 | 400 |
| label-large | 14 | 20 | 500 |
| label-medium | 12 | 16 | 500 |

Use one sans family for the interface. A monospace style is allowed for the guest coordinates
readout only.

## 3. Shape, spacing, elevation

| Token | Value |
|---|---|
| corner extra-small | 4 px |
| corner small | 8 px |
| corner medium | 12 px |
| corner large | 16 px |
| corner extra-large | 28 px |
| spacing steps | 4, 8, 12, 16, 24, 32 px (a 4 px grid) |
| elevation levels | 0, 1 (1 dp), 2 (3 dp), 3 (6 dp), 4 (8 dp), 5 (12 dp) |

Buttons and cards use the medium or large corner; dialogs use extra-large; the shell window
chrome uses small. Elevation is a surface tint plus a subtle shadow, not a colour change.

## 4. Application to `egui`

- Build one `egui::Visuals` per mode and switch it on the light/dark choice.
- Map: `panel_fill` and `window_fill` to `surface`; `faint_bg_color` to `surface-variant`;
  `override_text_color` to `on-surface`; `selection.bg_fill` to `primary-container`;
  `hyperlink_color` to `primary`; `warn_fg_color` and `error_fg_color` to `error`.
- Set widget rounding from the corner tokens and use the spacing tokens for item spacing and
  window margins. `egui` points are logical pixels, so the table values apply directly.
- The guest surface stays a black rectangle inside the themed chrome until the window transport
  exists.

## 5. Accent

Seed the tonal palette from the Windows accent colour when available, so the app matches the
desktop; otherwise use the baseline `#6750A4`.

- Read the accent from `HKCU\Software\Microsoft\Windows\DWM\AccentColor` (stored ABGR) or
  `DwmGetColorizationColor`.
- Generate the tonal palette with the Material 3 algorithm (HCT) from the seed; do not hand-pick
  hues.
- A high-contrast preference must override the generated palette with the accessible roles.

## 6. Surfaces

| Surface | Notes |
|---|---|
| shell window chrome | themed title and status bar; the guest surface is the content |
| settings | clipboard sync, GPU mode, data directory; one scrollable column |
| launcher | status card, preflight summary, Start Serapis, Stop, Collect Diagnostics, Open Data Folder, installed apps with Launch, Install APK row, and a collapsed Developer section |

Every surface follows this reference; a new surface adds tokens here before it is themed.
