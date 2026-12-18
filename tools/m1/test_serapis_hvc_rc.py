"""Guard rails for ``tools/m1/serapis-hvc.rc``: it must not flip desktop-mode device restrictions.

Setting ``persist.wm.debug.desktop_mode_enforce_device_restrictions`` to 0 before zygote makes
``SecondaryDisplayPolicy`` stop forcing the built-in display mirror, and display 2 reports
``canHostTasks=true``. It also makes WMShell's ``DesktopStateImpl`` treat the internal displays
as desktop-capable, so ``DesktopDisplayEventHandler`` creates a freeform desk root task on
display 0 and ``com.android.systemui`` crash-loops on ``unsupported windowingMode=5``.
See ``docs/evidence/2026-12-18-m3-window-bridge-desktop-mode.md``.

These tests are pure text analysis, so they run on any host without a shell or a Linux image.

Run with:  python -m unittest discover -s tools/m1 -p "test_*.py"
"""

import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
RC = HERE / "serapis-hvc.rc"

FORBIDDEN_PROPERTY = "persist.wm.debug.desktop_mode_enforce_device_restrictions"


def setprop_entries(text):
    """Yield ``(action, key, value)`` for every ``setprop`` line, in file order."""
    action = None
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("on "):
            action = line
            continue
        parts = line.split()
        if parts and parts[0] == "setprop":
            yield action, parts[1] if len(parts) > 1 else "", parts[2] if len(parts) > 2 else ""


def violations(text):
    """Return the reasons ``text`` would turn the desktop-mode device restrictions off."""
    problems = []
    for action, key, value in setprop_entries(text):
        if key == FORBIDDEN_PROPERTY:
            problems.append(
                "%s is set in %r; it triggers the windowingMode=5 desk crash loop"
                % (FORBIDDEN_PROPERTY, action)
            )
    return problems


class SerapisHvcRc(unittest.TestCase):
    def setUp(self):
        self.text = RC.read_text(encoding="utf-8")

    def test_it_does_not_toggle_the_desktop_mode_restriction(self):
        self.assertEqual(violations(self.text), [])

    def test_it_sets_no_properties_at_all(self):
        entries = list(setprop_entries(self.text))
        self.assertEqual(entries, [], entries)

    def test_the_console_permissions_are_still_granted(self):
        for device in ("/dev/hvc3", "/dev/hvc4"):
            self.assertIn("chmod 0666 %s" % device, self.text)

    def test_the_rc_has_no_tabs_or_crlf(self):
        self.assertNotIn("\t", self.text)
        self.assertNotIn("\r", self.text)


class TheCheckerItself(unittest.TestCase):
    def test_it_rejects_the_desktop_mode_setprop(self):
        bad = "on post-fs-data\n    setprop %s 0\n" % FORBIDDEN_PROPERTY
        problems = violations(bad)
        self.assertTrue(any("desk crash loop" in p for p in problems), problems)

    def test_it_rejects_the_desktop_mode_setprop_in_on_boot(self):
        bad = "on boot\n    setprop %s 0\n" % FORBIDDEN_PROPERTY
        problems = violations(bad)
        self.assertTrue(any("desk crash loop" in p for p in problems), problems)

    def test_it_accepts_a_clean_rc(self):
        clean = "on boot\n    chmod 0666 /dev/hvc3\n    chmod 0666 /dev/hvc4\n"
        self.assertEqual(violations(clean), [])


if __name__ == "__main__":
    unittest.main()
