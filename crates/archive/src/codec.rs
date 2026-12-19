//! Streaming decompression & strict verification for Stored (0), Deflate (8), and Zstandard (93).
//! Enforces:
//! - Exact compressed boundary consumption
//! - Clean codec EOF (aborts immediately on truncated ZSTD/Deflate streams — Regression B)
//! - Bounded ZSTD window log and decompression ratio checks
//! - Streaming CRC32 and exact uncompressed size verification

use crate::ArchiveError;
use crc32fast::Hasher;
use flate2::read::DeflateDecoder;
use std::io::{Read, Write};

pub const METHOD_STORED: u16 = 0;
pub const METHOD_DEFLATE: u16 = 8;
pub const METHOD_ZSTD: u16 = 93;

const IO_BUF_SIZE: usize = 64 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct CodecLimits {
    /// Maximum ZSTD window log (2^27 = 128 MiB default, prevents memory-bomb headers).
    pub zstd_window_log_max: u32,
    /// Optional max output bytes allowed for a single entry (safety cap).
    pub max_entry_uncompressed_bytes: Option<u64>,
    /// Maximum compression expansion ratio allowed before aborting (bomb mitigation).
    pub max_expansion_ratio: Option<u64>,
}

impl Default for CodecLimits {
    fn default() -> Self {
        Self {
            zstd_window_log_max: 27, // 128 MiB max decoder window
            max_entry_uncompressed_bytes: None,
            max_expansion_ratio: Some(250),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DecodeResult {
    pub compressed_consumed: u64,
    pub uncompressed_written: u64,
    pub crc32: u32,
}

/// Wrapper counting exact bytes read from a bounded reader.
struct CountingReader<R: Read> {
    inner: R,
    read_bytes: u64,
}

impl<R: Read> CountingReader<R> {
    fn new(inner: R) -> Self {
        Self {
            inner,
            read_bytes: 0,
        }
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read_bytes = self.read_bytes.saturating_add(n as u64);
        Ok(n)
    }
}

/// Decode a single entry from `compressed_reader` (bounded to `expected_compressed` bytes)
/// into `output_writer`, calling `on_output_chunk(bytes_delta)` for progress accounting.
pub fn decode_entry_stream<R: Read, W: Write, F>(
    entry_name: &str,
    method: u16,
    compressed_reader: R,
    expected_compressed: u64,
    expected_uncompressed: u64,
    expected_crc32: u32,
    limits: CodecLimits,
    output_writer: &mut W,
    mut on_output_chunk: F,
) -> Result<DecodeResult, ArchiveError>
where
    F: FnMut(u64),
{
    if let Some(max_bytes) = limits.max_entry_uncompressed_bytes {
        if expected_uncompressed > max_bytes {
            return Err(ArchiveError::DecompressionLimitExceeded(format!(
                "'{entry_name}' expected output {expected_uncompressed} exceeds limit {max_bytes}"
            )));
        }
    }
    if expected_compressed > 0 {
        if let Some(max_ratio) = limits.max_expansion_ratio {
            // Only flag bomb ratios when uncompressed output is meaningfully large (> 16 MiB).
            if expected_uncompressed > 16 * 1024 * 1024
                && expected_uncompressed / expected_compressed > max_ratio
            {
                return Err(ArchiveError::DecompressionLimitExceeded(format!(
                    "'{entry_name}' expansion ratio exceeds {max_ratio}x safety limit"
                )));
            }
        }
    }

    let mut counting = CountingReader::new(compressed_reader.take(expected_compressed));
    let mut hasher = Hasher::new();
    let mut total_written: u64 = 0;
    let mut buf = vec![0u8; IO_BUF_SIZE];

    match method {
        METHOD_STORED => {
            loop {
                let n = counting.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                output_writer.write_all(&buf[..n])?;
                hasher.update(&buf[..n]);
                total_written = total_written
                    .checked_add(n as u64)
                    .ok_or_else(|| ArchiveError::Malformed("output size overflow".into()))?;
                on_output_chunk(n as u64);
                check_runtime_output_cap(entry_name, total_written, expected_uncompressed)?;
            }
        }
        METHOD_DEFLATE => {
            let mut decoder = DeflateDecoder::new(&mut counting);
            loop {
                let n = match decoder.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                        return Err(ArchiveError::TruncatedStream {
                            entry: entry_name.to_string(),
                            detail: format!("deflate unexpected EOF: {e}"),
                        });
                    }
                    Err(e) => {
                        return Err(ArchiveError::DecoderError {
                            entry: entry_name.to_string(),
                            detail: format!("deflate error: {e}"),
                        });
                    }
                };
                if n == 0 {
                    break;
                }
                output_writer.write_all(&buf[..n])?;
                hasher.update(&buf[..n]);
                total_written = total_written
                    .checked_add(n as u64)
                    .ok_or_else(|| ArchiveError::Malformed("output size overflow".into()))?;
                on_output_chunk(n as u64);
                check_runtime_output_cap(entry_name, total_written, expected_uncompressed)?;
            }
        }
        METHOD_ZSTD => {
            let mut decoder = zstd::stream::read::Decoder::new(&mut counting).map_err(|e| {
                ArchiveError::DecoderError {
                    entry: entry_name.to_string(),
                    detail: format!("zstd init error: {e}"),
                }
            })?;
            decoder
                .window_log_max(limits.zstd_window_log_max)
                .map_err(|e| ArchiveError::DecoderError {
                    entry: entry_name.to_string(),
                    detail: format!("zstd window_log_max error: {e}"),
                })?;
            loop {
                let n = match decoder.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                        return Err(ArchiveError::TruncatedStream {
                            entry: entry_name.to_string(),
                            detail: format!("zstd truncated stream: {e}"),
                        });
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if msg.to_lowercase().contains("truncat")
                            || msg.to_lowercase().contains("incomplete")
                            || msg.to_lowercase().contains("eof")
                        {
                            return Err(ArchiveError::TruncatedStream {
                                entry: entry_name.to_string(),
                                detail: format!("zstd error: {msg}"),
                            });
                        }
                        return Err(ArchiveError::DecoderError {
                            entry: entry_name.to_string(),
                            detail: format!("zstd error: {msg}"),
                        });
                    }
                };
                if n == 0 {
                    break;
                }
                output_writer.write_all(&buf[..n])?;
                hasher.update(&buf[..n]);
                total_written = total_written
                    .checked_add(n as u64)
                    .ok_or_else(|| ArchiveError::Malformed("output size overflow".into()))?;
                on_output_chunk(n as u64);
                check_runtime_output_cap(entry_name, total_written, expected_uncompressed)?;
            }
        }
        other => return Err(ArchiveError::UnsupportedMethod(other)),
    }

    output_writer.flush()?;

    // Verify exact compressed boundary consumption.
    if counting.read_bytes != expected_compressed {
        return Err(ArchiveError::TruncatedStream {
            entry: entry_name.to_string(),
            detail: format!(
                "compressed boundary mismatch: consumed {} of {} bytes",
                counting.read_bytes, expected_compressed
            ),
        });
    }

    // Verify exact uncompressed output byte count.
    if total_written != expected_uncompressed {
        return Err(ArchiveError::SizeMismatch {
            entry: entry_name.to_string(),
            expected: expected_uncompressed,
            actual: total_written,
        });
    }

    // Verify CRC32 checksum.
    let actual_crc = hasher.finalize();
    if actual_crc != expected_crc32 {
        return Err(ArchiveError::CrcMismatch {
            entry: entry_name.to_string(),
            expected: expected_crc32,
            actual: actual_crc,
        });
    }

    Ok(DecodeResult {
        compressed_consumed: counting.read_bytes,
        uncompressed_written: total_written,
        crc32: actual_crc,
    })
}

fn check_runtime_output_cap(
    entry_name: &str,
    written: u64,
    expected: u64,
) -> Result<(), ArchiveError> {
    if written > expected {
        return Err(ArchiveError::SizeMismatch {
            entry: entry_name.to_string(),
            expected,
            actual: written,
        });
    }
    Ok(())
}
