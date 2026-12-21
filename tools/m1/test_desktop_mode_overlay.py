"""Tests for the static desktop-mode RRO source and its injection into the guest image.

The overlay sets framework-res ``config_isDesktopModeSupported`` to true while the device
restriction property stays at its default. That makes ``SecondaryDisplayPolicy`` stop forcing
the mirror setting and keeps the internal displays out of the desktop-mode Shell path, which is
the freeform desk the phone image rejects.
Android 17 only scans the vendor, odm, oem, product and system_ext overlay folders, so the APK
is installed under the repacked ``product_a`` partition at /product/overlay.
See ``docs/evidence/2026-12-18-m3-window-bridge-desktop-policy.md``.

Standard library only, run from the repository root:
    python -m unittest tools.m1.test_desktop_mode_overlay
"""

import re
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
OVERLAY = HERE / "desktop-mode-overlay"
MANIFEST = OVERLAY / "AndroidManifest.xml"
BOOLS = OVERLAY / "res" / "values" / "bools.xml"
SCRIPT = HERE / "build-agent-image.sh"

PRODUCT_OVERLAY_DIR = "$WORK/product_root/overlay/SerapisDesktopMode"
PRODUCT_OVERLAY_APK = "$WORK/product_root/overlay/SerapisDesktopMode/SerapisDesktopMode.apk"


class OverlaySource(unittest.TestCase):
    def setUp(self):
        self.manifest = MANIFEST.read_text(encoding="utf-8")
        self.bools = BOOLS.read_text(encoding="utf-8")

    def test_the_manifest_targets_framework_as_a_static_overlay(self):
        self.assertRegex(self.manifest, r"<overlay\b[^>]*android:targetPackage=\"android\"")
        self.assertRegex(self.manifest, r"<overlay\b[^>]*android:isStatic=\"true\"")
        self.assertRegex(self.manifest, r"<overlay\b[^>]*android:priority=\"1\"")
        self.assertRegex(self.manifest, r"<manifest\b[^>]*package=\"[^\"]+\"")

    def test_the_application_has_no_code(self):
        self.assertRegex(self.manifest, r"<application\b[^>]*android:hasCode=\"false\"")

    def test_it_sets_only_the_desktop_mode_supported_bool(self):
        values = re.findall(r"<bool\s+name=\"([^\"]+)\">([^<]+)</bool>", self.bools)
        self.assertEqual(values, [("config_isDesktopModeSupported", "true")])

    def test_the_bool_comment_names_the_product_overlay_folder(self):
        self.assertIn("/product/overlay", self.bools)

    def test_the_overlay_files_have_no_tabs_or_crlf(self):
        for text in (self.manifest, self.bools):
            self.assertNotIn("\t", text)
            self.assertNotIn("\r", text)


class ProfileProtection(unittest.TestCase):
    def test_profile_denies_the_injected_overlay_and_agent_paths(self):
        import json

        profile = json.loads((HERE / "desktop-profile.json").read_text(encoding="utf-8"))
        for path in (
            PRODUCT_OVERLAY_DIR.replace("$WORK/", ""),
            "system_root/system/priv-app/SerapisAgent",
            "system_root/system/etc/init/serapis-hvc.rc",
            "system_root/system/etc/permissions/privapp-permissions-serapis.xml",
        ):
            self.assertIn(path, profile["deny_paths"])


class ScriptInjection(unittest.TestCase):
    def setUp(self):
        self.script = SCRIPT.read_text(encoding="utf-8")

    def test_the_script_accepts_an_optional_overlay_apk(self):
        self.assertIn("--overlay-apk)", self.script)
        self.assertIn('OVERLAY_APK=""', self.script)

    def test_the_overlay_is_installed_under_product_overlay_with_pinned_modes(self):
        self.assertIn('install -d -m 0755 "$WORK/product_root/overlay"', self.script)
        self.assertIn('install -d -m 0755 "%s"' % PRODUCT_OVERLAY_DIR, self.script)
        self.assertIn(
            'chmod 0755 "$WORK/product_root/overlay" "%s"' % PRODUCT_OVERLAY_DIR, self.script
        )
        self.assertIn(
            'install -D -m 0644 "$OVERLAY_APK" "%s"' % PRODUCT_OVERLAY_APK, self.script
        )
        self.assertNotIn("system_root/system/overlay", self.script)

    def test_product_a_is_extracted_and_validated(self):
        self.assertIn(
            'python3 "$LP_TOOL" "$WORK/super.raw" --extract product_a --out "$WORK/product_a.img"',
            self.script,
        )
        self.assertIn("product_a not found in the LP metadata", self.script)
        self.assertIn("product_a is not a single linear extent", self.script)
        self.assertIn('mount -o loop,ro "$WORK/product_a.img"', self.script)

    def test_product_is_repacked_deterministically_with_its_file_contexts(self):
        self.assertIn("product_file_contexts", self.script)
        expected = (
            'mkfs.erofs -b "$BLOCK_SIZE" -z "$COMPRESSION" \\\n'
            '    -T "$FIXED_MTIME" --all-time -U clear \\\n'
            '    --file-contexts="$PRODUCT_CONTEXTS" \\\n'
            '    "$OUT/product_new.img" "$WORK/product_root"'
        )
        self.assertIn(expected, self.script)

    def test_product_new_image_gets_a_hashtree_footer_in_vbmeta_system(self):
        self.assertIn("--partition_name product", self.script)
        self.assertIn('--partition_size "$PRODUCT_SIZE"', self.script)
        self.assertRegex(
            self.script,
            r"make_vbmeta_image[\s\S]*\$OUT/product_new\.img",
        )

    def test_the_verify_dir_stages_the_three_sibling_images(self):
        self.assertIn("verify", self.script)
        for name in ("vbmeta_system.img", "system.img", "product.img", "system_ext.img"):
            self.assertRegex(self.script, r"\$WORK/verify/%s" % re.escape(name))

    def test_the_manifest_records_the_product_image_and_geometry(self):
        self.assertIn("--product-image", self.script)
        self.assertIn("--product-size", self.script)
        self.assertIn("--product-offset", self.script)


if __name__ == "__main__":
    unittest.main()
