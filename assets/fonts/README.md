# Bundled fonts

Serapis bundles three static Roboto weights under the Apache License 2.0.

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
