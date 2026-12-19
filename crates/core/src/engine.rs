//! High-level AUE extraction engine combining network range probing, ZIP/ZIP64 parsing,
//! streaming Stored/Deflate/ZSTD decoding, storage planning, crash reconciliation,
//! expired-URL replacement verification, and live telemetry.

use crate::db::{Db, DbError, OwnerLock};
use crate::metrics::{MetricsTracker, TelemetrySnapshot};
use crate::state::{JobState, TypedErrorCode};
use aue_archive::{
    decode_entry_stream, locate_eocd, parse_central_directory, parse_local_header,
    parse_zip64_locator, parse_zip64_record, ArchiveEntry, ArchiveError, ArchiveManifest,
    CodecLimits, ParserLimits, LOCAL_HEADER_FIXED_SIZE, MAX_EOCD_SCAN_BYTES, ZIP64_EOCD_MIN_SIZE,
    ZIP64_LOCATOR_SIZE,
};
use aue_network::{HttpClient, NetworkConfig, NetworkError, ProbeResult};
use aue_security::{redact_url, validate_source_url, SecurityError};
use aue_storage::{
    atomic_commit, available_space_bytes, cleanup_job_staging, ensure_staging_dir,
    file_crc32_and_size, plan_storage, resolve_safe_destination, staging_file_path, StorageError,
    StoragePlan, DEFAULT_SAFETY_RESERVE_BYTES,
};
use futures_util::StreamExt;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("{code:?}: {message}")]
    Typed {
        code: TypedErrorCode,
        message: String,
    },
    #[error(transparent)]
    Db(#[from] DbError),
    #[error(transparent)]
    Security(#[from] SecurityError),
    #[error(transparent)]
    Network(#[from] NetworkError),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl EngineError {
    pub fn code(&self) -> TypedErrorCode {
        match self {
            EngineError::Typed { code, .. } => *code,
            EngineError::Security(_) => TypedErrorCode::UnsafePathOrCollision,
            EngineError::Network(NetworkError::RangeNotSupported { .. }) => {
                TypedErrorCode::RangeNotSupported
            }
            EngineError::Network(NetworkError::WrongRangeResponse(_))
            | EngineError::Network(NetworkError::NonIdentityEncoding(_)) => {
                TypedErrorCode::WrongRangeResponse
            }
            EngineError::Network(NetworkError::AuthRequiredOrExpired { .. }) => {
                TypedErrorCode::AuthRequiredOrExpired
            }
            EngineError::Network(NetworkError::ResourceChanged(_)) => {
                TypedErrorCode::ResourceChanged
            }
            EngineError::Network(NetworkError::Timeout(_)) => TypedErrorCode::TimeoutOrStall,
            EngineError::Network(_) => TypedErrorCode::TimeoutOrStall,
            EngineError::Archive(ArchiveError::UnsupportedMethod(_)) => {
                TypedErrorCode::UnsupportedCodec
            }
            EngineError::Archive(ArchiveError::UnsupportedFeature(_)) => {
                TypedErrorCode::UnsupportedFormat
            }
            EngineError::Archive(ArchiveError::TruncatedStream { .. }) => {
                TypedErrorCode::TruncatedDecoder
            }
            EngineError::Archive(ArchiveError::CrcMismatch { .. }) => TypedErrorCode::CrcMismatch,
            EngineError::Archive(ArchiveError::SizeMismatch { .. }) => TypedErrorCode::SizeMismatch,
            EngineError::Archive(ArchiveError::Security(_)) => {
                TypedErrorCode::UnsafePathOrCollision
            }
            EngineError::Archive(_) => TypedErrorCode::MalformedZip,
            EngineError::Storage(StorageError::InsufficientSpace { .. }) => {
                TypedErrorCode::InsufficientDisk
            }
            EngineError::Storage(StorageError::PathEscape(_))
            | EngineError::Storage(StorageError::Security(_)) => {
                TypedErrorCode::UnsafePathOrCollision
            }
            EngineError::Storage(StorageError::PermissionDenied(_)) => {
                TypedErrorCode::PermissionDenied
            }
            EngineError::Storage(_) => TypedErrorCode::Internal,
            EngineError::Db(DbError::LockHeld(_)) => TypedErrorCode::OwnerLockHeld,
            EngineError::Db(_) => TypedErrorCode::DatabaseCorruption,
        }
    }
}

#[derive(Debug, Clone)]
pub struct InspectResult {
    pub probe: ProbeResult,
    pub manifest: ArchiveManifest,
    pub storage_plan: Option<StoragePlan>,
    pub metadata_bytes_transferred: u64,
}

#[derive(Debug, Clone)]
pub struct ExtractOptions {
    pub allow_local: bool,
    pub max_retries: u32,
    pub safety_reserve_bytes: u64,
    pub auth_header: Option<String>,
    pub cookie_header: Option<String>,
    pub job_id: Option<String>,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            allow_local: false,
            max_retries: 3,
            safety_reserve_bytes: DEFAULT_SAFETY_RESERVE_BYTES,
            auth_header: None,
            cookie_header: None,
            job_id: None,
        }
    }
}

/// Inspect a remote ZIP/ZIP64 archive using strict bounded HTTP Range probes.
pub async fn inspect_remote_zip(
    raw_url: &str,
    dest_hint: Option<&Path>,
    allow_local: bool,
    auth_header: Option<&str>,
    cookie_header: Option<&str>,
) -> Result<InspectResult, EngineError> {
    let url = validate_source_url(raw_url, allow_local)?;
    let client = HttpClient::new(NetworkConfig {
        allow_local,
        ..NetworkConfig::default()
    })?;

    let mut metadata_bytes: u64 = 0;
    let probe = client
        .probe_range(&url, auth_header, cookie_header, |n| {
            metadata_bytes = metadata_bytes.saturating_add(n);
        })
        .await?;

    let final_url = validate_source_url(&probe.final_url, allow_local)?;
    let total_size = probe.total_length;
    if total_size < 22 {
        return Err(EngineError::Archive(ArchiveError::Malformed(
            "remote resource smaller than 22-byte ZIP EOCD".into(),
        )));
    }

    let if_range = if probe.etag_is_strong {
        probe.etag.as_deref()
    } else {
        None
    };

    let tail_len = (MAX_EOCD_SCAN_BYTES as u64).min(total_size);
    let tail_start = total_size - tail_len;
    let tail = client
        .fetch_range_bytes(
            &final_url,
            tail_start,
            total_size - 1,
            if_range,
            auth_header,
            cookie_header,
            |n| metadata_bytes = metadata_bytes.saturating_add(n),
        )
        .await?;

    let mut eocd = locate_eocd(&tail, total_size)?;
    if eocd.is_zip64 {
        let loc_start = eocd
            .eocd_offset_in_file
            .checked_sub(ZIP64_LOCATOR_SIZE as u64)
            .ok_or_else(|| ArchiveError::Malformed("ZIP64 locator offset underflow".into()))?;
        let loc_buf = client
            .fetch_range_bytes(
                &final_url,
                loc_start,
                loc_start + (ZIP64_LOCATOR_SIZE as u64) - 1,
                if_range,
                auth_header,
                cookie_header,
                |n| metadata_bytes = metadata_bytes.saturating_add(n),
            )
            .await?;
        let loc = parse_zip64_locator(&loc_buf)?;
        let rec_buf = client
            .fetch_range_bytes(
                &final_url,
                loc.zip64_eocd_offset,
                loc.zip64_eocd_offset + (ZIP64_EOCD_MIN_SIZE as u64) - 1,
                if_range,
                auth_header,
                cookie_header,
                |n| metadata_bytes = metadata_bytes.saturating_add(n),
            )
            .await?;
        eocd = parse_zip64_record(&rec_buf, total_size)?;
    }

    let limits = ParserLimits::default();
    if eocd.cd_size > limits.max_central_dir_bytes {
        return Err(EngineError::Archive(ArchiveError::MetadataLimitExceeded(
            format!(
                "CD size {} exceeds limit {}",
                eocd.cd_size, limits.max_central_dir_bytes
            ),
        )));
    }
    let cd_end = eocd
        .cd_offset
        .checked_add(eocd.cd_size)
        .and_then(|v| v.checked_sub(1))
        .ok_or_else(|| ArchiveError::Malformed("invalid CD range".into()))?;
    let cd_bytes = client
        .fetch_range_bytes(
            &final_url,
            eocd.cd_offset,
            cd_end,
            if_range,
            auth_header,
            cookie_header,
            |n| metadata_bytes = metadata_bytes.saturating_add(n),
        )
        .await?;

    let manifest = parse_central_directory(&cd_bytes, &eocd, total_size, limits)?;

    let storage_plan = dest_hint.and_then(|dir| {
        let free = available_space_bytes(dir).ok()?;
        let max_entry = manifest
            .entries
            .iter()
            .filter(|e| !e.is_directory)
            .map(|e| e.uncompressed_size)
            .max()
            .unwrap_or(0);
        Some(plan_storage(
            "range_direct",
            free,
            manifest.total_uncompressed_bytes,
            manifest.content_length,
            max_entry,
            0,
            DEFAULT_SAFETY_RESERVE_BYTES,
            max_entry,
        ))
    });

    Ok(InspectResult {
        probe,
        manifest,
        storage_plan,
        metadata_bytes_transferred: metadata_bytes,
    })
}

/// Extract a remote ZIP/ZIP64 archive directly using HTTP Range requests (Mode A),
/// persisting progress/state to SQLite, reconciling previously verified files (Regressions G, K, M),
/// aborting immediately on truncated ZSTD streams (Regression B), and emitting throttled telemetry.
pub async fn extract_remote_zip<F>(
    raw_url: &str,
    dest_dir: &Path,
    db: &Db,
    opts: ExtractOptions,
    cancel: Arc<AtomicBool>,
    mut on_telemetry: F,
) -> Result<TelemetrySnapshot, EngineError>
where
    F: FnMut(&TelemetrySnapshot),
{
    let url = validate_source_url(raw_url, opts.allow_local)?;
    fs::create_dir_all(dest_dir).map_err(|e| StorageError::Io {
        path: dest_dir.display().to_string(),
        source: e,
    })?;

    // Single-owner OS lock on destination (Regression L).
    let lock_path = dest_dir.join(".aue.lock");
    let _owner_lock = OwnerLock::acquire(&lock_path)?;

    let job_id = opts
        .job_id
        .clone()
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let staging_dir = ensure_staging_dir(dest_dir, &job_id)?;

    let is_new = db.get_job(&job_id).is_err();
    if is_new {
        let label = url
            .path_segments()
            .and_then(|mut s| s.next_back())
            .filter(|s| !s.is_empty())
            .unwrap_or("remote-archive.zip");
        db.create_job(
            &job_id,
            label,
            raw_url,
            &dest_dir.display().to_string(),
            &staging_dir.display().to_string(),
            "range_direct",
        )?;
    }

    db.transition_job(
        &job_id,
        JobState::Inspecting,
        None,
        Some("Probing range support and ZIP manifest"),
    )?;

    let inspected = match inspect_remote_zip(
        raw_url,
        Some(dest_dir),
        opts.allow_local,
        opts.auth_header.as_deref(),
        opts.cookie_header.as_deref(),
    )
    .await
    {
        Ok(res) => res,
        Err(err) => {
            let code = err.code();
            let target_state = if code == TypedErrorCode::AuthRequiredOrExpired {
                JobState::WaitingForFreshUrl
            } else {
                JobState::Failed
            };
            let _ = db.transition_job(&job_id, target_state, Some(code), Some(&err.to_string()));
            return Err(err);
        }
    };

    // If resuming existing job, verify resource identity matches previous manifest (Regression H).
    if let Some((prev_fp, prev_len, _prev_etag)) = db.get_manifest_fingerprint(&job_id)? {
        if prev_fp != inspected.manifest.cd_fingerprint_sha256
            || prev_len != Some(inspected.manifest.content_length)
        {
            let err = EngineError::Typed {
                code: TypedErrorCode::ResourceChanged,
                message: "Replacement URL central directory fingerprint or length does not match existing job".into(),
            };
            db.transition_job(
                &job_id,
                JobState::Failed,
                Some(TypedErrorCode::ResourceChanged),
                Some(&err.to_string()),
            )?;
            return Err(err);
        }
    } else {
        db.save_manifest(
            &job_id,
            &inspected.manifest,
            inspected.probe.etag.as_deref(),
            inspected.probe.etag_is_strong,
            inspected.probe.last_modified.as_deref(),
        )?;
    }

    if inspected.manifest.has_encryption {
        let err = EngineError::Typed {
            code: TypedErrorCode::UnsupportedFormat,
            message: "Encrypted ZIP entries are not supported in M1".into(),
        };
        db.transition_job(
            &job_id,
            JobState::Failed,
            Some(err.code()),
            Some(&err.to_string()),
        )?;
        return Err(err);
    }

    // Reconcile existing final files (Regressions G, K, M) before planning storage.
    db.transition_job(
        &job_id,
        JobState::CheckingExisting,
        None,
        Some("Reconciling existing files"),
    )?;
    let stored_entries = db.list_entries(&job_id)?;
    let mut reused_bytes: u64 = 0;
    let mut metrics = MetricsTracker::new(&job_id, inspected.metadata_bytes_transferred, 0, 0);
    metrics.selected_entries = stored_entries.iter().filter(|e| e.is_selected).count() as u64;
    metrics.selected_compressed_total = Some(inspected.manifest.total_compressed_bytes);
    metrics.add_network_chunk(0, false);

    let mut pending_indices = Vec::new();
    for se in &stored_entries {
        if !se.is_selected {
            continue;
        }
        let target = resolve_safe_destination(dest_dir, &se.normalized_path)?;
        if se.is_directory {
            fs::create_dir_all(&target).map_err(|e| StorageError::Io {
                path: target.display().to_string(),
                source: e,
            })?;
            if se.status != "committed" && se.status != "reused" {
                db.mark_entry_committed(&job_id, se.id, 0, "00000000", false)?;
            }
            metrics.commit_entry(0, 0, false);
            continue;
        }

        // Fast + CRC integrity check for previously committed or crash-renamed files (Regressions G, K, M).
        if target.is_file() {
            let (obs_crc, obs_size) = file_crc32_and_size(&target)?;
            if obs_size == se.uncompressed_size && obs_crc == se.crc32_expected {
                db.mark_entry_committed(&job_id, se.id, obs_size, &format!("{obs_crc:08x}"), true)?;
                reused_bytes = reused_bytes.saturating_add(obs_size);
                metrics.commit_entry(se.compressed_size, obs_size, true);
                continue;
            }
            // File changed externally (Regression K): log and re-extract cleanly.
            db.log_event(
                &job_id,
                "warn",
                "file_changed_reextract",
                None,
                None,
                &format!(
                    "Existing file '{}' failed CRC/size check; re-extracting",
                    se.normalized_path
                ),
            )?;
        }
        pending_indices.push(se.entry_index);
    }

    // Storage preflight check after accounting for reused valid files.
    let free = available_space_bytes(dest_dir)?;
    let max_entry = inspected
        .manifest
        .entries
        .iter()
        .filter(|e| !e.is_directory)
        .map(|e| e.uncompressed_size)
        .max()
        .unwrap_or(0);
    let plan = plan_storage(
        "range_direct",
        free,
        inspected.manifest.total_uncompressed_bytes,
        inspected.manifest.content_length,
        max_entry,
        reused_bytes,
        opts.safety_reserve_bytes,
        max_entry,
    );
    metrics.free_disk_bytes = Some(free);
    metrics.estimated_peak_temp_avoided_bytes = Some(plan.estimated_temp_avoided_bytes);
    if !plan.fits {
        let err = StorageError::InsufficientSpace {
            required_bytes: plan.peak_required_bytes,
            available_bytes: plan.available_bytes,
            shortfall_bytes: plan.shortfall_bytes,
        };
        db.transition_job(
            &job_id,
            JobState::StorageBlocked,
            Some(TypedErrorCode::InsufficientDisk),
            Some(&err.to_string()),
        )?;
        return Err(err.into());
    }

    let client = HttpClient::new(NetworkConfig {
        allow_local: opts.allow_local,
        ..NetworkConfig::default()
    })?;
    let final_url = validate_source_url(&inspected.probe.final_url, opts.allow_local)?;
    let if_range = if inspected.probe.etag_is_strong {
        inspected.probe.etag.as_deref()
    } else {
        None
    };

    db.transition_job(
        &job_id,
        JobState::Downloading,
        None,
        Some("Extracting entries over HTTP Range"),
    )?;
    metrics.state = JobState::Downloading;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut tracked_staging: Vec<PathBuf> = Vec::new();

    for entry_idx in pending_indices {
        if cancel.load(Ordering::Relaxed) {
            metrics.state = JobState::Paused;
            db.transition_job(
                &job_id,
                JobState::Paused,
                None,
                Some("Paused safely by user"),
            )?;
            db.update_job_counters(
                &job_id,
                metrics.net_payload_lifetime_bytes,
                metrics.verified_bytes,
                metrics.reused_bytes,
                metrics.completed_entries,
            )?;
            let snap = metrics.snapshot();
            on_telemetry(&snap);
            return Ok(snap);
        }

        let entry = &inspected.manifest.entries[entry_idx];
        let se = &stored_entries[entry_idx];
        let final_path = resolve_safe_destination(dest_dir, &entry.normalized_path)?;
        let stage_path = staging_file_path(&staging_dir, entry.entry_index);
        tracked_staging.push(stage_path.clone());

        metrics.begin_entry(
            &entry.normalized_path,
            entry.compressed_size,
            entry.uncompressed_size,
        );

        let mut attempt: u32 = 0;
        loop {
            match extract_single_entry(
                &client,
                &final_url,
                entry,
                &stage_path,
                &final_path,
                if_range,
                opts.auth_header.as_deref(),
                opts.cookie_header.as_deref(),
                &cancel,
                &mut metrics,
                &mut last_emit,
                &mut on_telemetry,
            )
            .await
            {
                Ok(crc) => {
                    db.mark_entry_committed(
                        &job_id,
                        se.id,
                        entry.uncompressed_size,
                        &format!("{crc:08x}"),
                        false,
                    )?;
                    metrics.commit_entry(entry.compressed_size, entry.uncompressed_size, false);
                    db.update_job_counters(
                        &job_id,
                        metrics.net_payload_lifetime_bytes,
                        metrics.verified_bytes,
                        metrics.reused_bytes,
                        metrics.completed_entries,
                    )?;
                    break;
                }
                Err(err) => {
                    let _ = fs::remove_file(&stage_path);
                    if cancel.load(Ordering::Relaxed) {
                        metrics.rollback_current_entry();
                        metrics.state = JobState::Paused;
                        db.transition_job(
                            &job_id,
                            JobState::Paused,
                            None,
                            Some("Paused safely by user"),
                        )?;
                        let snap = metrics.snapshot();
                        on_telemetry(&snap);
                        return Ok(snap);
                    }
                    let code = err.code();
                    if code == TypedErrorCode::AuthRequiredOrExpired {
                        metrics.rollback_current_entry();
                        metrics.state = JobState::WaitingForFreshUrl;
                        db.transition_job(
                            &job_id,
                            JobState::WaitingForFreshUrl,
                            Some(code),
                            Some(&err.to_string()),
                        )?;
                        return Err(err);
                    }
                    let retryable = matches!(
                        err,
                        EngineError::Network(ref ne) if ne.is_retryable()
                    );
                    if retryable && attempt < opts.max_retries {
                        attempt += 1;
                        metrics.rollback_current_entry();
                        metrics.state = JobState::Retrying;
                        let backoff_ms = match err {
                            EngineError::Network(NetworkError::ServerThrottled {
                                retry_after_secs: Some(s),
                                ..
                            }) => s.min(10) * 1000,
                            _ => 150 * (1u64 << attempt.min(5)),
                        };
                        db.log_event(
                            &job_id,
                            "warn",
                            "entry_retry",
                            Some("downloading"),
                            Some("retrying"),
                            &format!(
                                "Retry {attempt}/{} for '{}': {}",
                                opts.max_retries, entry.normalized_path, err
                            ),
                        )?;
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        metrics.state = JobState::Downloading;
                        continue;
                    }
                    metrics.rollback_current_entry();
                    metrics.state = JobState::Failed;
                    db.transition_job(
                        &job_id,
                        JobState::Failed,
                        Some(code),
                        Some(&err.to_string()),
                    )?;
                    return Err(err);
                }
            }
        }
    }

    let _ = cleanup_job_staging(&staging_dir, &tracked_staging);
    metrics.state = JobState::Completed;
    metrics.network_state = "idle".into();
    metrics.decoder_state = "idle".into();
    metrics.disk_state = "idle".into();
    metrics.free_disk_bytes = available_space_bytes(dest_dir).ok();
    db.update_job_counters(
        &job_id,
        metrics.net_payload_lifetime_bytes,
        metrics.verified_bytes,
        metrics.reused_bytes,
        metrics.completed_entries,
    )?;
    db.transition_job(
        &job_id,
        JobState::Completed,
        None,
        Some("All selected entries verified and committed"),
    )?;
    let final_snap = metrics.snapshot();
    on_telemetry(&final_snap);
    Ok(final_snap)
}

#[allow(clippy::too_many_arguments)]
async fn extract_single_entry<F>(
    client: &HttpClient,
    url: &url::Url,
    entry: &ArchiveEntry,
    stage_path: &Path,
    final_path: &Path,
    if_range: Option<&str>,
    auth_header: Option<&str>,
    cookie_header: Option<&str>,
    cancel: &Arc<AtomicBool>,
    metrics: &mut MetricsTracker,
    last_emit: &mut Instant,
    on_telemetry: &mut F,
) -> Result<u32, EngineError>
where
    F: FnMut(&TelemetrySnapshot),
{
    // Handle zero-byte files cleanly without payload range request.
    if entry.compressed_size == 0 && entry.uncompressed_size == 0 {
        let f = File::create(stage_path).map_err(|e| StorageError::Io {
            path: stage_path.display().to_string(),
            source: e,
        })?;
        f.sync_all().ok();
        atomic_commit(stage_path, final_path)?;
        return Ok(0);
    }

    // Read & validate Local File Header (30 bytes minimum).
    let lh_end = entry
        .local_header_offset
        .checked_add(LOCAL_HEADER_FIXED_SIZE as u64 - 1)
        .ok_or_else(|| ArchiveError::Malformed("local header range overflow".into()))?;
    let lh_buf = client
        .fetch_range_bytes(
            url,
            entry.local_header_offset,
            lh_end,
            if_range,
            auth_header,
            cookie_header,
            |n| metrics.add_network_chunk(n, false),
        )
        .await?;
    let lh = parse_local_header(&lh_buf, entry)?;

    let range_start = lh.data_offset;
    let range_end = range_start
        .checked_add(entry.compressed_size)
        .and_then(|v| v.checked_sub(1))
        .ok_or_else(|| ArchiveError::Malformed("entry data range overflow".into()))?;

    // Stream exact compressed bytes with chunk-level accounting (Regression C)
    // into a bounded in-memory pipe or temp compressed chunk when small — here we use
    // a tokio-to-std bounded sync_channel so decoding runs incrementally with bounded RAM!
    let mut stream = client
        .open_range_bytes_stream(
            url,
            range_start,
            range_end,
            if_range,
            auth_header,
            cookie_header,
        )
        .await?;

    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<bytes::Bytes, String>>(16); // <= ~1 MiB in-flight
    let entry_name = entry.normalized_path.clone();
    let method = entry.compression_method;
    let comp_size = entry.compressed_size;
    let uncomp_size = entry.uncompressed_size;
    let expected_crc = entry.crc32_expected;
    let stage_owned = stage_path.to_path_buf();

    let decode_handle = tokio::task::spawn_blocking(move || {
        struct ChannelReader {
            rx: std::sync::mpsc::Receiver<Result<bytes::Bytes, String>>,
            cur: bytes::Bytes,
            pos: usize,
        }
        impl std::io::Read for ChannelReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                while self.pos >= self.cur.len() {
                    match self.rx.recv() {
                        Ok(Ok(chunk)) => {
                            self.cur = chunk;
                            self.pos = 0;
                        }
                        Ok(Err(e)) => {
                            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, e));
                        }
                        Err(_) => return Ok(0),
                    }
                }
                let avail = self.cur.len() - self.pos;
                let n = avail.min(buf.len());
                buf[..n].copy_from_slice(&self.cur[self.pos..self.pos + n]);
                self.pos += n;
                Ok(n)
            }
        }

        let file = File::create(&stage_owned).map_err(|e| ArchiveError::Io(e))?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        let reader = ChannelReader {
            rx,
            cur: bytes::Bytes::new(),
            pos: 0,
        };
        let res = decode_entry_stream(
            &entry_name,
            method,
            reader,
            comp_size,
            uncomp_size,
            expected_crc,
            CodecLimits::default(),
            &mut writer,
            |_| {},
        )?;
        Ok::<_, ArchiveError>(res)
    });

    let mut received: u64 = 0;
    let mut stream_err: Option<NetworkError> = None;
    metrics.decoder_state = "active".into();

    while let Some(chunk_res) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            drop(tx);
            let _ = decode_handle.await;
            return Err(EngineError::Typed {
                code: TypedErrorCode::Canceled,
                message: "canceled by user".into(),
            });
        }
        if decode_handle.is_finished() {
            // Regression B: Decoder already aborted (e.g., truncated/corrupt ZSTD) — stop HTTP immediately!
            drop(stream);
            break;
        }
        match chunk_res {
            Ok(chunk) => {
                received = received.saturating_add(chunk.len() as u64);
                metrics.add_network_chunk(chunk.len() as u64, true);
                if tx.send(Ok(chunk)).is_err() {
                    // Decoder stopped early — abort HTTP stream immediately!
                    drop(stream);
                    break;
                }
                if last_emit.elapsed() >= Duration::from_millis(250) {
                    let snap = metrics.snapshot();
                    on_telemetry(&snap);
                    *last_emit = Instant::now();
                }
            }
            Err(e) => {
                let msg = e.to_string();
                let _ = tx.send(Err(msg.clone()));
                stream_err = Some(NetworkError::Http {
                    status: e.status().map(|s| s.as_u16()),
                    detail: msg,
                });
                break;
            }
        }
    }
    drop(tx);

    let decode_res = decode_handle.await.map_err(|e| EngineError::Typed {
        code: TypedErrorCode::Internal,
        message: format!("decoder task join error: {e}"),
    })?;

    if let Some(ne) = stream_err {
        return Err(EngineError::Network(ne));
    }

    let res = decode_res?;
    if received != entry.compressed_size {
        return Err(EngineError::Archive(ArchiveError::TruncatedStream {
            entry: entry.normalized_path.clone(),
            detail: format!(
                "received {received} of {} compressed bytes",
                entry.compressed_size
            ),
        }));
    }

    metrics.add_output_chunk(res.uncompressed_written);
    metrics.state = JobState::Verifying;
    metrics.disk_state = "verifying".into();
    atomic_commit(stage_path, final_path)?;
    metrics.state = JobState::Downloading;
    metrics.decoder_state = "idle".into();
    metrics.disk_state = "idle".into();

    if last_emit.elapsed() >= Duration::from_millis(250) {
        let snap = metrics.snapshot();
        on_telemetry(&snap);
        *last_emit = Instant::now();
    }

    Ok(res.crc32)
}

/// Format a URL safely for display/logging (delegates to aue-security).
pub fn safe_source_label(url: &str) -> String {
    redact_url(url)
}
