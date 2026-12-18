"""Tests for tools/m1/assemble-agent-disk.py. Standard library only.

The safety net of the two-half procedure lives here: a hash mismatch, a missing artifact, or a
partition that moved must all stop the run before anything is written.

Run with:  python -m unittest discover -s tools/m1 -p "test_*.py"
"""

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

# The module name is importable, so `unittest discover -s tools/m1` finds these tests.
import assemble_agent_disk as assemble  # noqa: E402


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class VerifyTests(unittest.TestCase):
    def test_a_matching_artifact_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            payload = b"system"
            vbmeta = b"vb"
            (root / "system_new.img").write_bytes(payload)
            (root / "vbmeta_system.img").write_bytes(vbmeta)
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": len(payload), "sha256": digest(payload)},
                    "vbmeta_system.img": {"bytes": len(vbmeta), "sha256": digest(vbmeta)},
                }
            }
            assemble.verify(root, manifest)  # must not raise

    def test_a_wrong_hash_stops_the_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "system_new.img").write_bytes(b"tampered")
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": 8, "sha256": digest(b"system")}
                }
            }
            with self.assertRaises(SystemExit):
                assemble.verify(root, manifest)

    def test_a_missing_artifact_stops_the_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": 1, "sha256": "00"},
                    "vbmeta_system.img": {"bytes": 1, "sha256": "00"},
                }
            }
            with self.assertRaises(SystemExit):
                assemble.verify(Path(tmp), manifest)

    def test_an_incomplete_manifest_is_rejected_before_any_expansion(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            payload = b"system"
            (root / "system_new.img").write_bytes(payload)
            # vbmeta_system.img is simply absent from the manifest; without the fixed required
            # list the run would expand super.raw and then die with a FileNotFoundError.
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": len(payload), "sha256": digest(payload)}
                }
            }
            with self.assertRaises(SystemExit) as raised:
                assemble.verify(root, manifest)
            self.assertIn("vbmeta_system.img", str(raised.exception))

    def test_a_manifest_without_an_artifacts_key_is_a_clean_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(SystemExit):
                assemble.verify(Path(tmp), {})

    def test_a_malformed_artifact_entry_is_a_clean_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "system_new.img").write_bytes(b"system")
            (root / "vbmeta_system.img").write_bytes(b"vb")
            # A truncated manifest entry: missing the sha256 must not raise KeyError.
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": 6},
                    "vbmeta_system.img": {"bytes": 2, "sha256": "00"},
                }
            }
            with self.assertRaises(SystemExit) as raised:
                assemble.verify(root, manifest)
            self.assertIn("corrupt", str(raised.exception))

    def test_a_listed_product_artifact_must_match_its_hash(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            system = b"system"
            vbmeta = b"vb"
            product = b"product"
            (root / "system_new.img").write_bytes(system)
            (root / "vbmeta_system.img").write_bytes(vbmeta)
            (root / "product_new.img").write_bytes(product)
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": len(system), "sha256": digest(system)},
                    "vbmeta_system.img": {"bytes": len(vbmeta), "sha256": digest(vbmeta)},
                    "product_new.img": {"bytes": len(product), "sha256": digest(product)},
                }
            }
            assemble.verify(root, manifest)  # must not raise

            manifest["artifacts"]["product_new.img"]["sha256"] = digest(b"other")
            with self.assertRaises(SystemExit):
                assemble.verify(root, manifest)

    def test_a_listed_product_artifact_that_is_missing_stops_the_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "system_new.img").write_bytes(b"system")
            (root / "vbmeta_system.img").write_bytes(b"vb")
            manifest = {
                "artifacts": {
                    "system_new.img": {"bytes": 6, "sha256": digest(b"system")},
                    "vbmeta_system.img": {"bytes": 2, "sha256": digest(b"vb")},
                    "product_new.img": {"bytes": 7, "sha256": "00"},
                }
            }
            with self.assertRaises(SystemExit):
                assemble.verify(root, manifest)


class LoadManifestTests(unittest.TestCase):
    def test_a_valid_manifest_is_returned(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "artifacts.json").write_text('{"artifacts": {}}', encoding="utf-8")
            self.assertEqual(assemble.load_manifest(root), {"artifacts": {}})

    def test_a_missing_manifest_is_a_clean_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(SystemExit) as raised:
                assemble.load_manifest(Path(tmp))
            self.assertIn("no manifest", str(raised.exception))

    def test_truncated_json_is_a_clean_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "artifacts.json").write_text('{"artifacts": ', encoding="utf-8")
            with self.assertRaises(SystemExit) as raised:
                assemble.load_manifest(root)
            self.assertIn("not valid JSON", str(raised.exception))

    def test_a_json_array_is_rejected_as_corrupt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            # Valid JSON but not an object: `verify` would later die on `.get`.
            (root / "artifacts.json").write_text("[]", encoding="utf-8")
            with self.assertRaises(SystemExit) as raised:
                assemble.load_manifest(root)
            self.assertIn("not an object", str(raised.exception))


class InputTests(unittest.TestCase):
    def test_the_vendor_super_must_match_the_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            super_img = root / "super.img"
            super_img.write_bytes(b"stock")
            manifest = {
                "inputs": {"super.img": {"bytes": 5, "sha256": digest(b"stock")}}
            }
            assemble.verify_input(manifest, super_img)

            manifest["inputs"]["super.img"]["sha256"] = digest(b"other")
            with self.assertRaises(SystemExit):
                assemble.verify_input(manifest, super_img)

    def test_a_vendor_super_raw_is_not_hashed_and_says_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sparse = root / "super.img"
            sparse.write_bytes(b"stock")
            raw = root / "super.raw"
            raw.write_bytes(b"expanded")
            manifest = {
                "inputs": {"super.img": {"bytes": 5, "sha256": digest(b"stock")}}
            }
            # The raw file has no recorded hash; the function must warn, not hash-compare.
            assemble.verify_input(manifest, raw)

    def test_a_manifest_without_inputs_warns_instead_of_failing(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "super.img"
            path.write_bytes(b"x")
            assemble.verify_input({}, path)  # must not raise

    def test_work_inside_the_vendor_set_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vendor = root / "cf-img"
            vendor.mkdir()
            with self.assertRaises(SystemExit):
                assemble.refuse_in_place(vendor, vendor / "work", root / "out")
            assemble.refuse_in_place(vendor, root / "work", root / "out")


class OutCollisionTests(unittest.TestCase):
    def test_out_named_super_raw_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "work"
            work.mkdir()
            with self.assertRaises(SystemExit):
                assemble.refuse_out_collision(work, work / "super.raw")
            with self.assertRaises(SystemExit):
                # A relative path that resolves to the same file is caught too.
                assemble.refuse_out_collision(work, work / "." / "super.raw")

    def test_a_normal_out_path_is_allowed(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "work"
            work.mkdir()
            # `gpt-agent.raw` sits beside super.raw, which is the documented layout.
            assemble.refuse_out_collision(work, work / "gpt-agent.raw")

    def test_out_inside_the_artifacts_or_overlay_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            work = root / "work"
            artifacts = root / "artifacts"
            (work / "overlay").mkdir(parents=True)
            artifacts.mkdir()
            # Truncating a just-verified artifact, or a GPT source in the overlay, destroys it.
            with self.assertRaises(SystemExit):
                assemble.refuse_out_collision(
                    work, artifacts / "system_new.img", artifacts
                )
            with self.assertRaises(SystemExit):
                assemble.refuse_out_collision(
                    work, work / "overlay" / "vbmeta_system.img", artifacts
                )


class SuperImageTests(unittest.TestCase):
    def test_the_hashable_super_img_wins_and_raw_is_the_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(SystemExit):
                assemble.super_image_path(root)
            # A leftover super.raw must not shadow the file the manifest can hash.
            (root / "super.raw").write_bytes(b"r")
            self.assertEqual(assemble.super_image_path(root).name, "super.raw")
            (root / "super.img").write_bytes(b"s")
            self.assertEqual(assemble.super_image_path(root).name, "super.img")


class WriteSystemTests(unittest.TestCase):
    def test_a_size_mismatch_is_rejected_before_writing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            raw = root / "super.raw"
            raw.write_bytes(b"\0" * 8192)
            image = root / "system_new.img"
            image.write_bytes(b"short")
            with self.assertRaises(SystemExit):
                assemble.write_system_partition(raw, image, 4096, 8192)

    def test_an_exact_fit_is_written_at_the_offset(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            raw = root / "super.raw"
            raw.write_bytes(b"\0" * 8192)
            image = root / "system_new.img"
            image.write_bytes(b"A" * 4096)
            assemble.write_system_partition(raw, image, 4096, 4096)
            data = raw.read_bytes()
            self.assertEqual(data[4096:8192], b"A" * 4096)
            self.assertEqual(data[:4096], b"\0" * 4096)

    def test_a_truncated_super_error_names_the_partition(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            raw = root / "super.raw"
            raw.write_bytes(b"\0" * 8192)
            image = root / "product_new.img"
            image.write_bytes(b"A" * 4096)
            with self.assertRaises(SystemExit) as raised:
                assemble.write_system_partition(raw, image, 6144, 4096, "product_a")
            self.assertIn("product_a needs", str(raised.exception))


def write_minimal_super(path: Path, partitions: dict[str, tuple[int, int]]) -> None:
    """Write a tiny LP super image with one linear extent per named partition."""
    import struct

    data = bytearray(1 << 20)
    reserved = 4096
    metadata_max = 65536
    base = reserved + 4096 * 2
    struct.pack_into("<II", data, reserved, 0x616C4467, 52)
    struct.pack_into("<III", data, reserved + 40, metadata_max, 3, 4096)
    struct.pack_into("<IHHI", data, base, 0x414C5030, 10, 2, 256)
    struct.pack_into("<I", data, base + 44, 88)
    tables_base = base + 256
    names = list(partitions.items())
    struct.pack_into("<III", data, base + 80, 0, len(names), 64)
    ext_off = 64 * len(names)
    struct.pack_into("<III", data, base + 92, ext_off, len(names), 24)
    for index, (name, (sector, sectors)) in enumerate(names):
        entry = tables_base + index * 64
        encoded = name.encode("ascii")
        data[entry:entry + len(encoded)] = encoded
        struct.pack_into("<IIII", data, entry + 36, 1, index, 1, 0)
        extent = tables_base + ext_off + index * 24
        struct.pack_into("<QIQI", data, extent, sectors, 0, sector, 0)
    path.write_bytes(bytes(data))


class PartitionExtentTests(unittest.TestCase):
    def test_partition_extent_reads_one_linear_extent(self):
        with tempfile.TemporaryDirectory() as tmp:
            raw = Path(tmp) / "super.raw"
            write_minimal_super(raw, {"product_a": (16, 8), "system_a": (32, 16)})
            self.assertEqual(assemble.partition_extent(raw, "product_a"), (16 * 512, 8 * 512))
            self.assertEqual(assemble.partition_extent(raw, "system_a"), (32 * 512, 16 * 512))

    def test_a_missing_partition_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            raw = Path(tmp) / "super.raw"
            write_minimal_super(raw, {"system_a": (32, 16)})
            with self.assertRaises(SystemExit) as raised:
                assemble.partition_extent(raw, "product_a")
            self.assertIn("product_a", str(raised.exception))


class VbmetaTests(unittest.TestCase):
    def test_a_short_or_long_vbmeta_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vbmeta = root / "vbmeta_system.img"
            vbmeta.write_bytes(b"x" * 1024)
            with self.assertRaises(SystemExit):
                assemble.write_vbmeta(root, vbmeta)

    def test_a_full_slot_is_written_into_the_overlay(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vbmeta = root / "vbmeta_system.img"
            vbmeta.write_bytes(b"V" * 65536)
            assemble.write_vbmeta(root, vbmeta)
            self.assertEqual((root / "vbmeta_system.img").stat().st_size, 65536)


if __name__ == "__main__":
    unittest.main()
