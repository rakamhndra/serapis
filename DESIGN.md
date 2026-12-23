# Serapis Design Direction

This file is the design contract for every host surface: the launcher, settings, installer, and setup views.
It applies Material 3 Expressive through the existing `eframe` and `egui 0.32.3` stack.
It is also the direction and filter contract for `anti-slop`: `DESIGN.md` supplies identity, and the anti-slop rules supply the delivery gate.

## Design Read

**Design Read:** desktop runtime launcher for Windows users, Material 3 Expressive utility on a deep charcoal emerald/mint ground, dial `ENERGY 2 / RHYTHM 2 / MOTION 2`.

- **One focal point per screen:** the primary hero card or selected mode card is the single loudest element.
- **Deep charcoal ground:** surfaces stay quiet and legible; emerald mint carries action, tonal green containers group status, and charcoal steps separate regions.
- **Identity motif:** a crisp square cut against rounded geometry, carried by the supplied logo and repeated sparingly in shape choices, with scalloped status badges as the M3 Expressive accent.
- **Rhythm:** a landscape bento dashboard with fixed product regions and a few intentional breaks, not a different layout for every section.
- **Motion:** short transitions that explain state change, never looping decoration.

## Brand Assets Rule

- `assets/brand/serapis-symbol-background.svg` is the primary repository and app mark.
- `assets/brand/serapis-lockup-background.svg` is the primary horizontal lockup.
- `assets/brand/serapis-symbol.svg` and `assets/brand/serapis-lockup.svg` are the transparent foreground variants.
- The four SVG masters are supplied brand artwork; never alter, recolor, trace, or redesign their geometry in code or docs.
- `assets/brand/serapis.ico` and `assets/brand/serapis-icon-64.rgba` are generated only by `tools/brand/generate_brand_assets.py` from the primary background symbol.
- Any new icon size or platform asset must be derived from the same source files and documented in `assets/brand/README.md`.

## Colour Roles

The v0.5 host UI uses fixed Serapis schemes, not Windows-accent HCT generation.
The dark scheme uses the exact emerald/mint and charcoal roles from the supplied launcher mockups, and the light scheme is its accessible counterpart.
Use role names in code, never raw hex values outside this contract and `theme.rs`.
Text and icons use the paired `on-*` role over their parent fill.
Containers are fills, not text backgrounds unless paired with their `on-*` role.
Surface steps map to the launcher hierarchy: `surface` is the page ground, `surface_container_low` is the Logs dock, `surface_container` is a bento card or nav pill, `surface_container_high` is a hero card or inner tile, `surface_container_highest` is a raised control or icon tile, and `surface_container_lowest` is an input field.

### Light scheme

| Role | Value | Intended use |
|---|---|---|
| `primary` | `#006B4B` | Emerald: primary action, selection, and focus |
| `on_primary` | `#FFFFFF` | Text and icons on primary |
| `primary_container` | `#A4F5CD` | Tonal action, hover, and text selection fill |
| `on_primary_container` | `#002114` | Text and icons on primary container |
| `secondary` | `#2F5D48` | Deep green accent for emphasis, warnings, and secondary actions |
| `on_secondary` | `#FFFFFF` | Text and icons on secondary |
| `secondary_container` | `#BCEED1` | Accent container |
| `on_secondary_container` | `#052013` | Text and icons on accent container |
| `surface` | `#F7FBF8` | Soft mint paper background |
| `on_surface` | `#0D1511` | Primary text and icons |
| `on_surface_variant` | `#3E4A43` | Muted text and icons |
| `surface_variant` | `#D6E3DB` | Recessed neutral fill |
| `surface_container_lowest` | `#FFFFFF` | Input and lowest-emphasis container |
| `surface_container_low` | `#F0F7F2` | Low-emphasis group and dock |
| `surface_container` | `#E8F1EB` | Standard bento card and nav container |
| `surface_container_high` | `#E0EBE4` | Hero card and inner tile |
| `surface_container_highest` | `#D8E5DD` | Highest-emphasis group |
| `outline` | `#55645B` | Focus and essential borders |
| `outline_variant` | `#B6C7BC` | Decorative dividers and input strokes only |
| `error` | `#BA1A1A` | Error state and action |
| `on_error` | `#FFFFFF` | Text and icons on error |
| `error_container` | `#FFD0CC` | Error container |
| `on_error_container` | `#410002` | Text and icons on error container |

### Dark scheme

| Role | Value | Intended use |
|---|---|---|
| `primary` | `#5DF2A5` | Mint: primary action, selection, and focus |
| `on_primary` | `#00391C` | Text and icons on primary |
| `primary_container` | `#064E2B` | Tonal action, badge, and hover fill |
| `on_primary_container` | `#8CF8B9` | Text and icons on primary container |
| `secondary` | `#8CD7A8` | Muted mint accent for emphasis, progress, and secondary actions |
| `on_secondary` | `#00391C` | Text and icons on secondary |
| `secondary_container` | `#144029` | Accent container |
| `on_secondary_container` | `#C9F2D7` | Text and icons on accent container |
| `surface` | `#070B09` | Deep charcoal page background |
| `on_surface` | `#F0F6F2` | Primary text and icons |
| `on_surface_variant` | `#B4C5BC` | Muted text and icons |
| `surface_variant` | `#2B3B33` | Recessed neutral fill |
| `surface_container_lowest` | `#030504` | Input and lowest-emphasis container |
| `surface_container_low` | `#0D1310` | Logs dock and low-emphasis group |
| `surface_container` | `#121A16` | Standard bento card and nav container |
| `surface_container_high` | `#19241E` | Hero card and inner tile |
| `surface_container_highest` | `#223029` | Highest-emphasis group and raised icon tile |
| `outline` | `#7A8E83` | Focus and essential borders |
| `outline_variant` | `#2B3B33` | Decorative dividers and input strokes only |
| `error` | `#FFB4AB` | Error state and action |
| `on_error` | `#690005` | Text and icons on error |
| `error_container` | `#93000A` | Error container |
| `on_error_container` | `#FFDAD6` | Text and icons on error container |

### Verified contrast

The table records WCAG 2.x contrast ratios computed by `theme::contrast_ratio`, which uses sRGB linearization.
All listed text pairs meet or exceed 4.5:1 in both schemes, and essential UI and large text pairs meet or exceed 3:1.

| Pair | Light | Dark |
|---|---:|---:|
| `on_primary` on `primary` | 6.55:1 | 9.18:1 |
| `primary` on `surface` | 6.27:1 | 13.87:1 |
| `on_primary_container` on `primary_container` | 13.46:1 | 7.62:1 |
| `on_secondary` on `secondary` | 7.55:1 | 7.74:1 |
| `secondary` on `surface` | 7.23:1 | 11.69:1 |
| `on_secondary_container` on `secondary_container` | 13.32:1 | 9.56:1 |
| `on_surface` on `surface` | 17.76:1 | 18.07:1 |
| `on_surface_variant` on `surface` | 8.88:1 | 10.98:1 |
| `on_surface_variant` on `surface_variant` | 7.01:1 | 6.56:1 |
| `on_surface` on `surface_container_highest` | 14.28:1 | 12.59:1 |
| `on_surface_variant` on `surface_container_highest` | 7.14:1 | 7.65:1 |
| `on_surface` on `surface_container_high` | 15.16:1 | 14.61:1 |
| `on_surface_variant` on `surface_container_high` | 7.58:1 | 8.88:1 |
| `outline` on `surface` | 5.98:1 | 5.68:1 |
| `error` on `surface` | 6.19:1 | 11.66:1 |
| `on_error` on `error` | 6.46:1 | 7.72:1 |
| `on_error_container` on `error_container` | 12.36:1 | 7.24:1 |

Dark `primary` on `surface` reaches 13.87:1 and dark `secondary` on `surface` reaches 11.69:1.
`outline` is for borders and focus; it stays above 5:1 on both page grounds.
`outline_variant` is decorative only: 1.69:1 on light surface and 1.67:1 on dark surface, so it never carries text, focus, or the only state indication.
`error` is the only red and is never decorative.

## Shape Tokens

| Token | Value | Role |
|---|---:|---|
| `CORNER_NONE` | 0 | Square corners and crisp cuts |
| `CORNER_EXTRA_SMALL` | 4 | Compact tags and fine details |
| `CORNER_SMALL` | 8 | Small controls |
| `CORNER_MEDIUM` | 12 | Inputs, small tiles, and standard controls |
| `CORNER_LARGE` | 16 | Secondary cards and grouped rows |
| `CORNER_LARGE_INCREASED` | 20 | Bento cards, metric tiles, and setup sub-cards |
| `CORNER_EXTRA_LARGE` | 28 | Dialogs and windows |
| `CORNER_EXTRA_LARGE_INCREASED` | 32 | Hero card and primary bento cards |
| `CORNER_EXTRA_EXTRA_LARGE` | 48 | Large expressive containers |
| `CORNER_FULL` | 255 | Pills, switches, badges, and selection indicators |

Role mapping: hero and primary bento cards use 32, bento cards and metric tiles use 20, secondary cards and inner app tiles use 16, inputs and small tiles use 12, and pills, switches, and selection indicators use `full`.
Do not make every control pill-shaped; radius is hierarchy, not decoration.
Nested rounded objects use optical roundness: `inner_radius = (outer_radius - padding).max(0)`, implemented by `theme::nested_radius`.
Tiles inside bento cards use borderless tonal surface contrast: place a `surface_container_high` tile directly on a `surface_container` card with no stroke and no extra inner frame.
Never place a bordered card inside a bordered card inside a tinted tile.

## Material 3 Expressive Primitives

Two M3 Expressive primitives from the supplied mockups are implemented with pure `egui::Painter` geometry and zero extra crates.

- **Scalloped status badge:** `theme::scallop_circles` and `theme::paint_scalloped_badge` draw an eight-lobe silhouette from overlapping filled circles; the launcher hero card uses it as its status mark on a 48 px badge footprint.
- **Wavy progress indicator:** `theme::wave_points` and `theme::paint_wavy_progress` draw a horizontal wave train for real progress feedback; PR-10 ships the helper only and never renders a fake percentage or progress value, and PR-11 wires it to real download state.

## Typography

Static Roboto is the interface family: Regular 400 for body, Medium 500 for emphasized labels and small titles, Bold 700 for headlines, primary actions, and selected states.
The files live in `assets/fonts/` and are embedded through `include_bytes!`; no font crate is added.

| Role | Baseline | Emphasized | Primary use |
|---|---|---|---|
| Display large | 57 / 64, 400 | 57 / 64, 700 | Reserved for a single hero moment |
| Headline large | 32 / 40, 400 | 32 / 40, 700 | Hero state and screen title |
| Headline medium | 28 / 36, 400 | 28 / 36, 700 | Section or window heading |
| Title large | 22 / 28, 400 | 22 / 28, 700 | Major group title |
| Title medium | 16 / 24, 500 | 16 / 24, 700 | App row or card title |
| Body large | 16 / 24, 400 | 16 / 24, 500 | Primary reading text |
| Body medium | 14 / 20, 400 | 14 / 20, 500 | Supporting text |
| Label large | 14 / 20, 500 | 14 / 20, 700 | Primary action and selected navigation |
| Label medium | 12 / 16, 500 | 12 / 16, 700 | Status and compact labels |

`egui` maps Heading to headline medium emphasized (Bold 28), Body to body large Regular (16), Button to label large emphasized (Bold 14), and Small to label medium Medium (12).
Monospace remains available for the Logs pane and guest coordinate readout only; it is not a brand heading face.
Line height is documented for layout intent; `egui` draws font metrics and must not fake line height with hard-coded per-label padding.

## Spacing And Elevation

- Spacing uses a 4 px grid: 4, 8, 12, 16, 24, and 32.
- Group related items with 4 to 8 spacing, separate sections with 16 to 24, and separate major regions with 32.
- The landscape launcher uses a 16 px outer margin, 12 px column gaps, and a roughly 58/42 split between the wide left column and the narrow right column.
- Elevation is restrained: use surface-container steps first, a single subtle border or shadow only when a surface must lift above another.
- Do not place a shadowed card inside a bordered card inside a tinted tile.

## Motion

Motion is short, time-based, and purposeful in `egui`; do not add a hand-rolled spring physics engine.
Use `egui`'s time-based animation with a 0.16 s default for hover, selection, and focus feedback.
Reserve slightly longer transitions for mode changes or expanding primary content.
Animate only the property that explains the state change: color, opacity, position, or size.
Never pulse or loop decoration, and stop non-essential transitions when reduced motion is requested.

## Minimal Copy Rule

Every visible UI label and button is 1 to 4 words: `Start Serapis`, `Stop`, `Install APK`, `Collect Diagnostics`.
There are zero explanatory paragraphs inside the Installer or Launcher GUI.
An error shows one short cause line plus one action, with logs or details behind a real control.
Use sentence case, not uppercase tracking, and no em dash in UI copy.
Button labels name the action, not a generic promise: `Refresh tools`, `Install APK`, `Open Data Folder`, `Delete image`.
If a feature is unavailable, say the real blocker in one short phrase; never ship a control that only shows a toast.

## Anti-Slop Rules For Serapis

- **No Nested Boxes:** one container layer per region. Tiles inside bento cards use borderless tonal surface contrast, never a card inside a card, an icon tile inside a tinted tile inside a card, or a triple border stack for one label.
- **No Placebo Controls:** every enabled control performs its promised action. A control that cannot act is disabled with a real reason, or omitted.
- **No decorative controls:** no fake search, fake notifications, fake sync, fake phone apps, or placeholder settings.
- **Fixed product bento, not template mosaic:** the landscape launcher bento is the product's fixed four-region dashboard for session, apps, tools, and settings. Do not turn it into a generic feature-card collage, gradient text, glowing orbs, or emoji decoration.
- **Purpose before technique:** gradients, shadows, radius variation, and icons need a one-line reason tied to hierarchy, identity, or feedback.
- **Icons must be relevant:** use an icon only when it clarifies the action; if none fits, use text.
- **Real content only:** no invented numbers, fake progress percentages, fake testimonials, or unverified security or performance claims.
- **Both themes ship:** every surface and control must work in light and dark. A theme toggle that breaks one mode is a defect.

## Anti-Slop Delivery Gate

Complete this table on every UI pull request. Any FAIL blocks delivery until fixed and re-run.

| Check | PASS/FAIL | Required evidence |
|---|---|---|
| WCAG contrast | PASS/FAIL | Named foreground/background pairs tested, text at least 4.5:1, large text and essential graphics at least 3:1 |
| Nested Boxes | PASS/FAIL | Screen or component inspected; inner tiles use borderless tonal contrast and no card-in-card or triple container stacks exist |
| Placebo Controls | PASS/FAIL | Every enabled control performs its action or is disabled with a visible reason; no toast-only or fake phone controls |
| Copy length | PASS/FAIL | Installer and launcher labels are 1 to 4 words; zero explanatory paragraphs; specific action labels |
| Brand mark integrity | PASS/FAIL | Supplied SVG hashes unchanged; icon assets regenerated by the documented generator only |
| Keyboard and AccessKit focus | PASS/FAIL | Logical Tab order, Enter/Space activation, Escape closes dialogs, visible focus stroke at least 2 px, AccessKit names present |
| Light and dark themes | PASS/FAIL | Both schemes inspected or tested; text, surfaces, and state colors remain readable |
| Empty, loading, and error states | PASS/FAIL | Each state names the real condition and offers one next action |
| Liveliness dials | PASS/FAIL | Design Read matches the deliverable; one focal point, one deliberate accent, no endless motion |
| Design Read declared | PASS/FAIL | The PR states the Design Read and the reason for any expressive treatment |

A passing gate records evidence in the PR, not only a checked box.
