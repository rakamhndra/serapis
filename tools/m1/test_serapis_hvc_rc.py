"""Guard rails for ``tools/m1/serapis-hvc.rc``: the desktop-mode property must precede zygote.

The guest image marks a secondary built-in display as a mirror and refuses task launches on it
unless ``DesktopModeHelper`` sees desktop mode as supported on the internal display.
``DesktopModeHelper.ENFORCE_DEVICE_RESTRICTIONS`` is a ``static final`` read from
``persist.wm.debug.desktop_mode_enforce_device_restrictions`` when the class loads inside
system_server, so the property has to be set before zygote starts.
``on post-fs-data`` runs after ``/data`` is mounted and before ``zygote-start``, which lets the
``persist.`` write stick and still lands before system_server reads it.
See ``docs/evidence/2026-12-18-m3-window-bridge-desktop-mode.md``.

These tests are pure text analysis, so they run on any host without a shell or a Linux image.

Run with:  python -m unittest discover -s tools/m1 -p "test_*.py"
"""

import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
RC = HERE / "serapis-hvc.rc"

PROPERTY = "persist.wm.debug.desktop_mode_enforce_device_restrictions"
PRE_ZYGOTE_ACTIONS = ("on early-init", "on init", "on post-fs-data")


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
    """Return the reasons ``text`` would not set the desktop-mode property before zygote."""
    entries = list(setprop_entries(text))
    problems = []
    matching = [entry for entry in entries if entry[1] == PROPERTY]
    if len(matching) != 1:
        problems.append("%s must be set exactly once, found %d" % (PROPERTY, len(matching)))
    for action, key, value in entries:
        if key != PROPERTY:
            problems.append("unexpected setprop %s" % key)
            continue
        if value != "0":
            problems.append("%s must be 0, found %r" % (PROPERTY, value))
        if action not in PRE_ZYGOTE_ACTIONS:
            problems.append("%s is set in %r, which is not before zygote" % (PROPERTY, action))
    return problems


class SerapisHvcRc(unittest.TestCase):
    def setUp(self):
        self.text = RC.read_text(encoding="utf-8")

    def test_it_sets_the_desktop_mode_property_once_before_zygote(self):
        self.assertEqual(violations(self.text), [])

    def test_the_setprop_is_the_only_one(self):
        entries = list(setprop_entries(self.text))
        self.assertEqual(len(entries), 1, entries)
        self.assertEqual(entries[0][0], "on post-fs-data")
        self.assertEqual(entries[0][1], PROPERTY)
        self.assertEqual(entries[0][2], "0")

    def test_the_console_permissions_are_still_granted(self):
        for device in ("/dev/hvc3", "/dev/hvc4"):
            self.assertIn("chmod 0666 %s" % device, self.text)

    def test_the_rc_has_no_tabs_or_crlf(self):
        self.assertNotIn("\t", self.text)
        self.assertNotIn("\r", self.text)


class TheCheckerItself(unittest.TestCase):
    def test_it_rejects_a_setprop_in_on_boot(self):
        late = "on boot\n    setprop %s 0\n" % PROPERTY
        problems = violations(late)
        self.assertTrue(any("not before zygote" in p for p in problems), problems)

    def test_it_rejects_a_non_zero_value(self):
        wrong = "on post-fs-data\n    setprop %s 1\n" % PROPERTY
        problems = violations(wrong)
        self.assertTrue(any("must be 0" in p for p in problems), problems)

    def test_it_rejects_a_missing_setprop(self):
        missing = "on boot\n    chmod 0666 /dev/hvc3\n"
        problems = violations(missing)
        self.assertTrue(any("exactly once" in p for p in problems), problems)

    def test_it_rejects_a_second_setprop(self):
        extra = "on post-fs-data\n    setprop %s 0\n    setprop other.prop 1\n" % PROPERTY
        problems = violations(extra)
        self.assertTrue(any("unexpected setprop" in p for p in problems), problems)


if __name__ == "__main__":
    unittest.main()
