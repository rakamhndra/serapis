//! The raw GPT disk a direct kernel boot needs (port of `tools/m0/build_gpt_disk.py`).
//!
//! Cuttlefish's `assemble_cvd` builds the GPT and the composite disks, but it refuses to run
//! without KVM, so a Windows host cannot assemble them. This module writes one raw GPT disk with
//! the by-name partitions Android's first-stage init looks up under `/dev/block/by-name`, and it
//! fills the read-only system partitions from the extracted image set. The layout and the
//! partition order match the disk the M0 spike booted; `frp` is required because
//! `PersistentDataBlockService` opens it at boot.
//!
//! Only the standard library is used. GUIDs are derived deterministically from a seed so the disk
//! is reproducible, and CRC-32 is implemented inline (no dependency).

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const SECTOR: u64 = 512;
const ALIGN_SECTORS: u64 = 2048; // partitions start on a 1 MiB boundary, as sgdisk does
const TOTAL_ENTRIES: u32 = 128;
const ENTRY_SIZE: u32 = 128;
const HEADER_SIZE: usize = 92;
const GPT_SIGNATURE: &[u8; 8] = b"EFI PART";
const GPT_REVISION: u32 = 0x0001_0000;
const PROTECTIVE_MBR_TYPE: u8 = 0xEE;
/// The type GUID sgdisk prints as code 8300, "Linux filesystem".
const PARTITION_TYPE: &str = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";
const MIB: u64 = 1024 * 1024;
const KIB: u64 = 1024;

/// Default disk size: 12 GiB.
pub const DEFAULT_SIZE: u64 = 12 * 1024 * MIB;

/// (name, size in bytes, source file in the image dir). A source of `None` is an empty partition;
/// `"super"` is filled from the raw super image.
const PARTITIONS: &[(&str, u64, Option<&str>)] = &[
    ("misc", MIB, None),
    ("boot_a", 64 * MIB, Some("boot.img")),
    ("boot_b", 64 * MIB, Some("boot.img")),
    ("init_boot_a", 8 * MIB, Some("init_boot.img")),
    ("init_boot_b", 8 * MIB, Some("init_boot.img")),
    ("vendor_boot_a", 64 * MIB, Some("vendor_boot.img")),
    ("vendor_boot_b", 64 * MIB, Some("vendor_boot.img")),
    ("vbmeta_a", 64 * KIB, Some("vbmeta.img")),
    ("vbmeta_b", 64 * KIB, Some("vbmeta.img")),
    ("vbmeta_system_a", 64 * KIB, Some("vbmeta_system.img")),
    ("vbmeta_system_b", 64 * KIB, Some("vbmeta_system.img")),
    (
        "vbmeta_vendor_dlkm_a",
        64 * KIB,
        Some("vbmeta_vendor_dlkm.img"),
    ),
    (
        "vbmeta_vendor_dlkm_b",
        64 * KIB,
        Some("vbmeta_vendor_dlkm.img"),
    ),
    (
        "vbmeta_system_dlkm_a",
        64 * KIB,
        Some("vbmeta_system_dlkm.img"),
    ),
    (
        "vbmeta_system_dlkm_b",
        64 * KIB,
        Some("vbmeta_system_dlkm.img"),
    ),
    ("super", 8192 * MIB, Some("super")),
    // userdata and metadata are left blank: the guest formats them on first boot. The shipped
    // userdata.img is an Android sparse image, not a filesystem, so writing it raw fails.
    ("userdata", 2048 * MIB, None),
    ("metadata", 64 * MIB, None),
    ("frp", MIB, None),
];

/// One row of the resolved partition table, for the log and for tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionRow {
    pub name: String,
    pub first_lba: u64,
    pub last_lba: u64,
    pub source: Option<PathBuf>,
}

/// Byte progress reported while copying partition data into the GPT disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GptProgress {
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// Failure while building the GPT disk.
#[derive(Debug)]
pub enum GptError {
    Io(io::Error),
    Cancelled,
}

impl std::fmt::Display for GptError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => std::fmt::Display::fmt(error, formatter),
            Self::Cancelled => formatter.write_str("GPT disk build cancelled"),
        }
    }
}

impl std::error::Error for GptError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Cancelled => None,
        }
    }
}

impl From<io::Error> for GptError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Encode a GUID string in the mixed-endian GPT byte order (the first three fields little-endian).
fn guid_bytes(value: &str) -> [u8; 16] {
    let hex: String = value.chars().filter(|c| *c != '-').collect();
    let mut raw = [0u8; 16];
    for (index, byte) in raw.iter_mut().enumerate() {
        let start = index * 2;
        *byte = u8::from_str_radix(&hex[start..start + 2], 16).unwrap_or(0);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&[raw[3], raw[2], raw[1], raw[0]]);
    out[4..6].copy_from_slice(&[raw[5], raw[4]]);
    out[6..8].copy_from_slice(&[raw[7], raw[6]]);
    out[8..16].copy_from_slice(&raw[8..16]);
    out
}

/// A deterministic UUID string for `name`, so the disk is reproducible for a seed.
fn named_guid(name: &str) -> String {
    let a = fnv1a64(name.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let b = fnv1a64(name.as_bytes(), 0x8422_2325_cbf2_9ce4);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_be_bytes());
    bytes[8..].copy_from_slice(&b.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // variant
    std::format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-\
         {:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn fnv1a64(bytes: &[u8], offset: u64) -> u64 {
    let mut hash = offset;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// CRC-32 (IEEE 802.3), the checksum the GPT header and entry array use.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    crc ^ 0xffff_ffff
}

fn align_up(value: u64, multiple: u64) -> u64 {
    value.div_ceil(multiple) * multiple
}

/// A resolved row: name, first LBA, last LBA, source file (`None` = empty).
type LayoutRow = (String, u64, u64, Option<&'static str>);

/// Resolve the fixed partition sizes into (name, first_lba, last_lba) rows for a disk.
fn layout(size_bytes: u64) -> io::Result<Vec<LayoutRow>> {
    let total_sectors = size_bytes / SECTOR;
    let mut first = ALIGN_SECTORS;
    let mut rows = Vec::with_capacity(PARTITIONS.len());
    for (name, size, source) in PARTITIONS {
        let count = size / SECTOR;
        let last = first + count - 1;
        rows.push(((*name).to_owned(), first, last, *source));
        first = align_up(first + count, ALIGN_SECTORS);
    }
    let last_usable = total_sectors.saturating_sub(34);
    let last = rows.last().map(|row| row.2).unwrap_or(0);
    if last > last_usable {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            std::format!(
                "partitions need LBA {last} but the disk ends at {last_usable}; increase the size"
            ),
        ));
    }
    Ok(rows)
}

fn protective_mbr(total_sectors: u64) -> [u8; SECTOR as usize] {
    let mut mbr = [0u8; SECTOR as usize];
    mbr[0x1BE + 4] = PROTECTIVE_MBR_TYPE;
    mbr[0x1BE + 8..0x1BE + 12].copy_from_slice(&1u32.to_le_bytes());
    let count = (total_sectors - 1).min(u64::from(u32::MAX)) as u32;
    mbr[0x1BE + 12..0x1BE + 16].copy_from_slice(&count.to_le_bytes());
    mbr[0x1FE] = 0x55;
    mbr[0x1FF] = 0xAA;
    mbr
}

fn gpt_header(
    current_lba: u64,
    backup_lba: u64,
    first_usable: u64,
    last_usable: u64,
    disk_guid: &str,
    entries_lba: u64,
    entries_crc: u32,
) -> [u8; HEADER_SIZE] {
    let mut header = [0u8; HEADER_SIZE];
    header[0..8].copy_from_slice(GPT_SIGNATURE);
    header[8..12].copy_from_slice(&GPT_REVISION.to_le_bytes());
    header[12..16].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
    header[24..32].copy_from_slice(&current_lba.to_le_bytes());
    header[32..40].copy_from_slice(&backup_lba.to_le_bytes());
    header[40..48].copy_from_slice(&first_usable.to_le_bytes());
    header[48..56].copy_from_slice(&last_usable.to_le_bytes());
    header[56..72].copy_from_slice(&guid_bytes(disk_guid));
    header[72..80].copy_from_slice(&entries_lba.to_le_bytes());
    header[80..84].copy_from_slice(&TOTAL_ENTRIES.to_le_bytes());
    header[84..88].copy_from_slice(&ENTRY_SIZE.to_le_bytes());
    header[88..92].copy_from_slice(&entries_crc.to_le_bytes());
    let check = crc32(&header);
    header[16..20].copy_from_slice(&check.to_le_bytes());
    header
}

fn partition_entries(rows: &[LayoutRow], seed: &str) -> Vec<u8> {
    let type_guid = guid_bytes(PARTITION_TYPE);
    let mut entries = vec![0u8; (TOTAL_ENTRIES * ENTRY_SIZE) as usize];
    for (index, (name, first, last, _)) in rows.iter().enumerate() {
        let base = index * ENTRY_SIZE as usize;
        entries[base..base + 16].copy_from_slice(&type_guid);
        entries[base + 16..base + 32]
            .copy_from_slice(&guid_bytes(&named_guid(&std::format!("{seed}:{name}"))));
        entries[base + 32..base + 40].copy_from_slice(&first.to_le_bytes());
        entries[base + 40..base + 48].copy_from_slice(&last.to_le_bytes());
        // base+48..56 is the attribute flags, left zero.
        for (offset, unit) in name.encode_utf16().take(36).enumerate() {
            entries[base + 56 + offset * 2..base + 58 + offset * 2]
                .copy_from_slice(&unit.to_le_bytes());
        }
    }
    entries
}

fn copy_stream(
    src: &Path,
    disk: &mut File,
    offset: u64,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(GptProgress),
    done: &mut u64,
    total_bytes: u64,
) -> Result<u64, GptError> {
    if is_cancelled() {
        return Err(GptError::Cancelled);
    }
    let mut file = File::open(src)?;
    disk.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut copied = 0u64;
    loop {
        if is_cancelled() {
            return Err(GptError::Cancelled);
        }
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let chunk = buffer
            .get(..read)
            .ok_or_else(|| io::Error::other("read exceeded the GPT copy buffer"))?;
        disk.write_all(chunk)?;
        let read_u64 = u64::try_from(read).map_err(|_| io::Error::other("read size overflowed"))?;
        copied = copied
            .checked_add(read_u64)
            .ok_or_else(|| io::Error::other("partition copy size overflowed"))?;
        *done = done
            .checked_add(read_u64)
            .ok_or_else(|| io::Error::other("GPT progress overflowed"))?;
        on_progress(GptProgress {
            done_bytes: *done,
            total_bytes,
        });
    }
    Ok(copied)
}

/// Write the GPT disk at `out`, filling the system partitions from `images` and `super_path`.
///
/// `seed` makes the GUIDs deterministic; pass a stable name so a rerun produces the same disk.
pub fn build_gpt_disk(
    images: &Path,
    super_path: &Path,
    out: &Path,
    size_bytes: u64,
    seed: &str,
) -> io::Result<Vec<PartitionRow>> {
    build_gpt_disk_with_progress(
        images,
        super_path,
        out,
        size_bytes,
        seed,
        &|| false,
        &mut |_| {},
    )
    .map_err(|error| match error {
        GptError::Io(error) => error,
        GptError::Cancelled => io::Error::new(io::ErrorKind::Interrupted, "GPT build cancelled"),
    })
}

/// Write the GPT disk with cooperative cancellation and copied-byte progress.
#[expect(
    clippy::too_many_lines,
    reason = "keeping the existing GPT writer and progress hooks in one function"
)]
pub fn build_gpt_disk_with_progress(
    images: &Path,
    super_path: &Path,
    out: &Path,
    size_bytes: u64,
    seed: &str,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(GptProgress),
) -> Result<Vec<PartitionRow>, GptError> {
    if is_cancelled() {
        return Err(GptError::Cancelled);
    }
    let rows = layout(size_bytes)?;
    let disk_guid = named_guid(&std::format!("{seed}:disk-guid"));
    let entries = partition_entries(&rows, seed);
    let entries_crc = crc32(&entries);
    let total_sectors = size_bytes / SECTOR;
    let entries_sectors = u64::from(TOTAL_ENTRIES * ENTRY_SIZE) / SECTOR;
    let first_usable = 2 + entries_sectors;
    let last_usable = total_sectors - entries_sectors - 2;
    let backup_entries_lba = total_sectors - entries_sectors - 1;

    let mut sources: Vec<Option<(PathBuf, u64)>> = Vec::with_capacity(rows.len());
    let mut total_bytes = 0u64;
    for (name, first, last, source) in &rows {
        let Some(source_name) = source else {
            sources.push(None);
            continue;
        };
        let path = if *source_name == "super" {
            super_path.to_path_buf()
        } else {
            images.join(source_name)
        };
        if !path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                std::format!("missing image for partition {name}: {}", path.display()),
            )
            .into());
        }
        let capacity = (last - first + 1) * SECTOR;
        let size = fs::metadata(&path)?.len();
        if size > capacity {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                std::format!(
                    "{} is {size} bytes, partition {name} holds {capacity}",
                    path.display()
                ),
            )
            .into());
        }
        total_bytes = total_bytes
            .checked_add(size)
            .ok_or_else(|| io::Error::other("GPT total size overflowed"))?;
        sources.push(Some((path, size)));
    }

    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut disk = File::create(out)?;
    disk.set_len(size_bytes)?;
    disk.seek(SeekFrom::Start(0))?;
    disk.write_all(&protective_mbr(total_sectors))?;
    disk.write_all(&gpt_header(
        1,
        total_sectors - 1,
        first_usable,
        last_usable,
        &disk_guid,
        2,
        entries_crc,
    ))?;
    disk.seek(SeekFrom::Start(2 * SECTOR))?;
    disk.write_all(&entries)?;

    let mut done = 0u64;
    on_progress(GptProgress {
        done_bytes: 0,
        total_bytes,
    });
    let mut resolved = Vec::with_capacity(rows.len());
    for ((name, first, last, _), source) in rows.iter().zip(sources.iter()) {
        let Some((path, _)) = source else {
            resolved.push(PartitionRow {
                name: name.clone(),
                first_lba: *first,
                last_lba: *last,
                source: None,
            });
            continue;
        };
        copy_stream(
            path,
            &mut disk,
            first * SECTOR,
            is_cancelled,
            on_progress,
            &mut done,
            total_bytes,
        )?;
        resolved.push(PartitionRow {
            name: name.clone(),
            first_lba: *first,
            last_lba: *last,
            source: Some(path.clone()),
        });
    }
    if is_cancelled() {
        return Err(GptError::Cancelled);
    }

    disk.seek(SeekFrom::Start(backup_entries_lba * SECTOR))?;
    disk.write_all(&entries)?;
    disk.seek(SeekFrom::Start((total_sectors - 1) * SECTOR))?;
    disk.write_all(&gpt_header(
        total_sectors - 1,
        1,
        first_usable,
        last_usable,
        &disk_guid,
        backup_entries_lba,
        entries_crc,
    ))?;
    disk.flush()?;
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_known_check_value() {
        // "123456789" is the standard CRC-32 check value.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn guid_bytes_reverses_the_first_three_fields() {
        let bytes = guid_bytes("0FC63DAF-8483-4772-8E79-3D69D8477DE4");
        assert_eq!(bytes[0..4], [0xAF, 0x3D, 0xC6, 0x0F]);
        assert_eq!(bytes[4..6], [0x83, 0x84]);
        assert_eq!(bytes[6..8], [0x72, 0x47]);
        assert_eq!(bytes[8..10], [0x8E, 0x79]);
    }

    #[test]
    fn named_guids_are_stable_and_distinct() {
        assert_eq!(named_guid("a"), named_guid("a"));
        assert_ne!(named_guid("a"), named_guid("b"));
        let text = named_guid("a");
        assert_eq!(text.len(), 36);
        assert_eq!(text.as_bytes()[8], b'-');
    }

    #[test]
    fn the_layout_starts_on_a_one_mib_boundary_and_fits() {
        let rows = layout(DEFAULT_SIZE).unwrap();
        assert_eq!(rows[0].1, ALIGN_SECTORS);
        assert_eq!(rows[0].0, "misc");
        for row in &rows {
            assert_eq!(row.1 % 512, 0, "start aligned to the 1 MiB sector boundary");
        }
        assert_eq!(rows.last().unwrap().0, "frp");
    }

    #[test]
    fn a_disk_too_small_is_rejected() {
        assert!(layout(1024 * MIB).is_err());
    }

    #[test]
    fn the_header_has_the_signature_and_a_valid_crc() {
        let header = gpt_header(1, 99, 34, 90, &named_guid("d"), 2, 0x1234_5678);
        assert_eq!(&header[0..8], GPT_SIGNATURE);
        let mut copy = header;
        copy[16..20].copy_from_slice(&[0, 0, 0, 0]);
        let expected = crc32(&copy);
        assert_eq!(&header[16..20], &expected.to_le_bytes());
    }

    #[test]
    fn build_gpt_disk_with_progress_cancels_before_start() {
        let error = build_gpt_disk_with_progress(
            std::path::Path::new("missing-images"),
            std::path::Path::new("missing-super"),
            std::path::Path::new("missing-out"),
            DEFAULT_SIZE,
            "test",
            &|| true,
            &mut |_| {},
        )
        .unwrap_err();
        assert!(matches!(error, GptError::Cancelled));
    }

    #[test]
    fn copy_stream_cancels_mid_partition() {
        let root = std::env::temp_dir().join(format!("serapis-gpt-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("src.img");
        let dst = root.join("disk.img");
        let len = 2 * 1024 * 1024usize;
        std::fs::write(&src, vec![0u8; len]).unwrap();
        let mut disk = File::create(&dst).unwrap();
        disk.set_len(len as u64).unwrap();
        let cancelled = std::cell::Cell::new(false);
        let mut done = 0u64;
        let error = copy_stream(
            &src,
            &mut disk,
            0,
            &|| cancelled.get(),
            &mut |progress| {
                if progress.done_bytes > 0 {
                    cancelled.set(true);
                }
            },
            &mut done,
            len as u64,
        )
        .unwrap_err();
        assert!(matches!(error, GptError::Cancelled));
        let _ = std::fs::remove_dir_all(&root);
    }
}
