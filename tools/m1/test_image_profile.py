"""Guard rails for the declarative desktop image profile and its applier.

Standard library only and platform-neutral: no VM boot, no image writes, and no dependency on a
Linux filesystem. Run from the repository root:

    python -m unittest tools.m1.test_image_profile
"""

import copy
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import image_profile  # noqa: E402

PROFILE_PATH = HERE / "desktop-profile.json"

REQUIRED_DENY_PACKAGES = {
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
}

REQUIRED_DENY_PATHS = {
    "system_root/system/priv-app/SerapisAgent",
    "system_root/system/etc/init/serapis-hvc.rc",
    "system_root/system/etc/permissions/privapp-permissions-serapis.xml",
    "product_root/overlay/SerapisDesktopMode",
}


def load_profile():
    return json.loads(PROFILE_PATH.read_text(encoding="utf-8"))


def temp_tree(root, relative):
    target = root / Path(relative)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("fixture\n", encoding="utf-8")
    return target


class RequiredDesktopProfile(unittest.TestCase):
    def setUp(self):
        self.profile = load_profile()

    def test_required_deny_packages_and_paths_are_present(self):
        self.assertTrue(REQUIRED_DENY_PACKAGES <= set(self.profile["deny_packages"]))
        self.assertTrue(REQUIRED_DENY_PATHS <= set(self.profile["deny_paths"]))
        self.assertIn("com.android.bluetooth", self.profile["deny_packages"])

    def test_the_initial_profile_is_conservative(self):
        expected_removals = {
            "com.android.bips": ["system_root/system/priv-app/BuiltInPrintService"],
            "com.android.dreams.basic": ["system_root/system/app/BasicDreams"],
            "com.android.dreams.phototable": ["product_root/app/PhotoTable"],
            "com.android.printservice.recommendation": [
                "system_root/system/app/PrintRecommendationService"
            ],
            "com.android.printspooler": ["system_root/system/app/PrintSpooler"],
            "com.android.wallpaper.livepicker": [
                "system_root/system/priv-app/LiveWallpapersPicker"
            ],
            "com.android.wallpaperbackup": ["system_root/system/app/WallpaperBackup"],
        }
        actual_removals = {
            entry["package"]: entry["paths"] for entry in self.profile["remove"]
        }
        self.assertEqual(actual_removals, expected_removals)
        self.assertEqual(self.profile["remove_apex"], [])
        self.assertEqual(self.profile["tuning"]["properties"], {})
        self.assertIn("zram", self.profile["tuning"]["inspect_only"])
        self.assertIn("ro.lmk.*", self.profile["tuning"]["inspect_only"])

    def test_the_profile_itself_validates(self):
        image_profile.validate_profile(self.profile)

    def test_allow_list_never_collides_with_deny_packages(self):
        profile = copy.deepcopy(self.profile)
        profile["remove"] = [
            {
                "package": "com.android.settings",
                "paths": ["system_root/system/app/NotSettings"],
            }
        ]
        with self.assertRaises(image_profile.ProfileError):
            image_profile.validate_profile(profile)

    def test_allow_list_never_collides_with_deny_path_prefixes(self):
        for bad_path in (
            "system_root/system/priv-app/SerapisAgent",
            "system_root/system/priv-app/SerapisAgent/extra",
            "product_root/overlay/SerapisDesktopMode",
            "product_root/overlay/SerapisDesktopMode/extra",
            "product_root/overlay",
        ):
            profile = copy.deepcopy(self.profile)
            profile["remove"] = [
                {"package": "com.example.safe", "paths": [bad_path]}
            ]
            with self.subTest(bad_path=bad_path):
                with self.assertRaises(image_profile.ProfileError):
                    image_profile.validate_profile(profile)

    def test_valid_allow_entry_is_accepted(self):
        profile = copy.deepcopy(self.profile)
        profile["remove"] = [
            {
                "package": "com.example.demo",
                "paths": ["system_root/system/app/Demo"],
            }
        ]
        image_profile.validate_profile(profile)

    def test_remove_paths_are_strictly_relative_inside_partition_roots(self):
        for bad_path in (
            "/system_root/system/app/Demo",
            "system_root/../evil",
            "..",
            "system_root",
            "product_root",
            "other_root/system/app/Demo",
            "system_root\\system\\app\\Demo",
            "system_root//system/app/Demo",
            "system_root/system/app/Demo/",
            "C:/system_root/system/app/Demo",
        ):
            profile = copy.deepcopy(self.profile)
            profile["remove"] = [
                {"package": "com.example.demo", "paths": [bad_path]}
            ]
            with self.subTest(bad_path=bad_path):
                with self.assertRaises(image_profile.ProfileError):
                    image_profile.validate_profile(profile)

    def test_duplicate_or_empty_allow_entries_are_rejected(self):
        bad_entries = [
            [{"package": "", "paths": ["system_root/system/app/Demo"]}],
            [{"package": "com.example.demo", "paths": []}],
            [
                {"package": "com.example.demo", "paths": ["system_root/system/app/Demo"]},
                {"package": "com.example.demo", "paths": ["system_root/system/app/Other"]},
            ],
            [
                {"package": "com.example.demo", "paths": ["system_root/system/app/Demo"]},
                {"package": "com.example.other", "paths": ["system_root/system/app/Demo"]},
            ],
        ]
        for entries in bad_entries:
            profile = copy.deepcopy(self.profile)
            profile["remove"] = entries
            with self.subTest(entries=entries):
                with self.assertRaises(image_profile.ProfileError):
                    image_profile.validate_profile(profile)

        profile = copy.deepcopy(self.profile)
        profile["remove"] = [
            {"package": "com.example.demo", "paths": ["system_root/system/app/Demo"]}
        ]
        profile["remove_apex"] = [
            {"package": "com.example.demo", "paths": ["system_root/system/apex/Demo"]}
        ]
        with self.assertRaises(image_profile.ProfileError):
            image_profile.validate_profile(profile)

    def test_tuning_properties_are_allowlisted_and_well_formed(self):
        for key, value in (
            ("persist.sys.debug", "1"),
            ("debug.sf.nobootanimation", "true"),
            ("debug.sf.nobootanimation", "1\nro.evil=1"),
            ("debug.sf.nobootanimation", ""),
        ):
            profile = copy.deepcopy(self.profile)
            profile["tuning"]["properties"] = {key: value}
            with self.subTest(key=key, value=value):
                with self.assertRaises(image_profile.ProfileError):
                    image_profile.validate_profile(profile)

        profile = copy.deepcopy(self.profile)
        profile["tuning"]["inspect_only"] = ["unexpected"]
        with self.assertRaises(image_profile.ProfileError):
            image_profile.validate_profile(profile)


class ApplyProfile(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="serapis-image-profile-"))
        self.system_root = self.root / "system_root"
        self.product_root = self.root / "product_root"
        self.system_root.mkdir()
        self.product_root.mkdir()
        self.profile = copy.deepcopy(load_profile())
        self.profile["remove"] = [
            {
                "package": "com.example.demo",
                "paths": [
                    "system_root/system/app/Demo",
                    "product_root/app/ProductDemo",
                    "system_root/system/app/Missing",
                ],
            }
        ]
        temp_tree(self.system_root, "system/app/Demo/AndroidManifest.xml")
        temp_tree(self.product_root, "app/ProductDemo/AndroidManifest.xml")
        temp_tree(self.system_root, "system/app/Keep/Keep.apk")
        temp_tree(
            self.system_root,
            "system/priv-app/SerapisAgent/serapis-agent.apk",
        )
        temp_tree(
            self.product_root,
            "overlay/SerapisDesktopMode/SerapisDesktopMode.apk",
        )
        (self.system_root / "system" / "build.prop").write_text(
            "ro.product.name=serapis\n", encoding="utf-8", newline="\n"
        )

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def test_apply_removes_only_listed_paths_and_preserves_deny_paths(self):
        report = image_profile.apply_profile(
            self.profile, self.system_root, self.product_root
        )
        self.assertEqual(report["removed"], [
            "product_root/app/ProductDemo",
            "system_root/system/app/Demo",
        ])
        self.assertEqual(report["missing"], ["system_root/system/app/Missing"])
        self.assertEqual(report["skipped"], [])
        self.assertFalse((self.system_root / "system/app/Demo").exists())
        self.assertFalse((self.product_root / "app/ProductDemo").exists())
        self.assertTrue((self.system_root / "system/app/Keep/Keep.apk").is_file())
        self.assertTrue(
            (self.system_root / "system/priv-app/SerapisAgent/serapis-agent.apk").is_file()
        )
        self.assertTrue(
            (
                self.product_root
                / "overlay/SerapisDesktopMode/SerapisDesktopMode.apk"
            ).is_file()
        )

    def test_apply_is_deterministic_and_updates_tuning_properties(self):
        self.profile["tuning"]["properties"] = {"debug.sf.nobootanimation": "1"}
        first = image_profile.apply_profile(
            self.profile, self.system_root, self.product_root
        )
        second = image_profile.apply_profile(
            self.profile, self.system_root, self.product_root
        )
        self.assertEqual(second["removed"], [])
        self.assertEqual(second["missing"], sorted([
            "product_root/app/ProductDemo",
            "system_root/system/app/Demo",
            "system_root/system/app/Missing",
        ]))
        build_prop = (self.system_root / "system" / "build.prop").read_text(
            encoding="utf-8"
        )
        self.assertIn("debug.sf.nobootanimation=1", build_prop.splitlines())

    def test_apply_skips_symlink_targets_without_deleting_outside(self):
        outside = temp_tree(self.root, "outside/keep.txt")
        link_path = self.system_root / "system" / "app" / "SymlinkDemo"
        link_path.mkdir(parents=True)
        self.assertTrue(outside.is_file())
        profile = copy.deepcopy(self.profile)
        profile["remove"] = [
            {
                "package": "com.example.symlink",
                "paths": ["system_root/system/app/SymlinkDemo"],
            }
        ]
        with mock.patch.object(
            image_profile,
            "path_contains_symlink",
            side_effect=lambda root, parts: "SymlinkDemo" in parts,
        ):
            report = image_profile.apply_profile(
                profile, self.system_root, self.product_root
            )
        self.assertTrue(outside.is_file())
        self.assertTrue(link_path.exists())
        self.assertEqual(report["removed"], [])
        self.assertTrue(report["skipped"])
        self.assertTrue(any(item["path"].endswith("SymlinkDemo") for item in report["skipped"]))
        self.assertNotIn("system_root/system/app/SymlinkDemo", report["removed"])


if __name__ == "__main__":
    unittest.main()
