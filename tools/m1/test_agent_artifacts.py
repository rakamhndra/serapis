"""Tests for tools/m1/expand_super.py and tools/m1/write_manifest.py. Standard library only.

Run with:  python -m unittest discover -s tools/m1 -p "test_*.py"
"""

import hashlib
import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import expand_super  # noqa: E402

HERE = Path(__file__).resolve().parent


def sparse_image(chunks, blk_size=4096):
    """Build a sparse image. `chunks` is (type, blocks, payload-or-pattern)."""
    header = struct.pack(
        "<IHHHHIIII", 0xED26FF3A, 1, 0, 28, 12, blk_size, 0, len(chunks), 0
    )
    out = bytearray(header)
    for kind, blocks, payload in chunks:
        body = payload if isinstance(payload, bytes) else b""
        out += struct.pack("<HHII", kind, 0, blocks, 12 + len(body)) + body
    total_blocks = sum(blocks for _, blocks, _ in chunks)
    struct.pack_into("<I", out, 16, total_blocks)
    return bytes(out)


class SparseTests(unittest.TestCase):
    def test_a_crc32_chunk_does_not_inflate_the_size(self):
        data = sparse_image(
            [
                (0xCAC1, 1, b"ABCD".ljust(4096, b"\0")),
                (0xCAC4, 0, b"1234"),
            ]
        )
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "super.img"
            dst = Path(tmp) / "super.raw"
            src.write_bytes(data)
            size = expand_super.expand(src, dst)
            self.assertEqual(size, 4096)

    def test_the_same_path_is_refused(self):
        import subprocess

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "super.img"
            path.write_bytes(b"\0" * 64)
            completed = subprocess.run(
                [sys.executable, str(HERE / "expand_super.py"), str(path), str(path)],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(completed.returncode, 0)
            self.assertIn("refusing", completed.stderr)
            self.assertEqual(path.stat().st_size, 64)

    def test_a_raw_copy_never_leaves_a_partial_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "super.img"
            dst = root / "super.raw"
            src.write_bytes(b"R" * 5000)
            self.assertEqual(expand_super.copy_raw(src, dst), 5000)
            self.assertEqual(dst.read_bytes(), b"R" * 5000)
            # No `.part` leftovers in the destination directory.
            self.assertEqual([p.name for p in root.iterdir() if ".part" in p.name], [])

    def test_a_failed_copy_leaves_the_previous_file_untouched(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "super.img"
            dst = root / "super.raw"
            src.write_bytes(b"new")
            dst.write_bytes(b"previous")

            def explode(_out_path):
                raise SystemExit("simulated failure")

            with self.assertRaises(SystemExit):
                expand_super.write_atomically(dst, explode)
            self.assertEqual(dst.read_bytes(), b"previous")
            self.assertEqual([p.name for p in root.iterdir() if ".part" in p.name], [])

    def test_a_failed_expansion_leaves_no_raw_behind(self):
        # The declared size does not match the chunks written, so the post-check fails.
        data = sparse_image([(0xCAC1, 1, b"ABCD".ljust(4096, b"\0"))])
        data = bytearray(data)
        struct.pack_into("<I", data, 16, 2)  # total_blocks: claim two blocks
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "super.img"
            dst = root / "super.raw"
            src.write_bytes(bytes(data))
            with self.assertRaises(SystemExit):
                expand_super.expand(src, dst)
            self.assertFalse(dst.exists())
            self.assertEqual([p.name for p in root.iterdir() if ".part" in p.name], [])

    def test_an_absurd_declared_size_is_rejected_before_writing(self):
        # One fill chunk claiming the whole 32-bit block range: exabytes of raw output.
        data = sparse_image([(0xCAC2, 0xFFFFFFFF, b"ABCD")])
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "super.img"
            dst = root / "super.raw"
            src.write_bytes(data)
            with self.assertRaises(SystemExit) as raised:
                expand_super.expand(src, dst)
            self.assertIn("byte limit", str(raised.exception))
            self.assertFalse(dst.exists())

    def test_a_chunk_that_overruns_the_declared_size_is_rejected_early(self):
        # The header is plausible (two blocks), but the chunks add up to three.
        chunks = [(0xCAC2, 1, b"ABCD"), (0xCAC2, 2, b"WXYZ")]
        data = bytearray(sparse_image(chunks))
        struct.pack_into("<I", data, 16, 2)  # total_blocks = 2, chunks still write 3
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "super.img"
            dst = root / "super.raw"
            src.write_bytes(bytes(data))
            with self.assertRaises(SystemExit) as raised:
                expand_super.expand(src, dst)
            self.assertIn("would write to", str(raised.exception))
            self.assertFalse(dst.exists())

    def test_expand_refuses_the_same_path_too(self):
        data = sparse_image([(0xCAC1, 1, b"ABCD".ljust(4096, b"\0"))])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "super.img"
            path.write_bytes(data)
            with self.assertRaises(SystemExit):
                expand_super.expand(path, path)
            # The sparse source is intact: only the temporary file was ever written.
            self.assertEqual(path.read_bytes(), data)

    def test_an_oversized_fill_chunk_streams(self):
        data = sparse_image([(0xCAC2, 512, b"ABCD")])
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "super.img"
            dst = Path(tmp) / "super.raw"
            src.write_bytes(data)
            self.assertEqual(expand_super.expand(src, dst), 512 * 4096)
            self.assertEqual(dst.read_bytes()[:8], b"ABCDABCD")

    def test_raw_fill_and_dont_care_are_expanded(self):
        data = sparse_image(
            [
                (0xCAC1, 1, b"ABCD".ljust(4096, b"\0")),
                (0xCAC2, 1, b"WXYZ"),
                (0xCAC3, 1, b""),
            ]
        )
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "super.img"
            dst = Path(tmp) / "super.raw"
            src.write_bytes(data)
            size = expand_super.expand(src, dst)
            self.assertEqual(size, 3 * 4096)
            # The CRC32 chunk above is zero-block, so it must not inflate the total.
            raw = dst.read_bytes()
            self.assertEqual(raw[0:4], b"ABCD")
            self.assertEqual(raw[4096:4100], b"WXYZ")
            self.assertEqual(raw[8192:8196], b"\0\0\0\0")

    def test_a_short_body_is_rejected(self):
        data = sparse_image([(0xCAC1, 1, b"AB")])
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "super.img"
            src.write_bytes(data)
            with self.assertRaises(SystemExit):
                expand_super.expand(src, Path(tmp) / "super.raw")

    def test_a_non_sparse_file_is_detected(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "super.raw"
            path.write_bytes(b"\0" * 64)
            self.assertFalse(expand_super.is_sparse(path))


class ManifestTests(unittest.TestCase):
    def test_hashes_are_recorded_for_every_artifact(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        import write_manifest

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
                "--salt", "00" * 32,
                "--rollback", "1780617600",
                "--partition-size", "955084800",
                "--partition-offset", "573440",
                "--source-origin", "local-user-supplied",
            ]
            self.assertEqual(write_manifest.main(), 0)
            manifest = json.loads(manifest_path.read_text(encoding="utf-8"))

            for name in write_manifest.ARTIFACTS:
                digest = hashlib.sha256(name.encode()).hexdigest()
                self.assertEqual(manifest["artifacts"][name]["sha256"], digest)
                self.assertEqual(manifest["artifacts"][name]["bytes"], len(name))
            self.assertEqual(
                manifest["determinism"]["avbtool"]["salt"], "00" * 32
            )
            self.assertEqual(
                manifest["determinism"]["partition"]["offset_sector"], "573440"
            )
            self.assertTrue(
                any("RSA" in item for item in manifest["caveats"])
            )
            self.assertIn("windows_checklist", manifest)

    def test_a_missing_artifact_is_an_error(self):
        import write_manifest

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "out"
            vendor = root / "vendor"
            out.mkdir()
            vendor.mkdir()
            sys.argv = [
                "write_manifest.py",
                "--out", str(out / "artifacts.json"),
                "--vendor", str(vendor),
                "--out-dir", str(out),
                "--source-origin", "local-user-supplied",
            ]
            with self.assertRaises(SystemExit):
                write_manifest.main()


if __name__ == "__main__":
    unittest.main()
