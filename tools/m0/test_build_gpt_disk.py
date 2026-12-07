"""Tests for tools/m0/build_gpt_disk.py. Standard library only.

Run with:  python -m unittest discover -s tools/m0 -p "test_*.py"
"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import build_gpt_disk as b  # noqa: E402
import composite_disk as cd  # noqa: E402

GiB = 1024 * 1024 * 1024
MiB = 1024 * 1024


class GuidTests(unittest.TestCase):
    def test_byte_order_matches_the_uefi_spec(self):
        # First three fields little-endian, last two big-endian.
        # The well-known on-disk form of that GUID is AF3DC60F-8384-7247-....
        self.assertEqual(
            b.guid_bytes("0FC63DAF-8483-4772-8E79-3D69D8477DE4"),
            bytes.fromhex("af3dc60f83847247" "8e793d69d8477de4"),
        )


class SizeTests(unittest.TestCase):
    def test_suffixes(self):
        self.assertEqual(b.parse_size("12GiB"), 12 * GiB)
        self.assertEqual(b.parse_size("64MiB"), 64 * MiB)
        self.assertEqual(b.parse_size("64KiB"), 64 * 1024)
        self.assertEqual(b.parse_size("1024"), 1024)


class LayoutTests(unittest.TestCase):
    def test_layout_matches_the_disk_the_m0_spike_booted(self):
        parts = b.layout(12 * GiB)
        names = [p[0] for p in parts]
        self.assertEqual(len(parts), 19)
        # frp is the partition whose absence stopped system_server.
        self.assertIn("frp", names)
        by_name = {p[0]: p for p in parts}
        self.assertEqual(by_name["misc"][1:3], (2048, 4095))
        self.assertEqual(by_name["vbmeta_a"][1], 561152)
        self.assertEqual(by_name["super"][1:3], (577536, 17354751))
        self.assertEqual(by_name["userdata"][1], 17354752)
        self.assertEqual(by_name["metadata"][1], 21549056)
        self.assertEqual(by_name["frp"][1:3], (21680128, 21682175))

    def test_starts_are_one_mib_aligned(self):
        for _name, first_lba, _last, _source in b.layout(12 * GiB):
            self.assertEqual(first_lba % b.ALIGN_SECTORS, 0)

    def test_a_too_small_disk_is_rejected(self):
        with self.assertRaises(ValueError):
            b.layout(9 * GiB)

    def test_every_source_file_is_named(self):
        for name, _size, source in b.PARTITIONS:
            if source is not None:
                self.assertTrue(source.endswith(".img") or source == "super", name)


class BuildTests(unittest.TestCase):
    def test_writes_a_parseable_gpt_with_partition_contents(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "a.img").write_bytes(b"A" * b.SECTOR)
            (root / "b.img").write_bytes(b"B" * (2 * b.SECTOR))
            original = b.PARTITIONS
            b.PARTITIONS = [
                ("misc", 1 * MiB, None),
                ("boot_a", 1 * MiB, "a.img"),
                ("frp", 1 * MiB, "b.img"),
            ]
            try:
                out = root / "disk.img"
                size = 8 * MiB
                self.assertEqual(b.build(root, root / "super.raw", out, size, "seed"), 0)
                data = out.read_bytes()
                self.assertEqual(len(data), size)

                self.assertEqual(data[0x1FE:0x200], b"\x55\xaa")
                self.assertEqual(data[b.SECTOR : b.SECTOR + 8], b"EFI PART")
                last = (size // b.SECTOR - 1) * b.SECTOR
                self.assertEqual(data[last : last + 8], b"EFI PART")

                _backup, partitions = cd.parse_gpt_header(data[: 34 * b.SECTOR])
                self.assertEqual([p.label for p in partitions], ["misc", "boot_a", "frp"])
                boot = next(p for p in partitions if p.label == "boot_a")
                frp = next(p for p in partitions if p.label == "frp")
                # The last LBA is what a reader takes from the entry; a wrong
                # attribute offset silently zeroes it and the partition looks
                # enormous. Assert the whole range, not just the start.
                self.assertEqual((boot.first_lba, boot.last_lba), (4096, 6143))
                self.assertEqual((frp.first_lba, frp.last_lba), (6144, 8191))
                self.assertEqual(boot.size, 1 * MiB)
                self.assertEqual(data[boot.offset : boot.offset + b.SECTOR], b"A" * b.SECTOR)
                self.assertEqual(data[frp.offset : frp.offset + 2 * b.SECTOR], b"B" * (2 * b.SECTOR))
            finally:
                b.PARTITIONS = original

    def test_a_source_larger_than_its_partition_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "a.img").write_bytes(b"A" * (2 * MiB))
            original = b.PARTITIONS
            b.PARTITIONS = [("boot_a", 1 * MiB, "a.img")]
            try:
                with self.assertRaises(SystemExit):
                    b.build(root, root / "super.raw", root / "disk.img", 8 * MiB, "seed")
            finally:
                b.PARTITIONS = original

    def test_a_missing_source_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            original = b.PARTITIONS
            b.PARTITIONS = [("boot_a", 1 * MiB, "missing.img")]
            try:
                with self.assertRaises(SystemExit):
                    b.build(root, root / "super.raw", root / "disk.img", 8 * MiB, "seed")
            finally:
                b.PARTITIONS = original

    def test_seeded_guids_are_stable(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "a.img").write_bytes(b"A" * b.SECTOR)
            original = b.PARTITIONS
            b.PARTITIONS = [("boot_a", 1 * MiB, "a.img")]
            try:
                first = root / "one.img"
                second = root / "two.img"
                b.build(root, root / "super.raw", first, 8 * MiB, "seed")
                b.build(root, root / "super.raw", second, 8 * MiB, "seed")
                self.assertEqual(first.read_bytes()[: 34 * b.SECTOR],
                                 second.read_bytes()[: 34 * b.SECTOR])
            finally:
                b.PARTITIONS = original


if __name__ == "__main__":
    unittest.main()
