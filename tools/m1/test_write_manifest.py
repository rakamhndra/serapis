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
                "--source-origin", "local-user-supplied",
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
                "--source-origin", "local-user-supplied",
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
                "--source-origin", "local-user-supplied",
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            self.assertNotIn("desktop_mode_overlay", manifest["agent_payload"])
            self.assertNotIn("product_new.img", manifest["artifacts"])
            self.assertNotIn("product", manifest["determinism"])

    def test_provenance_origin_controls_distribution_eligibility(self):
        cases = [
            (
                ["--source-origin", "self-built-aosp",
                 "--aosp-tag", "android-17.0.0_r1",
                 "--build-recipe", "tools/release/build-aosp.sh@abc123"],
                True,
            ),
            (
                ["--source-origin", "aosp-ci-mirror",
                 "--build-id", "16968706",
                 "--aosp-target", "aosp_x86_64-trunk_staging-userdebug",
                 "--upstream-url", "https://ci.android.com/builds/submitted/16968706/latest/super.img",
                 "--kernel-source", "https://android.googlesource.com/kernel/common/+/android16-6.12"],
                True,
            ),
            (
                ["--source-origin", "aosp-ci-mirror",
                 "--build-id", "16968706"],
                False,
            ),
            (
                ["--source-origin", "aosp-ci-mirror",
                 "--build-id", "16968706",
                 "--aosp-target", "aosp_x86_64-trunk_staging-userdebug",
                 "--upstream-url", "http://ci.android.com/builds/submitted/16968706/latest/super.img",
                 "--kernel-source", "https://android.googlesource.com/kernel/common/+/android16-6.12"],
                False,
            ),
            (
                ["--source-origin", "aosp-ci-mirror",
                 "--build-id", "16968706",
                 "--aosp-target", "aosp_x86_64-trunk_staging-userdebug",
                 "--upstream-url", "https://ci.android.com/builds/submitted/16968706/latest/super.img",
                 "--kernel-source", "http://android.googlesource.com/kernel/common"],
                False,
            ),
            (["--source-origin", "local-user-supplied"], False),
            (["--source-origin", "aosp-ci-development-only"], False),
        ]
        for extra, eligible in cases:
            with self.subTest(extra=extra), tempfile.TemporaryDirectory() as tmp:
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
                    *extra,
                ]
                self.assertEqual(write_manifest.main(), 0)
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                self.assertEqual(manifest["provenance"]["source_origin"], extra[1])
                self.assertEqual(manifest["provenance"]["distribution_eligible"], eligible)

    def test_self_built_origin_requires_tag_and_recipe(self):
        for extra in (
            ["--source-origin", "self-built-aosp"],
            ["--source-origin", "self-built-aosp", "--aosp-tag", "android-17.0.0_r1"],
        ):
            with self.subTest(extra=extra), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                out = root / "out"
                vendor = root / "vendor"
                out.mkdir()
                vendor.mkdir()
                (vendor / "super.img").write_bytes(b"super")
                for name in write_manifest.ARTIFACTS:
                    (out / name).write_bytes(name.encode())
                sys.argv = [
                    "write_manifest.py",
                    "--out", str(out / "artifacts.json"),
                    "--vendor", str(vendor),
                    "--out-dir", str(out),
                    *extra,
                ]
                with self.assertRaises(SystemExit):
                    write_manifest.main()

    def test_aosp_ci_mirror_requires_explicit_numeric_build_id(self):
        for extra in (
            ["--source-origin", "aosp-ci-mirror"],
            ["--source-origin", "aosp-ci-mirror", "--build-id", "build-abc"],
        ):
            with self.subTest(extra=extra), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                out = root / "out"
                vendor = root / "vendor"
                out.mkdir()
                vendor.mkdir()
                (vendor / "super.img").write_bytes(b"super")
                for name in write_manifest.ARTIFACTS:
                    (out / name).write_bytes(name.encode())
                sys.argv = [
                    "write_manifest.py",
                    "--out", str(out / "artifacts.json"),
                    "--vendor", str(vendor),
                    "--out-dir", str(out),
                    *extra,
                ]
                with self.assertRaises(SystemExit):
                    write_manifest.main()

    def test_aosp_ci_mirror_provenance_fields_are_recorded(self):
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
                "--source-origin", "aosp-ci-mirror",
                "--build-id", "16968706",
                "--ci-branch", "aosp-android-latest-release",
                "--aosp-target", "aosp_x86_64-trunk_staging-userdebug",
                "--upstream-url", "https://ci.android.com/builds/submitted/16968706/latest/super.img",
                "--kernel-source", "https://android.googlesource.com/kernel/common/+/android16-6.12",
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            provenance = manifest["provenance"]
            self.assertEqual(provenance["source_origin"], "aosp-ci-mirror")
            self.assertEqual(provenance["aosp_build_id"], "16968706")
            self.assertEqual(provenance["aosp_target"], "aosp_x86_64-trunk_staging-userdebug")
            self.assertEqual(
                provenance["upstream_url"],
                "https://ci.android.com/builds/submitted/16968706/latest/super.img",
            )
            self.assertEqual(
                provenance["kernel_source"],
                "https://android.googlesource.com/kernel/common/+/android16-6.12",
            )
            self.assertEqual(provenance["ci_branch"], "aosp-android-latest-release")
            self.assertTrue(provenance["distribution_eligible"])
            self.assertEqual(manifest["guest_source"]["build_id"], "16968706")

    def test_https_url_validation_requires_an_authority(self):
        self.assertTrue(write_manifest.is_https_url("https://example.invalid/image.zip"))
        self.assertFalse(write_manifest.is_https_url("http://example.invalid/image.zip"))
        self.assertFalse(write_manifest.is_https_url("https:///image.zip"))
        self.assertFalse(write_manifest.is_https_url("https://?x=1"))
        self.assertFalse(write_manifest.is_https_url("https://example.invalid/a b.zip"))
        self.assertFalse(write_manifest.is_https_url(None))

    def test_invalid_source_origin_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            (vendor / "super.img").write_bytes(b"super")
            for name in write_manifest.ARTIFACTS:
                (out / name).write_bytes(name.encode())
            sys.argv = [
                "write_manifest.py",
                "--out", str(out / "artifacts.json"),
                "--vendor", str(vendor),
                "--out-dir", str(out),
                "--source-origin", "google-ci-cuttlefish",
            ]
            with self.assertRaises(SystemExit):
                write_manifest.main()

    def test_manifest_records_profile_hash_removals_and_tuning(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            (vendor / "super.img").write_bytes(b"super")
            for name in write_manifest.ARTIFACTS:
                (out / name).write_bytes(name.encode())
            profile = HERE / "desktop-profile.json"
            report = root / "profile-report.json"
            report.write_text(
                json.dumps({
                    "removed": ["system_root/system/app/Demo"],
                    "missing": ["system_root/system/app/Missing"],
                    "skipped": [{"path": "system_root/system/app/Sym", "reason": "symlink"}],
                }),
                encoding="utf-8",
            )
            manifest_path = out / "artifacts.json"
            sys.argv = [
                "write_manifest.py",
                "--out", str(manifest_path),
                "--vendor", str(vendor),
                "--out-dir", str(out),
                "--source-origin", "local-user-supplied",
                "--profile", str(profile),
                "--profile-report", str(report),
                "--compression", "lz4hc,12",
                "--block-size", "4096",
                "--mtime", "0",
                "--uuid", "00000000-0000-0000-0000-000000000000",
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
            recorded = manifest["image_profile"]
            self.assertEqual(recorded["path"], "desktop-profile.json")
            self.assertEqual(recorded["bytes"], profile.stat().st_size)
            self.assertEqual(recorded["sha256"], write_manifest.sha256(profile))
            self.assertEqual(recorded["removed"], ["system_root/system/app/Demo"])
            self.assertEqual(recorded["missing"], ["system_root/system/app/Missing"])
            self.assertEqual(recorded["skipped"][0]["reason"], "symlink")
            self.assertEqual(
                recorded["tuning"]["properties"],
                {},
            )
            self.assertEqual(
                recorded["tuning"]["inspect_only"],
                ["zram", "ro.lmk.*"],
            )
            determinism = manifest["determinism"]["mkfs_erofs"]
            self.assertEqual(determinism["compression"], "lz4hc,12")
            self.assertEqual(
                determinism["environment"],
                {"LC_ALL": "C", "TZ": "UTC", "umask": "022"},
            )

    def test_profile_without_report_or_with_bad_report_is_rejected(self):
        for report_payload in (None, "not-json", "[]"):
            with self.subTest(report_payload=report_payload), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                out = root / "out"
                vendor = root / "vendor"
                out.mkdir()
                vendor.mkdir()
                (vendor / "super.img").write_bytes(b"super")
                for name in write_manifest.ARTIFACTS:
                    (out / name).write_bytes(name.encode())
                profile = HERE / "desktop-profile.json"
                args = [
                    "write_manifest.py",
                    "--out", str(out / "artifacts.json"),
                    "--vendor", str(vendor),
                    "--out-dir", str(out),
                    "--source-origin", "local-user-supplied",
                    "--profile", str(profile),
                ]
                if report_payload is not None:
                    report = root / "report.json"
                    report.write_text(report_payload, encoding="utf-8")
                    args += ["--profile-report", str(report)]
                sys.argv = args
                with self.assertRaises(SystemExit):
                    write_manifest.main()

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
                "--source-origin", "local-user-supplied",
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
