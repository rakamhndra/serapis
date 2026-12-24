"""Guard rails for ``tools/m1/build-agent-image.sh``: directory modes must not follow the umask.

The image is assembled from a copied tree, so a directory's mode becomes a guest-visible fact.
On 2026-12-10 a build host produced ``/system/priv-app/SerapisAgent`` as ``0754``: ``system_server``
(uid 1000) is "other" for that directory, could not traverse it, and never read the agent APK.
The package failed to install, ``BootReceiver`` never ran, and the handshake timed out with no
obvious cause. See ``docs/evidence/2026-12-10-agent-image-build.md``.

These tests are pure text analysis, so they run on any host without a shell or a Linux image.

Run with:  python -m unittest discover -s tools/m1 -p "test_*.py"
"""

import posixpath
import re
import shlex
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "build-agent-image.sh"

UMASK_PINNED = re.compile(r"^\s*umask\s+022\s*$")
REQUIRED_DIR_MODE = "0755"


def logical_lines(text):
    """Yield each logical line, joining backslash continuations into one string."""
    buffer = ""
    for raw in text.splitlines():
        line = raw.rstrip()
        if line.endswith("\\"):
            buffer += line[:-1] + " "
            continue
        buffer += line
        yielded = buffer.strip()
        buffer = ""
        if yielded:
            yield yielded
    if buffer.strip():
        yield buffer.strip()


def argv_of(line):
    """Split a shell line into words, or None when it is not a command we can read."""
    try:
        return shlex.split(line, comments=True)
    except ValueError:
        return None


def explicit_directory_creations(lines):
    """Map each explicitly created directory to the index of its ``install -d -m 0755`` line."""
    created = {}
    for index, line in enumerate(lines):
        argv = argv_of(line)
        if not argv or argv[0] != "install" or len(argv) < 5:
            continue
        if argv[1] == "-d" and argv[2] == "-m" and argv[3] == REQUIRED_DIR_MODE:
            created.setdefault(argv[-1], index)
    return created


def pinned_directory_modes(lines):
    """Directories whose mode is set explicitly with a ``chmod 0755`` line."""
    pinned = set()
    for line in lines:
        argv = argv_of(line)
        if argv and argv[0] == "chmod" and len(argv) >= 3 and argv[1] == REQUIRED_DIR_MODE:
            pinned.update(argv[2:])
    return pinned


def find_violations(text):
    """Return the reasons ``text`` would let the umask decide an Android directory's mode."""
    lines = list(logical_lines(text))
    problems = []

    if not any(UMASK_PINNED.match(line) for line in lines):
        problems.append("the script must pin the umask with `umask 022`")

    created = explicit_directory_creations(lines)
    pinned = pinned_directory_modes(lines)
    for index, line in enumerate(lines):
        argv = argv_of(line)
        if not argv or argv[0] != "install" or len(argv) < 2:
            continue
        # Only a `-D` install lets install create the parent, and only that path can inherit umask.
        if argv[1] != "-D":
            continue
        if len(argv) < 2:
            continue
        destination = argv[-1]
        parent = posixpath.dirname(destination)
        if not parent:
            continue
        made_at = created.get(parent)
        if made_at is None:
            problems.append(
                "`install -D` writes into %s but no `install -d -m %s %s` creates it first"
                % (destination, REQUIRED_DIR_MODE, parent)
            )
        elif made_at > index:
            problems.append(
                "`install -d -m %s %s` appears after the copy into it"
                % (REQUIRED_DIR_MODE, parent)
            )
    # `install -d` leaves an existing directory's mode alone, so creation alone is not a guarantee.
    for directory in created:
        if directory not in pinned:
            problems.append(
                "%s is created with `install -d -m %s` but no `chmod %s` pins its mode, so an "
                "existing directory keeps its old mode" % (directory, REQUIRED_DIR_MODE, REQUIRED_DIR_MODE)
            )
    return problems


class BuildAgentImagePermissions(unittest.TestCase):
    def setUp(self):
        self.text = SCRIPT.read_text(encoding="utf-8")
        self.lines = list(logical_lines(self.text))

    def test_the_script_pins_the_umask(self):
        self.assertTrue(
            any(UMASK_PINNED.match(line) for line in self.lines),
            "build-agent-image.sh must set `umask 022` so the host cannot decide image modes",
        )

    def test_every_install_D_target_has_an_explicit_0755_directory(self):
        self.assertEqual(find_violations(self.text), [])

    def test_the_android_injection_directories_are_created_explicitly(self):
        created = explicit_directory_creations(self.lines)
        for directory in (
            "$WORK/system_root/system/priv-app/SerapisAgent",
            "$WORK/system_root/system/etc/init",
        ):
            self.assertIn(
                directory,
                created,
                "%s must be created with `install -d -m 0755` before the APK or rc file is copied"
                % directory,
            )

    def test_the_agent_apk_lands_below_an_explicitly_created_directory(self):
        target = "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
        parents = [
            posixpath.dirname(target),
        ]
        created = explicit_directory_creations(self.lines)
        self.assertIn(posixpath.dirname(target), created)
        self.assertTrue(parents)

    def test_the_desktop_mode_overlay_lands_below_an_explicitly_created_directory(self):
        target = "$WORK/product_root/overlay/SerapisDesktopMode/SerapisDesktopMode.apk"
        created = explicit_directory_creations(self.lines)
        self.assertIn(posixpath.dirname(target), created)
        self.assertIn("--overlay-apk", self.text)


class DeterministicRepackContract(unittest.TestCase):
    def setUp(self):
        self.text = SCRIPT.read_text(encoding="utf-8")

    def test_deterministic_environment_is_pinned(self):
        self.assertIn("export LC_ALL=C", self.text)
        self.assertIn("export TZ=UTC", self.text)
        self.assertIn('umask 022', self.text)

    def test_compression_selector_accepts_only_approved_values(self):
        self.assertIn('COMPRESSION="lz4hc,9"', self.text)
        self.assertIn("--compression)", self.text)
        self.assertRegex(self.text, r"lz4\|lz4hc,9\|lz4hc,12")

    def test_profile_is_optional_and_runs_between_injection_and_mkfs_erofs(self):
        self.assertIn('PROFILE=""', self.text)
        self.assertIn("--profile)", self.text)
        self.assertIn('[ -n "$PROFILE" ]', self.text)
        self.assertIn('image_profile.py" apply', self.text)
        injection = self.text.index('install -D -m 0644 "$OVERLAY_APK"')
        apply_profile = self.text.index('image_profile.py" apply')
        mkfs = self.text.index('mkfs.erofs -b "$BLOCK_SIZE"')
        self.assertLess(injection, apply_profile)
        self.assertLess(apply_profile, mkfs)

    def test_provenance_origin_flags_are_required_and_forwarded(self):
        self.assertIn('SOURCE_ORIGIN=""', self.text)
        self.assertIn("--source-origin)", self.text)
        self.assertIn('[ -n "$SOURCE_ORIGIN" ]', self.text)
        self.assertIn("self-built-aosp", self.text)
        self.assertIn("--aosp-tag", self.text)
        self.assertIn("--build-recipe", self.text)
        self.assertIn('--source-origin "$SOURCE_ORIGIN"', self.text)

    def test_aosp_ci_mirror_flags_are_required_and_forwarded(self):
        self.assertIn("aosp-ci-mirror", self.text)
        for var, flag in (
            ("AOSP_TARGET", "--aosp-target"),
            ("UPSTREAM_URL", "--upstream-url"),
            ("KERNEL_SOURCE", "--kernel-source"),
        ):
            self.assertIn('%s)' % flag, self.text)
            self.assertIn('%s "$%s"' % (flag, var), self.text)
        self.assertIn('PROVENANCE+=(--aosp-target "$AOSP_TARGET")', self.text)
        self.assertIn('PROVENANCE+=(--upstream-url "$UPSTREAM_URL")', self.text)
        self.assertIn('PROVENANCE+=(--kernel-source "$KERNEL_SOURCE")', self.text)
        self.assertIn("--source-origin aosp-ci-mirror requires --build-id", self.text)


class TheCheckerItself(unittest.TestCase):
    """A guard rail that cannot fail is not a guard rail, so feed it the shape of the old bug."""

    def test_it_rejects_the_injection_with_no_directory_creation(self):
        broken = """
set -euo pipefail
info "== 4/6 inject the agent and its device rule"
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
"""
        problems = find_violations(broken)
        self.assertTrue(problems, "the pre-fix injection must be reported as a violation")
        self.assertTrue(any("no `install -d -m 0755" in p for p in problems))

    def test_it_rejects_a_missing_umask_even_when_directories_are_explicit(self):
        no_umask = """
install -d -m 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
chmod 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
"""
        problems = find_violations(no_umask)
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("umask 022", problems[0])

    def test_it_rejects_a_directory_created_with_the_wrong_mode(self):
        wrong_mode = """
umask 022
install -d -m 0775 "$WORK/system_root/system/priv-app/SerapisAgent"
chmod 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
"""
        problems = find_violations(wrong_mode)
        self.assertTrue(problems)
        self.assertTrue(any("creates it first" in p for p in problems), problems)

    def test_it_rejects_a_directory_created_after_the_copy(self):
        out_of_order = """
umask 022
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
install -d -m 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
chmod 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
"""
        problems = find_violations(out_of_order)
        self.assertTrue(problems)
        self.assertTrue(any("appears after the copy" in p for p in problems), problems)

    def test_it_rejects_a_created_directory_without_a_pinned_mode(self):
        # `install -d` leaves an existing directory alone, so creation without `chmod` still lets a
        # stale 0754 survive.
        unpinned = """
umask 022
install -d -m 0755 "$WORK/system_root/system/priv-app/SerapisAgent"
install -D -m 0644 "$APK" "$WORK/system_root/system/priv-app/SerapisAgent/serapis-agent.apk"
"""
        problems = find_violations(unpinned)
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("pins its mode", problems[0])


if __name__ == "__main__":
    unittest.main()
