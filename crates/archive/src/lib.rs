//! Streaming ZIP/ZIP64 manifest parser, local-header validator, and bounded-memory
//! decoders for Stored (0), Deflate (8), and Zstandard (93).

pub mod codec;
pub mod synthetic;
pub mod zip_parser;

pub use codec::{
    decode_entry_stream, CodecLimits, DecodeResult, METHOD_DEFLATE, METHOD_STORED, METHOD_ZSTD,
};
pub use synthetic::{build_synthetic_zip, SyntheticEntry};
pub use zip_parser::{
    locate_eocd, parse_central_directory, parse_local_header, parse_zip64_locator,
    parse_zip64_record, ArchiveEntry, ArchiveManifest, EocdInfo, LocalHeaderInfo, ParserLimits,
    Zip64Locator, LOCAL_HEADER_FIXED_SIZE, MAX_EOCD_SCAN_BYTES, ZIP64_EOCD_MIN_SIZE,
    ZIP64_LOCATOR_SIZE,
};

use aue_security::SecurityError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("Malformed ZIP structure: {0}")]
    Malformed(String),

    #[error("Unsupported archive feature: {0}")]
    UnsupportedFeature(String),

    #[error("Unsupported compression method: {0}")]
    UnsupportedMethod(u16),

    #[error("Metadata limit exceeded: {0}")]
    MetadataLimitExceeded(String),

    #[error("Decompression limit exceeded: {0}")]
    DecompressionLimitExceeded(String),

    #[error("Truncated compressed stream for '{entry}': {detail}")]
    TruncatedStream { entry: String, detail: String },

    #[error("Decoder error for '{entry}': {detail}")]
    DecoderError { entry: String, detail: String },

    #[error("CRC32 mismatch for '{entry}': expected {expected:#010x}, got {actual:#010x}")]
    CrcMismatch {
        entry: String,
        expected: u32,
        actual: u32,
    },

    #[error("Size mismatch for '{entry}': expected {expected} bytes, got {actual} bytes")]
    SizeMismatch {
        entry: String,
        expected: u64,
        actual: u64,
    },

    #[error("Local header mismatch for '{entry}': {detail}")]
    LocalHeaderMismatch { entry: String, detail: String },

    #[error("Overlapping entry byte ranges detected near '{0}'")]
    OverlappingEntries(String),

    #[error(transparent)]
    Security(#[from] SecurityError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
