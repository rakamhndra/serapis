# Images and distribution channels

This file defines how guest images are obtained, verified, and updated. It also defines how
users can bring their own image, the same path needed for a BYO-Play variant without the
project distributing anything that belongs to Google.

## 1. Three image sources

| Source | When it is used | Who is responsible for its contents |
|---|---|---|
| Official channel | default, ordinary users | the project; `self-built-aosp` builds and `aosp-ci-mirror` vendor `.zip` archives with published provenance |
| Pre-installed folder | the user brings their own image, offline, or a community variant | the user |
| Local build | contributors, license audit, BYO-Play | the user |

Search order during `serapis init`:

```
1. --image <path>            → use, verify hash
2. pre-installed folder       → use, verify hash when a manifest is available
3. official channel           → download if missing, verify hash
4. fail                       → exit code 3, with a message naming the three options
```

The pre-installed folder is checked at the following locations, in order. The pattern comes
from Waydroid (`preinstalled_images_paths`), which lets a distro package or a user provide an
image without a distribution server.

| OS | Location |
|---|---|
| Linux | `$XDG_DATA_HOME/serapis/extra/images`, `/usr/share/serapis/extra/images` |
| Windows | `%LOCALAPPDATA%\Serapis\extra\images`, `%PROGRAMDATA%\Serapis\extra\images` |

If an image is found in the pre-installed folder, the download is skipped and the channel is
set to `null`. The project never touches the contents of an image the user brings.

## 2. Channel format

Two separate channels, the way Waydroid separates system and vendor. The separation matters
because the system image (Android) and the vendor image (drivers, HAL) have different release
cycles.

```json
{
  "response": [
    {
      "datetime": 1790000000,
      "id": "9f2c...e41",
      "url": "https://example.invalid/serapis/system/2026-12-01/system.zip",
      "size": 1288490188
    }
  ]
}
```

| Key | Rule |
|---|---|
| `response` | array; the entry with the largest `datetime` is the candidate |
| `datetime` | epoch seconds; not a date a human can read |
| `id` | SHA-256 of the `url` file; required, not optional |
| `url` | HTTPS only |
| `size` | bytes; used to reject a truncated download before hashing |

Selection rule: download the entry whose `datetime` is newer than the stored one. If the
`datetime` is the same, there is no download. This prevents repeated downloads on every
`init`.

### Channel v2 manifest

The launcher's Channel v2 manifest is the JSON object served from `DEFAULT_CHANNEL_V2_MANIFEST_URL` (`https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json`).
It carries `schema_version: 2`, `provenance`, an HTTPS `url`, a 64-character `sha256`, and a positive `size`.
Accepted `provenance.origin` values are `self-built-aosp` and `aosp-ci-mirror`.
`aosp-ci-mirror` requires non-empty digits-only `aosp_build_id`, non-empty `aosp_target`, an HTTPS `upstream_url`, an HTTPS `kernel_source` reference to the published GPL-2.0 kernel source, and optional `ci_branch`.
Mirror archives are flat standard vendor image `.zip` files attached to GitHub Releases in `rakamhndra/serapis-images` under the 2 GiB per-file limit; manifest `403` and `404` responses map to `Channel unavailable`, and image download `403` and `404` responses map to `Image unavailable`.

## 3. Verification

| Stage | Check | Failure |
|---|---|---|
| before download | valid JSON schema, `url` is HTTPS | reject the channel, use the local image |
| after download | size = `size` | delete the file, retry once |
| after download | SHA-256 = `id` | delete the file, never extract |
| after extraction | directory structure matches the manifest | delete, report |
| at boot | image + kernel + configuration hashes match the manifest | refuse to boot, ask for `init` |

A file that fails verification is deleted, not kept under a `.bad` name. Keeping a failed file
means someone will use it sooner or later.

## 4. Compatibility

The image carries a manifest that states:

```json
{
  "schema": 1,
  "android": "15",
  "abi": "x86_64",
  "kernel": "6.1-gki",
  "supervisor_min": "0.2.0",
  "built_from": "aosp-tag android-15.0.0_r1"
}
```

The supervisor rejects an image when `schema` is larger than the one it knows, or when
`supervisor_min` is higher than its own version. The rejection happens before the VM starts,
with a message naming both versions.

## 5. Image licenses

- Images in the official channel may only come from AOSP builds made in-house, or from `aosp-ci-mirror` standard vendor image `.zip` archives with complete declared provenance and a published GPL-2.0 kernel source reference.
- The GPL-2.0 kernel obligation is met through published sources and build scripts; an `aosp-ci-mirror` manifest must name that source in `provenance.kernel_source`.
- Third-party AOSP CI artifacts without complete mirror provenance are not used for distribution.
  Their redistribution status is not stated explicitly; until that is clear, they may only be used for local development.
  Do not copy another project's Google CI Cuttlefish provenance model into the official channel.
- Google-signed images (`google_apis`, `google_apis_playstore` variants) never enter the
  official channel.
- GApps are never distributed in any form, including as a "sample".

## 6. Repack provenance manifest

`tools/m1/write_manifest.py` requires `--source-origin` and records a `provenance` object in
`artifacts.json`:

- `self-built-aosp` requires `--aosp-tag` and `--build-recipe`, and is `distribution_eligible: true`.
- `aosp-ci-mirror` requires an explicit numeric `--build-id` and records `aosp_build_id`, `aosp_target`, `upstream_url`, `kernel_source`, and optional `ci_branch`.
  It is `distribution_eligible: true` only when the required mirror fields are complete and the upstream and kernel source URLs are HTTPS-valid.
  The `kernel_source` URL records the published GPL-2.0 kernel source obligation for the image.
- `local-user-supplied` and `aosp-ci-development-only` are valid for local testing and stay
  non-distributable.
- The AOSP testkey is for local development only; an official channel image requires
  project-approved signing material outside this repository.
- The desktop debloat profile is opt-in via `--profile`; when used, `artifacts.json` records the
  profile SHA-256, removed/missing/skipped paths, and tuning metadata.

## 6. Sources

- Waydroid, `tools/helpers/images.py` and `tools/config/__init__.py`: the `response` schema,
  `id` verification as SHA-256, two channels, `preinstalled_images_paths`:
  <https://github.com/waydroid/waydroid/blob/main/tools/helpers/images.py>
- AOSP, licenses and headers:
  <https://source.android.com/docs/setup/about/licenses>
