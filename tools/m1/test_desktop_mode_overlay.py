"""Tests for the static desktop-mode RRO source and its injection into the guest image.

The overlay sets framework-res ``config_isDesktopModeSupported`` to true while the device
restriction property stays at its default. That makes ``SecondaryDisplayPolicy`` stop forcing
the mirror setting and keeps the internal displays out of the desktop-mode Shell path, which is
the freeform desk the phone image rejects.
See ``docs/evidence/2026-12-18-m3-window-bridge-desktop-mode.md``.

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

OVERLAY_DIR = "system/overlay/SerapisDesktopMode"
OVERLAY_NAME = "SerapisDesktopMode.apk"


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

    def test_the_overlay_files_have_no_tabs_or_crlf(self):
        for text in (self.manifest, self.bools):
            self.assertNotIn("\t", text)
            self.assertNotIn("\r", text)


class ScriptInjection(unittest.TestCase):
    def setUp(self):
        self.script = SCRIPT.read_text(encoding="utf-8")

    def test_the_script_accepts_an_optional_overlay_apk(self):
        self.assertIn("--overlay-apk)", self.script)
        self.assertIn('OVERLAY_APK=""', self.script)

    def test_the_overlay_is_installed_under_system_overlay_with_pinned_modes(self):
        self.assertIn("install -d -m 0755", self.script)
        self.assertIn(OVERLAY_DIR, self.script)
        self.assertIn(OVERLAY_NAME, self.script)
        self.assertRegex(
            self.script,
            r"install -D -m 0644 \"\$OVERLAY_APK\" "
            r"\"\$WORK/system_root/system/overlay/SerapisDesktopMode/SerapisDesktopMode\.apk\"",
        )
        self.assertRegex(
            self.script,
            r"chmod 0755 \"\$WORK/system_root/system/overlay/SerapisDesktopMode\"",
        )

    def test_the_manifest_records_the_overlay_apk(self):
        self.assertIn("--overlay-apk", self.script)
        self.assertRegex(self.script, r"write_manifest\.py[\s\S]*OVERLAY")


if __name__ == "__main__":
    unittest.main()
