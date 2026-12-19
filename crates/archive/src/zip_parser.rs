//! Safe, bounded ZIP/ZIP64 EOCD, Central Directory, and Local File Header parsing.

use crate::ArchiveError;
use aue_security::{check_path_collisions, is_zip_symlink_external_attr, normalize_archive_path};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SIG_EOCD: u32 = 0x0605_4b50;
pub const SIG_ZIP64_LOCATOR: u32 = 0x0706_4b50;
pub const SIG_ZIP64_EOCD: u32 = 0x0606_4b50;
pub const SIG_CENTRAL_DIR: u32 = 0x0201_4b50;
pub const SIG_LOCAL_HEADER: u32 = 0x0403_4b50;

pub const MAX_EOCD_SCAN_BYTES: usize = 65_557; // 22-byte EOCD + max 65535-byte comment
pub const ZIP64_LOCATOR_SIZE: usize = 20;
pub const ZIP64_EOCD_MIN_SIZE: usize = 56;
pub const LOCAL_HEADER_FIXED_SIZE: usize = 30;

/// Metadata safety caps protecting against malformed/bomb archives.
#[derive(Debug, Clone, Copy)]
pub struct ParserLimits {
    pub max_central_dir_bytes: u64,
    pub max_entries: usize,
    pub max_filename_bytes: usize,
}

impl Default for ParserLimits {
    fn default() -> Self {
        Self {
            max_central_dir_bytes: 128 * 1024 * 1024, // 128 MiB hard cap
            max_entries: 500_000,
            max_filename_bytes: 4_096,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EocdInfo {
    pub is_zip64: bool,
    pub eocd_offset_in_file: u64,
    pub disk_number: u32,
    pub cd_disk: u32,
    pub total_entries: u64,
    pub cd_size: u64,
    pub cd_offset: u64,
}

#[derive(Debug, Clone)]
pub struct Zip64Locator {
    pub cd_disk: u32,
    pub zip64_eocd_offset: u64,
    pub total_disks: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub entry_index: usize,
    pub normalized_path: String,
    pub is_directory: bool,
    pub is_symlink: bool,
    pub compression_method: u16,
    pub general_purpose_flags: u16,
    pub version_made_by: u16,
    pub crc32_expected: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub data_offset: Option<u64>,
    pub is_encrypted: bool,
    pub uses_data_descriptor: bool,
    pub external_attr: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveManifest {
    pub is_zip64: bool,
    pub content_length: u64,
    pub cd_offset: u64,
    pub cd_size: u64,
    pub cd_fingerprint_sha256: String,
    pub total_entries: usize,
    pub total_compressed_bytes: u64,
    pub total_uncompressed_bytes: u64,
    pub has_encryption: bool,
    pub has_unsupported_method: bool,
    pub has_symlinks: bool,
    pub entries: Vec<ArchiveEntry>,
}

#[derive(Debug, Clone)]
pub struct LocalHeaderInfo {
    pub compression_method: u16,
    pub general_purpose_flags: u16,
    pub filename_len: usize,
    pub extra_len: usize,
    pub data_offset: u64,
}

fn read_u16(buf: &[u8], off: usize) -> Result<u16, ArchiveError> {
    let end = off
        .checked_add(2)
        .ok_or_else(|| ArchiveError::Malformed("u16 offset overflow".into()))?;
    let s = buf
        .get(off..end)
        .ok_or_else(|| ArchiveError::Malformed("unexpected EOF reading u16".into()))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(buf: &[u8], off: usize) -> Result<u32, ArchiveError> {
    let end = off
        .checked_add(4)
        .ok_or_else(|| ArchiveError::Malformed("u32 offset overflow".into()))?;
    let s = buf
        .get(off..end)
        .ok_or_else(|| ArchiveError::Malformed("unexpected EOF reading u32".into()))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64(buf: &[u8], off: usize) -> Result<u64, ArchiveError> {
    let end = off
        .checked_add(8)
        .ok_or_else(|| ArchiveError::Malformed("u64 offset overflow".into()))?;
    let s = buf
        .get(off..end)
        .ok_or_else(|| ArchiveError::Malformed("unexpected EOF reading u64".into()))?;
    Ok(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

/// Locate the End of Central Directory record inside `tail`, which represents the last
/// `tail.len()` bytes of a file of size `file_size`.
pub fn locate_eocd(tail: &[u8], file_size: u64) -> Result<EocdInfo, ArchiveError> {
    if tail.len() < 22 {
        return Err(ArchiveError::Malformed(
            "archive tail shorter than 22-byte EOCD".into(),
        ));
    }
    let tail_start = file_size
        .checked_sub(tail.len() as u64)
        .ok_or_else(|| ArchiveError::Malformed("tail length exceeds file size".into()))?;

    // Search backwards for signature 0x06054b50 where comment length matches trailing bytes.
    let mut pos = tail.len() - 22;
    loop {
        if read_u32(tail, pos)? == SIG_EOCD {
            let comment_len = read_u16(tail, pos + 20)? as usize;
            if pos + 22 + comment_len == tail.len() {
                let disk_number = read_u16(tail, pos + 4)? as u32;
                let cd_disk = read_u16(tail, pos + 6)? as u32;
                let entries_this_disk = read_u16(tail, pos + 8)? as u64;
                let total_entries = read_u16(tail, pos + 10)? as u64;
                let cd_size = read_u32(tail, pos + 12)? as u64;
                let cd_offset = read_u32(tail, pos + 16)? as u64;

                let is_zip64 = disk_number == 0xFFFF
                    || cd_disk == 0xFFFF
                    || entries_this_disk == 0xFFFF
                    || total_entries == 0xFFFF
                    || cd_size == 0xFFFF_FFFF
                    || cd_offset == 0xFFFF_FFFF;

                if !is_zip64
                    && (disk_number != 0 || cd_disk != 0 || entries_this_disk != total_entries)
                {
                    return Err(ArchiveError::UnsupportedFeature(
                        "split/multi-disk ZIP archives are not yet supported".into(),
                    ));
                }

                return Ok(EocdInfo {
                    is_zip64,
                    eocd_offset_in_file: tail_start
                        .checked_add(pos as u64)
                        .ok_or_else(|| ArchiveError::Malformed("EOCD offset overflow".into()))?,
                    disk_number,
                    cd_disk,
                    total_entries,
                    cd_size,
                    cd_offset,
                });
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }

    Err(ArchiveError::Malformed(
        "ZIP End of Central Directory (EOCD) signature not found".into(),
    ))
}

/// Parse the 20-byte ZIP64 EOCD Locator immediately preceding the classic EOCD.
pub fn parse_zip64_locator(buf: &[u8]) -> Result<Zip64Locator, ArchiveError> {
    if buf.len() != ZIP64_LOCATOR_SIZE {
        return Err(ArchiveError::Malformed(format!(
            "expected {ZIP64_LOCATOR_SIZE}-byte ZIP64 locator, got {}",
            buf.len()
        )));
    }
    if read_u32(buf, 0)? != SIG_ZIP64_LOCATOR {
        return Err(ArchiveError::Malformed(
            "ZIP64 EOCD locator signature mismatch".into(),
        ));
    }
    let cd_disk = read_u32(buf, 4)?;
    let zip64_eocd_offset = read_u64(buf, 8)?;
    let total_disks = read_u32(buf, 16)?;
    if total_disks > 1 || cd_disk != 0 {
        return Err(ArchiveError::UnsupportedFeature(
            "multi-disk ZIP64 archives are not yet supported".into(),
        ));
    }
    Ok(Zip64Locator {
        cd_disk,
        zip64_eocd_offset,
        total_disks,
    })
}

/// Parse the ZIP64 End of Central Directory Record (minimum 56 bytes).
pub fn parse_zip64_record(buf: &[u8], file_size: u64) -> Result<EocdInfo, ArchiveError> {
    if buf.len() < ZIP64_EOCD_MIN_SIZE {
        return Err(ArchiveError::Malformed(
            "ZIP64 EOCD record shorter than 56 bytes".into(),
        ));
    }
    if read_u32(buf, 0)? != SIG_ZIP64_EOCD {
        return Err(ArchiveError::Malformed(
            "ZIP64 EOCD record signature mismatch".into(),
        ));
    }
    let _record_size = read_u64(buf, 4)?;
    let disk_number = read_u32(buf, 16)?;
    let cd_disk = read_u32(buf, 20)?;
    let entries_this_disk = read_u64(buf, 24)?;
    let total_entries = read_u64(buf, 32)?;
    let cd_size = read_u64(buf, 40)?;
    let cd_offset = read_u64(buf, 48)?;

    if disk_number != 0 || cd_disk != 0 || entries_this_disk != total_entries {
        return Err(ArchiveError::UnsupportedFeature(
            "multi-disk ZIP64 archives are not yet supported".into(),
        ));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| ArchiveError::Malformed("ZIP64 CD end offset overflow".into()))?;
    if cd_end > file_size {
        return Err(ArchiveError::Malformed(
            "ZIP64 Central Directory extends beyond file size".into(),
        ));
    }

    Ok(EocdInfo {
        is_zip64: true,
        eocd_offset_in_file: cd_end,
        disk_number,
        cd_disk,
        total_entries,
        cd_size,
        cd_offset,
    })
}

/// Decode entry filename according to ZIP general-purpose flag bit 11 (UTF-8) or CP437 fallback.
fn decode_filename(raw: &[u8], flags: u16) -> Result<String, ArchiveError> {
    let utf8_flag = (flags & (1 << 11)) != 0;
    if utf8_flag {
        std::str::from_utf8(raw)
            .map(|s| s.to_string())
            .map_err(|_| ArchiveError::Malformed("invalid UTF-8 in flagged entry filename".into()))
    } else if raw.is_ascii() {
        Ok(String::from_utf8_lossy(raw).into_owned())
    } else {
        // CP437 decoding via IBM866/UTF-8? Use minimal exact CP437 lookup for high bytes.
        Ok(decode_cp437(raw))
    }
}

fn decode_cp437(bytes: &[u8]) -> String {
    const HIGH: [char; 128] = [
        '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{00E0}', '\u{00E5}',
        '\u{00E7}', '\u{00EA}', '\u{00EB}', '\u{00E8}', '\u{00EF}', '\u{00EE}', '\u{00EC}',
        '\u{00C4}', '\u{00C5}', '\u{00C9}', '\u{00E6}', '\u{00C6}', '\u{00F4}', '\u{00F6}',
        '\u{00F2}', '\u{00FB}', '\u{00F9}', '\u{00FF}', '\u{00D6}', '\u{00DC}', '\u{00A2}',
        '\u{00A3}', '\u{00A5}', '\u{20A7}', '\u{0192}', '\u{00E1}', '\u{00ED}', '\u{00F3}',
        '\u{00FA}', '\u{00F1}', '\u{00D1}', '\u{00AA}', '\u{00BA}', '\u{00BF}', '\u{2310}',
        '\u{00AC}', '\u{00BD}', '\u{00BC}', '\u{00A1}', '\u{00AB}', '\u{00BB}', '\u{2591}',
        '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}',
        '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{255C}', '\u{255B}',
        '\u{2510}', '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}',
        '\u{255E}', '\u{255F}', '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}',
        '\u{2550}', '\u{256C}', '\u{2567}', '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}',
        '\u{2558}', '\u{2552}', '\u{2553}', '\u{256B}', '\u{256A}', '\u{2518}', '\u{250C}',
        '\u{2588}', '\u{2584}', '\u{258C}', '\u{2590}', '\u{2580}', '\u{03B1}', '\u{00DF}',
        '\u{0393}', '\u{03C0}', '\u{03A3}', '\u{03C3}', '\u{00B5}', '\u{03C4}', '\u{03A6}',
        '\u{0398}', '\u{03A9}', '\u{03B4}', '\u{221E}', '\u{03C6}', '\u{03B5}', '\u{2229}',
        '\u{2261}', '\u{00B1}', '\u{2265}', '\u{2264}', '\u{2320}', '\u{2321}', '\u{00F7}',
        '\u{2248}', '\u{00B0}', '\u{2219}', '\u{00B7}', '\u{221A}', '\u{207F}', '\u{00B2}',
        '\u{25A0}', '\u{00A0}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(HIGH[(b - 0x80) as usize]);
        }
    }
    out
}

/// Apply ZIP64 extended information extra field (`0x0001`) if any 32-bit field holds sentinel.
fn apply_zip64_extra(
    extra: &[u8],
    uncompressed: &mut u64,
    compressed: &mut u64,
    local_offset: &mut u64,
) -> Result<(), ArchiveError> {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let header_id = read_u16(extra, pos)?;
        let data_size = read_u16(extra, pos + 2)? as usize;
        pos += 4;
        let end = pos
            .checked_add(data_size)
            .ok_or_else(|| ArchiveError::Malformed("extra field length overflow".into()))?;
        if end > extra.len() {
            return Err(ArchiveError::Malformed("truncated extra field".into()));
        }
        if header_id == 0x0001 {
            let block = &extra[pos..end];
            let mut cursor = 0usize;
            if *uncompressed == 0xFFFF_FFFF {
                *uncompressed = read_u64(block, cursor)?;
                cursor += 8;
            }
            if *compressed == 0xFFFF_FFFF {
                *compressed = read_u64(block, cursor)?;
                cursor += 8;
            }
            if *local_offset == 0xFFFF_FFFF {
                *local_offset = read_u64(block, cursor)?;
            }
            return Ok(());
        }
        pos = end;
    }
    Ok(())
}

/// Parse the complete Central Directory into a validated `ArchiveManifest`.
pub fn parse_central_directory(
    cd_bytes: &[u8],
    eocd: &EocdInfo,
    file_size: u64,
    limits: ParserLimits,
) -> Result<ArchiveManifest, ArchiveError> {
    if cd_bytes.len() as u64 > limits.max_central_dir_bytes {
        return Err(ArchiveError::MetadataLimitExceeded(format!(
            "central directory {} bytes exceeds limit {}",
            cd_bytes.len(),
            limits.max_central_dir_bytes
        )));
    }
    if eocd.total_entries > limits.max_entries as u64 {
        return Err(ArchiveError::MetadataLimitExceeded(format!(
            "entry count {} exceeds limit {}",
            eocd.total_entries, limits.max_entries
        )));
    }

    let cd_hash = hex::encode(Sha256::digest(cd_bytes));
    let mut entries = Vec::with_capacity(eocd.total_entries as usize);
    let mut paths_for_collision = Vec::with_capacity(eocd.total_entries as usize);

    let mut pos = 0usize;
    let mut total_compressed: u64 = 0;
    let mut total_uncompressed: u64 = 0;
    let mut has_encryption = false;
    let mut has_unsupported_method = false;
    let mut has_symlinks = false;

    for idx in 0..(eocd.total_entries as usize) {
        if pos + 46 > cd_bytes.len() {
            return Err(ArchiveError::Malformed(format!(
                "truncated central directory header at entry {idx}"
            )));
        }
        if read_u32(cd_bytes, pos)? != SIG_CENTRAL_DIR {
            return Err(ArchiveError::Malformed(format!(
                "central directory signature mismatch at entry {idx}"
            )));
        }

        let version_made_by = read_u16(cd_bytes, pos + 4)?;
        let flags = read_u16(cd_bytes, pos + 8)?;
        let method = read_u16(cd_bytes, pos + 10)?;
        let crc32 = read_u32(cd_bytes, pos + 16)?;
        let mut compressed = read_u32(cd_bytes, pos + 20)? as u64;
        let mut uncompressed = read_u32(cd_bytes, pos + 24)? as u64;
        let name_len = read_u16(cd_bytes, pos + 28)? as usize;
        let extra_len = read_u16(cd_bytes, pos + 30)? as usize;
        let comment_len = read_u16(cd_bytes, pos + 32)? as usize;
        let external_attr = read_u32(cd_bytes, pos + 38)?;
        let mut local_offset = read_u32(cd_bytes, pos + 42)? as u64;

        if name_len > limits.max_filename_bytes {
            return Err(ArchiveError::MetadataLimitExceeded(format!(
                "filename length {name_len} exceeds limit {}",
                limits.max_filename_bytes
            )));
        }

        let name_start = pos + 46;
        let extra_start = name_start
            .checked_add(name_len)
            .ok_or_else(|| ArchiveError::Malformed("entry name overflow".into()))?;
        let comment_start = extra_start
            .checked_add(extra_len)
            .ok_or_else(|| ArchiveError::Malformed("entry extra overflow".into()))?;
        let next_pos = comment_start
            .checked_add(comment_len)
            .ok_or_else(|| ArchiveError::Malformed("entry comment overflow".into()))?;
        if next_pos > cd_bytes.len() {
            return Err(ArchiveError::Malformed(format!(
                "central directory entry {idx} extends past buffer"
            )));
        }

        let raw_name = decode_filename(&cd_bytes[name_start..extra_start], flags)?;
        let extra = &cd_bytes[extra_start..comment_start];

        if uncompressed == 0xFFFF_FFFF || compressed == 0xFFFF_FFFF || local_offset == 0xFFFF_FFFF {
            apply_zip64_extra(extra, &mut uncompressed, &mut compressed, &mut local_offset)?;
        }

        if local_offset >= file_size {
            return Err(ArchiveError::Malformed(format!(
                "entry {idx} local_header_offset {local_offset} >= file_size {file_size}"
            )));
        }

        let (normalized_path, is_directory) = normalize_archive_path(&raw_name)?;
        let is_symlink = is_zip_symlink_external_attr(version_made_by, external_attr);
        let is_encrypted = (flags & 1) != 0;
        let uses_data_descriptor = (flags & (1 << 3)) != 0;

        if is_encrypted {
            has_encryption = true;
        }
        if !is_directory && !matches!(method, 0 | 8 | 93) {
            has_unsupported_method = true;
        }
        if is_symlink {
            has_symlinks = true;
        }

        total_compressed = total_compressed
            .checked_add(compressed)
            .ok_or_else(|| ArchiveError::Malformed("total compressed size overflow".into()))?;
        total_uncompressed = total_uncompressed
            .checked_add(uncompressed)
            .ok_or_else(|| ArchiveError::Malformed("total uncompressed size overflow".into()))?;

        paths_for_collision.push((normalized_path.clone(), is_directory));
        entries.push(ArchiveEntry {
            entry_index: idx,
            normalized_path,
            is_directory,
            is_symlink,
            compression_method: method,
            general_purpose_flags: flags,
            version_made_by,
            crc32_expected: crc32,
            compressed_size: compressed,
            uncompressed_size: uncompressed,
            local_header_offset: local_offset,
            data_offset: None,
            is_encrypted,
            uses_data_descriptor,
            external_attr,
        });

        pos = next_pos;
    }

    // Reject exact, case-folded, and Unicode NFC collisions before any disk writes.
    check_path_collisions(&paths_for_collision)?;

    // Reject overlapping compressed payload intervals between local header offsets.
    let mut sorted_offsets: Vec<(u64, u64, &str)> = entries
        .iter()
        .filter(|e| !e.is_directory && e.compressed_size > 0)
        .map(|e| {
            let min_end = e
                .local_header_offset
                .saturating_add(LOCAL_HEADER_FIXED_SIZE as u64)
                .saturating_add(e.compressed_size);
            (e.local_header_offset, min_end, e.normalized_path.as_str())
        })
        .collect();
    sorted_offsets.sort_unstable_by_key(|t| t.0);
    for w in sorted_offsets.windows(2) {
        if w[0].1 > w[1].0 {
            return Err(ArchiveError::OverlappingEntries(w[1].2.to_string()));
        }
    }

    Ok(ArchiveManifest {
        is_zip64: eocd.is_zip64,
        content_length: file_size,
        cd_offset: eocd.cd_offset,
        cd_size: eocd.cd_size,
        cd_fingerprint_sha256: cd_hash,
        total_entries: entries.len(),
        total_compressed_bytes: total_compressed,
        total_uncompressed_bytes: total_uncompressed,
        has_encryption,
        has_unsupported_method,
        has_symlinks,
        entries,
    })
}

/// Validate a Local File Header (first 30 bytes minimum) against its Central Directory entry
/// and return the resolved `data_offset` of the compressed payload.
pub fn parse_local_header(
    header: &[u8],
    entry: &ArchiveEntry,
) -> Result<LocalHeaderInfo, ArchiveError> {
    if header.len() < LOCAL_HEADER_FIXED_SIZE {
        return Err(ArchiveError::LocalHeaderMismatch {
            entry: entry.normalized_path.clone(),
            detail: "local header shorter than 30 bytes".into(),
        });
    }
    if read_u32(header, 0)? != SIG_LOCAL_HEADER {
        return Err(ArchiveError::LocalHeaderMismatch {
            entry: entry.normalized_path.clone(),
            detail: "signature mismatch".into(),
        });
    }
    let flags = read_u16(header, 6)?;
    let method = read_u16(header, 8)?;
    let name_len = read_u16(header, 26)? as usize;
    let extra_len = read_u16(header, 28)? as usize;

    if method != entry.compression_method {
        return Err(ArchiveError::LocalHeaderMismatch {
            entry: entry.normalized_path.clone(),
            detail: format!(
                "compression method mismatch (CD={}, local={method})",
                entry.compression_method
            ),
        });
    }
    if (flags & 1) != (entry.general_purpose_flags & 1) {
        return Err(ArchiveError::LocalHeaderMismatch {
            entry: entry.normalized_path.clone(),
            detail: "encryption flag mismatch".into(),
        });
    }

    let data_offset = entry
        .local_header_offset
        .checked_add(LOCAL_HEADER_FIXED_SIZE as u64)
        .and_then(|v| v.checked_add(name_len as u64))
        .and_then(|v| v.checked_add(extra_len as u64))
        .ok_or_else(|| ArchiveError::Malformed("local header data_offset overflow".into()))?;

    Ok(LocalHeaderInfo {
        compression_method: method,
        general_purpose_flags: flags,
        filename_len: name_len,
        extra_len,
        data_offset,
    })
}
