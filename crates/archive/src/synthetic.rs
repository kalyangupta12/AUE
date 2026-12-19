//! Synthetic ZIP / ZIP64 archive builder supporting Stored (0), Deflate (8), and Zstandard (93).
//! Used by unit tests, integration tests, and CLI demos — zero giant repo blobs.

use crate::codec::{METHOD_DEFLATE, METHOD_STORED, METHOD_ZSTD};
use crate::zip_parser::{
    SIG_CENTRAL_DIR, SIG_EOCD, SIG_LOCAL_HEADER, SIG_ZIP64_EOCD, SIG_ZIP64_LOCATOR,
};
use crc32fast::Hasher;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::io::Write;

#[derive(Debug, Clone)]
pub struct SyntheticEntry {
    pub path: String,
    pub data: Vec<u8>,
    pub method: u16,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub utf8: bool,
}

impl SyntheticEntry {
    pub fn file(path: impl Into<String>, data: Vec<u8>, method: u16) -> Self {
        Self {
            path: path.into(),
            data,
            method,
            is_dir: false,
            is_symlink: false,
            utf8: true,
        }
    }

    pub fn dir(path: impl Into<String>) -> Self {
        let mut p = path.into();
        if !p.ends_with('/') {
            p.push('/');
        }
        Self {
            path: p,
            data: Vec::new(),
            method: METHOD_STORED,
            is_dir: true,
            is_symlink: false,
            utf8: true,
        }
    }
}

pub fn build_synthetic_zip(entries: &[SyntheticEntry], force_zip64: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();

    for e in entries {
        let local_offset = out.len() as u64;
        let name_bytes = e.path.as_bytes();
        let flags: u16 = if e.utf8 { 1 << 11 } else { 0 };
        let uncompressed = e.data.len() as u64;

        let mut hasher = Hasher::new();
        hasher.update(&e.data);
        let crc = hasher.finalize();

        let compressed_bytes = if e.is_dir {
            Vec::new()
        } else {
            match e.method {
                METHOD_STORED => e.data.clone(),
                METHOD_DEFLATE => {
                    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                    enc.write_all(&e.data).expect("deflate write");
                    enc.finish().expect("deflate finish")
                }
                METHOD_ZSTD => zstd::stream::encode_all(e.data.as_slice(), 3).expect("zstd encode"),
                m => panic!("unsupported synthetic method {m}"),
            }
        };
        let compressed = compressed_bytes.len() as u64;

        let use_z64_entry = force_zip64
            || uncompressed >= 0xFFFF_FFFF
            || compressed >= 0xFFFF_FFFF
            || local_offset >= 0xFFFF_FFFF;
        let version_needed: u16 = if e.method == METHOD_ZSTD {
            63
        } else if use_z64_entry {
            45
        } else {
            20
        };
        let version_made_by: u16 = if e.is_symlink {
            0x031E
        } else {
            (3 << 8) | version_needed
        };
        let external_attr: u32 = if e.is_symlink {
            (0o120777u32) << 16
        } else if e.is_dir {
            (0o040755u32) << 16
        } else {
            (0o100644u32) << 16
        };

        // Local File Header
        out.extend_from_slice(&SIG_LOCAL_HEADER.to_le_bytes());
        out.extend_from_slice(&version_needed.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&e.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(compressed as u32).to_le_bytes());
        out.extend_from_slice(&(uncompressed as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed_bytes);

        // Optional ZIP64 extra field for CD
        let mut extra = Vec::new();
        if force_zip64 {
            extra.extend_from_slice(&0x0001u16.to_le_bytes());
            extra.extend_from_slice(&24u16.to_le_bytes());
            extra.extend_from_slice(&uncompressed.to_le_bytes());
            extra.extend_from_slice(&compressed.to_le_bytes());
            extra.extend_from_slice(&local_offset.to_le_bytes());
        }

        // Central Directory Header
        cd.extend_from_slice(&SIG_CENTRAL_DIR.to_le_bytes());
        cd.extend_from_slice(&version_made_by.to_le_bytes());
        cd.extend_from_slice(&version_needed.to_le_bytes());
        cd.extend_from_slice(&flags.to_le_bytes());
        cd.extend_from_slice(&e.method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(
            &(if force_zip64 {
                0xFFFF_FFFF
            } else {
                compressed as u32
            })
            .to_le_bytes(),
        );
        cd.extend_from_slice(
            &(if force_zip64 {
                0xFFFF_FFFF
            } else {
                uncompressed as u32
            })
            .to_le_bytes(),
        );
        cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        cd.extend_from_slice(&external_attr.to_le_bytes());
        cd.extend_from_slice(
            &(if force_zip64 {
                0xFFFF_FFFF
            } else {
                local_offset as u32
            })
            .to_le_bytes(),
        );
        cd.extend_from_slice(name_bytes);
        cd.extend_from_slice(&extra);
    }

    let cd_offset = out.len() as u64;
    let cd_size = cd.len() as u64;
    out.extend_from_slice(&cd);

    let total_entries = entries.len() as u64;
    if force_zip64 {
        let zip64_eocd_offset = out.len() as u64;
        // ZIP64 End of Central Directory Record (56 bytes)
        out.extend_from_slice(&SIG_ZIP64_EOCD.to_le_bytes());
        out.extend_from_slice(&44u64.to_le_bytes()); // size of remaining record
        out.extend_from_slice(&45u16.to_le_bytes()); // version made by
        out.extend_from_slice(&45u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u32.to_le_bytes()); // disk number
        out.extend_from_slice(&0u32.to_le_bytes()); // cd disk
        out.extend_from_slice(&total_entries.to_le_bytes());
        out.extend_from_slice(&total_entries.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());

        // ZIP64 Locator (20 bytes)
        out.extend_from_slice(&SIG_ZIP64_LOCATOR.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&zip64_eocd_offset.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());

        // Classic EOCD with sentinels
        out.extend_from_slice(&SIG_EOCD.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    } else {
        out.extend_from_slice(&SIG_EOCD.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total_entries as u16).to_le_bytes());
        out.extend_from_slice(&(total_entries as u16).to_le_bytes());
        out.extend_from_slice(&(cd_size as u32).to_le_bytes());
        out.extend_from_slice(&(cd_offset as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{decode_entry_stream, CodecLimits};
    use crate::zip_parser::{
        locate_eocd, parse_central_directory, parse_local_header, parse_zip64_locator,
        parse_zip64_record, ParserLimits, ZIP64_EOCD_MIN_SIZE, ZIP64_LOCATOR_SIZE,
    };
    use std::io::Cursor;

    fn roundtrip_archive(force_zip64: bool) {
        let entries = vec![
            SyntheticEntry::dir("docs/"),
            SyntheticEntry::file(
                "docs/hello.txt",
                b"hello stored world!".to_vec(),
                METHOD_STORED,
            ),
            SyntheticEntry::file(
                "data/deflate.bin",
                b"deflate me repeatedly! ".repeat(500),
                METHOD_DEFLATE,
            ),
            SyntheticEntry::file(
                "models/zstd_asset.dat",
                b"zstandard method 93 synthetic payload ".repeat(600),
                METHOD_ZSTD,
            ),
            SyntheticEntry::file("empty.txt", Vec::new(), METHOD_STORED),
        ];
        let zip = build_synthetic_zip(&entries, force_zip64);
        let tail_start = zip.len().saturating_sub(65_557);
        let mut eocd = locate_eocd(&zip[tail_start..], zip.len() as u64).unwrap();
        if eocd.is_zip64 {
            let loc_off = (eocd.eocd_offset_in_file as usize) - ZIP64_LOCATOR_SIZE;
            let loc = parse_zip64_locator(&zip[loc_off..loc_off + ZIP64_LOCATOR_SIZE]).unwrap();
            let rec_off = loc.zip64_eocd_offset as usize;
            eocd = parse_zip64_record(
                &zip[rec_off..rec_off + ZIP64_EOCD_MIN_SIZE],
                zip.len() as u64,
            )
            .unwrap();
        }
        let cd_start = eocd.cd_offset as usize;
        let cd_end = cd_start + eocd.cd_size as usize;
        let manifest = parse_central_directory(
            &zip[cd_start..cd_end],
            &eocd,
            zip.len() as u64,
            ParserLimits::default(),
        )
        .unwrap();
        assert_eq!(manifest.entries.len(), entries.len());
        assert_eq!(manifest.is_zip64, force_zip64);

        for (m, orig) in manifest.entries.iter().zip(entries.iter()) {
            if m.is_directory {
                continue;
            }
            let lh_off = m.local_header_offset as usize;
            let lh = parse_local_header(&zip[lh_off..lh_off + 30], m).unwrap();
            let data_start = lh.data_offset as usize;
            let data_end = data_start + (m.compressed_size as usize);
            let mut out = Vec::new();
            let res = decode_entry_stream(
                &m.normalized_path,
                m.compression_method,
                Cursor::new(&zip[data_start..data_end]),
                m.compressed_size,
                m.uncompressed_size,
                m.crc32_expected,
                CodecLimits::default(),
                &mut out,
                |_| {},
            )
            .unwrap();
            assert_eq!(out, orig.data);
            assert_eq!(res.uncompressed_written, orig.data.len() as u64);
        }
    }

    #[test]
    fn regression_a_zip_and_zip64_stored_deflate_zstd() {
        roundtrip_archive(false);
        roundtrip_archive(true);
    }

    #[test]
    fn regression_b_truncated_zstd_aborts_immediately() {
        let payload = b"compressible zstd frame content ".repeat(1000);
        let entry = SyntheticEntry::file("big.zst", payload.clone(), METHOD_ZSTD);
        let zip = build_synthetic_zip(&[entry], false);
        let eocd = locate_eocd(&zip, zip.len() as u64).unwrap();
        let cd = &zip[eocd.cd_offset as usize..(eocd.cd_offset + eocd.cd_size) as usize];
        let manifest =
            parse_central_directory(cd, &eocd, zip.len() as u64, ParserLimits::default()).unwrap();
        let m = &manifest.entries[0];
        let lh = parse_local_header(&zip[m.local_header_offset as usize..], m).unwrap();
        let start = lh.data_offset as usize;
        // Truncate compressed stream in half
        let half = (m.compressed_size / 2) as usize;
        let truncated = &zip[start..start + half];
        let mut out = Vec::new();
        let err = decode_entry_stream(
            &m.normalized_path,
            m.compression_method,
            Cursor::new(truncated),
            m.compressed_size,
            m.uncompressed_size,
            m.crc32_expected,
            CodecLimits::default(),
            &mut out,
            |_| {},
        )
        .unwrap_err();
        assert!(
            matches!(err, crate::ArchiveError::TruncatedStream { .. }),
            "expected TruncatedStream, got {err:?}"
        );
    }

    #[test]
    fn rejects_zip_slip_manifest() {
        let bad = SyntheticEntry::file("../escape.txt", b"boom".to_vec(), METHOD_STORED);
        let zip = build_synthetic_zip(&[bad], false);
        let eocd = locate_eocd(&zip, zip.len() as u64).unwrap();
        let cd = &zip[eocd.cd_offset as usize..(eocd.cd_offset + eocd.cd_size) as usize];
        let res = parse_central_directory(cd, &eocd, zip.len() as u64, ParserLimits::default());
        assert!(res.is_err());
    }
}
