"""Validate and deterministically apply the declarative desktop image profile.

The profile is a small JSON contract shared by the Linux repack script, the manifest writer
and tests. It removes only explicitly allow-listed package paths from the extracted scratch
trees, never touches the pristine image or vendor set, and records what happened. Tuning is
limited to a checked-in allowlist of low-risk properties.

Standard library only. Run from the repository root:

    python3 tools/m1/image_profile.py validate --profile tools/m1/desktop-profile.json
    python3 tools/m1/image_profile.py apply --profile tools/m1/desktop-profile.json \
        --system-root <extracted>/system_root --product-root <extracted>/product_root \
        --report <scratch>/profile-report.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import sys
from pathlib import Path

SCHEMA = 1
PARTITION_ROOTS = ("system_root", "product_root")

REQUIRED_DENY_PACKAGES = frozenset({
    "dev.serapis.agent",
    "dev.serapis.overlay.desktopmode",
    "com.android.settings",
    "com.android.systemui",
    "com.android.webview",
    "com.android.packageinstaller",
    "com.android.permissioncontroller",
    "com.android.launcher3",
    "com.android.launcher",
    "com.android.launcher2",
    "com.android.phone",
    "com.android.providers.telephony",
    "com.android.inputmethod.latin",
    "com.android.inputdevices",
    "com.android.server.telecom",
    "com.android.bluetooth",
})

REQUIRED_DENY_PATHS = frozenset({
    "system_root/system/priv-app/SerapisAgent",
    "system_root/system/etc/init/serapis-hvc.rc",
    "system_root/system/etc/permissions/privapp-permissions-serapis.xml",
    "product_root/overlay/SerapisDesktopMode",
})

# Low-risk image properties only. Anything that changes the boot-property contract, zram or
# LMK policy needs measured spike evidence before it can join this allowlist.
ALLOWED_TUNING_PROPERTIES = {
    "debug.sf.nobootanimation": frozenset({"0", "1"}),
}
ALLOWED_INSPECTIONS = frozenset({"zram", "ro.lmk.*"})


class ProfileError(ValueError):
    """The profile is invalid or an application target is unsafe."""


def profile_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def validate_relative_path(value: object) -> str:
    """Validate one partition-relative removal or deny path and return it unchanged."""
    if not isinstance(value, str) or not value:
        raise ProfileError("path must be a non-empty string")
    if "\\" in value:
        raise ProfileError(f"path must use forward slashes: {value!r}")
    if value.startswith("/"):
        raise ProfileError(f"path must be relative: {value!r}")
    if ":" in value:
        raise ProfileError(f"path must not contain a drive prefix: {value!r}")
    parts = value.split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise ProfileError(f"path must not contain empty, '.', or '..' segments: {value!r}")
    if len(parts) < 2 or parts[0] not in PARTITION_ROOTS:
        raise ProfileError(
            f"path must sit below one of {', '.join(PARTITION_ROOTS)}: {value!r}"
        )
    return value


def paths_collide(first: str, second: str) -> bool:
    return (
        first == second
        or first.startswith(second + "/")
        or second.startswith(first + "/")
    )


def _validate_string_list(value: object, label: str) -> list[str]:
    if not isinstance(value, list):
        raise ProfileError(f"{label} must be a list")
    items = []
    seen = set()
    for item in value:
        if not isinstance(item, str) or not item:
            raise ProfileError(f"{label} entries must be non-empty strings")
        if item in seen:
            raise ProfileError(f"duplicate {label} entry: {item}")
        seen.add(item)
        items.append(item)
    return items


def _validate_remove_entries(
    entries: object,
    label: str,
    deny_packages: set[str],
    deny_paths: list[str],
    seen_packages: set[str],
    seen_paths: set[str],
) -> None:
    if not isinstance(entries, list):
        raise ProfileError(f"{label} must be a list")
    for index, entry in enumerate(entries):
        if not isinstance(entry, dict):
            raise ProfileError(f"{label}[{index}] must be an object")
        package = entry.get("package")
        paths = entry.get("paths")
        if not isinstance(package, str) or not package:
            raise ProfileError(f"{label}[{index}].package must be a non-empty string")
        if any(character.isspace() for character in package):
            raise ProfileError(f"{label}[{index}].package must not contain whitespace")
        if package in deny_packages:
            raise ProfileError(
                f"{label}[{index}] removes denied package {package!r}"
            )
        if package in seen_packages:
            raise ProfileError(f"duplicate allow-list package: {package}")
        seen_packages.add(package)
        if not isinstance(paths, list) or not paths:
            raise ProfileError(f"{label}[{index}].paths must be a non-empty list")
        for raw_path in paths:
            path = validate_relative_path(raw_path)
            if path in seen_paths:
                raise ProfileError(f"duplicate allow-list path: {path}")
            seen_paths.add(path)
            for deny_path in deny_paths:
                if paths_collide(path, deny_path):
                    raise ProfileError(
                        f"{label}[{index}] path {path!r} collides with deny path {deny_path!r}"
                    )


def validate_tuning(tuning: object) -> None:
    if not isinstance(tuning, dict):
        raise ProfileError("tuning must be an object")
    properties = tuning.get("properties")
    if not isinstance(properties, dict):
        raise ProfileError("tuning.properties must be an object")
    for key, value in properties.items():
        if not isinstance(key, str) or key not in ALLOWED_TUNING_PROPERTIES:
            raise ProfileError(f"tuning property is not allow-listed: {key!r}")
        if not isinstance(value, str) or value not in ALLOWED_TUNING_PROPERTIES[key]:
            raise ProfileError(
                f"tuning property {key!r} has unsupported value {value!r}"
            )
    inspect_only = _validate_string_list(tuning.get("inspect_only", []), "tuning.inspect_only")
    for item in inspect_only:
        if item not in ALLOWED_INSPECTIONS:
            raise ProfileError(f"tuning.inspect_only entry is not allow-listed: {item!r}")


def validate_profile(profile: object) -> None:
    if not isinstance(profile, dict):
        raise ProfileError("profile must be a JSON object")
    if profile.get("schema") != SCHEMA:
        raise ProfileError(f"profile schema must be {SCHEMA}")
    name = profile.get("profile")
    if not isinstance(name, str) or not name:
        raise ProfileError("profile name must be a non-empty string")

    deny_packages = _validate_string_list(profile.get("deny_packages"), "deny_packages")
    missing_packages = sorted(REQUIRED_DENY_PACKAGES - set(deny_packages))
    if missing_packages:
        raise ProfileError(
            "deny_packages is missing required entries: " + ", ".join(missing_packages)
        )

    deny_paths = [
        validate_relative_path(path)
        for path in _validate_string_list(profile.get("deny_paths"), "deny_paths")
    ]
    missing_paths = sorted(REQUIRED_DENY_PATHS - set(deny_paths))
    if missing_paths:
        raise ProfileError(
            "deny_paths is missing required entries: " + ", ".join(missing_paths)
        )

    seen_packages: set[str] = set()
    seen_paths: set[str] = set()
    for field in ("remove", "remove_apex"):
        _validate_remove_entries(
            profile.get(field),
            field,
            set(deny_packages),
            deny_paths,
            seen_packages,
            seen_paths,
        )

    validate_tuning(profile.get("tuning"))


def load_profile(path: Path) -> dict:
    try:
        profile = json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise ProfileError(f"cannot read profile {path}: {exc}") from exc
    except (json.JSONDecodeError, UnicodeDecodeError) as exc:
        raise ProfileError(f"profile {path} is not valid UTF-8 JSON: {exc}") from exc
    validate_profile(profile)
    return profile


def path_contains_symlink(root: Path, parts: tuple[str, ...]) -> bool:
    current = root
    if current.is_symlink():
        return True
    for part in parts:
        current = current / part
        if current.is_symlink():
            return True
    return False


def apply_tuning(profile: dict, system_root: Path) -> list[str]:
    properties = profile["tuning"]["properties"]
    if not properties:
        return []
    build_prop = system_root / "system" / "build.prop"
    if not build_prop.is_file():
        raise ProfileError(f"no build.prop to apply tuning: {build_prop}")
    lines = build_prop.read_text(encoding="utf-8").splitlines()
    existing: dict[str, str] = {}
    for line in lines:
        stripped = line.strip()
        if not stripped or stripped.startswith("#") or "=" not in stripped:
            continue
        key, value = stripped.split("=", 1)
        existing.setdefault(key.strip(), value.strip())

    added = []
    for key in sorted(properties):
        value = properties[key]
        if key in existing:
            if existing[key] != value:
                raise ProfileError(
                    f"build.prop already sets {key}={existing[key]!r}, "
                    f"profile wants {value!r}"
                )
            continue
        lines.append(f"{key}={value}")
        added.append(key)
    if added:
        build_prop.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return added


def apply_profile(profile: dict, system_root: Path, product_root: Path) -> dict:
    validate_profile(profile)
    roots = {
        "system_root": Path(system_root),
        "product_root": Path(product_root),
    }
    for name, root in roots.items():
        if not root.is_dir():
            raise ProfileError(f"{name} is not a directory: {root}")

    removed: list[str] = []
    missing: list[str] = []
    skipped: list[dict] = []
    for field in ("remove", "remove_apex"):
        for entry in sorted(profile[field], key=lambda item: item["package"]):
            package = entry["package"]
            for path in sorted(entry["paths"]):
                root_name, *rest = path.split("/")
                root = roots[root_name]
                parts = tuple(rest)
                if path_contains_symlink(root, parts):
                    skipped.append(
                        {"package": package, "path": path, "reason": "symlink path"}
                    )
                    continue
                target = root.joinpath(*parts)
                if not target.exists():
                    missing.append(path)
                    continue
                if target.is_dir():
                    shutil.rmtree(target)
                else:
                    target.unlink()
                removed.append(path)

    applied_properties = apply_tuning(profile, roots["system_root"])
    removed.sort()
    missing.sort()
    skipped.sort(key=lambda item: (item["path"], item["package"], item["reason"]))
    return {
        "profile": profile["profile"],
        "removed": removed,
        "missing": missing,
        "skipped": skipped,
        "applied_properties": sorted(applied_properties),
    }


def write_report(path: Path, report: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    validate_parser = subparsers.add_parser("validate")
    validate_parser.add_argument("--profile", type=Path, required=True)

    apply_parser = subparsers.add_parser("apply")
    apply_parser.add_argument("--profile", type=Path, required=True)
    apply_parser.add_argument("--system-root", type=Path, required=True)
    apply_parser.add_argument("--product-root", type=Path, required=True)
    apply_parser.add_argument("--report", type=Path)

    args = parser.parse_args(argv)
    try:
        profile = load_profile(args.profile)
        if args.command == "validate":
            print(
                f"profile OK: {profile['profile']} "
                f"sha256={profile_sha256(args.profile)}"
            )
            return 0
        report = apply_profile(profile, args.system_root, args.product_root)
        if args.report is not None:
            write_report(args.report, report)
        print(json.dumps(report, sort_keys=True))
        return 0
    except ProfileError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
