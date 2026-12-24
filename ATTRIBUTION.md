# Attribution and trademark notice

## The Android robot ("Bugdroid")

The Serapis symbol contains the Android robot head. That work is reproduced and modified from
work created and shared by **Google**, and used under the terms of the **Creative Commons
Attribution 3.0 License (CC BY 3.0)**.

| | |
|---|---|
| **Original work** | Android robot, <https://developer.android.com/distribute/marketing-tools/brand-guidelines?hl=id#android_robot> |
| **License** | CC BY 3.0, <https://creativecommons.org/licenses/by/3.0/> |
| **Copyright holder** | Google LLC |
| **Used in** | [`assets/brand/serapis-lockup-background.svg`](assets/brand/serapis-lockup-background.svg), [`assets/brand/serapis-lockup.svg`](assets/brand/serapis-lockup.svg), [`assets/brand/serapis-symbol-background.svg`](assets/brand/serapis-symbol-background.svg), [`assets/brand/serapis-symbol.svg`](assets/brand/serapis-symbol.svg), and the derived icon assets |

### Changes made

CC BY 3.0 requires that changes be indicated (Section 4(b)). These changes were made to the
original work:

1. The robot head was separated from its body and used as a single element.
2. Combined with the Apis horn motif (two circular arcs curving in opposite directions) into one mark.
3. Recolored to `#3DDC84` and white, following the project palette.
4. Recomposed geometrically so it stays legible at 16 to 256 px.
5. Placed as an SVG path and styled with gradients and an optional background inside the Serapis logo files.

No other part of the original work is used.

### Limits

The CC BY 3.0 license covers the robot **artwork**, not any trademark. "Android", the Android
robot, "Google", and "Google Play" are trademarks of Google LLC.

This attribution **does not** state endorsement, sponsorship, or affiliation with Google.
Serapis is not a Google product, is not sponsored by Google, and is not affiliated with it. The
Serapis logo must not be read as a sign that Serapis is an official Android product.

## Other assets

| Asset | Status |
|---|---|
| Wordmark and the "Serapis" composition in the lockup | original work of this project |
| The name "Serapis" | a deity's name from the Greco-Egyptian tradition. No other party's trademark is claimed, but using it as a product mark still needs review before a public release; see design document §9.7 |
| Palette `#FFFFFF` / `#3DDC84` and dark background tones | cannot be claimed as exclusive property |

## Fonts

### Roboto

Serapis bundles static Roboto Regular, Medium, and Bold from the official `googlefonts/roboto-2` repository under the Apache License 2.0.

| | |
|---|---|
| **Source** | `googlefonts/roboto-2`, tag `v2.138`, commit `ab4876f650a4aeb9b661c83fee47f908c739bb70` |
| **Source files** | <https://github.com/googlefonts/roboto-2/tree/ab4876f650a4aeb9b661c83fee47f908c739bb70/src/hinted> |
| **License** | Apache License 2.0, [`assets/fonts/LICENSE.txt`](assets/fonts/LICENSE.txt) |
| **Used in** | [`assets/fonts/Roboto-Regular.ttf`](assets/fonts/Roboto-Regular.ttf), [`assets/fonts/Roboto-Medium.ttf`](assets/fonts/Roboto-Medium.ttf), [`assets/fonts/Roboto-Bold.ttf`](assets/fonts/Roboto-Bold.ttf) |

### Material Symbols Rounded

Serapis bundles a static, subsetted derivative of Material Symbols Rounded from the official `google/material-design-icons` repository under the Apache License 2.0.

| | |
|---|---|
| **Source** | `google/material-design-icons`, commit `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7` (no Material Symbols release tag) |
| **Source URL** | <https://raw.githubusercontent.com/google/material-design-icons/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont/MaterialSymbolsRounded%5BFILL%2CGRAD%2Copsz%2Cwght%5D.ttf> |
| **Changes** | instantiated as a static font at `FILL=0`, `GRAD=0`, `opsz=24`, `wght=400` and subsetted to 36 codepoints used by `crates/serapis-shell/src/icons.rs` |
| **License** | Apache License 2.0, [`assets/fonts/LICENSE.txt`](assets/fonts/LICENSE.txt) |
| **Used in** | [`assets/fonts/MaterialSymbolsRounded.ttf`](assets/fonts/MaterialSymbolsRounded.ttf) |

SHA-256 checksums for the bundled font files are recorded in [`assets/fonts/README.md`](assets/fonts/README.md).

## Software components

Third-party components the project will use are governed by their own licenses. The full list
is in design document §9.1; in short: crosvm (BSD-3-Clause) and the runtime libraries it loads,
libslirp (BSD-3-Clause) and r8brain (MIT, `version-6.5`, commit `3c930bf`), gfxstream (Apache-2.0),
AOSP (per file), Linux kernel (GPL-2.0-only). The r8brain copyright and permission notice required
by MIT are reproduced in [NOTICE](NOTICE).
