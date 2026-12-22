# Serapis Design Direction

This file is the design contract for every host surface: the launcher, settings, installer, and later setup views.
It applies Material 3 Expressive through the existing `eframe` and `egui 0.32.3` stack.
It is also the direction and filter contract for `anti-slop`: `DESIGN.md` supplies identity, and the anti-slop rules supply the delivery gate.

## Design Read

**Design Read:** desktop runtime launcher for Windows users, Material 3 Expressive utility with warm crafted clarity, dial `ENERGY 2 / RHYTHM 2 / MOTION 2`.

- **One focal point per screen:** the primary action or selected app group is the single loudest element.
- **Warm paper ground:** surfaces stay quiet and legible; Nile Teal carries action, Saffron marks one deliberate accent.
- **Identity motif:** a crisp square cut against rounded geometry, carried by the supplied logo and repeated sparingly in shape choices.
- **Rhythm:** consistent structure with a few intentional breaks, not a different layout for every section.
- **Motion:** short transitions that explain state change, never looping decoration.

## Brand Assets Rule

- `assets/brand/serapis-symbol-background.svg` is the primary repository and app mark.
- `assets/brand/serapis-lockup-background.svg` is the primary horizontal lockup.
- `assets/brand/serapis-symbol.svg` and `assets/brand/serapis-lockup.svg` are the transparent foreground variants.
- The four SVG masters are supplied brand artwork; never alter, recolor, trace, or redesign their geometry in code or docs.
- `assets/brand/serapis.ico` and `assets/brand/serapis-icon-64.rgba` are generated only by `tools/brand/generate_brand_assets.py` from the primary background symbol.
- Any new icon size or platform asset must be derived from the same source files and documented in `assets/brand/README.md`.

## Colour Roles

The v0.4 host UI uses fixed Serapis schemes, not Windows-accent HCT generation.
Use role names in code, never raw hex values outside this contract and `theme.rs`.
Text and icons use the paired `on-*` role over their parent fill.
Containers are fills, not text backgrounds unless paired with their `on-*` role.

### Light scheme

| Role | Value | Intended use |
|---|---|---|
| `primary` | `#006B5F` | Nile Teal: primary action and focus |
| `on_primary` | `#FFFFFF` | Text and icons on primary |
| `primary_container` | `#9CF2E2` | Tonal action, hover, and text selection fill |
| `on_primary_container` | `#00201C` | Text and icons on primary container |
| `secondary` | `#7A5900` | Saffron accent for emphasis, warnings, and selection detail |
| `on_secondary` | `#FFFFFF` | Text and icons on secondary |
| `secondary_container` | `#FFDF9E` | Accent container |
| `on_secondary_container` | `#271900` | Text and icons on accent container |
| `surface` | `#FBF8F2` | Warm paper background |
| `on_surface` | `#1A1C1B` | Primary text and icons |
| `on_surface_variant` | `#3F4946` | Muted text and icons |
| `surface_variant` | `#DAE5E1` | Recessed neutral fill |
| `surface_container_lowest` | `#FFFFFF` | Input and lowest-emphasis container |
| `surface_container_low` | `#F5F1EA` | Low-emphasis group |
| `surface_container` | `#EFEAE2` | Standard container |
| `surface_container_high` | `#E9E4DC` | Raised group |
| `surface_container_highest` | `#E3DED6` | Highest-emphasis group |
| `outline` | `#5A6663` | Focus and essential borders |
| `outline_variant` | `#C0C9C5` | Decorative dividers only |
| `error` | `#BA1A1A` | Error state and action |
| `on_error` | `#FFFFFF` | Text and icons on error |
| `error_container` | `#FFDAD6` | Error container |
| `on_error_container` | `#410002` | Text and icons on error container |

### Dark scheme

| Role | Value | Intended use |
|---|---|---|
| `primary` | `#80D5C6` | Luminous Nile Teal: primary action and focus |
| `on_primary` | `#003731` | Text and icons on primary |
| `primary_container` | `#005048` | Tonal action, hover, and text selection fill |
| `on_primary_container` | `#9CF2E2` | Text and icons on primary container |
| `secondary` | `#F2C14E` | Warm Saffron accent |
| `on_secondary` | `#3F2E00` | Text and icons on secondary |
| `secondary_container` | `#5A4300` | Accent container |
| `on_secondary_container` | `#FFDF9E` | Text and icons on accent container |
| `surface` | `#101412` | Near-black green paper |
| `on_surface` | `#E1E3E0` | Primary text and icons |
| `on_surface_variant` | `#BEC9C5` | Muted text and icons |
| `surface_variant` | `#3F4946` | Recessed neutral fill |
| `surface_container_lowest` | `#0B0F0D` | Input and lowest-emphasis container |
| `surface_container_low` | `#181C1A` | Low-emphasis group |
| `surface_container` | `#1C201E` | Standard container |
| `surface_container_high` | `#262B28` | Raised group |
| `surface_container_highest` | `#313633` | Highest-emphasis group |
| `outline` | `#899391` | Focus and essential borders |
| `outline_variant` | `#3F4946` | Decorative dividers only |
| `error` | `#FFB4AB` | Error state and action |
| `on_error` | `#690005` | Text and icons on error |
| `error_container` | `#93000A` | Error container |
| `on_error_container` | `#FFDAD6` | Text and icons on error container |

### Verified contrast

The table records WCAG 2.x contrast ratios computed by `theme::contrast_ratio`, which uses sRGB linearization.
All listed text pairs meet or exceed 4.5:1 in both schemes.

| Pair | Light | Dark |
|---|---:|---:|
| `on_primary` on `primary` | 6.43:1 | 7.70:1 |
| `primary` on `surface` | 6.06:1 | 10.83:1 |
| `on_primary_container` on `primary_container` | 13.25:1 | 7.23:1 |
| `on_secondary` on `secondary` | 6.45:1 | 7.81:1 |
| `secondary` on `surface` | 6.08:1 | 11.07:1 |
| `on_secondary_container` on `secondary_container` | 13.30:1 | 7.28:1 |
| `on_surface` on `surface` | 16.16:1 | 14.38:1 |
| `on_surface_variant` on `surface` | 8.79:1 | 10.92:1 |
| `on_surface_variant` on `surface_variant` | 7.22:1 | 5.48:1 |
| `on_surface` on `surface_container_highest` | 12.80:1 | 9.53:1 |
| `on_surface_variant` on `surface_container_highest` | 6.96:1 | 7.24:1 |
| `outline` on `surface` | 5.64:1 | 5.88:1 |
| `on_error` on `error` | 6.46:1 | 7.72:1 |
| `on_error_container` on `error_container` | 13.26:1 | 7.24:1 |

Dark `primary` on `surface` reaches 10.83:1 and dark `secondary` on `surface` reaches 11.07:1.
`outline` is for borders and focus; on light `surface_container_highest` it is 4.46:1 and is not used as body text.
`outline_variant` is decorative only: 1.60:1 on light surface and 1.99:1 on dark surface, so it never carries text, focus, or the only state indication.
`error` is the only red and is never decorative.

## Shape Tokens

| Token | Value | Role |
|---|---:|---|
| `CORNER_NONE` | 0 | Square corners and crisp cuts |
| `CORNER_EXTRA_SMALL` | 4 | Compact tags and fine details |
| `CORNER_SMALL` | 8 | Small controls |
| `CORNER_MEDIUM` | 12 | Inputs and standard controls |
| `CORNER_LARGE` | 16 | Secondary cards and grouped rows |
| `CORNER_LARGE_INCREASED` | 20 | Large nested content |
| `CORNER_EXTRA_LARGE` | 28 | Dialogs and windows |
| `CORNER_EXTRA_LARGE_INCREASED` | 32 | Setup hero card |
| `CORNER_EXTRA_EXTRA_LARGE` | 48 | Large expressive containers |
| `CORNER_FULL` | 255 | Primary actions and selection indicators |

Role mapping: Setup hero card uses 32, secondary cards use 16, inputs use 12, and primary actions and selection indicators use `full`.
Do not make every control pill-shaped; radius is hierarchy, not decoration.
Nested rounded objects use optical roundness: `inner_radius = (outer_radius - padding).max(0)`, implemented by `theme::nested_radius`.
Example: a 32 px hero card with 12 px padding uses a 20 px inner radius.

## Typography

Static Roboto is the interface family: Regular 400 for body, Medium 500 for emphasized labels and small titles, Bold 700 for headlines, primary actions, and selected states.
The files live in `assets/fonts/` and are embedded through `include_bytes!`; no font crate is added.

| Role | Baseline | Emphasized | Primary use |
|---|---|---|---|
| Display large | 57 / 64, 400 | 57 / 64, 700 | Reserved for a single hero moment |
| Headline large | 32 / 40, 400 | 32 / 40, 700 | Screen title |
| Headline medium | 28 / 36, 400 | 28 / 36, 700 | Section or window heading |
| Title large | 22 / 28, 400 | 22 / 28, 700 | Major group title |
| Title medium | 16 / 24, 500 | 16 / 24, 700 | App row or card title |
| Body large | 16 / 24, 400 | 16 / 24, 500 | Primary reading text |
| Body medium | 14 / 20, 400 | 14 / 20, 500 | Supporting text |
| Label large | 14 / 20, 500 | 14 / 20, 700 | Primary action and selected navigation |
| Label medium | 12 / 16, 500 | 12 / 16, 700 | Status and compact labels |

`egui` maps Heading to headline medium emphasized (Bold 28), Body to body large Regular (16), Button to label large emphasized (Bold 14), and Small to label medium Medium (12).
Monospace remains available for the guest coordinate readout only; it is not a brand heading face.
Line height is documented for layout intent; `egui` draws font metrics and must not fake line height with hard-coded per-label padding.

## Spacing And Elevation

- Spacing uses a 4 px grid: 4, 8, 12, 16, 24, and 32.
- Group related items with 4 to 8 spacing, separate sections with 16 to 24, and separate major regions with 32.
- Elevation is restrained: use surface-container steps first, a single subtle border or shadow only when a surface must lift above another.
- Do not place a shadowed card inside a bordered card inside a tinted tile.

## Motion

Motion is short, time-based, and purposeful in `egui`; do not add a hand-rolled spring physics engine.
Use `egui`'s time-based animation with a 0.16 s default for hover, selection, and focus feedback.
Reserve slightly longer transitions for mode changes or expanding primary content.
Animate only the property that explains the state change: color, opacity, position, or size.
Never pulse or loop decoration, and stop non-essential transitions when reduced motion is requested.

## Minimal Copy Rule

Every visible UI label and button is 1 to 4 words: `Start`, `Stop`, `Install APK`, `Collect Diagnostics`.
There are zero explanatory paragraphs inside the Installer or Launcher GUI.
An error shows one short cause line plus one action, with logs or details behind a real control.
Use sentence case, not uppercase tracking, and no em dash in UI copy.
Button labels name the action, not a generic promise: `Download Image`, `Pair Phone`, `Open Data Folder`.
If a feature is unavailable, say the real blocker in one short phrase; never ship a control that only shows a toast.

## Anti-Slop Rules For Serapis

- **No Nested Boxes:** one container layer per region. No card inside a card, no icon tile inside a tinted tile inside a card, and no triple border stack for one label.
- **No Placebo Controls:** every enabled control performs its promised action. A control that cannot act is disabled with a real reason, or omitted.
- **No decorative controls:** no fake search, fake notifications, fake sync, or placeholder settings.
- **No AI template shapes:** no hero-metric row, no identical feature-card grid, no bento mosaic, no gradient text, no glowing orbs, and no emoji decoration.
- **Purpose before technique:** gradients, shadows, radius variation, and icons need a one-line reason tied to hierarchy, identity, or feedback.
- **Icons must be relevant:** use an icon only when it clarifies the action; if none fits, use text.
- **Real content only:** no invented numbers, fake testimonials, or unverified security or performance claims.
- **Both themes ship:** every surface and control must work in light and dark. A theme toggle that breaks one mode is a defect.

## Anti-Slop Delivery Gate

Complete this table on every UI pull request. Any FAIL blocks delivery until fixed and re-run.

| Check | PASS/FAIL | Required evidence |
|---|---|---|
| WCAG contrast | PASS/FAIL | Named foreground/background pairs tested, text at least 4.5:1, large text and essential graphics at least 3:1 |
| Nested Boxes | PASS/FAIL | Screen or component inspected; no card-in-card, icon-in-tile-in-card, or triple container stacks |
| Placebo Controls | PASS/FAIL | Every enabled control performs its action or is disabled with a visible reason; no toast-only controls |
| Copy length | PASS/FAIL | Installer and launcher labels are 1 to 4 words; zero explanatory paragraphs; specific action labels |
| Brand mark integrity | PASS/FAIL | Supplied SVG hashes unchanged; icon assets regenerated by the documented generator only |
| Keyboard and AccessKit focus | PASS/FAIL | Logical Tab order, Enter/Space activation, Escape closes dialogs, visible focus stroke at least 2 px, AccessKit names present |
| Light and dark themes | PASS/FAIL | Both schemes inspected or tested; text, surfaces, and state colors remain readable |
| Empty, loading, and error states | PASS/FAIL | Each state names the real condition and offers one next action |
| Liveliness dials | PASS/FAIL | Design Read matches the deliverable; one focal point, one deliberate accent, no endless motion |
| Design Read declared | PASS/FAIL | The PR states the Design Read and the reason for any expressive treatment |

A passing gate records evidence in the PR, not only a checked box.
