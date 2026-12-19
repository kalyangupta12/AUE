//! Storage planning, job-owned staging, atomic commits, safe cleanup, and file verification.

use aue_security::{normalize_archive_path, SecurityError};
use crc32fast::Hasher;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

pub const DEFAULT_SAFETY_RESERVE_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB
pub const FAT32_MAX_FILE_BYTES: u64 = 4_294_967_295; // 4 GiB - 1

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("Insufficient disk space: required {required_bytes} bytes, available {available_bytes} bytes (short by {shortfall_bytes} bytes)")]
    InsufficientSpace {
        required_bytes: u64,
        available_bytes: u64,
        shortfall_bytes: u64,
    },

    #[error("Path escapes destination directory: {0}")]
    PathEscape(String),

    #[error(transparent)]
    Security(#[from] SecurityError),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("I/O error at '{path}': {source}")]
    Io { path: String, source: io::Error },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoragePlan {
    pub mode: String,
    pub available_bytes: u64,
    pub selected_output_bytes: u64,
    pub compressed_bytes: u64,
    pub largest_incomplete_entry_bytes: u64,
    pub overhead_bytes: u64,
    pub safety_reserve_bytes: u64,
    pub reused_bytes: u64,
    pub peak_required_bytes: u64,
    pub conventional_peak_bytes: u64,
    pub estimated_temp_avoided_bytes: u64,
    pub fits: bool,
    pub shortfall_bytes: u64,
    pub has_file_over_fat32_limit: bool,
}

/// Calculate peak disk requirement and compare with actual volume free space.
pub fn plan_storage(
    mode: &str,
    available_bytes: u64,
    selected_output_bytes: u64,
    compressed_bytes: u64,
    largest_incomplete_entry_bytes: u64,
    reused_bytes: u64,
    safety_reserve_bytes: u64,
    max_single_entry_bytes: u64,
) -> StoragePlan {
    let remaining_output = selected_output_bytes.saturating_sub(reused_bytes);
    // Conservative operational overhead (SQLite DB + logs + metadata buffers: ~16 MiB floor).
    let overhead_bytes = (16 * 1024 * 1024u64).max(selected_output_bytes / 1000);
    let conventional_peak_bytes = compressed_bytes
        .saturating_add(selected_output_bytes)
        .saturating_add(overhead_bytes)
        .saturating_add(safety_reserve_bytes);

    let peak_required_bytes = match mode {
        "download_then_extract" => compressed_bytes
            .saturating_add(remaining_output)
            .saturating_add(overhead_bytes)
            .saturating_add(safety_reserve_bytes),
        // Mode A / Mode B: final output + staging for active entry + overhead + safety reserve.
        _ => remaining_output
            .saturating_add(largest_incomplete_entry_bytes)
            .saturating_add(overhead_bytes)
            .saturating_add(safety_reserve_bytes),
    };

    let fits = available_bytes >= peak_required_bytes;
    let shortfall_bytes = peak_required_bytes.saturating_sub(available_bytes);
    let estimated_temp_avoided_bytes = conventional_peak_bytes.saturating_sub(peak_required_bytes);

    StoragePlan {
        mode: mode.to_string(),
        available_bytes,
        selected_output_bytes,
        compressed_bytes,
        largest_incomplete_entry_bytes,
        overhead_bytes,
        safety_reserve_bytes,
        reused_bytes,
        peak_required_bytes,
        conventional_peak_bytes,
        estimated_temp_avoided_bytes,
        fits,
        shortfall_bytes,
        has_file_over_fat32_limit: max_single_entry_bytes > FAT32_MAX_FILE_BYTES,
    }
}

/// Query free bytes on the volume hosting `dir`.
pub fn available_space_bytes(dir: &Path) -> Result<u64, StorageError> {
    let probe = if dir.exists() {
        dir.to_path_buf()
    } else {
        dir.ancestors()
            .find(|p| p.exists())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    };
    fs2::available_space(&probe).map_err(|e| map_io(&probe, e))
}

/// Create and return the job-owned staging directory inside `dest_dir/.aue-staging/<job_id>`.
pub fn ensure_staging_dir(dest_dir: &Path, job_id: &str) -> Result<PathBuf, StorageError> {
    fs::create_dir_all(dest_dir).map_err(|e| map_io(dest_dir, e))?;
    let staging = dest_dir.join(".aue-staging").join(job_id);
    fs::create_dir_all(&staging).map_err(|e| map_io(&staging, e))?;
    Ok(staging)
}

/// Deterministic, collision-free staging filename scoped strictly under `staging_dir`.
pub fn staging_file_path(staging_dir: &Path, entry_index: usize) -> PathBuf {
    staging_dir.join(format!("entry-{entry_index:08}.part"))
}

/// Resolve a validated relative archive path strictly beneath `dest_root`.
/// Verifies no parent traversal and rejects symlinked ancestor components.
pub fn resolve_safe_destination(
    dest_root: &Path,
    raw_rel_path: &str,
) -> Result<PathBuf, StorageError> {
    let (normalized, _is_dir) = normalize_archive_path(raw_rel_path)?;
    let mut target = dest_root.to_path_buf();
    for seg in normalized.split('/') {
        let p = Path::new(seg);
        let mut comps = p.components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(name)), None) => {
                target.push(name);
                if target.exists() {
                    let meta = fs::symlink_metadata(&target).map_err(|e| map_io(&target, e))?;
                    if meta.file_type().is_symlink() {
                        return Err(StorageError::PathEscape(format!(
                            "destination component is a symlink: {}",
                            target.display()
                        )));
                    }
                }
            }
            _ => {
                return Err(StorageError::PathEscape(format!(
                    "invalid path component '{seg}'"
                )));
            }
        }
    }
    Ok(target)
}

/// Atomically commit a verified staging file to `final_path`.
pub fn atomic_commit(staging_path: &Path, final_path: &Path) -> Result<(), StorageError> {
    if let Some(parent) = final_path.parent() {
        fs::create_dir_all(parent).map_err(|e| map_io(parent, e))?;
    }
    // On Windows, `fs::rename` fails if destination already exists; handle explicit replacement safely.
    #[cfg(windows)]
    if final_path.exists() {
        fs::remove_file(final_path).map_err(|e| map_io(final_path, e))?;
    }
    fs::rename(staging_path, final_path).map_err(|e| map_io(final_path, e))?;
    Ok(())
}

/// Safely remove only tracked job-owned staging files and empty job staging directory.
/// Never recursively removes user destination files.
pub fn cleanup_job_staging(staging_dir: &Path, tracked_files: &[PathBuf]) -> Vec<String> {
    let mut removed = Vec::new();
    for file in tracked_files {
        if file.starts_with(staging_dir) && file.is_file() {
            if fs::remove_file(file).is_ok() {
                removed.push(file.display().to_string());
            }
        }
    }
    let _ = fs::remove_dir(staging_dir);
    if let Some(parent) = staging_dir.parent() {
        let _ = fs::remove_dir(parent); // succeeds only when completely empty
    }
    removed
}

/// Compute CRC32 and exact byte count of an existing local file (streaming, bounded RAM).
pub fn file_crc32_and_size(path: &Path) -> Result<(u32, u64), StorageError> {
    let mut f = File::open(path).map_err(|e| map_io(path, e))?;
    let mut hasher = Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size: u64 = 0;
    loop {
        let n = f.read(&mut buf).map_err(|e| map_io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size = size.saturating_add(n as u64);
    }
    Ok((hasher.finalize(), size))
}

/// Compute SHA-256 hex digest of an existing local file (streaming).
pub fn file_sha256_hex(path: &Path) -> Result<String, StorageError> {
    let mut f = File::open(path).map_err(|e| map_io(path, e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| map_io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn map_io(path: &Path, err: io::Error) -> StorageError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        StorageError::PermissionDenied(path.display().to_string())
    } else {
        StorageError::Io {
            path: path.display().to_string(),
            source: err,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_plan_matches_71_75_scenario() {
        // Real motivating problem: ~71.26 GiB compressed, ~72.91 GiB extracted, ~105 GB (~97.79 GiB) free
        let gib = 1024u64 * 1024 * 1024;
        let compressed = (71.26 * gib as f64) as u64;
        let extracted = (72.91 * gib as f64) as u64;
        let free = 105_000_000_000u64;
        let largest_entry = 2 * gib;

        let mode_a = plan_storage(
            "range_direct",
            free,
            extracted,
            compressed,
            largest_entry,
            0,
            DEFAULT_SAFETY_RESERVE_BYTES,
            largest_entry,
        );
        assert!(mode_a.fits, "Mode A should fit on 105 GB free");
        assert!(mode_a.estimated_temp_avoided_bytes > 65 * gib);

        let mode_c = plan_storage(
            "download_then_extract",
            free,
            extracted,
            compressed,
            largest_entry,
            0,
            DEFAULT_SAFETY_RESERVE_BYTES,
            largest_entry,
        );
        assert!(!mode_c.fits, "Mode C must NOT fit on 105 GB free");
        assert!(mode_c.shortfall_bytes > 40 * gib);
    }

    #[test]
    fn rejects_escape_in_destination_resolution() {
        let root = Path::new("e:/AUE/tmp-dest");
        assert!(resolve_safe_destination(root, "../outside.txt").is_err());
        assert!(resolve_safe_destination(root, "C:/Windows/file.dll").is_err());
        assert!(resolve_safe_destination(root, "ok/sub/file.bin").is_ok());
    }
}
