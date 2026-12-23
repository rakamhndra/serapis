# Bundled fonts

Serapis bundles three static Roboto weights and one static Material Symbols Rounded subset under the Apache License 2.0.

## Roboto

| File | Weight | Bytes | SHA-256 |
|---|---:|---:|---|
| `Roboto-Regular.ttf` | 400 | 515,100 | `56a45233d29f11b4dfb86d248e921939d115778f87325e7ae8cc108383d6664d` |
| `Roboto-Medium.ttf` | 500 | 511,592 | `2879a5ecb7fbfa13a7fc3e2cdd7fecbf73aa45e91b541dfdfa2c442eed0aac21` |
| `Roboto-Bold.ttf` | 700 | 514,260 | `61f89f8db49261c2f6106e8dccc35df7b2f7ed909020db40a3fc905e95f99334` |

- **Source:** `googlefonts/roboto-2`, tag `v2.138`, commit `ab4876f650a4aeb9b661c83fee47f908c739bb70`.
- **Source directory:** <https://github.com/googlefonts/roboto-2/tree/ab4876f650a4aeb9b661c83fee47f908c739bb70/src/hinted>.
- **Release:** <https://github.com/googlefonts/roboto-2/releases/tag/v2.138>.
- **License:** Apache License 2.0, reproduced in [`LICENSE.txt`](LICENSE.txt), SHA-256 `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`.
- **Usage:** embedded into `serapis-shell` with `include_bytes!` for the theme's Regular, Medium, and Bold families.
- **Rule:** do not substitute variable fonts or add a font crate; static weights are the v0.4 contract.

## Material Symbols Rounded

| File | Instance | Glyphs | Bytes | SHA-256 |
|---|---|---:|---:|---|
| `MaterialSymbolsRounded.ttf` | `FILL=0`, `GRAD=0`, `opsz=24`, `wght=400` | 36 | 7,936 | `fecb04ee7880a558bb016ceb5d547108b1c8ec1c83df8dbb6b95e432e6819b1f` |

- **Source:** `google/material-design-icons`, commit `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7` (no Material Symbols release tag).
- **Source directory:** <https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont>.
- **Source URL:** <https://raw.githubusercontent.com/google/material-design-icons/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/variablefont/MaterialSymbolsRounded%5BFILL%2CGRAD%2Copsz%2Cwght%5D.ttf>.
- **Derivation:** instantiated as a static font with `fonttools` from the official variable font and subset to the 36 codepoints referenced by `crates/serapis-shell/src/icons.rs`.
- **License:** Apache License 2.0, reproduced in [`LICENSE.txt`](LICENSE.txt), SHA-256 `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`.
- **Usage:** embedded into `serapis-shell` with `include_bytes!` as the `Material Symbols Rounded` font family for interface icons.
- **Rule:** regenerate the subset and update this table when `icons.rs` gains a glyph; never reload the icon font per frame.
