"""Assemble the agent-injected boot disk on Windows, from the Linux build's artifacts.

The Linux half (``tools/m1/build-agent-image.sh``) produces ``system_new.img``,
``vbmeta_system.img`` and ``artifacts.json``. This half does the disk work, which needs no Linux
tooling and keeps a 12 GiB artifact off the Codespace:

    1. verify every artifact against ``artifacts.json``;
    2. expand the local ``cf-img/super.img`` to ``super.raw`` (sparse or raw both work);
    3. read the LP metadata to find ``system_a`` and check it is linear and large enough;
    4. write ``system_new.img`` into ``super.raw`` at that offset;
    5. swap in the re-signed ``vbmeta_system.img``;
    6. run ``tools/m0/build_gpt_disk.py`` to produce ``gpt-agent.raw`` outside the repository.

Standard library only, matching ``tools/m0/build_gpt_disk.py``. The offset is never hard-coded:
it comes from the LP metadata on every run, so an image set that moved is rejected before
anything is written.

Usage:
    python tools/m1/assemble_agent_disk.py \
        --artifacts  D:\\images\\agent-artifacts \\
        --vendor     D:\\images\\cf-img \\
        --work       D:\\images\\agent-build \\
        --out        D:\\images\\agent-build\\gpt-agent.raw
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "m0"))

import expand_super  # noqa: E402  (tools/m1)
import lp_tool  # noqa: E402  (tools/m1)

SECTOR = 512
# LP extent target type for a plain linear mapping.
TARGET_LINEAR = 0
# The artifacts the Windows half cannot work without, regardless of what the manifest lists.
REQUIRED_ARTIFACTS = ("system_new.img", "vbmeta_system.img")
# The repacked product_a image is present only in manifests from builds that repack product.
PRODUCT_ARTIFACT_NAME = "product_new.img"
OPTIONAL_ARTIFACTS = (PRODUCT_ARTIFACT_NAME,)
PRODUCT_PARTITION = "product_a"


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load_manifest(artifacts_dir: Path) -> dict:
    """Read ``artifacts.json``, rejecting anything that is not a JSON object.

    The manifest is copied out of the Codespace, so it is untrusted input: a truncated download
    or a hand edit must produce this module's own message, not a ``JSONDecodeError`` or an
    ``AttributeError`` traceback that reads like a bug in the tool.
    """
    path = artifacts_dir / "artifacts.json"
    if not path.is_file():
        raise SystemExit(f"no manifest at {path}")
    try:
        manifest = json.loads(path.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, UnicodeDecodeError) as exc:
        raise SystemExit(f"{path} is not valid JSON: {exc}")
    if not isinstance(manifest, dict):
        raise SystemExit(
            f"{path} holds {type(manifest).__name__}, not an object; artifacts.json is corrupt"
        )
    return manifest


def verify(artifacts_dir: Path, manifest: dict) -> None:
    """Refuse to continue unless every required artifact matches its recorded hash.

    The required names are fixed here rather than read from the manifest: a truncated download
    or an older schema could omit `system_new.img` entirely, and this is the gate that is
    supposed to catch that before the multi-GiB expansion runs.
    """
    recorded = manifest.get("artifacts") or {}
    missing = [name for name in REQUIRED_ARTIFACTS if name not in recorded]
    if missing:
        raise SystemExit(
            f"artifacts.json has no entry for {', '.join(missing)}; "
            "the manifest is incomplete or from an older build"
        )
    checked = list(REQUIRED_ARTIFACTS) + [
        name for name in OPTIONAL_ARTIFACTS if name in recorded
    ]
    for name in checked:
        expected = recorded[name]
        # The manifest is copied out of the Codespace, so it is untrusted input: a hand-edited or
        # truncated entry must produce the module's own message, not a KeyError traceback.
        if not isinstance(expected, dict) or "bytes" not in expected or "sha256" not in expected:
            raise SystemExit(
                f"{name}: the manifest entry is not {{bytes, sha256}}; artifacts.json is corrupt"
            )
        path = artifacts_dir / name
        if not path.is_file():
            raise SystemExit(f"missing artifact: {path}")
        size = path.stat().st_size
        if size != expected["bytes"]:
            raise SystemExit(
                f"{name}: {size} bytes, manifest says {expected['bytes']}"
            )
        actual = sha256(path)
        if actual != expected["sha256"]:
            raise SystemExit(
                f"{name}: sha256 {actual}, manifest says {expected['sha256']}"
            )
        print(f"verified {name} ({size} bytes)")


def verify_input(manifest: dict, source: Path) -> None:
    """Prove the image set is the one the Linux half built against.

    The manifest records the file the Linux half consumed, normally the sparse `vendor/super.img`.
    When the vendor directory holds a `super.raw` instead, there is no recorded hash for it, so
    the pairing is checked by the offset and the artifact size only, and this says so instead of
    silently trusting an unrelated file.
    """
    expected = (manifest.get("inputs") or {}).get("super.img")
    if not expected:
        print("warning: manifest has no super.img hash; skipping the input check")
        return
    if source.name != "super.img":
        print(
            f"WARNING: {source.name} is not the recorded input, so it cannot be hash-checked; "
            "only the offset and artifact size cross-checks apply"
        )
        return
    if "bytes" not in expected or "sha256" not in expected:
        raise SystemExit(
            "inputs.super.img is not {bytes, sha256} in the manifest; artifacts.json is corrupt"
        )
    actual_size = source.stat().st_size
    if actual_size != expected["bytes"]:
        raise SystemExit(
            f"{source.name}: {actual_size} bytes, the manifest recorded {expected['bytes']}"
        )
    actual = sha256(source)
    if actual != expected["sha256"]:
        raise SystemExit(
            f"{source.name}: sha256 {actual}, the manifest recorded {expected['sha256']}; "
            "the artifacts were built from a different image set"
        )
    print(f"verified {source.name} against the manifest")


def refuse_in_place(vendor: Path, work: Path, out: Path) -> None:
    """Refuse an output path that would overwrite the pristine vendor image set."""
    vendor_resolved = vendor.resolve()
    for label, path in (("--work", work), ("--out", out)):
        resolved = path.resolve()
        if resolved == vendor_resolved or vendor_resolved in resolved.parents:
            raise SystemExit(
                f"{label} is inside the vendor image directory ({vendor}); writing there would "
                "overwrite the input set"
            )


def refuse_out_collision(work: Path, out: Path, artifacts: Path | None = None) -> None:
    """Refuse an ``--out`` that would destroy an input of the GPT build.

    ``build_gpt_disk.py`` opens ``--out`` with truncation before reading ``--super`` and the
    overlay sources, so an ``--out`` that is the scratch ``super.raw``, one of the artifacts
    (which were just hash-verified), or a file in the overlay would erase something the build
    still has to read. All three end as a silently corrupt disk or a lost artifact.
    """
    super_raw = (work / "super.raw").resolve()
    resolved = out.resolve()
    if resolved == super_raw:
        raise SystemExit(
            f"--out is {super_raw}, which this tool also uses as its scratch super image; "
            "build_gpt_disk.py would truncate the source. Pick another name for the disk."
        )
    guarded = [("the work overlay", work / "overlay")]
    if artifacts is not None:
        guarded.append(("--artifacts", artifacts))
    for label, directory in guarded:
        root = directory.resolve()
        if resolved == root or root in resolved.parents:
            raise SystemExit(
                f"--out is inside {label} ({root}); build_gpt_disk.py truncates the output "
                "before reading its inputs, so this would destroy a file the build needs"
            )


def partition_extent(super_raw: Path, partition_name: str) -> tuple[int, int]:
    """Return ``(offset_bytes, size_bytes)`` of a partition, read from the LP metadata."""
    with super_raw.open("rb") as fh:
        geometry = lp_tool.parse_geometry(fh)
        meta = lp_tool.parse_metadata(fh, geometry)
        parts = lp_tool.read_partitions(fh, meta)
        extents = lp_tool.read_extents(fh, meta)

    part = next((p for p in parts if p["name"] == partition_name), None)
    if part is None:
        raise SystemExit(f"{partition_name} not found in the LP metadata")
    if part["num_extents"] != 1:
        raise SystemExit(
            f"{partition_name} has {part['num_extents']} extents; "
            "this tool expects one linear extent"
        )
    # The index comes straight from the on-disk metadata; a foreign or corrupt super.raw can
    # point past the extent table, and a bare IndexError would be the wrong failure mode here.
    index = part["first_extent_index"]
    if not 0 <= index < len(extents):
        raise SystemExit(
            f"{partition_name} points at extent {index}, but the table holds {len(extents)}; "
            "the super image is corrupt or not the one this tool expects"
        )
    extent = extents[index]
    if extent["target_type"] != TARGET_LINEAR:
        raise SystemExit(
            f"{partition_name} extent type is {extent['target_type']}, not linear"
        )
    offset = extent["target_data"] * SECTOR
    size = extent["num_sectors"] * SECTOR
    print(f"{partition_name}: offset {offset} (sector {extent['target_data']}), size {size}")
    return offset, size


def system_a_extent(super_raw: Path) -> tuple[int, int]:
    """Return ``(offset_bytes, size_bytes)`` of ``system_a``, read from the LP metadata."""
    return partition_extent(super_raw, "system_a")


def super_image_path(vendor: Path) -> Path:
    """Prefer ``super.img``, the file the manifest records a hash for.

    A ``super.raw`` is only a fallback: nothing in ``artifacts.json`` ties it to the Linux build,
    so preferring it would silently disable the input check while still passing the offset
    cross-check (which only catches an image set that moved, not a different one with the same
    geometry).
    """
    sparse = vendor / "super.img"
    if sparse.is_file():
        return sparse
    raw = vendor / "super.raw"
    if raw.is_file():
        print(
            "WARNING: using vendor super.raw; the manifest records no hash for it, so this "
            "image set cannot be tied to the Linux build"
        )
        return raw
    raise SystemExit(f"no super.img or super.raw in {vendor}")


def write_system_partition(
    super_raw: Path,
    system_img: Path,
    offset: int,
    size: int,
    partition_name: str = "system_a",
) -> None:
    """Copy a partition image into ``super_raw`` at ``offset``, refusing a bad fit."""
    source_size = system_img.stat().st_size
    if source_size != size:
        # The AVB footer pads to the partition size in the Linux step, so an exact fit is the
        # contract; anything else means the two halves used different metadata (or a stale
        # artifact) and the result would not boot.
        raise SystemExit(
            f"{system_img} is {source_size} bytes but the partition is {size}; "
            "rebuild with the partition size from this image set"
        )
    # A truncated super.raw would make `seek(offset)` land past EOF and the write silently extend
    # the file with a hole, producing a layout the LP metadata no longer describes.
    available = super_raw.stat().st_size
    if offset + size > available:
        raise SystemExit(
            f"{super_raw} is {available} bytes; {partition_name} needs {offset + size}. "
            "The raw image is truncated or came from another image set."
        )
    with super_raw.open("r+b") as dst:
        dst.seek(offset)
        with system_img.open("rb") as src:
            for chunk in iter(lambda: src.read(1 << 20), b""):
                dst.write(chunk)
    print(f"wrote {system_img.name} into {super_raw.name} at {offset}")


def make_overlay(vendor: Path, work: Path) -> Path:
    """Build a vendor-shaped directory in ``--work`` with the re-signed vbmeta swapped in.

    ``build_gpt_disk.py`` reads every partition source from its ``--images`` directory, so the
    new ``vbmeta_system.img`` has to sit beside the rest of the set. Copying the whole vendor
    directory would duplicate ``super.img`` needlessly, so only the files the GPT layout names
    are copied; ``super`` is passed separately with ``--super``.
    """
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "m0"))
    import build_gpt_disk  # noqa: E402  (tools/m0)

    overlay = work / "overlay"
    overlay.mkdir(parents=True, exist_ok=True)
    for _name, _size, source in build_gpt_disk.PARTITIONS:
        # `vbmeta_system.img` is supplied by the artifact, not the vendor set; copying it here
        # would be dead work and would make the vendor set's copy mandatory.
        if source in (None, "super", "vbmeta_system.img"):
            continue
        src = vendor / source
        if not src.is_file():
            raise SystemExit(f"vendor set is missing {source} (needed for the GPT layout)")
        dst = overlay / source
        # Always overwrite: a rebuilt image of the same size would otherwise leave a stale copy
        # in an overlay that persists across runs, and the disk would carry the wrong partition.
        shutil.copyfile(src, dst)
    print(f"overlay ready at {overlay}")
    return overlay


def write_vbmeta(overlay: Path, vbmeta: Path) -> None:
    """Swap the re-signed vbmeta into the overlay the GPT builder reads."""
    data = vbmeta.read_bytes()
    if len(data) != 65536:
        raise SystemExit(
            f"{vbmeta} is {len(data)} bytes; the GPT slot is 65536 and a short file fails reads"
        )
    (overlay / "vbmeta_system.img").write_bytes(data)
    print(f"overlay vbmeta_system.img replaced ({len(data)} bytes)")


def build_disk(images: Path, super_raw: Path, out: Path) -> None:
    script = Path(__file__).resolve().parent.parent / "m0" / "build_gpt_disk.py"
    command = [
        sys.executable,
        str(script),
        "--images",
        str(images),
        "--super",
        str(super_raw),
        "--out",
        str(out),
        "--seed",
        "serapis-agent",
    ]
    print("running:", " ".join(command))
    completed = subprocess.run(command, check=False)
    if completed.returncode != 0:
        raise SystemExit(f"build_gpt_disk.py failed with exit {completed.returncode}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifacts", type=Path, required=True,
                        help="directory holding system_new.img, vbmeta_system.img, artifacts.json")
    parser.add_argument("--vendor", type=Path, required=True,
                        help="extracted image directory (boot.img, vendor_boot.img, super.img, ...)")
    parser.add_argument("--work", type=Path, required=True,
                        help="scratch directory for super.raw; must be outside the repository")
    parser.add_argument("--out", type=Path, required=True,
                        help="where to write gpt-agent.raw; must be outside the repository")
    args = parser.parse_args()

    repo = Path(__file__).resolve().parent.parent.parent
    for label, path in (("--work", args.work), ("--out", args.out)):
        if path.resolve().is_relative_to(repo):
            raise SystemExit(
                f"{label} must be outside the repository ({repo}); picking it there would commit "
                "a multi-GiB artifact by accident"
            )

    manifest = load_manifest(args.artifacts)

    refuse_in_place(args.vendor, args.work, args.out)
    refuse_out_collision(args.work, args.out, args.artifacts)
    verify(args.artifacts, manifest)

    args.work.mkdir(parents=True, exist_ok=True)
    super_raw = args.work / "super.raw"
    source = super_image_path(args.vendor)
    verify_input(manifest, source)
    # `refuse_in_place` already rejects `--work` inside `--vendor`, so the source can never be
    # the scratch file here; the copy below is always a real copy.
    if expand_super.is_sparse(source):
        size = expand_super.expand(source, super_raw)
        print(f"expanded {source.name} -> {super_raw.name} ({size} bytes)")
    else:
        expand_super.copy_raw(source, super_raw)
        print(f"copied {source.name} -> {super_raw.name}")

    offset, size = system_a_extent(super_raw)
    # `.get(...) or {}` also covers an explicit `null`, which an older or hand-edited manifest
    # can carry; `.get(k, {})` alone would then raise AttributeError on the next lookup.
    recorded = (manifest.get("determinism") or {}).get("partition") or {}
    if recorded.get("offset_sector") not in (None, ""):
        try:
            expected = int(recorded["offset_sector"])
        except (TypeError, ValueError):
            raise SystemExit(
                f"determinism.partition.offset_sector is not an integer: "
                f"{recorded['offset_sector']!r}"
            )
        if expected != offset // SECTOR:
            raise SystemExit(
                f"system_a moved: metadata says sector {offset // SECTOR}, the Linux build "
                f"recorded {expected}; the artifact was built from a different image set"
            )

    write_system_partition(
        super_raw, args.artifacts / "system_new.img", offset, size, "system_a"
    )
    if PRODUCT_ARTIFACT_NAME in (manifest.get("artifacts") or {}):
        product_offset, product_size = partition_extent(super_raw, PRODUCT_PARTITION)
        recorded_product = (manifest.get("determinism") or {}).get("product") or {}
        if recorded_product.get("offset_sector") not in (None, ""):
            try:
                expected_product = int(recorded_product["offset_sector"])
            except (TypeError, ValueError):
                raise SystemExit(
                    "determinism.product.offset_sector is not an integer: "
                    f"{recorded_product['offset_sector']!r}"
                )
            if expected_product != product_offset // SECTOR:
                raise SystemExit(
                    f"{PRODUCT_PARTITION} moved: metadata says sector "
                    f"{product_offset // SECTOR}, the Linux build recorded {expected_product}; "
                    "the artifact was built from a different image set"
                )
        write_system_partition(
            super_raw,
            args.artifacts / PRODUCT_ARTIFACT_NAME,
            product_offset,
            product_size,
            PRODUCT_PARTITION,
        )
    overlay = make_overlay(args.vendor, args.work)
    write_vbmeta(overlay, args.artifacts / "vbmeta_system.img")
    build_disk(overlay, super_raw, args.out)

    print(f"wrote {args.out} ({args.out.stat().st_size} bytes)")
    print(f"sha256 {sha256(args.out)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
