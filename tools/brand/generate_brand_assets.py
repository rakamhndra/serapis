#!/usr/bin/env python3
"""Generate the multi-resolution ICO and raw RGBA icon from the original symbol.

The original `assets/brand/serapis-symbol.png` is the 256x256 RGBA export of
`serapis-symbol.svg`. The icon places that shape unchanged on a dark rounded
tile so the white artwork stays visible on both light and dark Windows surfaces.
This generator requires Pillow and uses only the Python standard library for
PNG and ICO containers.

Run from the repository root:
    python tools/brand/generate_brand_assets.py
    python tools/brand/generate_brand_assets.py --check
"""

from __future__ import annotations

import struct
import sys
import zlib
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
BRAND = ROOT / "assets" / "brand"
SOURCE = BRAND / "serapis-symbol.png"

ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)
RGBA_SIZE = 64
TILE_COLOR = (16, 20, 18, 255)
TILE_RADIUS = 56
MARK_INSET = 24


def master_icon() -> Image.Image:
    source = Image.open(SOURCE).convert("RGBA")
    if source.size != (256, 256):
        raise ValueError(f"expected a 256x256 source symbol, got {source.size}")
    master = Image.new("RGBA", (256, 256), (0, 0, 0, 0))
    draw = ImageDraw.Draw(master)
    draw.rounded_rectangle((0, 0, 255, 255), radius=TILE_RADIUS, fill=TILE_COLOR)
    edge = 256 - MARK_INSET * 2
    mark = source.resize((edge, edge), Image.Resampling.LANCZOS)
    master.alpha_composite(mark, (MARK_INSET, MARK_INSET))
    return master


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + kind
        + payload
        + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
    )


def png_bytes(image: Image.Image) -> bytes:
    width, height = image.size
    rgba = image.tobytes()
    stride = width * 4
    raw = b"".join(b"\x00" + rgba[y * stride : (y + 1) * stride] for y in range(height))
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", header)
        + png_chunk(b"IDAT", zlib.compress(raw, 9))
        + png_chunk(b"IEND", b"")
    )


def dib_bytes(image: Image.Image) -> bytes:
    width, height = image.size
    top_down = image.tobytes()
    xor = bytearray()
    for y in range(height - 1, -1, -1):
        row = top_down[y * width * 4 : (y + 1) * width * 4]
        for x in range(width):
            offset = x * 4
            red, green, blue, alpha = row[offset : offset + 4]
            xor.extend((blue, green, red, alpha))
    mask_stride = ((width + 31) // 32) * 4
    mask = bytearray(mask_stride * height)
    for y in range(height):
        row = top_down[y * width * 4 : (y + 1) * width * 4]
        for x in range(width):
            if row[x * 4 + 3] == 0:
                mask[(height - 1 - y) * mask_stride + x // 8] |= 0x80 >> (x % 8)
    mask = bytes(mask)
    header = struct.pack(
        "<IiiHHIIiiII",
        40,
        width,
        height * 2,
        1,
        32,
        0,
        len(xor) + len(mask),
        0,
        0,
        0,
        0,
    )
    return header + bytes(xor) + mask


def ico_bytes(master: Image.Image) -> bytes:
    blobs: list[tuple[int, bytes]] = []
    for size in ICO_SIZES:
        frame = master.resize((size, size), Image.Resampling.LANCZOS)
        blob = png_bytes(frame) if size == 256 else dib_bytes(frame)
        blobs.append((size, blob))

    offset = 6 + 16 * len(blobs)
    directory = bytearray(struct.pack("<HHH", 0, 1, len(blobs)))
    for size, blob in blobs:
        dimension = 0 if size == 256 else size
        directory.extend(
            struct.pack(
                "<BBBBHHII",
                dimension,
                dimension,
                0,
                0,
                1,
                32,
                len(blob),
                offset,
            )
        )
        offset += len(blob)
    return bytes(directory) + b"".join(blob for _, blob in blobs)


def verify_ico(data: bytes) -> None:
    reserved, kind, count = struct.unpack_from("<HHH", data, 0)
    if (reserved, kind, count) != (0, 1, len(ICO_SIZES)):
        raise ValueError("unexpected ICO header")
    seen: list[int] = []
    for index in range(count):
        entry = 6 + index * 16
        width_byte, height_byte, _, _, _, bits, length, offset = struct.unpack_from(
            "<BBBBHHII", data, entry
        )
        width = 256 if width_byte == 0 else width_byte
        height = 256 if height_byte == 0 else height_byte
        if width != height or bits != 32:
            raise ValueError(f"invalid frame geometry at index {index}")
        frame = data[offset : offset + length]
        if len(frame) != length:
            raise ValueError(f"truncated frame at index {index}")
        if width == 256:
            if frame[:8] != b"\x89PNG\r\n\x1a\n":
                raise ValueError("256 px frame is not PNG")
            png_width, png_height = struct.unpack_from(">II", frame, 16)
            if (png_width, png_height) != (width, height):
                raise ValueError("256 px PNG dimensions do not match")
        else:
            header, dib_width, dib_height, planes, dib_bits = struct.unpack_from(
                "<IiiHH", frame, 0
            )
            if (header, dib_width, dib_height, planes, dib_bits) != (
                40,
                width,
                height * 2,
                1,
                32,
            ):
                raise ValueError(f"invalid DIB frame at index {index}")
        seen.append(width)
    if tuple(seen) != ICO_SIZES:
        raise ValueError(f"unexpected ICO frames: {seen}")


def outputs() -> dict[Path, bytes]:
    master = master_icon()
    ico = ico_bytes(master)
    verify_ico(ico)
    rgba = master.resize((RGBA_SIZE, RGBA_SIZE), Image.Resampling.LANCZOS).tobytes()
    if len(rgba) != RGBA_SIZE * RGBA_SIZE * 4:
        raise ValueError("RGBA byte length does not match geometry")
    return {
        BRAND / "serapis.ico": ico,
        BRAND / "serapis-icon-64.rgba": rgba,
    }


def main(argv: list[str]) -> int:
    unknown = [arg for arg in argv if arg != "--check"]
    if unknown:
        print(f"unknown arguments: {' '.join(unknown)}", file=sys.stderr)
        return 2
    check = "--check" in argv
    stale: list[Path] = []
    for path, content in outputs().items():
        if check:
            if not path.exists() or path.read_bytes() != content:
                stale.append(path)
        else:
            path.write_bytes(content)
            print(f"wrote {path.relative_to(ROOT)} ({len(content)} bytes)")
    if check and stale:
        for path in stale:
            print(f"stale: {path.relative_to(ROOT)}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
