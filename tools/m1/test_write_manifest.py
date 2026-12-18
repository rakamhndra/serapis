"""Provenance tests for tools/m1/write_manifest.py. Standard library only."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import write_manifest  # noqa: E402


class ProvenanceTests(unittest.TestCase):
    def test_kernel_version_prefers_the_cached_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            vendor = Path(tmp)
            (vendor / "kernel_version.txt").write_text(
                "Linux version 6.12.74-android16-6-test\n", encoding="utf-8"
            )
            self.assertEqual(
                write_manifest.kernel_version(vendor),
                "Linux version 6.12.74-android16-6-test",
            )

    def test_kernel_version_reads_a_raw_banner(self):
        with tempfile.TemporaryDirectory() as tmp:
            vendor = Path(tmp)
            (vendor / "kernel.bin").write_bytes(
                b"\0" * 128 + b"Linux version 6.12.74-test (kleaf) #1\n" + b"\0" * 64
            )
            self.assertEqual(
                write_manifest.kernel_version(vendor),
                "Linux version 6.12.74-test (kleaf) #1",
            )

    def test_kernel_version_is_none_without_a_banner(self):
        with tempfile.TemporaryDirectory() as tmp:
            vendor = Path(tmp)
            (vendor / "boot.img").write_bytes(b"ANDROID!" + b"\0" * 256)
            self.assertIsNone(write_manifest.kernel_version(vendor))

    def test_flags_win_over_the_vendor_metadata(self):
        with tempfile.TemporaryDirectory() as tmp:
            vendor = Path(tmp)
            (vendor / "android-info.txt").write_text(
                "build_id=from-info\nbranch=aosp-from-info\n", encoding="utf-8"
            )
            (vendor / "kernel_version.txt").write_text("Linux version 9\n", encoding="utf-8")
            facts = write_manifest.build_facts(vendor, "flag-id", "flag-branch", None)
            self.assertEqual(facts["build_id"], "flag-id")
            self.assertEqual(facts["ci_branch"], "flag-branch")
            self.assertEqual(facts["kernel_version"], "Linux version 9")

    def test_the_vendor_metadata_fills_the_gaps(self):
        with tempfile.TemporaryDirectory() as tmp:
            vendor = Path(tmp)
            (vendor / "android-info.txt").write_text(
                "build_number=16968706\nbranch=aosp-android-latest-release\n", encoding="utf-8"
            )
            facts = write_manifest.build_facts(vendor, None, None, None)
            self.assertEqual(facts["build_id"], "16968706")
            self.assertEqual(facts["ci_branch"], "aosp-android-latest-release")
            self.assertIsNone(facts["kernel_version"])

    def test_the_manifest_carries_the_provenance(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            (vendor / "super.img").write_bytes(b"super")
            (vendor / "kernel_version.txt").write_text("Linux version 6.12.74-test\n")
            for name in write_manifest.ARTIFACTS:
                (out / name).write_bytes(name.encode())

            manifest_path = out / "artifacts.json"
            sys.argv = [
                "write_manifest.py",
                "--out", str(manifest_path),
                "--vendor", str(vendor),
                "--out-dir", str(out),
                "--build-id", "16968706",
                "--ci-branch", "aosp-android-latest-release",
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            source = manifest["guest_source"]
            self.assertEqual(source["build_id"], "16968706")
            self.assertEqual(source["ci_branch"], "aosp-android-latest-release")
            self.assertEqual(source["kernel_version"], "Linux version 6.12.74-test")
            self.assertEqual(source["android_info"], {})

    def test_the_manifest_records_the_overlay_apk_when_given(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            (vendor / "super.img").write_bytes(b"super")
            for name in write_manifest.ARTIFACTS:
                (out / name).write_bytes(name.encode())
            overlay = root / "SerapisDesktopMode.apk"
            overlay.write_bytes(b"overlay-apk")

            manifest_path = out / "artifacts.json"
            sys.argv = [
                "write_manifest.py",
                "--out", str(manifest_path),
                "--vendor", str(vendor),
                "--out-dir", str(out),
                "--overlay-apk", str(overlay),
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            recorded = manifest["agent_payload"]["desktop_mode_overlay"]
            self.assertEqual(recorded["path"], "SerapisDesktopMode.apk")
            self.assertEqual(recorded["bytes"], len(b"overlay-apk"))
            self.assertEqual(len(recorded["sha256"]), 64)

    def test_the_manifest_omits_the_overlay_apk_when_not_given(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            (vendor / "super.img").write_bytes(b"super")
            for name in write_manifest.ARTIFACTS:
                (out / name).write_bytes(name.encode())

            manifest_path = out / "artifacts.json"
            sys.argv = [
                "write_manifest.py",
                "--out", str(manifest_path),
                "--vendor", str(vendor),
                "--out-dir", str(out),
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            self.assertNotIn("desktop_mode_overlay", manifest["agent_payload"])
            self.assertNotIn("product_new.img", manifest["artifacts"])
            self.assertNotIn("product", manifest["determinism"])

    def test_the_manifest_records_the_product_image_and_geometry(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            (vendor / "super.img").write_bytes(b"super")
            for name in write_manifest.ARTIFACTS:
                (out / name).write_bytes(name.encode())
            product = out / "product_new.img"
            product.write_bytes(b"product-image")

            manifest_path = out / "artifacts.json"
            sys.argv = [
                "write_manifest.py",
                "--out", str(manifest_path),
                "--vendor", str(vendor),
                "--out-dir", str(out),
                "--product-image", str(product),
                "--product-size", "292118528",
                "--product-offset", "2048",
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            recorded = manifest["artifacts"]["product_new.img"]
            self.assertEqual(recorded["bytes"], len(b"product-image"))
            self.assertEqual(len(recorded["sha256"]), 64)
            self.assertEqual(
                manifest["determinism"]["product"],
                {"size_bytes": "292118528", "offset_sector": "2048"},
            )


if __name__ == "__main__":
    unittest.main()
