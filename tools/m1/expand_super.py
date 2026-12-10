"""Expand an Android sparse image to raw, standard library only.

The Codespace half of the agent pipeline needs a raw ``super.raw`` and must not depend on
``simg2img`` (ships with the AOSP host tools) or on a Rust build. This mirrors
``serapis_hypervisor::image::expand_sparse``, which the same conversion goes through on the
Windows side.

Sparse format, from ``system/core/libsparse/sparse_format.h``:

    sparse_header: magic u32, major u16, minor u16, file_hdr_sz u16, chunk_hdr_sz u16,
                   blk_sz u32, total_blks u32, total_chunks u32, checksum u32
    chunk_header:  type u16, reserved u16, chunk_sz u32, total_sz u32

| type   | meaning      | payload                              |
|--------|--------------|--------------------------------------|
| 0xCAC1 | raw          | ``total_sz - chunk_hdr_sz`` bytes     |
| 0xCAC2 | fill         | one 4 byte pattern, repeated         |
| 0xCAC3 | don't care   | zeros                                |
| 0xCAC4 | crc32        | a checksum chunk, no data            |

Usage:
    python3 tools/m1/expand_super.py super.img super.raw
"""

from __future__ import annotations

import os
import struct
import sys
import tempfile
from pathlib import Path

SPARSE_MAGIC = 0xED26FF3A
CHUNK_RAW = 0xCAC1
CHUNK_FILL = 0xCAC2
CHUNK_DONT_CARE = 0xCAC3
CHUNK_CRC32 = 0xCAC4
COPY_BLOCK = 1 << 20
# Sanity bound on the raw size the header may claim: 64 GiB is far above any Android `super`
# image and small enough that a corrupt header cannot exhaust the disk before being rejected.
MAX_IMAGE_BYTES = 64 << 30


def is_sparse(path: Path) -> bool:
    with path.open("rb") as fh:
        head = fh.read(4)
    return len(head) == 4 and struct.unpack("<I", head)[0] == SPARSE_MAGIC


def write_atomically(dst: Path, produce) -> int:
    """Run ``produce(out)`` against a temporary file and publish it only on success.

    A failed or interrupted conversion must not leave a truncated ``super.raw`` behind: the
    Windows half reuses that path across runs, and a partial file can be accepted as a real
    image. The temporary file is created in the destination directory (so the rename stays on
    one filesystem) and disappears on any exception.
    """
    dst.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(prefix=dst.name + ".", suffix=".part", dir=dst.parent)
    os.close(fd)
    tmp = Path(name)
    try:
        produce(tmp)
        os.replace(tmp, dst)
    finally:
        if tmp.exists():
            tmp.unlink()
    return dst.stat().st_size


def copy_raw(src: Path, dst: Path) -> int:
    """Copy a raw image verbatim, atomically and without loading it into memory."""
    if dst.exists() and src.resolve() == dst.resolve():
        raise SystemExit(f"refusing to overwrite the input image: {src} is {dst}")

    def produce(out_path: Path) -> None:
        with src.open("rb") as fh, out_path.open("wb") as out:
            for chunk in iter(lambda: fh.read(COPY_BLOCK), b""):
                out.write(chunk)

    return write_atomically(dst, produce)


def validate_header(src: Path, fh) -> tuple[int, int, int, int, int]:
    """Check the sparse header before the destination is truncated."""
    header = fh.read(28)
    if len(header) != 28:
        raise SystemExit(f"{src}: file is too short for a sparse header")
    (magic, major, _minor, file_hdr, chunk_hdr, block_size, total_blocks,
     total_chunks, _crc) = struct.unpack("<IHHHHIIII", header)
    if magic != SPARSE_MAGIC:
        raise SystemExit(f"{src}: not a sparse image (magic {magic:#010x})")
    if major != 1:
        raise SystemExit(f"{src}: sparse major version {major} is not supported")
    # The format needs a multiple of 4 as well: a 1- or 2-byte block makes the FILL branch write
    # nothing while the byte counter still advances.
    if block_size < 4 or block_size & (block_size - 1):
        raise SystemExit(f"{src}: block size {block_size} is not a power of two >= 4")
    if file_hdr < 28 or chunk_hdr < 12:
        raise SystemExit(f"{src}: header sizes are wrong")
    # A `super` image is a few GiB, never more than a few tens of GiB. A header claiming exabytes
    # is corrupt, and refusing it here keeps a bogus `total_blocks` from streaming until the disk
    # fills; the per-chunk guard below only catches the inconsistent case.
    declared = total_blocks * block_size
    if declared > MAX_IMAGE_BYTES:
        raise SystemExit(
            f"{src}: header declares {declared} bytes, more than the {MAX_IMAGE_BYTES} byte limit"
        )
    return file_hdr, chunk_hdr, block_size, total_blocks, total_chunks


def expand(src: Path, dst: Path) -> int:
    """Write the raw image and return its size in bytes.

    The output goes to a sibling temporary file and is renamed onto `dst` only after the whole
    stream checks out. A rejected or truncated input must not leave a partly written `super.raw`
    behind: a partial file is worse than a missing one, because a later step may accept it.
    """
    # `expand` is a library entry point as well as the CLI below, so the identical-path guard
    # lives here too: `os.replace` would otherwise overwrite the sparse source with its own
    # expansion and destroy the only copy.
    if dst.exists() and src.resolve() == dst.resolve():
        raise SystemExit(f"refusing to overwrite the input image: {src} is {dst}")

    with src.open("rb") as probe:
        file_hdr, chunk_hdr, block_size, total_blocks, total_chunks = validate_header(src, probe)

    def produce(out_path: Path) -> None:
        _expand_into(src, out_path, file_hdr, chunk_hdr, block_size, total_blocks, total_chunks)

    return write_atomically(dst, produce)


def _expand_into(src: Path, out_path: Path, file_hdr: int, chunk_hdr: int, block_size: int,
                 total_blocks: int, total_chunks: int) -> None:
    expected = total_blocks * block_size
    with src.open("rb") as fh, out_path.open("wb") as out:
        fh.read(file_hdr)

        written = 0
        for index in range(total_chunks):
            chunk = fh.read(chunk_hdr)
            if len(chunk) != chunk_hdr:
                raise SystemExit(f"{src}: chunk {index} header is short")
            kind, _reserved, chunk_blocks, total_size = struct.unpack("<HHII", chunk[:12])
            payload = total_size - chunk_hdr
            if payload < 0:
                raise SystemExit(f"{src}: chunk {index} is smaller than its header")
            want = chunk_blocks * block_size
            # Check the running total before writing: a corrupt header claiming 0xFFFFFFFF blocks
            # would otherwise stream terabytes of zeros (or fill the disk) before the post-loop
            # check rejects the image.
            if written + want > expected:
                raise SystemExit(
                    f"{src}: chunk {index} would write to {written + want} bytes, "
                    f"the header declares {expected}"
                )

            if kind == CHUNK_RAW:
                if payload != want:
                    raise SystemExit(
                        f"{src}: chunk {index} holds {payload} bytes, declares {want}"
                    )
                left = payload
                while left:
                    piece = fh.read(min(1 << 20, left))
                    if not piece:
                        raise SystemExit(f"{src}: chunk {index} body is short")
                    out.write(piece)
                    left -= len(piece)
            elif kind == CHUNK_FILL:
                if payload != 4:
                    raise SystemExit(f"{src}: chunk {index} fill payload is {payload}")
                pattern = fh.read(4)
                if len(pattern) != 4:
                    raise SystemExit(f"{src}: chunk {index} fill value is short")
                # Batch the repetition into at most 1 MiB. The pattern repeats over a byte count
                # that is always a multiple of 4, so the batch needs no block alignment; this
                # also keeps a malformed, huge `block_size` from allocating GiBs.
                batch = (pattern * ((1 << 20) // 4))
                left = want
                while left:
                    take = min(len(batch), left)
                    out.write(batch[:take])
                    left -= take
            elif kind == CHUNK_DONT_CARE:
                if payload:
                    # The spec says a don't-care chunk carries no payload; consuming it silently
                    # would shift every later chunk header.
                    raise SystemExit(
                        f"{src}: chunk {index} don't-care payload is {payload}"
                    )
                zeros = b"\0" * min(1 << 20, want or 1)
                left = want
                while left:
                    take = min(len(zeros), left)
                    out.write(zeros[:take])
                    left -= take
            elif kind == CHUNK_CRC32:
                # A checksum chunk carries no output. Reading its payload keeps the stream in
                # sync, but the blocks it covers are not part of the image, so they must not
                # advance `written`.
                if payload:
                    if len(fh.read(payload)) != payload:
                        raise SystemExit(f"{src}: chunk {index} crc payload is short")
                continue
            else:
                raise SystemExit(f"{src}: unknown chunk type {kind:#06x}")
            written += want

        if written != expected:
            raise SystemExit(
                f"{src}: wrote {written} bytes, header declares {expected}"
            )


def main() -> int:
    if len(sys.argv) != 3:
        raise SystemExit(__doc__.strip().splitlines()[-1])
    src, dst = Path(sys.argv[1]), Path(sys.argv[2])
    if not src.is_file():
        raise SystemExit(f"no such file: {src}")
    # Truncating the destination before reading it would destroy a multi-GiB input image, so an
    # identical path is refused before anything is created. Compare resolved paths, not strings.
    if dst.exists() and src.resolve() == dst.resolve():
        raise SystemExit(f"refusing to overwrite the input image: {src} is {dst}")
    if not is_sparse(src):
        # A raw super.img is already what the caller needs; copying keeps the CLI uniform.
        size = copy_raw(src, dst)
        print(f"{src} is not sparse; copied verbatim to {dst} ({size} bytes)")
        return 0
    size = expand(src, dst)
    print(f"expanded {src} -> {dst} ({size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
