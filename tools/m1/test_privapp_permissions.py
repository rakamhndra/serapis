"""Guard rails for the privileged permission allowlist used by the agent image.

The agent requests ``WRITE_SECURE_SETTINGS`` and is installed as a privileged system app.
Without a matching ``privapp-permissions`` entry, ``system_server`` aborts at boot, so these
text checks keep the manifest, allowlist XML, agent application id and build script aligned.
"""

import re
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
ALLOWLIST = HERE / "privapp-permissions-serapis.xml"
SCRIPT = HERE / "build-agent-image.sh"
BUILD_GRADLE = REPO / "guest" / "agent" / "build.gradle.kts"
MANIFEST = REPO / "guest" / "agent" / "src" / "main" / "AndroidManifest.xml"
PERMISSION = "android.permission.WRITE_SECURE_SETTINGS"


class PrivappPermissionsTests(unittest.TestCase):
    def test_allowlist_package_matches_the_agent_application_id(self):
        match = re.search(r'applicationId\s*=\s*"([^"]+)"', BUILD_GRADLE.read_text(encoding="utf-8"))
        self.assertIsNotNone(match, "guest/agent/build.gradle.kts must declare applicationId")
        root = ET.parse(ALLOWLIST).getroot()
        packages = [node.attrib.get("package") for node in root.findall("privapp-permissions")]
        self.assertEqual(packages, [match.group(1)])

    def test_manifest_requests_the_allowlisted_permission(self):
        root = ET.parse(MANIFEST).getroot()
        android = "{http://schemas.android.com/apk/res/android}"
        permissions = [
            node.attrib.get(android + "name")
            for node in root.findall("uses-permission")
        ]
        self.assertIn(PERMISSION, permissions)
        allowlist = ET.parse(ALLOWLIST).getroot()
        listed = [
            node.attrib.get("name")
            for node in allowlist.findall("./privapp-permissions/permission")
        ]
        self.assertIn(PERMISSION, listed)

    def test_build_script_installs_the_allowlist_under_system_permissions(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertIn(
            'install -D -m 0644 "$REPO_ROOT/tools/m1/privapp-permissions-serapis.xml" \\\n'
            '    "$WORK/system_root/system/etc/permissions/privapp-permissions-serapis.xml"',
            text,
        )
        self.assertIn(
            '--privapp-allowlist "$REPO_ROOT/tools/m1/privapp-permissions-serapis.xml"',
            text,
        )


if __name__ == "__main__":
    unittest.main()
