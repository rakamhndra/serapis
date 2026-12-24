"""Write ``artifacts.json``: what the agent build produced and from what.

The manifest is the contract between the Linux build host and the Windows assembly step. It
records the input image's identity, the tool versions that shaped the output, the parameters
that must be identical on a rebuild, and the SHA-256 of every artifact so a download can be
verified before it is trusted.

Usage:
    python3 tools/m1/write_manifest.py --out artifacts.json --vendor cf-img --out-dir .
        --source-origin {self-built-aosp,local-user-supplied,aosp-ci-development-only,aosp-ci-mirror}
        [--aosp-tag TAG] [--build-recipe REF]
        [--aosp-target TARGET] [--upstream-url URL] [--kernel-source URL]
        [--profile FILE --profile-report JSON]
        [--salt HEX] [--rollback N] [--partition-size BYTES] [--partition-offset SECTOR]
        [--label system] [--mtime 0] [--uuid U] [--build-id ID] [--ci-branch BRANCH]
        [--kernel-version VER]

Inputs that cannot be discovered on this host (the kernel version baked into ``boot.img``, the
CI build id, the AOSP branch) are reported as ``null`` rather than guessed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

# Files the Linux step produces. Their hashes go into the manifest; the Windows step refuses to
# write anything if a downloaded copy does not match.
ARTIFACTS = ("system_new.img", "vbmeta_system.img")
SOURCE_ORIGINS = (
    "self-built-aosp",
    "local-user-supplied",
    "aosp-ci-development-only",
    "aosp-ci-mirror",
)
MKFS_ENVIRONMENT = {"LC_ALL": "C", "TZ": "UTC", "umask": "022"}


def is_ascii_digits(value: str | None) -> bool:
    return bool(value) and value.isascii() and value.isdigit()


def is_https_url(value: str | None) -> bool:
    if not isinstance(value, str) or any(ch.isspace() for ch in value):
        return False
    if not value.lower().startswith("https://"):
        return False
    rest = value[len("https://"):]
    for delimiter in ("/", "?", "#"):
        rest = rest.split(delimiter, 1)[0]
    return bool(rest)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def version_of(command: list[str]) -> str | None:
    """Run a tool's version command and return its first line, or None.

    A non-zero exit means the tool does not implement the command; its usage text is not a
    version and must not be recorded as one.
    """
    try:
        out = subprocess.run(command, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        return None
    if out.returncode != 0:
        return None
    text = (out.stdout or "").strip()
    return text.splitlines()[0] if text else None


def read_build_info(vendor: Path) -> dict[str, str]:
    """Read whatever ``android-info.txt`` exposes; the stock set carries little."""
    path = vendor / "android-info.txt"
    info: dict[str, str] = {}
    if not path.is_file():
        return info
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        if "=" in line:
            key, _, value = line.partition("=")
            info[key.strip()] = value.strip()
    return info


# The Linux kernel banner lives in the decompressed payload. The pinned Cuttlefish build
# compresses it with zstd, and `kernel_version.txt` is the file the extraction writes when it can
# read the banner. Searching the whole boot.img for "Linux version " also works for the gzip and
# uncompressed builds, so try that first.
KERNEL_BANNER = b"Linux version "
KERNEL_VERSION_FILE = "kernel_version.txt"


def kernel_version(vendor: Path) -> str | None:
    """Return the guest kernel banner if the vendor directory exposes it."""
    cached = vendor / KERNEL_VERSION_FILE
    if cached.is_file():
        text = cached.read_text(encoding="utf-8", errors="replace").strip()
        return text or None
    for name in ("kernel.bin", "boot.img"):
        path = vendor / name
        if not path.is_file():
            continue
        with path.open("rb") as fh:
            # The banner is plain ASCII near the start of the decompressed kernel; in boot.img it
            # is inside the compressed section, so this only finds it when the image is raw.
            blob = fh.read(64 * 1024 * 1024)
        index = blob.find(KERNEL_BANNER)
        if index >= 0:
            end = blob.find(b"\n", index)
            end = len(blob) if end < 0 else end
            line = blob[index:end].decode("utf-8", "replace").strip()
            return line or None
    return None


def build_facts(vendor: Path, build_id, ci_branch, kernel) -> dict[str, str | None]:
    """Combine explicit flags with whatever the vendor set records, flags winning."""
    info = read_build_info(vendor)
    # `android-info.txt` carries no kernel banner, so the banner comes from the flag or the
    # vendor files; the provenance keys below only look at the metadata.
    return {
        "build_id": build_id or info.get("build_id") or info.get("build_number"),
        "ci_branch": ci_branch or info.get("ci_branch") or info.get("branch"),
        "kernel_version": kernel or kernel_version(vendor),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--vendor", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--salt", default=None)
    parser.add_argument("--rollback", default=None)
    parser.add_argument("--partition-size", default=None)
    parser.add_argument("--partition-offset", default=None)
    parser.add_argument("--label", default="system")
    parser.add_argument("--mtime", default="0")
    parser.add_argument("--uuid", default=None)
    parser.add_argument("--block-size", default=None,
                        help="mkfs.erofs -b value; changes the image bytes")
    parser.add_argument("--compression", default=None,
                        help="mkfs.erofs -z value; changes the image bytes")
    parser.add_argument("--apk", type=Path, default=None,
                        help="the injected agent APK; its hash identifies the agent build")
    parser.add_argument("--file-contexts", type=Path, default=None,
                        help="the SELinux file contexts used by mkfs.erofs")
    parser.add_argument("--overlay-apk", type=Path, default=None,
                        help="the static desktop-mode RRO APK injected into the image")
    parser.add_argument("--privapp-allowlist", type=Path, default=None,
                        help="the privileged permission allowlist installed in the system image")
    parser.add_argument("--product-image", type=Path, default=None,
                        help="the repacked product_a image written into the super image")
    parser.add_argument("--product-size", default=None,
                        help="the product_a partition size in bytes")
    parser.add_argument("--product-offset", default=None,
                        help="the product_a extent start sector inside super")
    parser.add_argument("--build-id", default=None,
                        help="the AOSP CI build id the image set came from")
    parser.add_argument("--ci-branch", default=None,
                        help="the AOSP CI branch, e.g. aosp-android-latest-release")
    parser.add_argument("--kernel-version", default=None,
                        help="the guest kernel banner; read from the vendor set when omitted")
    parser.add_argument("--source-origin", choices=SOURCE_ORIGINS, required=True,
                        help="where the input image set came from; self-built-aosp and complete "
                             "aosp-ci-mirror outputs can be distribution eligible")
    parser.add_argument("--aosp-tag", default=None,
                        help="published AOSP tag; required for self-built-aosp")
    parser.add_argument("--build-recipe", default=None,
                        help="published build recipe reference; required for self-built-aosp")
    parser.add_argument("--aosp-target", default=None,
                        help="AOSP build target; required for aosp-ci-mirror distribution eligibility")
    parser.add_argument("--upstream-url", default=None,
                        help="upstream AOSP CI artifact URL; required for aosp-ci-mirror distribution eligibility")
    parser.add_argument("--kernel-source", default=None,
                        help="published GPL-2.0 kernel source URL; required for aosp-ci-mirror distribution eligibility")
    parser.add_argument("--profile", type=Path, default=None,
                        help="the desktop profile JSON applied during the Linux repack")
    parser.add_argument("--profile-report", type=Path, default=None,
                        help="the JSON report produced by image_profile.py apply")
    args = parser.parse_args()

    if args.source_origin == "self-built-aosp":
        if not args.aosp_tag or not args.build_recipe:
            raise SystemExit(
                "--source-origin self-built-aosp requires --aosp-tag and --build-recipe"
            )
        distribution_eligible = True
    elif args.source_origin == "aosp-ci-mirror":
        if not args.build_id:
            raise SystemExit("--source-origin aosp-ci-mirror requires --build-id")
        if not is_ascii_digits(args.build_id):
            raise SystemExit("--source-origin aosp-ci-mirror requires a numeric --build-id")
        distribution_eligible = (
            bool(args.aosp_target and args.aosp_target.strip())
            and is_https_url(args.upstream_url)
            and is_https_url(args.kernel_source)
        )
    else:
        distribution_eligible = False

    artifacts = {}
    for name in ARTIFACTS:
        path = args.out_dir / name
        if not path.is_file():
            raise SystemExit(f"missing artifact: {path}")
        artifacts[name] = {"bytes": path.stat().st_size, "sha256": sha256(path)}
    if args.product_image is not None:
        if not args.product_image.is_file():
            raise SystemExit(f"missing product image: {args.product_image}")
        artifacts["product_new.img"] = {
            "bytes": args.product_image.stat().st_size,
            "sha256": sha256(args.product_image),
        }

    super_img = args.vendor / "super.img"
    inputs = {}
    if super_img.is_file():
        inputs["super.img"] = {
            "bytes": super_img.stat().st_size,
            "sha256": sha256(super_img),
        }
    # The agent payload and the SELinux contexts end up inside system_new.img, so an auditor has
    # to be able to name them without trusting the build log.
    payload = {}
    for label, path in (
        ("agent_apk", args.apk),
        ("file_contexts", args.file_contexts),
        ("desktop_mode_overlay", args.overlay_apk),
        ("privapp_allowlist", args.privapp_allowlist),
    ):
        if path is not None:
            if not path.is_file():
                raise SystemExit(f"missing {label}: {path}")
            payload[label] = {
                "path": path.name,
                "bytes": path.stat().st_size,
                "sha256": sha256(path),
            }

    facts = build_facts(args.vendor, args.build_id, args.ci_branch, args.kernel_version)

    image_profile = None
    if args.profile is not None or args.profile_report is not None:
        if args.profile is None or args.profile_report is None:
            raise SystemExit("--profile and --profile-report must be given together")
        if not args.profile.is_file():
            raise SystemExit(f"missing profile: {args.profile}")
        if not args.profile_report.is_file():
            raise SystemExit(f"missing profile report: {args.profile_report}")
        try:
            profile_data = json.loads(args.profile.read_text(encoding="utf-8"))
            report = json.loads(args.profile_report.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, UnicodeDecodeError, OSError) as exc:
            raise SystemExit(f"profile or profile report is not valid JSON: {exc}")
        if not isinstance(profile_data, dict):
            raise SystemExit(f"{args.profile} is not a JSON object")
        if not isinstance(report, dict):
            raise SystemExit(f"{args.profile_report} is not a JSON object")
        for field in ("removed", "missing", "skipped"):
            if not isinstance(report.get(field), list):
                raise SystemExit(
                    f"{args.profile_report} has no {field} list"
                )
        tuning = profile_data.get("tuning")
        if not isinstance(tuning, dict):
            raise SystemExit(f"{args.profile} has no tuning object")
        if report.get("profile") not in (None, profile_data.get("profile")):
            raise SystemExit(
                f"{args.profile_report} was produced by profile {report.get('profile')!r}, "
                f"not {profile_data.get('profile')!r}"
            )
        image_profile = {
            "path": args.profile.name,
            "bytes": args.profile.stat().st_size,
            "sha256": sha256(args.profile),
            "removed": report["removed"],
            "missing": report["missing"],
            "skipped": report["skipped"],
            "applied_properties": report.get("applied_properties", []),
            "tuning": tuning,
        }

    determinism = {
        # Reproducible flags passed to mkfs.erofs. A rebuild must use the same values.
        "mkfs_erofs": {
            "mtime": args.mtime,
            "all_time": True,
            "uuid": args.uuid,
            "label": args.label,
            "block_size": args.block_size,
            "compression": args.compression,
            "environment": MKFS_ENVIRONMENT,
        },
        # avbtool's salt defaults to /dev/urandom, so it has to be pinned here.
        "avbtool": {"salt": args.salt, "rollback_index": args.rollback},
        "partition": {
            "name": "system_a",
            "size_bytes": args.partition_size,
            "offset_sector": args.partition_offset,
        },
    }
    if args.product_image is not None:
        determinism["product"] = {
            "size_bytes": args.product_size,
            "offset_sector": args.product_offset,
        }

    manifest = {
        "schema": 1,
        "produced_by": {
            "script": "tools/m1/build-agent-image.sh",
            "mkfs_erofs": version_of(["mkfs.erofs", "--version"]),
            # `avbtool --version` works on the AOSP tool; `--help` would only record a usage block.
            "avbtool": version_of(["avbtool", "--version"]),
            "python": sys.version.split()[0],
        },
        "guest_source": {
            "build_id": facts["build_id"],
            "ci_branch": facts["ci_branch"],
            "kernel_version": facts["kernel_version"],
            "android_info": read_build_info(args.vendor),
        },
        "provenance": {
            "source_origin": args.source_origin,
            "aosp_tag": args.aosp_tag,
            "build_recipe": args.build_recipe,
            "aosp_build_id": args.build_id,
            "aosp_target": args.aosp_target,
            "upstream_url": args.upstream_url,
            "kernel_source": args.kernel_source,
            "ci_branch": args.ci_branch,
            "distribution_eligible": distribution_eligible,
        },
        "image_profile": image_profile,
        "inputs": inputs,
        "agent_payload": payload,
        "artifacts": artifacts,
        "determinism": determinism,
        "caveats": [
            "vbmeta_system.img is signed; the RSA signature can differ between runs even when "
            "every input is identical, because the padding is randomised. Compare the descriptor "
            "with 'avbtool info_image', not the file hash, when auditing a rebuild.",
            "mkfs.erofs compression output depends on the erofs-utils version recorded above; a "
            "different version can change the image size and hash.",
            "The Windows assembly writes system_new.img into super.raw at the offset recorded in "
            "determinism.partition, after reading it from the LP metadata rather than trusting "
            "this manifest.",
        ],
        "windows_checklist": [
            "gh codespace cp -e 'remote:.../artifacts/*' -r local-artifacts/",
            "The Windows assembly verifies each sha256 above before writing anything.",
            "Store gpt-agent.raw in a personal location outside the repository.",
            "Only then delete the Codespace.",
        ],
    }

    args.out.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
