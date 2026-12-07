"""Write the raw GPT disk the Serapis direct kernel boot needs.

Cuttlefish's ``assemble_cvd`` builds the GPT and the composite disks, but it
refuses to run without KVM (nested virtualization needs Windows 11), so a
Windows host cannot assemble them. This module writes one raw GPT disk with the
by-name partitions Android's first-stage init looks up under
``/dev/block/by-name``, and it fills the read-only system partitions from the
extracted image set.

The partition set and order match the disk the M0 spike booted. The important
entry is ``frp``: ``system_server`` starts ``PersistentDataBlockService`` at
boot, that service opens ``/dev/block/by-name/frp``, and a disk without the
partition leaves the service to time out, which stops ``system_server``. Every
other partition is what first-stage mount reads.

The read-only system partitions are filled from the extracted images. The
writable data partitions (``userdata``, ``metadata``, ``misc``, ``frp``) are
left blank on purpose: the guest formats them on first boot. Writing the
shipped ``userdata.img`` raw is wrong because it is an Android sparse image, not
a filesystem, and the guest then cannot mount or format it.

Only the Python standard library is used, so this runs on Windows directly with
no WSL and no ``sgdisk``.

Usage:
    python tools/m0/build_gpt_disk.py --images cf-img --super super.raw \
        --out gpt.raw [--size 12GiB] [--seed NAME]
"""

from __future__ import annotations

import argparse
import struct
import sys
import uuid as uuidlib
import zlib
from pathlib import Path

SECTOR = 512
ALIGN_SECTORS = 2048  # partitions start on a 1 MiB boundary, as sgdisk does
TOTAL_ENTRIES = 128
ENTRY_SIZE = 128
HEADER_SIZE = 92
GPT_SIGNATURE = b"EFI PART"
GPT_REVISION = 0x0001_0000
PROTECTIVE_MBR_TYPE = 0xEE
# The type GUID sgdisk prints as code 8300, "Linux filesystem".
PARTITION_TYPE = "0FC63DAF-8483-4772-8E79-3D69D8477DE4"

MIB = 1024 * 1024
KIB = 1024

# (name, size in bytes, source file in the image dir). A source of None is an
# empty partition; "super" is filled from --super. The order is the layout the
# M0 spike verified.
PARTITIONS: list[tuple[str, int, str | None]] = [
    ("misc", 1 * MIB, None),
    ("boot_a", 64 * MIB, "boot.img"),
    ("boot_b", 64 * MIB, "boot.img"),
    ("init_boot_a", 8 * MIB, "init_boot.img"),
    ("init_boot_b", 8 * MIB, "init_boot.img"),
    ("vendor_boot_a", 64 * MIB, "vendor_boot.img"),
    ("vendor_boot_b", 64 * MIB, "vendor_boot.img"),
    ("vbmeta_a", 64 * KIB, "vbmeta.img"),
    ("vbmeta_b", 64 * KIB, "vbmeta.img"),
    ("vbmeta_system_a", 64 * KIB, "vbmeta_system.img"),
    ("vbmeta_system_b", 64 * KIB, "vbmeta_system.img"),
    ("vbmeta_vendor_dlkm_a", 64 * KIB, "vbmeta_vendor_dlkm.img"),
    ("vbmeta_vendor_dlkm_b", 64 * KIB, "vbmeta_vendor_dlkm.img"),
    ("vbmeta_system_dlkm_a", 64 * KIB, "vbmeta_system_dlkm.img"),
    ("vbmeta_system_dlkm_b", 64 * KIB, "vbmeta_system_dlkm.img"),
    ("super", 8192 * MIB, "super"),
    # userdata and metadata are left blank: the guest formats them on first
    # boot. Writing the shipped userdata.img raw fails because it is an Android
    # sparse image (its first bytes are the 0xED26FF3A magic, not a
    # filesystem), and the guest then refuses to mount or format it, so
    # `vdc cryptfs init_user0` fails and init reboots into recovery.
    ("userdata", 2048 * MIB, None),
    ("metadata", 64 * MIB, None),
    ("frp", 1 * MIB, None),
]

def guid_bytes(value: str) -> bytes:
    """Encode a GUID string in the mixed-endian GPT byte order.

    The first three fields are little-endian and the last two are big-endian,
    per the UEFI specification's ``EFI_GUID``.
    """
    raw = uuidlib.UUID(value).bytes
    return raw[0:4][::-1] + raw[4:6][::-1] + raw[6:8][::-1] + raw[8:16]


def align_up(value: int, multiple: int) -> int:
    return (value + multiple - 1) // multiple * multiple


def parse_size(text: str) -> int:
    """Parse a size such as ``12GiB``, ``64MiB`` or ``1048576`` into bytes."""
    stripped = text.strip()
    lowered = stripped.lower()
    units = {
        "kib": KIB,
        "kb": 1000,
        "mib": MIB,
        "mb": 1000 * 1000,
        "gib": 1024 * MIB,
        "gb": 1000 * 1000 * 1000,
    }
    for suffix, scale in units.items():
        if lowered.endswith(suffix):
            number = stripped[: -len(suffix)]
            return int(number) * scale
    return int(stripped)


def protective_mbr(total_sectors: int) -> bytes:
    """The LBA 0 protective MBR that marks the disk as GPT in use."""
    mbr = bytearray(SECTOR)
    entry = bytearray(16)
    entry[0] = 0x00  # not bootable
    entry[4] = PROTECTIVE_MBR_TYPE
    struct.pack_into("<I", entry, 8, 1)  # start LBA
    struct.pack_into("<I", entry, 12, min(total_sectors - 1, 0xFFFF_FFFF))
    mbr[0x1BE : 0x1BE + 16] = entry
    mbr[0x1FE : 0x1FE + 2] = b"\x55\xaa"
    return bytes(mbr)


def partition_entries(
    parts: list[tuple[str, int, int, str | None]], disk_guid: str, seed: str | None
) -> bytes:
    """The 128 entry array of the primary GPT, one 128 byte record per partition."""
    entries = bytearray(TOTAL_ENTRIES * ENTRY_SIZE)
    for index, (name, first_lba, last_lba, _source) in enumerate(parts):
        record = bytearray(ENTRY_SIZE)
        record[0:16] = guid_bytes(PARTITION_TYPE)
        unique = _named_guid(seed, f"{disk_guid}:{name}")
        record[16:32] = guid_bytes(unique)
        struct.pack_into("<QQ", record, 32, first_lba, last_lba)
        struct.pack_into("<Q", record, 48, 0)  # attribute flags
        label = name.encode("utf-16-le")
        record[56 : 56 + len(label)] = label
        entries[index * ENTRY_SIZE : (index + 1) * ENTRY_SIZE] = record
    return bytes(entries)


def _named_guid(seed: str | None, name: str) -> str:
    if seed is None:
        return str(uuidlib.uuid4())
    return str(uuidlib.uuid5(uuidlib.NAMESPACE_URL, f"serapis-gpt:{seed}:{name}"))


def gpt_header(
    *,
    current_lba: int,
    backup_lba: int,
    first_usable: int,
    last_usable: int,
    disk_guid: str,
    entries_lba: int,
    entries_crc: int,
) -> bytes:
    """One 92 byte GPT header, with its CRC32 filled in."""
    header = bytearray(HEADER_SIZE)
    header[0:8] = GPT_SIGNATURE
    struct.pack_into("<I", header, 8, GPT_REVISION)
    struct.pack_into("<I", header, 12, HEADER_SIZE)
    # The CRC at offset 16 covers the header with that field zeroed, so it is
    # written last.
    struct.pack_into("<Q", header, 24, current_lba)
    struct.pack_into("<Q", header, 32, backup_lba)
    struct.pack_into("<Q", header, 40, first_usable)
    struct.pack_into("<Q", header, 48, last_usable)
    header[56:72] = guid_bytes(disk_guid)
    struct.pack_into("<Q", header, 72, entries_lba)
    struct.pack_into("<I", header, 80, TOTAL_ENTRIES)
    struct.pack_into("<I", header, 84, ENTRY_SIZE)
    struct.pack_into("<I", header, 88, entries_crc)
    struct.pack_into("<I", header, 16, zlib.crc32(bytes(header)) & 0xFFFF_FFFF)
    return bytes(header)


def layout(size_bytes: int) -> list[tuple[str, int, int, str | None]]:
    """Resolve the partition table into (name, first_lba, last_lba, source) rows.

    Starts are aligned to a 1 MiB boundary, the way sgdisk aligned the disk the
    M0 spike booted.
    """
    total_sectors = size_bytes // SECTOR
    first = ALIGN_SECTORS
    parts: list[tuple[str, int, int, str | None]] = []
    for name, size, source in PARTITIONS:
        count = size // SECTOR
        last = first + count - 1
        parts.append((name, first, last, source))
        first = align_up(first + count, ALIGN_SECTORS)
    last_usable = total_sectors - 34
    if parts[-1][2] > last_usable:
        raise ValueError(
            f"partitions need LBA {parts[-1][2]} but the disk ends at {last_usable}; "
            "increase --size"
        )
    return parts


def build(images: Path, super_path: Path, out: Path, size_bytes: int, seed: str | None) -> int:
    parts = layout(size_bytes)
    # Keep the disk GUID stable for a given seed but distinct from partition GUIDs.
    disk_guid = _named_guid(seed, "disk-guid")
    entries = partition_entries(parts, disk_guid, seed)
    entries_crc = zlib.crc32(entries) & 0xFFFF_FFFF

    total_sectors = size_bytes // SECTOR
    entries_sectors = TOTAL_ENTRIES * ENTRY_SIZE // SECTOR
    first_usable = 2 + entries_sectors
    last_usable = total_sectors - entries_sectors - 2
    backup_entries_lba = total_sectors - entries_sectors - 1

    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("wb") as disk:
        disk.truncate(size_bytes)
        disk.seek(0)
        disk.write(protective_mbr(total_sectors))
        disk.write(
            gpt_header(
                current_lba=1,
                backup_lba=total_sectors - 1,
                first_usable=first_usable,
                last_usable=last_usable,
                disk_guid=disk_guid,
                entries_lba=2,
                entries_crc=entries_crc,
            )
        )
        disk.seek(2 * SECTOR)
        disk.write(entries)

        for name, first_lba, last_lba, source in parts:
            if source is None:
                continue  # a zeroed partition, left as the sparse hole
            path = super_path if source == "super" else images / source
            if not path.exists():
                raise SystemExit(f"missing image for partition {name}: {path}")
            size = path.stat().st_size
            capacity = (last_lba - first_lba + 1) * SECTOR
            if size > capacity:
                raise SystemExit(
                    f"{path} is {size} bytes, partition {name} holds {capacity}"
                )
            # super.raw is several GiB, so stream it rather than reading it whole.
            disk.seek(first_lba * SECTOR)
            with path.open("rb") as source_file:
                for chunk in iter(lambda: source_file.read(1 << 20), b""):
                    disk.write(chunk)

        disk.seek(backup_entries_lba * SECTOR)
        disk.write(entries)
        disk.seek((total_sectors - 1) * SECTOR)
        disk.write(
            gpt_header(
                current_lba=total_sectors - 1,
                backup_lba=1,
                first_usable=first_usable,
                last_usable=last_usable,
                disk_guid=disk_guid,
                entries_lba=backup_entries_lba,
                entries_crc=entries_crc,
            )
        )

    print(f"wrote {out} ({size_bytes} bytes, {total_sectors} sectors), {len(parts)} partitions")
    for name, first_lba, last_lba, source in parts:
        filled = "empty" if source is None else (super_path if source == "super" else images / source)
        print(f"  {name:24} lba {first_lba:>9}-{last_lba:<9} {filled}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--images", type=Path, required=True, help="directory of extracted images")
    parser.add_argument(
        "--super",
        type=Path,
        default=None,
        help="raw super image (default: <images>/super.raw)",
    )
    parser.add_argument("--out", type=Path, required=True, help="the disk to write")
    parser.add_argument("--size", default="12GiB", help="disk size, e.g. 12GiB (default)")
    parser.add_argument(
        "--seed",
        default=None,
        help="derive GUIDs deterministically from this name instead of random",
    )
    args = parser.parse_args()

    super_path = args.super or (args.images / "super.raw")
    return build(args.images, super_path, args.out, parse_size(args.size), args.seed)


if __name__ == "__main__":
    sys.exit(main())
