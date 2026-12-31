//! Building the guest image set for a direct kernel boot.
//!
//! The Cuttlefish x86_64 images cannot be booted by handing crosvm
//! `super.img` and `vendor_boot.img`. The guest is assembled from several
//! pieces, each with its own container format:
//!
//! - `boot.img` holds the kernel as a bzImage at a 4 KiB offset.
//! - `vendor_boot.img` holds the vendor ramdisk as an LZ4 legacy stream, and a
//!   bootconfig section after it. Both are decoded here and re-emitted in the
//!   forms the kernel loader accepts: a gzip initramfs and a bootconfig with the
//!   kernel trailer.
//! - `super.img` is an Android sparse image. crosvm reads block devices by size,
//!   so it is expanded to a raw image first.
//!
//! Everything is a pure function of its input bytes except [`build`], so the
//! conversions are tested without a VM.

use std::fmt;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Size of the Android boot image header page used by these images.
pub const BOOT_PAGE: usize = 4096;

/// Where the kernel starts inside `boot.img`.
///
/// The header at offset 0 says `ANDROID!` but its version fields are zero; the
/// data begins at the first page, and `kernel_size` is the only field with a
/// value. The bzImage inside starts with `HdrS` at offset 0x202 of the 512 byte
/// setup block.
pub const BOOT_DATA_OFFSET: usize = BOOT_PAGE;

/// Signature of the x86 bzImage setup header.
const HDRS: &[u8] = b"HdrS";

/// First bytes of an LZ4 legacy stream.
const LZ4_LEGACY: &[u8] = b"\x02\x21\x4c\x18";

/// Largest block an LZ4 legacy stream can carry: `LZ4_compressBound(4 MiB)`, that is
/// `4 MiB + 4 MiB / 255 + 16`.
const LZ4_MAX_BLOCK: usize = 4_210_768;

/// First bytes of a sparse (Android ext4) image: `SPARSE_HEADER_MAGIC` in
/// `system/core/libsparse/sparse_format.h`.
const SPARSE_MAGIC: u32 = 0xED26_FF3A;

/// Trailer the kernel bootconfig parser requires at the end of an initrd.
const BOOTCONFIG_TRAILER: &[u8] = b"#BOOTCONFIG\n";

/// Progress phase reported while building the kernel, initramfs, and super image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildPhase {
    Kernel,
    Initramfs,
    SuperExpand,
    SuperCopy,
}

impl BuildPhase {
    /// Short human-readable phase name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Kernel => "kernel",
            Self::Initramfs => "initramfs",
            Self::SuperExpand => "super-expand",
            Self::SuperCopy => "super-copy",
        }
    }
}

/// Progress reported by [`build_with_progress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildProgress {
    pub phase: BuildPhase,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
}

/// Output of a build, one entry per artifact, for the log and for tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub name: String,
    pub bytes: u64,
    pub note: String,
}

#[derive(Debug)]
pub enum BuildError {
    Io {
        path: String,
        source: std::io::Error,
    },
    Format {
        path: String,
        detail: String,
    },
    Sparse {
        path: String,
        detail: String,
    },
    Cancelled,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::Io { path, source } => write!(f, "{path}: {source}"),
            BuildError::Format { path, detail } => write!(f, "{path}: {detail}"),
            BuildError::Sparse { path, detail } => write!(f, "{path}: {detail}"),
            BuildError::Cancelled => f.write_str("image build cancelled"),
        }
    }
}

impl std::error::Error for BuildError {}

fn io(path: &Path, source: std::io::Error) -> BuildError {
    BuildError::Io {
        path: path.display().to_string(),
        source,
    }
}

fn format_error(path: &Path, detail: impl Into<String>) -> BuildError {
    BuildError::Format {
        path: path.display().to_string(),
        detail: detail.into(),
    }
}

fn word(data: &[u8], offset: usize) -> u32 {
    let mut bytes = [0u8; 4];
    if let Some(slice) = data.get(offset..offset + 4) {
        bytes.copy_from_slice(slice);
    }
    u32::from_le_bytes(bytes)
}

fn align_to(value: usize, page: usize) -> usize {
    if page == 0 {
        value
    } else {
        value.div_ceil(page) * page
    }
}

/// Extract the bzImage from an Android `boot.img`.
///
/// The kernel is copied as is. The setup stub inside it decompresses the
/// payload, so nothing in the compressed stream needs to be understood here.
pub fn extract_kernel(boot_img: &[u8]) -> Result<Vec<u8>, BuildError> {
    let path = Path::new("boot.img");
    if boot_img.len() < BOOT_DATA_OFFSET + 64 {
        return Err(format_error(path, "shorter than one boot page"));
    }
    if &boot_img[0..8] != b"ANDROID!" {
        return Err(format_error(
            path,
            std::format!("magic is {:02x?}, expected ANDROID!", &boot_img[0..8]),
        ));
    }
    let kernel_size = word(boot_img, 8) as usize;
    if kernel_size == 0 {
        return Err(format_error(path, "kernel_size is 0 in the header"));
    }
    let end = BOOT_DATA_OFFSET + kernel_size;
    if end > boot_img.len() {
        return Err(format_error(
            path,
            std::format!(
                "header says {kernel_size} bytes of kernel, image only has {}",
                boot_img.len() - BOOT_DATA_OFFSET
            ),
        ));
    }
    let kernel = &boot_img[BOOT_DATA_OFFSET..end];
    // Cuttlefish images zero the 0xAA55 signature, so the HdrS header is what
    // identifies a bzImage here, not the two bytes before it.
    let setup = kernel
        .windows(HDRS.len())
        .position(|window| window == HDRS)
        .ok_or_else(|| format_error(path, "kernel has no HdrS setup header"))?;
    if setup < 0x202 {
        return Err(format_error(
            path,
            "HdrS is too close to the start to be a setup header",
        ));
    }
    Ok(kernel.to_vec())
}

/// Decode an LZ4 legacy stream.
///
/// The stream in `vendor_boot.img` starts with `0x184C2102` and a 4 byte field
/// that reads 3,009,577, which is neither the stream size nor the block size, so
/// that field is skipped and the real framing follows: each block is
/// `[u32 size][LZ4 block]`. A zero size, a size past the input or the block size
/// limit, or a block that does not decode, ends the stream: the rest is padding.
/// Decoding also stops once `stop_at` bytes have been produced.
///
/// An error means the input is not an LZ4 legacy stream at all, not that the
/// stream ended early.
pub fn lz4_legacy_decode(src: &[u8], stop_at: Option<usize>) -> Result<Vec<u8>, String> {
    if src.len() < 8 || &src[0..4] != LZ4_LEGACY {
        return Err(std::format!(
            "not an LZ4 legacy stream: {:02x?}",
            &src[..src.len().min(4)]
        ));
    }
    let mut out = Vec::new();
    let mut pos = 4usize;
    loop {
        if stop_at.is_some_and(|limit| out.len() >= limit) || pos + 4 > src.len() {
            break;
        }
        let size = word(src, pos) as usize;
        let start = pos + 4;
        let end = start.saturating_add(size);
        if size == 0 || size > LZ4_MAX_BLOCK || end > src.len() {
            break;
        }
        let Ok(bytes) = lz4_block_decode(&src[start..end], stop_at, &out) else {
            break;
        };
        let reached = stop_at.is_some_and(|limit| bytes.len() >= limit);
        out = bytes;
        pos = end;
        if reached {
            break;
        }
    }
    Ok(out)
}

/// Decode one LZ4 block, continuing the output buffer `prefix`.
///
/// `stop_at` counts total output bytes. A block always contributes at least one
/// token, so a limit at or below the prefix length only applies after the token
/// has been read; testing it first would turn a one-block stream into nothing.
fn lz4_block_decode(src: &[u8], stop_at: Option<usize>, prefix: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = prefix.to_vec();
    let mut pos = 0usize;
    while pos + 1 < src.len() {
        if out.len() > prefix.len() && stop_at.is_some_and(|limit| out.len() >= limit) {
            break;
        }
        let token = src[pos];
        pos += 1;
        let mut literal = usize::from(token >> 4);
        if literal == 15 {
            loop {
                let byte = *src.get(pos).ok_or("literal length runs past input")?;
                pos += 1;
                literal += usize::from(byte);
                if byte != 255 {
                    break;
                }
            }
        }
        let end = pos.checked_add(literal).ok_or("literal length overflow")?;
        if end > src.len() {
            return Err(std::format!("literal run at {pos} runs past input"));
        }
        out.extend_from_slice(&src[pos..end]);
        pos = end;
        if stop_at.is_some_and(|limit| out.len() >= limit) {
            break;
        }
        if pos + 2 > src.len() {
            break;
        }
        let offset = usize::from(src[pos]) | (usize::from(src[pos + 1]) << 8);
        pos += 2;
        if offset == 0 {
            break;
        }
        if offset > out.len() {
            return Err(std::format!(
                "match offset {offset} at input {pos}, output {}",
                out.len()
            ));
        }
        let mut len = usize::from(token & 0x0F);
        if len == 15 {
            loop {
                let byte = *src.get(pos).ok_or("match length runs past input")?;
                pos += 1;
                len += usize::from(byte);
                if byte != 255 {
                    break;
                }
            }
        }
        len += 4;
        let start = out.len() - offset;
        for index in 0..len {
            let byte = out[start + index];
            out.push(byte);
        }
    }
    Ok(out)
}

/// Walk a newc cpio archive and return its length up to and including the trailer.
///
/// The decoded ramdisk has bytes after the trailer that no member claims, so the
/// archive length comes from the trailer, not from the buffer end.
pub fn cpio_length(data: &[u8]) -> Result<usize, String> {
    let mut pos = 0usize;
    loop {
        if pos + 110 > data.len() {
            return Err(std::format!("archive ends at {pos} without a trailer"));
        }
        if &data[pos..pos + 6] != b"070701" {
            return Err(std::format!(
                "no newc magic at {pos}, found {:02x?}",
                &data[pos..(pos + 6).min(data.len())]
            ));
        }
        let namesize = hex8(&data[pos + 94..pos + 102])?;
        let filesize = hex8(&data[pos + 54..pos + 62])?;
        let name_start = pos + 110;
        let name_end = name_start
            .checked_add(namesize)
            .filter(|end| *end <= data.len())
            .ok_or_else(|| std::format!("member name at {pos} runs past input"))?;
        let name = if namesize > 0 {
            &data[name_start..name_end - 1]
        } else {
            &data[0..0]
        };
        pos = align4(name_end);
        if name == b"TRAILER!!!" {
            // The trailer carries no data, so its `filesize` field is not part of the archive.
            // `pos` is already the aligned end of the trailer name, which is the archive length.
            // Bound it: a truncated archive must be an error here, not an out-of-range length
            // that a caller slicing `data[..length]` would panic on.
            if pos > data.len() {
                return Err(std::format!(
                    "trailer ends at {pos}, past the {} byte input",
                    data.len()
                ));
            }
            return Ok(pos);
        }
        pos = align4(pos.saturating_add(filesize));
    }
}

fn align4(value: usize) -> usize {
    (value + 3) & !3
}

fn hex8(field: &[u8]) -> Result<usize, String> {
    let text = std::str::from_utf8(field).map_err(|_| "cpio field is not ASCII")?;
    usize::from_str_radix(text, 16).map_err(|_| std::format!("bad cpio hex {text:?}"))
}

/// The parsed `vendor_boot_img_hdr_v4` from `system/tools/mkbootimg`.
///
/// Fields are read by offset, not by casting a struct, so the reader stays
/// correct even where the C layout would insert padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VendorBootHeader {
    pub version: u32,
    pub page_size: u32,
    pub kernel_addr: u32,
    pub ramdisk_addr: u32,
    pub vendor_ramdisk_size: u32,
    pub cmdline: [u8; 2048],
    pub tags_addr: u32,
    pub name: [u8; 16],
    pub header_size: u32,
    pub dtb_size: u32,
    pub dtb_addr: u64,
    pub table_entry_size: u32,
    pub table_entry_num: u32,
    pub table_size: u32,
    pub bootconfig_size: u32,
}

impl VendorBootHeader {
    // Field offsets of `struct vendor_boot_img_hdr_v4` in
    // `system/tools/mkbootimg/include/bootimg/bootimg.h`. Read by offset, not by
    // casting the struct, so a C layout mistake cannot shift every later field.
    /// Offset of `tags_addr`, right after `cmdline[2048]`.
    const TAGS_ADDR: usize = 2076;
    /// Offset of `name[16]`, right after `tags_addr`.
    const NAME: usize = 2080;
    /// Offset of `header_size`; `dtb_size` and the 8 byte `dtb_addr` follow it.
    const V4_FIELDS: usize = 2096;
    /// Offset of `dtb_size`, right after `header_size`.
    const DTB_SIZE: usize = 2100;
    /// Offset of the 8 byte `dtb_addr`.
    const DTB_ADDR: usize = 2104;
    /// Offset of `vendor_ramdisk_table_size`.
    const TABLE_SIZE: usize = 2112;
    /// Offset of `vendor_ramdisk_table_entry_num`: the number of entries.
    const TABLE_ENTRY_NUM: usize = 2116;
    /// Offset of `vendor_ramdisk_table_entry_size`: the size of one entry, not
    /// the size of the table.
    const TABLE_ENTRY_SIZE: usize = 2120;
    /// Offset of `vendor_bootconfig_size`.
    const BOOTCONFIG_SIZE: usize = 2124;

    pub fn parse(image: &[u8]) -> Result<Self, BuildError> {
        let path = Path::new("vendor_boot.img");
        if image.len() < Self::BOOTCONFIG_SIZE + 4 || &image[0..8] != b"VNDRBOOT" {
            return Err(format_error(path, "not a VNDRBOOT image"));
        }
        let version = word(image, 8);
        if version != 4 {
            return Err(format_error(
                path,
                std::format!("vendor boot header v{version}, only v4 is supported"),
            ));
        }
        let mut dtb_addr = [0u8; 8];
        dtb_addr.copy_from_slice(&image[Self::DTB_ADDR..Self::DTB_ADDR + 8]);
        let mut header = Self {
            version,
            page_size: word(image, 12),
            kernel_addr: word(image, 16),
            ramdisk_addr: word(image, 20),
            vendor_ramdisk_size: word(image, 24),
            cmdline: [0; 2048],
            tags_addr: word(image, Self::TAGS_ADDR),
            name: [0; 16],
            header_size: word(image, Self::V4_FIELDS),
            dtb_size: word(image, Self::DTB_SIZE),
            dtb_addr: u64::from_le_bytes(dtb_addr),
            table_entry_size: word(image, Self::TABLE_ENTRY_SIZE),
            table_entry_num: word(image, Self::TABLE_ENTRY_NUM),
            table_size: word(image, Self::TABLE_SIZE),
            bootconfig_size: word(image, Self::BOOTCONFIG_SIZE),
        };
        header.cmdline.copy_from_slice(&image[28..28 + 2048]);
        header
            .name
            .copy_from_slice(&image[Self::NAME..Self::NAME + 16]);
        if header.page_size == 0 || !header.page_size.is_power_of_two() {
            return Err(format_error(
                path,
                std::format!("page size {} is not a power of two", header.page_size),
            ));
        }
        Ok(header)
    }

    /// The kernel command line the header records, without trailing zeros.
    pub fn cmdline_text(&self) -> String {
        let end = self
            .cmdline
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(2048);
        String::from_utf8_lossy(&self.cmdline[..end])
            .trim()
            .to_owned()
    }

    /// Offset of the vendor ramdisk, the first section after the header.
    pub fn data_offset(&self) -> usize {
        align_to(self.header_size as usize, self.page_size as usize)
    }

    /// Offset of the vendor ramdisk table.
    ///
    /// The v4 layout, per `unpack_vendor_boot_image`, is: the header, then the
    /// vendor ramdisk fragments placed back to back, then the dtb, then the
    /// ramdisk table, then the bootconfig. Each section starts on a page
    /// boundary measured from the start of the image, and the table is sized by
    /// its own field, not by entry count times entry size.
    pub fn table_offset(&self) -> usize {
        let page = self.page_size as usize;
        let ramdisk = self.data_offset() + align_to(self.vendor_ramdisk_size as usize, page);
        ramdisk + align_to(self.dtb_size as usize, page)
    }

    /// Offset of the bootconfig text.
    pub fn bootconfig_offset(&self) -> usize {
        self.table_offset() + align_to(self.table_size as usize, self.page_size as usize)
    }
}

/// Decode one vendor ramdisk fragment.
///
/// A v4 image keeps the ramdisk as one or more compressed fragments, placed
/// back to back in the data region; each one is an LZ4 legacy stream (magic
/// `02 21 4c 18`) or a gzip member.
pub fn decode_fragment(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.starts_with(LZ4_LEGACY) {
        lz4_legacy_decode(data, None)
    } else if data.starts_with(&[0x1F, 0x8B]) {
        gunzip(data)
    } else {
        Err(std::format!(
            "unknown ramdisk compression, first bytes {:02x?}",
            &data[..data.len().min(4)]
        ))
    }
}

/// The vendor ramdisk as the gzip initramfs crosvm passes on `--initrd`.
///
/// The decoded stream carries the cpio archive followed by padding, so only the
/// bytes up to the trailer are kept.
pub fn vendor_ramdisk(vendor_boot: &[u8]) -> Result<Vec<u8>, BuildError> {
    let path = Path::new("vendor_boot.img");
    let header = VendorBootHeader::parse(vendor_boot)?;
    let start = header.data_offset();
    let end = start
        .checked_add(header.vendor_ramdisk_size as usize)
        .filter(|end| *end <= vendor_boot.len())
        .ok_or_else(|| format_error(path, "vendor ramdisk runs past the image"))?;
    let decoded =
        decode_fragment(&vendor_boot[start..end]).map_err(|detail| format_error(path, detail))?;
    let length = cpio_length(&decoded).map_err(|detail| format_error(path, detail))?;
    Ok(gzip_stored(&decoded[..length]))
}

/// The bootconfig text recorded in `vendor_boot.img`.
///
/// A build with no bootconfig records a size of zero, which means an empty
/// text, not an error.
pub fn vendor_bootconfig_text(vendor_boot: &[u8]) -> Result<Vec<u8>, BuildError> {
    let path = Path::new("vendor_boot.img");
    let header = VendorBootHeader::parse(vendor_boot)?;
    let size = header.bootconfig_size as usize;
    if size == 0 {
        return Ok(Vec::new());
    }
    let start = header.bootconfig_offset();
    let end = start
        .checked_add(size)
        .filter(|end| *end <= vendor_boot.len())
        .ok_or_else(|| format_error(path, "bootconfig runs past the image"))?;
    Ok(vendor_boot[start..end].to_vec())
}

/// Append a `bootconfig` section to an initramfs.
///
/// The kernel reads the bootconfig from the tail of the initrd, not from a
/// separate file:
///
/// ```text
/// [initrd][bootconfig][padding][size(le32)][checksum(le32)][#BOOTCONFIG\n]
/// ```
///
/// The size counts the text plus its null padding, and the padding is chosen so
/// the 20 byte footer starts on a four byte boundary in the file, because the
/// kernel reads the size and checksum as `u32` from guest memory. The checksum
/// is the sum of the section bytes, not of little endian words: the kernel adds
/// one byte at a time in `xbc_calc_checksum` (`include/linux/bootconfig.h`).
/// Without this section every `androidboot.*` key is silently dropped.
pub fn bootconfig_append(initrd: &[u8], text: &[u8]) -> Vec<u8> {
    let mut section = text.to_vec();
    section.push(0);
    let footer = 8 + BOOTCONFIG_TRAILER.len();
    while !(initrd.len() + section.len() + footer).is_multiple_of(4) {
        section.push(0);
    }
    let checksum = section
        .iter()
        .fold(0u32, |sum, byte| sum.wrapping_add(u32::from(*byte)));
    let mut out = Vec::with_capacity(initrd.len() + section.len() + footer);
    out.extend_from_slice(initrd);
    out.extend_from_slice(&section);
    out.extend_from_slice(&(section.len() as u32).to_le_bytes());
    out.extend_from_slice(&checksum.to_le_bytes());
    out.extend_from_slice(BOOTCONFIG_TRAILER);
    out
}

const CRC_TABLE: [u32; 256] = crc_table();

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                0xEDB8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc = CRC_TABLE[((crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

/// Pack `data` as a gzip member of stored (uncompressed) deflate blocks.
///
/// The build has no third-party dependency and the payload is read into memory
/// anyway, so a stored stream keeps this small and honest. The CRC and size
/// trailer are real: gzip readers verify both.
pub fn gzip_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65_535 * 5 + 32);
    out.extend_from_slice(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xFF]);
    let mut remaining = data;
    loop {
        let chunk = remaining.len().min(65_535);
        let last = chunk == remaining.len();
        out.push(u8::from(last));
        out.extend_from_slice(&(chunk as u16).to_le_bytes());
        out.extend_from_slice(&(!(chunk as u16)).to_le_bytes());
        out.extend_from_slice(&remaining[..chunk]);
        remaining = &remaining[chunk..];
        if last {
            break;
        }
    }
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

/// Read the first member of a gzip file (RFC 1952, deflate per RFC 1951).
///
/// A vendor ramdisk fragment may be gzip instead of LZ4. Only the first member
/// is decoded and the CRC and size trailer is checked, so a corrupt fragment
/// fails here rather than in the guest.
pub fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 18 || !data.starts_with(&[0x1F, 0x8B]) {
        return Err("not a gzip file".to_owned());
    }
    let method = data[2];
    if method != 8 {
        return Err(std::format!("compression method {method} is not deflate"));
    }
    let flags = data[3];
    let mut pos = 10usize;
    if flags & 0x04 != 0 {
        let extra = usize::from(u16::from_le_bytes(
            data.get(pos..pos + 2)
                .ok_or("truncated gzip extra length")?
                .try_into()
                .map_err(|_| "truncated gzip extra length")?,
        ));
        pos += 2 + extra;
    }
    for mask in [0x08u8, 0x10u8] {
        if flags & mask != 0 {
            let end = data
                .get(pos..)
                .and_then(|rest| rest.iter().position(|byte| *byte == 0))
                .ok_or("unterminated gzip header name")?;
            pos += end + 1;
        }
    }
    if flags & 0x02 != 0 {
        pos += 2;
    }
    if pos > data.len() {
        return Err("gzip header runs past the input".to_owned());
    }
    let (out, used) = inflate(&data[pos..])?;
    let end = pos + used;
    let trailer = data.get(end..end + 8).ok_or("gzip trailer is missing")?;
    let crc = u32::from_le_bytes(trailer[0..4].try_into().map_err(|_| "gzip trailer")?);
    let size = u32::from_le_bytes(trailer[4..8].try_into().map_err(|_| "gzip trailer")?);
    if crc != crc32(&out) {
        return Err(std::format!("gzip CRC {crc:#010x} does not match the data"));
    }
    if size != out.len() as u32 {
        return Err(std::format!(
            "gzip size {size} does not match {}",
            out.len()
        ));
    }
    Ok(out)
}

struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self, String> {
        let mut count = [0u16; 16];
        for length in lengths {
            count[usize::from(*length)] += 1;
        }
        count[0] = 0;
        let mut left = 1i32;
        for used in &count[1..] {
            left = (left << 1) - i32::from(*used);
            if left < 0 {
                return Err("over-subscribed Huffman code".to_owned());
            }
        }
        let mut offsets = [0u16; 16];
        for length in 1..15 {
            offsets[length + 1] = offsets[length] + count[length];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (value, length) in lengths.iter().enumerate() {
            if *length != 0 {
                symbol[usize::from(offsets[usize::from(*length)])] = value as u16;
                offsets[usize::from(*length)] += 1;
            }
        }
        Ok(Self { count, symbol })
    }

    /// Read one code from the bit reader and return the symbol it stands for.
    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, String> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for length in 1..16 {
            code |= bits.need(1)? as i32;
            let count = i32::from(self.count[length]);
            if code - first < count {
                return Ok(self.symbol[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid Huffman code".to_owned())
    }
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buffer: u32,
    bits: u32,
}

impl Bits<'_> {
    fn need(&mut self, count: u32) -> Result<u32, String> {
        while self.bits < count {
            let byte = *self.data.get(self.pos).ok_or("deflate data ends early")?;
            self.buffer |= u32::from(byte) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
        let value = self.buffer & ((1 << count) - 1);
        self.buffer >>= count;
        self.bits -= count;
        Ok(value)
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed_trees() -> (Huffman, Huffman) {
    let mut literals = [0u8; 288];
    for (index, length) in literals.iter_mut().enumerate() {
        *length = match index {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let distances = [5u8; 30];
    (
        Huffman::new(&literals).expect("the fixed literal tree is valid"),
        Huffman::new(&distances).expect("the fixed distance tree is valid"),
    )
}

/// Inflate one raw deflate stream and return the bytes used.
fn inflate(data: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let mut bits = Bits {
        data,
        pos: 0,
        buffer: 0,
        bits: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.need(1)? == 1;
        let kind = bits.need(2)?;
        match kind {
            0 => {
                bits.buffer = 0;
                bits.bits = 0;
                let header = data
                    .get(bits.pos..bits.pos + 4)
                    .ok_or("truncated stored block")?;
                let len = u32::from(u16::from_le_bytes([header[0], header[1]]));
                let nlen = u32::from(u16::from_le_bytes([header[2], header[3]]));
                if len != !nlen & 0xFFFF {
                    return Err("stored block length does not match its complement".to_owned());
                }
                bits.pos += 4;
                let end = bits.pos + len as usize;
                out.extend_from_slice(data.get(bits.pos..end).ok_or("truncated stored block")?);
                bits.pos = end;
            }
            1 => {
                let (literals, distances) = fixed_trees();
                symbols(&mut bits, &literals, &distances, &mut out)?;
            }
            2 => {
                let hlit = bits.need(5)? as usize + 257;
                let hdist = bits.need(5)? as usize + 1;
                let hclen = bits.need(4)? as usize + 4;
                let mut code_lengths = [0u8; 19];
                for order in CODE_ORDER.iter().take(hclen) {
                    code_lengths[*order] = bits.need(3)? as u8;
                }
                let code_tree = Huffman::new(&code_lengths)?;
                let mut lengths = vec![0u8; hlit + hdist];
                let mut index = 0;
                while index < lengths.len() {
                    match code_tree.decode(&mut bits)? {
                        symbol @ 0..=15 => {
                            lengths[index] = symbol as u8;
                            index += 1;
                        }
                        16 => {
                            let previous = *index
                                .checked_sub(1)
                                .and_then(|at| lengths.get(at))
                                .ok_or("code length repeat before any length")?;
                            let repeat = 3 + bits.need(2)? as usize;
                            let end = index + repeat;
                            lengths
                                .get_mut(index..end)
                                .ok_or("code lengths run past the table")?
                                .fill(previous);
                            index = end;
                        }
                        repeat_symbol @ (17 | 18) => {
                            let repeat = if repeat_symbol == 17 {
                                3 + bits.need(3)? as usize
                            } else {
                                11 + bits.need(7)? as usize
                            };
                            let end = index + repeat;
                            lengths
                                .get_mut(index..end)
                                .ok_or("code lengths run past the table")?
                                .fill(0);
                            index = end;
                        }
                        _ => return Err("invalid code length symbol".to_owned()),
                    }
                }
                let literals = Huffman::new(&lengths[..hlit])?;
                let distances = Huffman::new(&lengths[hlit..])?;
                symbols(&mut bits, &literals, &distances, &mut out)?;
            }
            _ => return Err("reserved deflate block type".to_owned()),
        }
        if last {
            break;
        }
    }
    let used = bits.pos - (bits.bits / 8) as usize;
    Ok((out, used))
}

fn symbols(
    bits: &mut Bits<'_>,
    literals: &Huffman,
    distances: &Huffman,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    loop {
        let symbol = literals.decode(bits)?;
        match symbol {
            0..=255 => out.push(symbol as u8),
            256 => return Ok(()),
            257..=285 => {
                let index = usize::from(symbol - 257);
                let length = usize::from(LENGTH_BASE[index])
                    + bits.need(u32::from(LENGTH_EXTRA[index]))? as usize;
                let index = usize::from(distances.decode(bits)?);
                if index >= DIST_BASE.len() {
                    return Err("invalid distance symbol".to_owned());
                }
                let distance = usize::from(DIST_BASE[index])
                    + bits.need(u32::from(DIST_EXTRA[index]))? as usize;
                if distance > out.len() {
                    return Err("distance reaches before the output start".to_owned());
                }
                let start = out.len() - distance;
                for offset in 0..length {
                    let byte = out[start + offset];
                    out.push(byte);
                }
            }
            _ => return Err("invalid literal symbol".to_owned()),
        }
    }
}

/// Expand an Android sparse image into a raw image stream.
///
/// The header is `sparse_header` from `system/core/libsparse/sparse_format.h`:
/// magic, major, minor, file header size, chunk header size, block size, block
/// count, chunk count, checksum. Each `chunk_header` is: type, reserved, chunk
/// block count, total size.
///
/// | type | meaning | payload |
/// |---|---|---|
/// | 0xCAC1 | raw | `total_size - 12` bytes copied as is |
/// | 0xCAC2 | fill | one 4 byte pattern repeated for the whole chunk |
/// | 0xCAC3 | don't care | zeros |
pub fn expand_sparse(src: &mut impl Read, dst: &mut impl Write) -> Result<u64, String> {
    expand_sparse_with_progress(src, dst, &|| false, &mut |_, _| {}).map_err(|error| match error {
        SparseFailure::Cancelled => "cancelled".to_owned(),
        SparseFailure::Message(detail) => detail,
    })
}

enum SparseFailure {
    Cancelled,
    Message(String),
}

/// Expand a sparse image with cancellation and byte progress.
fn expand_sparse_with_progress(
    src: &mut impl Read,
    dst: &mut impl Write,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<u64, SparseFailure> {
    let mut header = [0u8; 28];
    src.read_exact(&mut header).map_err(|error| {
        SparseFailure::Message(std::format!("cannot read sparse header: {error}"))
    })?;
    let magic = word(&header, 0);
    if magic != SPARSE_MAGIC {
        return Err(SparseFailure::Message(std::format!(
            "not a sparse image: magic {magic:#010x}"
        )));
    }
    let major = u16::from_le_bytes([header[4], header[5]]);
    let file_header_size = usize::from(u16::from_le_bytes([header[8], header[9]]));
    let chunk_header_size = usize::from(u16::from_le_bytes([header[10], header[11]]));
    let block_size = word(&header, 12) as usize;
    let block_count = u64::from(word(&header, 16));
    let chunks = word(&header, 20);
    if major != 1 {
        return Err(SparseFailure::Message(std::format!(
            "sparse major version {major} is not supported"
        )));
    }
    if !(file_header_size >= 28 && chunk_header_size >= 12 && block_size.is_power_of_two()) {
        return Err(SparseFailure::Message(std::format!(
            "sparse header sizes are wrong: file {file_header_size}, chunk {chunk_header_size}, block {block_size}"
        )));
    }
    let total = block_count
        .checked_mul(block_size as u64)
        .ok_or_else(|| SparseFailure::Message("sparse image size overflowed".to_owned()))?;
    let mut skip = vec![0u8; file_header_size - 28];
    src.read_exact(&mut skip).map_err(|error| {
        SparseFailure::Message(std::format!(
            "cannot read the rest of the file header: {error}"
        ))
    })?;

    let mut written = 0u64;
    let mut block = vec![0u8; block_size];
    for _ in 0..chunks {
        if is_cancelled() {
            return Err(SparseFailure::Cancelled);
        }
        let mut chunk = vec![0u8; chunk_header_size];
        src.read_exact(&mut chunk).map_err(|error| {
            SparseFailure::Message(std::format!("cannot read a chunk header: {error}"))
        })?;
        let kind = u16::from_le_bytes([chunk[0], chunk[1]]);
        let chunk_blocks = u64::from(word(&chunk, 4));
        let total_size = word(&chunk, 8) as usize;
        let payload = total_size
            .checked_sub(chunk_header_size)
            .ok_or_else(|| SparseFailure::Message("chunk is smaller than its header".to_owned()))?;
        let bytes = chunk_blocks * block_size as u64;
        match kind {
            0xCAC1 => {
                if payload as u64 != bytes {
                    return Err(SparseFailure::Message(std::format!(
                        "raw chunk holds {payload}, declares {bytes}"
                    )));
                }
                let mut left = payload;
                let mut piece = vec![0u8; (1 << 20).min(payload.max(1))];
                while left > 0 {
                    if is_cancelled() {
                        return Err(SparseFailure::Cancelled);
                    }
                    let take = left.min(piece.len());
                    src.read_exact(&mut piece[..take]).map_err(|error| {
                        SparseFailure::Message(std::format!("raw chunk body: {error}"))
                    })?;
                    dst.write_all(&piece[..take])
                        .map_err(|error| SparseFailure::Message(std::format!("write: {error}")))?;
                    left -= take;
                }
            }
            0xCAC2 => {
                if payload != 4 {
                    return Err(SparseFailure::Message(std::format!(
                        "fill chunk payload is {payload}, expected 4"
                    )));
                }
                let mut pattern = [0u8; 4];
                src.read_exact(&mut pattern).map_err(|error| {
                    SparseFailure::Message(std::format!("fill pattern: {error}"))
                })?;
                for (index, byte) in block.iter_mut().enumerate() {
                    *byte = pattern[index % 4];
                }
                write_blocks(dst, &block, bytes).map_err(SparseFailure::Message)?;
            }
            0xCAC3 => {
                block.fill(0);
                write_blocks(dst, &block, bytes).map_err(SparseFailure::Message)?;
            }
            0xCAC4 => {
                return Err(SparseFailure::Message(
                    "CRC32 chunk: unsupported".to_owned(),
                ));
            }
            other => {
                return Err(SparseFailure::Message(std::format!(
                    "unknown chunk type {other:#06x}"
                )));
            }
        }
        written = written
            .checked_add(bytes)
            .ok_or_else(|| SparseFailure::Message("sparse output size overflowed".to_owned()))?;
        on_progress(written, total);
    }
    if written != total {
        return Err(SparseFailure::Message(std::format!(
            "wrote {written} bytes, header says {total}"
        )));
    }
    Ok(written)
}

fn write_blocks(dst: &mut impl Write, block: &[u8], bytes: u64) -> Result<(), String> {
    let mut left = bytes;
    while left > 0 {
        let take = (left as usize).min(block.len());
        dst.write_all(&block[..take])
            .map_err(|error| std::format!("write: {error}"))?;
        left -= take as u64;
    }
    Ok(())
}

/// Serapis's own `androidboot.*` text for the direct kernel boot.
///
/// The file header records the provenance. A build can replace it with
/// [`build`]'s override argument; the vendor_boot text is always appended after
/// whichever base is used, so the image's own `androidboot.hardware` wins.
pub const DEFAULT_BOOTCONFIG: &[u8] = include_bytes!("../data/bootconfig.txt");

/// Join two bootconfig texts into one section, line by line.
///
/// Empty lines are dropped and every kept line ends in exactly one newline. The
/// kernel rejects a bootconfig that defines the same key twice, so a key that
/// both sources name keeps one line: the later source wins, which is why the
/// vendor_boot text is appended last.
fn merge_bootconfig(first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut lines: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for source in [first, second] {
        for line in source.split(|byte| *byte == b'\n') {
            let line = trim_ascii(line);
            if line.is_empty() {
                continue;
            }
            // Comments are never keys, so they cannot collide with anything.
            if line[0] == b'#' {
                lines.push((Vec::new(), line.to_vec()));
                continue;
            }
            let key = bootconfig_key(line);
            let position = lines
                .iter()
                .position(|(existing, _)| !existing.is_empty() && *existing == key);
            match position {
                // Move the redefined key to the end so a comment stays next to
                // the key it precedes.
                Some(index) => {
                    lines.remove(index);
                    lines.push((key, line.to_vec()));
                }
                None => lines.push((key, line.to_vec())),
            }
        }
    }
    let mut text = Vec::new();
    for (_, line) in lines {
        text.extend_from_slice(&line);
        text.push(b'\n');
    }
    text
}

/// The key of a bootconfig line: the text before the first `=`, trimmed.
fn bootconfig_key(line: &[u8]) -> Vec<u8> {
    let end = line
        .iter()
        .position(|byte| *byte == b'=')
        .unwrap_or(line.len());
    trim_ascii(&line[..end]).to_vec()
}

fn trim_ascii(mut line: &[u8]) -> &[u8] {
    while let Some((first, rest)) = line.split_first() {
        if !first.is_ascii_whitespace() {
            break;
        }
        line = rest;
    }
    while let Some((last, rest)) = line.split_last() {
        if !last.is_ascii_whitespace() {
            break;
        }
        line = rest;
    }
    line
}

/// Build the artifacts a direct kernel boot needs.
///
/// `bootconfig_override` replaces [`DEFAULT_BOOTCONFIG`]; pass `None` to use
/// the committed default. The vendor_boot text is appended in both cases.
pub fn build(
    vendor: &Path,
    out: &Path,
    bootconfig_override: Option<&[u8]>,
) -> Result<Vec<Artifact>, BuildError> {
    build_with_progress(vendor, out, bootconfig_override, &|| false, &mut |_| {})
}

fn cancelled(is_cancelled: &dyn Fn() -> bool) -> Result<(), BuildError> {
    if is_cancelled() {
        Err(BuildError::Cancelled)
    } else {
        Ok(())
    }
}

fn write_artifact(
    path: &Path,
    bytes: &[u8],
    phase: BuildPhase,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(BuildProgress),
) -> Result<(), BuildError> {
    cancelled(is_cancelled)?;
    let mut file = fs::File::create(path).map_err(|error| io(path, error))?;
    let total =
        u64::try_from(bytes.len()).map_err(|_| format_error(path, "artifact size overflowed"))?;
    on_progress(BuildProgress {
        phase,
        done_bytes: 0,
        total_bytes: Some(total),
    });
    let mut done = 0u64;
    for chunk in bytes.chunks(1024 * 1024) {
        cancelled(is_cancelled)?;
        file.write_all(chunk).map_err(|error| io(path, error))?;
        let chunk_len = u64::try_from(chunk.len())
            .map_err(|_| format_error(path, "artifact chunk size overflowed"))?;
        done = done
            .checked_add(chunk_len)
            .ok_or_else(|| format_error(path, "artifact progress overflowed"))?;
        on_progress(BuildProgress {
            phase,
            done_bytes: done,
            total_bytes: Some(total),
        });
    }
    file.flush().map_err(|error| io(path, error))?;
    Ok(())
}

fn copy_artifact(
    src: &Path,
    dst: &Path,
    phase: BuildPhase,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(BuildProgress),
) -> Result<u64, BuildError> {
    cancelled(is_cancelled)?;
    let mut input = fs::File::open(src).map_err(|error| io(src, error))?;
    let total = input.metadata().map_err(|error| io(src, error))?.len();
    let mut output = fs::File::create(dst).map_err(|error| io(dst, error))?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut done = 0u64;
    on_progress(BuildProgress {
        phase,
        done_bytes: 0,
        total_bytes: Some(total),
    });
    loop {
        cancelled(is_cancelled)?;
        let read = input.read(&mut buffer).map_err(|error| io(src, error))?;
        if read == 0 {
            break;
        }
        let chunk = buffer
            .get(..read)
            .ok_or_else(|| format_error(src, "read exceeded the copy buffer"))?;
        output.write_all(chunk).map_err(|error| io(dst, error))?;
        let read_u64 =
            u64::try_from(read).map_err(|_| format_error(src, "read size overflowed"))?;
        done = done
            .checked_add(read_u64)
            .ok_or_else(|| format_error(src, "copy progress overflowed"))?;
        on_progress(BuildProgress {
            phase,
            done_bytes: done,
            total_bytes: Some(total),
        });
    }
    output.flush().map_err(|error| io(dst, error))?;
    Ok(done)
}

/// Build the boot artifacts with cooperative cancellation and byte progress.
pub fn build_with_progress(
    vendor: &Path,
    out: &Path,
    bootconfig_override: Option<&[u8]>,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(BuildProgress),
) -> Result<Vec<Artifact>, BuildError> {
    cancelled(is_cancelled)?;
    fs::create_dir_all(out).map_err(|error| io(out, error))?;
    let mut artifacts = Vec::new();

    let boot_path = vendor.join("boot.img");
    let boot = fs::read(&boot_path).map_err(|error| io(&boot_path, error))?;
    let kernel = extract_kernel(&boot)?;
    let kernel_path = out.join("kernel.bin");
    write_artifact(
        &kernel_path,
        &kernel,
        BuildPhase::Kernel,
        is_cancelled,
        on_progress,
    )?;
    artifacts.push(Artifact {
        name: "kernel.bin".to_owned(),
        bytes: kernel.len() as u64,
        note: "bzImage from boot.img, at its 4 KiB offset".to_owned(),
    });

    let vendor_boot_path = vendor.join("vendor_boot.img");
    let vendor_boot = fs::read(&vendor_boot_path).map_err(|error| io(&vendor_boot_path, error))?;
    let ramdisk = vendor_ramdisk(&vendor_boot)?;
    let vendor_text = vendor_bootconfig_text(&vendor_boot)?;
    let base = bootconfig_override.unwrap_or(DEFAULT_BOOTCONFIG);
    let bootconfig = merge_bootconfig(base, &vendor_text);
    let initrd = bootconfig_append(&ramdisk, &bootconfig);
    let initrd_path = out.join("initramfs.img");
    write_artifact(
        &initrd_path,
        &initrd,
        BuildPhase::Initramfs,
        is_cancelled,
        on_progress,
    )?;
    artifacts.push(Artifact {
        name: "initramfs.img".to_owned(),
        bytes: initrd.len() as u64,
        note: std::format!(
            "gzip vendor ramdisk plus a {}-byte bootconfig section",
            bootconfig.len()
        ),
    });
    let text_path = out.join("bootconfig.txt");
    write_artifact(
        &text_path,
        &bootconfig,
        BuildPhase::Initramfs,
        is_cancelled,
        on_progress,
    )?;
    artifacts.push(Artifact {
        name: "bootconfig.txt".to_owned(),
        bytes: bootconfig.len() as u64,
        note: "merged bootconfig text, shown here for reading; the kernel gets it in initramfs.img"
            .to_owned(),
    });

    let super_path = vendor.join("super.img");
    if super_path.exists() {
        let raw_path = out.join("super.raw");
        let mut file = fs::File::open(&super_path).map_err(|error| io(&super_path, error))?;
        let mut head = [0u8; 4];
        file.read_exact(&mut head)
            .map_err(|error| io(&super_path, error))?;
        file.seek(SeekFrom::Start(0))
            .map_err(|error| io(&super_path, error))?;
        let bytes = if word(&head, 0) == SPARSE_MAGIC {
            let raw_path_for_error = raw_path.clone();
            let mut raw =
                fs::File::create(&raw_path).map_err(|error| io(&raw_path_for_error, error))?;
            expand_sparse_with_progress(&mut file, &mut raw, is_cancelled, &mut |done, total| {
                on_progress(BuildProgress {
                    phase: BuildPhase::SuperExpand,
                    done_bytes: done,
                    total_bytes: Some(total),
                });
            })
            .map_err(|failure| match failure {
                SparseFailure::Cancelled => BuildError::Cancelled,
                SparseFailure::Message(detail) => BuildError::Sparse {
                    path: super_path.display().to_string(),
                    detail,
                },
            })?
        } else {
            copy_artifact(
                &super_path,
                &raw_path,
                BuildPhase::SuperCopy,
                is_cancelled,
                on_progress,
            )?
        };
        artifacts.push(Artifact {
            name: "super.raw".to_owned(),
            bytes,
            note: "super.img expanded to a raw block device image".to_owned(),
        });
    }
    cancelled(is_cancelled)?;
    Ok(artifacts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_kernel() -> Vec<u8> {
        let mut kernel = vec![0u8; 0x400];
        kernel[0x1FE] = 0x55;
        kernel[0x1FF] = 0xAA;
        kernel[0x202..0x206].copy_from_slice(b"HdrS");
        kernel
    }

    fn boot_image(kernel: &[u8]) -> Vec<u8> {
        let mut image = vec![0u8; BOOT_DATA_OFFSET + kernel.len()];
        image[0..8].copy_from_slice(b"ANDROID!");
        image[8..12].copy_from_slice(&(kernel.len() as u32).to_le_bytes());
        image[BOOT_DATA_OFFSET..].copy_from_slice(kernel);
        image
    }

    fn newc_header(name: &str, size: usize) -> String {
        std::format!(
            "070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
            0,
            0o100644,
            0,
            0,
            1,
            0,
            size,
            0,
            0,
            0,
            0,
            name.len() + 1,
            0
        )
    }

    fn cpio(members: &[(&str, &[u8])], pad_to_record: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, body) in members {
            out.extend_from_slice(newc_header(name, body.len()).as_bytes());
            out.extend_from_slice(name.as_bytes());
            out.push(0);
            while out.len() % 4 != 0 {
                out.push(0);
            }
            out.extend_from_slice(body);
            while out.len() % 4 != 0 {
                out.push(0);
            }
        }
        out.extend_from_slice(newc_header("TRAILER!!!", 0).as_bytes());
        out.extend_from_slice(b"TRAILER!!!\0");
        while out.len() % 4 != 0 {
            out.push(0);
        }
        if pad_to_record {
            while out.len() % 512 != 0 {
                out.push(0);
            }
        }
        out
    }

    /// Wrap `payload` in LZ4 legacy blocks: `[u32 size][block]` after the magic.
    ///
    /// Each block holds up to 0xFF00 bytes of literals, which is enough to
    /// exercise multi-block decoding without a compressor.
    fn lz4_literals(payload: &[u8]) -> Vec<u8> {
        let mut stream = vec![0x02, 0x21, 0x4C, 0x18];
        let mut rest = payload;
        loop {
            let take = rest.len().min(0xFF00);
            if take == 0 {
                stream.extend_from_slice(&[0, 0, 0, 0]);
                return stream;
            }
            let mut block = Vec::new();
            if take < 15 {
                block.push(u8::try_from(take << 4).unwrap());
            } else {
                block.push(0xF0);
                let mut extra = take - 15;
                loop {
                    let byte = u8::try_from(extra.min(255)).unwrap();
                    block.push(byte);
                    extra -= usize::from(byte);
                    if byte != 255 {
                        break;
                    }
                }
            }
            block.extend_from_slice(&rest[..take]);
            stream.extend_from_slice(&(block.len() as u32).to_le_bytes());
            stream.extend_from_slice(&block);
            rest = &rest[take..];
            if rest.is_empty() {
                // A zero size ends the stream, as the vendor image's padding does.
                stream.extend_from_slice(&[0, 0, 0, 0]);
                return stream;
            }
        }
    }

    /// A legacy stream with one block, for tests that build a block by hand.
    fn lz4_stream(block: &[u8]) -> Vec<u8> {
        let mut stream = vec![0x02, 0x21, 0x4C, 0x18];
        stream.extend_from_slice(&(block.len() as u32).to_le_bytes());
        stream.extend_from_slice(block);
        stream.extend_from_slice(&[0, 0, 0, 0]);
        stream
    }

    const VENDOR_PAGE: usize = 2048;
    const VENDOR_RAMDISK: usize = 0x1000;
    const VENDOR_DTB: usize = 72;

    /// A v4 vendor image with the section order of `unpack_vendor_boot_image`:
    /// header, ramdisk fragments, dtb, ramdisk table, bootconfig.
    fn vendor_image(bootconfig: &[u8]) -> Vec<u8> {
        const TABLE: usize = 108;
        let ramdisk_at = align_to(2128, VENDOR_PAGE);
        let dtb_at = ramdisk_at + align_to(VENDOR_RAMDISK, VENDOR_PAGE);
        let table_at = dtb_at + align_to(VENDOR_DTB, VENDOR_PAGE);
        let text_at = table_at + align_to(TABLE, VENDOR_PAGE);
        let mut image = vec![0u8; text_at + bootconfig.len()];
        image[0..8].copy_from_slice(b"VNDRBOOT");
        image[8..12].copy_from_slice(&4u32.to_le_bytes());
        image[12..16].copy_from_slice(&(VENDOR_PAGE as u32).to_le_bytes());
        image[24..28].copy_from_slice(&(VENDOR_RAMDISK as u32).to_le_bytes());
        image[28..28 + 18].copy_from_slice(b"console=ttyS0 init");
        image[2096..2100].copy_from_slice(&2128u32.to_le_bytes());
        image[2100..2104].copy_from_slice(&(VENDOR_DTB as u32).to_le_bytes());
        image[2104..2112].copy_from_slice(&0x11F0_0000u64.to_le_bytes());
        // One ramdisk entry of 108 bytes, then the bootconfig size.
        image[2112..2116].copy_from_slice(&(TABLE as u32).to_le_bytes());
        image[2116..2120].copy_from_slice(&1u32.to_le_bytes());
        image[2120..2124].copy_from_slice(&108u32.to_le_bytes());
        image[2124..2128].copy_from_slice(&(bootconfig.len() as u32).to_le_bytes());
        image[text_at..text_at + bootconfig.len()].copy_from_slice(bootconfig);
        image
    }

    #[test]
    fn kernel_is_the_bzimage_after_the_boot_page() {
        let kernel = fake_kernel();
        assert_eq!(extract_kernel(&boot_image(&kernel)).unwrap(), kernel);
    }

    #[test]
    fn a_boot_image_without_hdrs_is_rejected() {
        let error = extract_kernel(&boot_image(&[0u8; 0x400])).unwrap_err();
        assert!(error.to_string().contains("HdrS"), "{error}");
    }

    #[test]
    fn a_truncated_kernel_is_rejected() {
        let kernel = fake_kernel();
        let mut image = boot_image(&kernel);
        image.truncate(BOOT_DATA_OFFSET + 0x100);
        let error = extract_kernel(&image).unwrap_err();
        assert!(error.to_string().contains("only has"), "{error}");
    }

    #[test]
    fn cpio_length_stops_at_the_trailer_not_the_buffer_end() {
        let archive = cpio(&[("init", b"x")], false);
        let mut padded = archive.clone();
        padded.extend_from_slice(&[0xFF; 64]);
        assert_eq!(cpio_length(&padded).unwrap(), archive.len());
    }

    #[test]
    fn cpio_without_trailer_is_an_error() {
        let archive = cpio(&[("init", b"x")], false);
        let error = cpio_length(&archive[..120]).unwrap_err();
        assert!(error.contains("trailer"), "{error}");
    }

    #[test]
    fn cpio_length_never_returns_more_than_the_buffer() {
        // A truncated archive must be an error, never a length past the buffer: the caller slices
        // `data[..length]`, so an out-of-range length would panic instead of a build error.
        let archive = cpio(&[("init", b"x")], false);
        for cut in 0..archive.len() {
            if let Ok(length) = cpio_length(&archive[..cut]) {
                assert!(length <= cut, "length {length} exceeds buffer {cut}");
            }
        }
    }

    #[test]
    fn lz4_literal_only_block_roundtrips() {
        let payload = b"070701hello";
        let mut block = vec![u8::try_from(payload.len() << 4).unwrap()];
        block.extend_from_slice(payload);
        assert_eq!(
            lz4_legacy_decode(&lz4_stream(&block), None).unwrap(),
            payload
        );
    }

    #[test]
    fn lz4_overlapping_match_repeats() {
        // literal "ab", then a match of length 6 at offset 2: "abababab".
        let mut block = vec![0x22];
        block.extend_from_slice(b"ab");
        block.extend_from_slice(&2u16.to_le_bytes());
        assert_eq!(
            lz4_legacy_decode(&lz4_stream(&block), None).unwrap(),
            b"abababab"
        );
    }

    #[test]
    fn lz4_bad_offset_ends_the_stream() {
        // A corrupt block looks like padding to the vendor image: the decoder
        // keeps what it produced and stops rather than failing the build.
        let mut block = vec![0x20];
        block.extend_from_slice(b"hi");
        block.extend_from_slice(&9u16.to_le_bytes());
        assert_eq!(
            lz4_legacy_decode(&lz4_stream(&block), None).unwrap(),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn lz4_zero_size_ends_the_stream() {
        let stream = lz4_literals(b"abcd");
        assert_eq!(lz4_legacy_decode(&stream, None).unwrap(), b"abcd");
    }

    #[test]
    fn lz4_size_past_the_input_ends_the_stream() {
        let mut stream = lz4_literals(b"abcd");
        let tail = stream.len();
        stream[tail - 4..].copy_from_slice(&0x1000u32.to_le_bytes());
        assert_eq!(lz4_legacy_decode(&stream, None).unwrap(), b"abcd");
    }

    #[test]
    fn lz4_rejects_a_foreign_magic() {
        let error = lz4_legacy_decode(b"LZ4block", None).unwrap_err();
        assert!(error.contains("not an LZ4 legacy stream"), "{error}");
    }

    #[test]
    fn lz4_stop_at_keeps_only_the_archive() {
        let archive = cpio(&[("init", b"x")], false);
        let decoded = lz4_legacy_decode(&lz4_literals(&archive), Some(archive.len())).unwrap();
        assert_eq!(decoded, archive);
    }

    #[test]
    fn lz4_second_block_continues_the_first() {
        let payload: Vec<u8> = (0u32..0xC000)
            .map(|value| u8::try_from(value % 251).unwrap())
            .collect();
        let decoded = lz4_legacy_decode(&lz4_literals(&payload), None).unwrap();
        assert_eq!(decoded, payload);
    }

    #[test]
    fn vendor_header_reads_cmdline_and_config_size() {
        let text = b"androidboot.a=1\n";
        let image = vendor_image(text);
        let header = VendorBootHeader::parse(&image).unwrap();
        assert_eq!(header.version, 4);
        assert_eq!(header.page_size, 2048);
        assert_eq!(header.header_size, 2128);
        assert_eq!(header.dtb_size, 72);
        assert_eq!(header.dtb_addr, 0x11F0_0000);
        assert_eq!(header.table_size, 108);
        assert_eq!(header.table_entry_num, 1);
        assert_eq!(header.table_entry_size, 108);
        assert_eq!(header.cmdline_text(), "console=ttyS0 init");
        assert_eq!(header.bootconfig_size, 16);
        // The 2128 byte header fills two pages, then one page each for the
        // ramdisk, the dtb and the ramdisk table.
        assert_eq!(header.data_offset(), 4096);
        assert_eq!(header.table_offset(), 10240);
        assert_eq!(header.bootconfig_offset(), 12288);
        let start = header.bootconfig_offset();
        let size = header.bootconfig_size as usize;
        assert!(
            start + size <= image.len(),
            "text {start}+{size} past image {} (data {} table {} ramdisk {} dtb {})",
            image.len(),
            header.data_offset(),
            header.table_offset(),
            header.vendor_ramdisk_size,
            header.dtb_size
        );
        assert_eq!(&image[start..start + size], text);
    }

    #[test]
    fn a_vendor_image_without_bootconfig_has_empty_text() {
        let image = vendor_image(b"");
        let header = VendorBootHeader::parse(&image).unwrap();
        assert_eq!(header.bootconfig_size, 0);
        assert_eq!(vendor_bootconfig_text(&image).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn vendor_ramdisk_is_a_gzip_cpio() {
        let ramdisk = cpio(&[("init", b"x")], true);
        let stream = lz4_literals(&ramdisk);
        let mut image = vec![0u8; VENDOR_RAMDISK + stream.len()];
        image[0..8].copy_from_slice(b"VNDRBOOT");
        image[8..12].copy_from_slice(&4u32.to_le_bytes());
        image[12..16].copy_from_slice(&(VENDOR_PAGE as u32).to_le_bytes());
        image[24..28].copy_from_slice(&(stream.len() as u32).to_le_bytes());
        image[2096..2100].copy_from_slice(&2128u32.to_le_bytes());
        image[VENDOR_RAMDISK..].copy_from_slice(&stream);
        let gz = vendor_ramdisk(&image).unwrap();
        assert_eq!(&gz[0..3], &[0x1F, 0x8B, 0x08]);
        // The ramdisk is trimmed to the cpio trailer, so the padding after it
        // is not part of the gzip member.
        let archived = &ramdisk[..cpio_length(&ramdisk).unwrap()];
        let crc = u32::from_le_bytes(gz[gz.len() - 8..gz.len() - 4].try_into().unwrap());
        assert_eq!(crc, crc32(archived));
        let size = u32::from_le_bytes(gz[gz.len() - 4..].try_into().unwrap());
        assert_eq!(size as usize, archived.len());
    }

    #[test]
    fn a_gzip_fragment_is_decoded_like_an_lz4_one() {
        let archive = cpio(&[("init", b"gzip payload")], false);
        assert_eq!(decode_fragment(&gzip_stored(&archive)).unwrap(), archive);
    }

    #[test]
    fn a_fragment_with_an_unknown_format_is_rejected() {
        let error = decode_fragment(b"plain bytes").unwrap_err();
        assert!(error.contains("unknown ramdisk compression"), "{error}");
    }

    /// A real deflate stream: Python's gzip at level 9, which emits dynamic
    /// Huffman blocks, for "the quick brown fox jumps over the lazy dog. "
    /// repeated 40 times.
    const DYNAMIC_GZIP: &[u8] = &[
        0x1F, 0x8B, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0x2B, 0xC9, 0x48, 0x55, 0x28,
        0x2C, 0xCD, 0x4C, 0xCE, 0x56, 0x48, 0x2A, 0xCA, 0x2F, 0xCF, 0x53, 0x48, 0xCB, 0xAF, 0x50,
        0xC8, 0x2A, 0xCD, 0x2D, 0x28, 0x56, 0xC8, 0x2F, 0x4B, 0x2D, 0x52, 0x28, 0x01, 0x4A, 0xE7,
        0x24, 0x56, 0x55, 0x2A, 0xA4, 0xE4, 0xA7, 0xEB, 0x81, 0x79, 0xA3, 0x8A, 0x47, 0x15, 0x8F,
        0x2A, 0x1E, 0x55, 0x3C, 0xAA, 0x78, 0x54, 0xF1, 0x30, 0x52, 0x0C, 0x00, 0xA4, 0xBB, 0x76,
        0xFD, 0x08, 0x07, 0x00, 0x00,
    ];

    fn dynamic_plain() -> Vec<u8> {
        let mut plain = Vec::new();
        for _ in 0..40 {
            plain.extend_from_slice(b"the quick brown fox jumps over the lazy dog. ");
        }
        plain
    }

    #[test]
    fn gunzip_reads_a_dynamic_huffman_stream() {
        assert_eq!(gunzip(DYNAMIC_GZIP).unwrap(), dynamic_plain());
    }

    #[test]
    fn gunzip_reads_a_stored_stream() {
        let data = b"stored gzip payload".repeat(3);
        assert_eq!(gunzip(&gzip_stored(&data)).unwrap(), data);
    }

    #[test]
    fn gunzip_rejects_a_corrupt_crc() {
        let mut gz = gzip_stored(b"crc checked");
        let at = gz.len() - 8;
        gz[at] ^= 0xFF;
        let error = gunzip(&gz).unwrap_err();
        assert!(error.contains("CRC"), "{error}");
    }

    #[test]
    fn bootconfig_is_appended_to_the_initrd_the_way_the_kernel_reads_it() {
        let initrd = b"initrd bytes";
        let text = b"androidboot.hardware=test";
        let out = bootconfig_append(initrd, text);
        assert!(out.starts_with(initrd));
        let trailer_at = out.len() - BOOTCONFIG_TRAILER.len();
        assert_eq!(&out[trailer_at..], BOOTCONFIG_TRAILER);
        let size_at = trailer_at - 8;
        let size = u32::from_le_bytes(out[size_at..size_at + 4].try_into().unwrap()) as usize;
        // The text, its terminal null and enough padding to put the footer on a
        // four byte boundary after this twelve byte initrd.
        assert_eq!(size, 28);
        let section = &out[initrd.len()..size_at];
        assert_eq!(section.len(), size);
        assert_eq!(&section[..text.len()], text);
        assert!(section[text.len()..].iter().all(|byte| *byte == 0));
        let checksum = u32::from_le_bytes(
            out[trailer_at - 4..trailer_at]
                .try_into()
                .expect("four checksum bytes"),
        );
        // The kernel adds one byte at a time, so a word sum is not the answer.
        let expected = section
            .iter()
            .fold(0u32, |sum, byte| sum.wrapping_add(u32::from(*byte)));
        assert_eq!(checksum, expected);
        let word_sum = section.chunks(4).fold(0u32, |sum, chunk| {
            sum.wrapping_add(u32::from_le_bytes(
                chunk.try_into().expect("a four byte word"),
            ))
        });
        assert_ne!(
            checksum, word_sum,
            "the fixture must distinguish a byte sum from a word sum"
        );
    }

    #[test]
    fn an_empty_bootconfig_still_adds_a_section() {
        let out = bootconfig_append(b"x", b"");
        let footer = 8 + BOOTCONFIG_TRAILER.len();
        let size_at = out.len() - footer;
        let size = u32::from_le_bytes(out[size_at..size_at + 4].try_into().unwrap()) as usize;
        let checksum = u32::from_le_bytes(out[size_at + 4..size_at + 8].try_into().unwrap());
        assert_eq!(size, 3);
        assert_eq!(checksum, 0);
        assert_eq!(
            &out[out.len() - BOOTCONFIG_TRAILER.len()..],
            BOOTCONFIG_TRAILER
        );
        assert!(out[1..size_at].iter().all(|byte| *byte == 0));
        assert_eq!((1 + size + footer) % 4, 0);
    }

    #[test]
    fn merge_keeps_both_sources_in_order_and_drops_blank_lines() {
        let merged = merge_bootconfig(b"a=1\n\n  b=2  \n", b"c=3\n");
        assert_eq!(merged, b"a=1\nb=2\nc=3\n");
    }

    #[test]
    fn merge_of_an_empty_source_changes_nothing() {
        assert_eq!(merge_bootconfig(b"", b"x=1"), b"x=1\n");
        assert_eq!(merge_bootconfig(b"x=1", b""), b"x=1\n");
    }

    #[test]
    fn the_default_bootconfig_is_not_empty_and_ends_with_a_newline() {
        assert!(!DEFAULT_BOOTCONFIG.is_empty());
        assert_eq!(DEFAULT_BOOTCONFIG.last(), Some(&b'\n'));
    }

    #[test]
    fn the_default_bootconfig_boots_permissive_for_the_agent() {
        let text = std::str::from_utf8(DEFAULT_BOOTCONFIG).expect("the bootconfig is ASCII");
        assert!(
            text.contains("androidboot.selinux=permissive"),
            "the alpha boots permissive so the guest agent can use /dev/hvc3"
        );
    }

    #[test]
    fn merge_keeps_one_line_per_key_and_the_later_source_wins() {
        let merged = merge_bootconfig(b"a=1\nb=2\n", b"b=3\nc=4\n");
        assert_eq!(merged, b"a=1\nb=3\nc=4\n");
    }

    #[test]
    fn merge_keeps_comments_that_look_like_keys() {
        let merged = merge_bootconfig(b"# a=1\nx=2\n", b"# a=1\nx=3\n");
        assert_eq!(merged, b"# a=1\n# a=1\nx=3\n");
    }

    /// The kernel rejects a bootconfig that defines a key twice, so the default
    /// and the vendor text together must define each key once.
    #[test]
    fn the_merged_default_and_vendor_text_define_each_key_once() {
        const VENDOR_TEXT: &[u8] = b"androidboot.hardware=cutf_cvm\n\
kernel.vmw_vsock_virtio_transport_common.virtio_transport_max_vsock_pkt_buf_size=16384\n";
        let merged = merge_bootconfig(DEFAULT_BOOTCONFIG, VENDOR_TEXT);
        let text = std::str::from_utf8(&merged).expect("the bootconfig is ASCII");
        let mut keys = std::collections::HashSet::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let key = line
                .split('=')
                .next()
                .expect("a key before the equals sign");
            assert!(keys.insert(key.trim()), "duplicate key {key:?}");
        }
        assert!(text.contains("androidboot.hardware=cutf_cvm\n"));
        assert!(text.contains("androidboot.fstab_suffix=cf.f2fs.hctr2\n"));
    }

    #[test]
    fn gzip_stored_carries_a_real_crc_and_size() {
        let blob = gzip_stored(b"hello ramdisk");
        assert_eq!(&blob[0..3], &[0x1F, 0x8B, 0x08]);
        let crc = u32::from_le_bytes(blob[blob.len() - 8..blob.len() - 4].try_into().unwrap());
        assert_eq!(crc, crc32(b"hello ramdisk"));
        let size = u32::from_le_bytes(blob[blob.len() - 4..].try_into().unwrap());
        assert_eq!(size, 13);
    }

    fn sparse(chunks: &[(u16, u32, &[u8])], blocks: u32) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&SPARSE_MAGIC.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&28u16.to_le_bytes());
        out.extend_from_slice(&12u16.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&blocks.to_le_bytes());
        out.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for (kind, chunk_blocks, body) in chunks {
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&chunk_blocks.to_le_bytes());
            out.extend_from_slice(&((12 + body.len()) as u32).to_le_bytes());
            out.extend_from_slice(body);
        }
        out
    }

    #[test]
    fn the_sparse_magic_is_the_android_format_value() {
        // `SPARSE_HEADER_MAGIC` in `system/core/libsparse/sparse_format.h`. The bytes on disk are
        // `3a ff 26 ed`; a wrong constant made `image build` copy a sparse `super.img` verbatim.
        assert_eq!(SPARSE_MAGIC, 0xed26_ff3a);
    }

    #[test]
    fn a_real_sparse_header_is_recognised_and_expanded() {
        // The header written with the literal Android magic, not the constant, so a wrong
        // constant cannot make this pass by matching itself.
        let mut image = Vec::new();
        image.extend_from_slice(&[0x3a, 0xff, 0x26, 0xed]);
        image.extend_from_slice(&1u16.to_le_bytes()); // major
        image.extend_from_slice(&0u16.to_le_bytes()); // minor
        image.extend_from_slice(&28u16.to_le_bytes()); // file header size
        image.extend_from_slice(&12u16.to_le_bytes()); // chunk header size
        image.extend_from_slice(&4u32.to_le_bytes()); // block size
        image.extend_from_slice(&1u32.to_le_bytes()); // block count
        image.extend_from_slice(&1u32.to_le_bytes()); // chunk count
        image.extend_from_slice(&0u32.to_le_bytes()); // checksum
        image.extend_from_slice(&0xCAC1u16.to_le_bytes()); // raw chunk
        image.extend_from_slice(&0u16.to_le_bytes());
        image.extend_from_slice(&1u32.to_le_bytes()); // one block
        image.extend_from_slice(&16u32.to_le_bytes()); // total size
        image.extend_from_slice(b"WXYZ");

        let mut out = Vec::new();
        let bytes = expand_sparse(&mut std::io::Cursor::new(image), &mut out).unwrap();
        assert_eq!(bytes, 4);
        assert_eq!(out, b"WXYZ");
    }

    #[test]
    fn sparse_raw_fill_and_dont_care_expand() {
        let image = sparse(
            &[
                (0xCAC1, 1, b"ABCD"),
                (0xCAC2, 2, &[0x11, 0x22, 0x33, 0x44]),
                (0xCAC3, 1, b""),
            ],
            4,
        );
        let mut out = Vec::new();
        let bytes = expand_sparse(&mut std::io::Cursor::new(image), &mut out).unwrap();
        assert_eq!(bytes, 16);
        assert_eq!(&out[0..4], b"ABCD");
        assert_eq!(
            &out[4..12],
            &[0x11, 0x22, 0x33, 0x44, 0x11, 0x22, 0x33, 0x44]
        );
        assert_eq!(&out[12..16], &[0, 0, 0, 0]);
    }

    #[test]
    fn sparse_total_size_must_match_the_header() {
        let image = sparse(&[(0xCAC1, 1, b"ABCD")], 9);
        let mut out = Vec::new();
        let error = expand_sparse(&mut std::io::Cursor::new(image), &mut out).unwrap_err();
        assert!(error.contains("header says 36"), "{error}");
    }

    #[test]
    fn sparse_rejects_foreign_magic() {
        let mut out = Vec::new();
        let error = expand_sparse(&mut std::io::Cursor::new(vec![0u8; 32]), &mut out).unwrap_err();
        assert!(error.contains("not a sparse image"), "{error}");
    }

    #[test]
    fn build_with_progress_cancels_before_start() {
        let root =
            std::env::temp_dir().join(format!("serapis-image-cancel-start-{}", std::process::id()));
        let vendor = root.join("vendor");
        let out = root.join("out");
        std::fs::create_dir_all(&vendor).unwrap();
        let error = build_with_progress(&vendor, &out, None, &|| true, &mut |_| {}).unwrap_err();
        assert!(matches!(error, BuildError::Cancelled));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn vendor_fixture() -> Vec<u8> {
        let archive = cpio(&[("init", b"x")], false);
        let mut ramdisk = lz4_literals(&archive);
        ramdisk.resize(VENDOR_RAMDISK, 0);
        let mut image = vendor_image(b"");
        let start = align_to(2128, VENDOR_PAGE);
        image[start..start + VENDOR_RAMDISK].copy_from_slice(&ramdisk);
        image
    }

    #[test]
    fn build_with_progress_cancels_mid_super_copy() {
        let root =
            std::env::temp_dir().join(format!("serapis-image-cancel-super-{}", std::process::id()));
        let vendor = root.join("vendor");
        let out = root.join("out");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&vendor).unwrap();
        std::fs::write(vendor.join("boot.img"), boot_image(&fake_kernel())).unwrap();
        std::fs::write(vendor.join("vendor_boot.img"), vendor_fixture()).unwrap();
        std::fs::write(vendor.join("super.img"), vec![0u8; 2 * 1024 * 1024]).unwrap();
        let cancelled = std::cell::Cell::new(false);
        let error =
            build_with_progress(&vendor, &out, None, &|| cancelled.get(), &mut |progress| {
                if progress.phase == BuildPhase::SuperCopy && progress.done_bytes > 0 {
                    cancelled.set(true);
                }
            })
            .unwrap_err();
        assert!(matches!(error, BuildError::Cancelled));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sparse_expansion_cancels_between_chunks() {
        let image = sparse(&[(0xCAC2, 1, &[0xAA; 4]), (0xCAC2, 1, &[0xBB; 4])], 2);
        let mut out = Vec::new();
        let calls = std::cell::Cell::new(0u32);
        let error = expand_sparse_with_progress(
            &mut std::io::Cursor::new(image),
            &mut out,
            &|| calls.get() > 0,
            &mut |_, _| {
                calls.set(calls.get() + 1);
            },
        )
        .unwrap_err();
        assert!(matches!(error, SparseFailure::Cancelled));
    }
}
