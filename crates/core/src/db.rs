//! SQLite persistence layer (schema v1 matching docs/sqlite-schema.md)
//! and exclusive single-owner OS file lock (Regression L).

use crate::metrics::now_ms;
use crate::state::{JobState, TypedErrorCode};
use aue_archive::ArchiveManifest;
use aue_security::redact_url;
use fs2::FileExt;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Owner lock is already held by another AUE process at {0}")]
    LockHeld(String),
    #[error("Job not found: {0}")]
    NotFound(String),
}

/// Exclusive single-owner lock preventing concurrent UI/CLI writes to the same target.
pub struct OwnerLock {
    _file: File,
    path: PathBuf,
}

impl OwnerLock {
    pub fn acquire(lock_path: &Path) -> Result<Self, DbError> {
        if let Some(parent) = lock_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)?;
        file.try_lock_exclusive()
            .map_err(|_| DbError::LockHeld(lock_path.display().to_string()))?;
        Ok(Self {
            _file: file,
            path: lock_path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for OwnerLock {
    fn drop(&mut self) {
        let _ = self._file.unlock();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub label: String,
    pub redacted_source: String,
    pub destination_dir: String,
    pub staging_dir: String,
    pub mode: String,
    pub state: JobState,
    pub total_entries: u64,
    pub selected_entries: u64,
    pub completed_entries: u64,
    pub compressed_total_bytes: Option<u64>,
    pub uncompressed_total_bytes: Option<u64>,
    pub net_payload_lifetime_bytes: u64,
    pub verified_bytes: u64,
    pub reused_bytes: u64,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct StoredEntry {
    pub id: i64,
    pub entry_index: usize,
    pub normalized_path: String,
    pub is_directory: bool,
    pub compression_method: u16,
    pub crc32_expected: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub is_selected: bool,
    pub status: String,
    pub final_size_bytes: Option<u64>,
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, DbError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<(), DbError> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at_ms INTEGER NOT NULL,
                description TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                label TEXT NOT NULL,
                redacted_source TEXT NOT NULL,
                credential_ref_id TEXT,
                destination_dir TEXT NOT NULL,
                staging_dir TEXT NOT NULL,
                mode TEXT NOT NULL,
                state TEXT NOT NULL,
                priority INTEGER NOT NULL DEFAULT 0,
                max_concurrency INTEGER NOT NULL DEFAULT 4,
                bandwidth_limit_bps INTEGER,
                conflict_policy TEXT NOT NULL DEFAULT 'skip_verified',
                total_entries INTEGER NOT NULL DEFAULT 0,
                selected_entries INTEGER NOT NULL DEFAULT 0,
                completed_entries INTEGER NOT NULL DEFAULT 0,
                compressed_total_bytes INTEGER,
                uncompressed_total_bytes INTEGER,
                selected_uncompressed_bytes INTEGER NOT NULL DEFAULT 0,
                selected_compressed_bytes INTEGER NOT NULL DEFAULT 0,
                net_payload_lifetime_bytes INTEGER NOT NULL DEFAULT 0,
                net_useful_compressed_bytes INTEGER NOT NULL DEFAULT 0,
                output_written_bytes INTEGER NOT NULL DEFAULT 0,
                verified_bytes INTEGER NOT NULL DEFAULT 0,
                reused_bytes INTEGER NOT NULL DEFAULT 0,
                error_code TEXT,
                error_message TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                last_progress_at_ms INTEGER,
                completed_at_ms INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_jobs_state_priority ON jobs(state, priority DESC, created_at_ms ASC);

            CREATE TABLE IF NOT EXISTS archive_manifests (
                job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
                format TEXT NOT NULL,
                content_length INTEGER,
                etag TEXT,
                etag_is_strong INTEGER NOT NULL DEFAULT 0,
                last_modified TEXT,
                cd_offset INTEGER NOT NULL,
                cd_size INTEGER NOT NULL,
                cd_fingerprint_sha256 TEXT NOT NULL,
                entry_count INTEGER NOT NULL,
                has_encryption INTEGER NOT NULL DEFAULT 0,
                has_unsupported_method INTEGER NOT NULL DEFAULT 0,
                has_unsafe_entries INTEGER NOT NULL DEFAULT 0,
                inspected_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS archive_entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                entry_index INTEGER NOT NULL,
                normalized_path TEXT NOT NULL,
                entry_type TEXT NOT NULL,
                compression_method INTEGER NOT NULL,
                general_purpose_flags INTEGER NOT NULL,
                crc32_expected INTEGER NOT NULL,
                compressed_size INTEGER NOT NULL,
                uncompressed_size INTEGER NOT NULL,
                local_header_offset INTEGER NOT NULL,
                data_offset INTEGER,
                is_encrypted INTEGER NOT NULL DEFAULT 0,
                is_selected INTEGER NOT NULL DEFAULT 1,
                status TEXT NOT NULL,
                staging_rel_path TEXT,
                final_mtime_ns INTEGER,
                final_size_bytes INTEGER,
                attempt_count INTEGER NOT NULL DEFAULT 0,
                last_error_code TEXT,
                UNIQUE(job_id, entry_index)
            );
            CREATE INDEX IF NOT EXISTS idx_entries_job_status ON archive_entries(job_id, status, is_selected);

            CREATE TABLE IF NOT EXISTS attempts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                entry_id INTEGER REFERENCES archive_entries(id) ON DELETE CASCADE,
                attempt_number INTEGER NOT NULL,
                started_at_ms INTEGER NOT NULL,
                ended_at_ms INTEGER,
                http_status INTEGER,
                bytes_received INTEGER NOT NULL DEFAULT 0,
                bytes_rolled_back INTEGER NOT NULL DEFAULT 0,
                outcome TEXT,
                error_code TEXT,
                sanitized_detail TEXT
            );

            CREATE TABLE IF NOT EXISTS checkpoints (
                entry_id INTEGER PRIMARY KEY REFERENCES archive_entries(id) ON DELETE CASCADE,
                job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                resume_level TEXT NOT NULL,
                compressed_offset INTEGER NOT NULL,
                uncompressed_offset INTEGER NOT NULL,
                partial_crc32 INTEGER,
                validator_etag TEXT,
                cd_fingerprint_sha256 TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS verification_records (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                entry_id INTEGER NOT NULL REFERENCES archive_entries(id) ON DELETE CASCADE,
                verified_at_ms INTEGER NOT NULL,
                method TEXT NOT NULL,
                expected_digest TEXT,
                observed_digest TEXT,
                compressed_consumed_exact INTEGER NOT NULL,
                decoder_eof_clean INTEGER NOT NULL,
                passed INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS job_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                created_at_ms INTEGER NOT NULL,
                severity TEXT NOT NULL,
                event_type TEXT NOT NULL,
                from_state TEXT,
                to_state TEXT,
                message TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_job_events_job_time ON job_events(job_id, created_at_ms DESC);

            CREATE TABLE IF NOT EXISTS preferences (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS credential_references (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                keyring_service TEXT NOT NULL,
                keyring_account TEXT NOT NULL,
                origin_hint TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                last_used_at_ms INTEGER
            );
            "#,
        )?;
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT version FROM schema_migrations WHERE version = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            self.conn.execute(
                "INSERT INTO schema_migrations (version, applied_at_ms, description) VALUES (1, ?1, 'Initial AUE v1 schema')",
                params![now_ms()],
            )?;
        }
        Ok(())
    }

    pub fn create_job(
        &self,
        job_id: &str,
        label: &str,
        raw_url: &str,
        destination_dir: &str,
        staging_dir: &str,
        mode: &str,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let redacted = redact_url(raw_url);
        self.conn.execute(
            "INSERT INTO jobs (id, label, redacted_source, destination_dir, staging_dir, mode, state, created_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', ?7, ?7)",
            params![job_id, label, redacted, destination_dir, staging_dir, mode, now],
        )?;
        self.log_event(
            job_id,
            "info",
            "job_created",
            None,
            Some("queued"),
            &format!("Created job for {redacted}"),
        )?;
        Ok(())
    }

    pub fn transition_job(
        &self,
        job_id: &str,
        to: JobState,
        error_code: Option<TypedErrorCode>,
        error_msg: Option<&str>,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let current: String = self.conn.query_row(
            "SELECT state FROM jobs WHERE id = ?1",
            params![job_id],
            |r| r.get(0),
        )?;
        let completed_at = if to == JobState::Completed {
            Some(now)
        } else {
            None
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE jobs SET state = ?2, error_code = ?3, error_message = ?4, updated_at_ms = ?5,
             completed_at_ms = COALESCE(?6, completed_at_ms) WHERE id = ?1",
            params![
                job_id,
                to.as_str(),
                error_code.map(|c| c.as_str()),
                error_msg,
                now,
                completed_at
            ],
        )?;
        let sev = if error_code.is_some() {
            "error"
        } else {
            "info"
        };
        let msg = error_msg.unwrap_or(to.as_str());
        tx.execute(
            "INSERT INTO job_events (job_id, created_at_ms, severity, event_type, from_state, to_state, message)
             VALUES (?1, ?2, ?3, 'state_transition', ?4, ?5, ?6)",
            params![job_id, now, sev, current, to.as_str(), msg],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_manifest(
        &self,
        job_id: &str,
        manifest: &ArchiveManifest,
        etag: Option<&str>,
        etag_is_strong: bool,
        last_modified: Option<&str>,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let fmt = if manifest.is_zip64 { "zip64" } else { "zip" };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO archive_manifests
             (job_id, format, content_length, etag, etag_is_strong, last_modified, cd_offset, cd_size, cd_fingerprint_sha256, entry_count, has_encryption, has_unsupported_method, has_unsafe_entries, inspected_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                job_id,
                fmt,
                manifest.content_length as i64,
                etag,
                etag_is_strong as i64,
                last_modified,
                manifest.cd_offset as i64,
                manifest.cd_size as i64,
                manifest.cd_fingerprint_sha256,
                manifest.total_entries as i64,
                manifest.has_encryption as i64,
                manifest.has_unsupported_method as i64,
                manifest.has_symlinks as i64,
                now
            ],
        )?;
        for e in &manifest.entries {
            let entry_type = if e.is_symlink {
                "rejected_link"
            } else if e.is_directory {
                "directory"
            } else {
                "file"
            };
            let status = if e.is_symlink { "rejected" } else { "pending" };
            let selected = !e.is_symlink;
            tx.execute(
                "INSERT OR IGNORE INTO archive_entries
                 (job_id, entry_index, normalized_path, entry_type, compression_method, general_purpose_flags, crc32_expected, compressed_size, uncompressed_size, local_header_offset, is_encrypted, is_selected, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    job_id,
                    e.entry_index as i64,
                    e.normalized_path,
                    entry_type,
                    e.compression_method as i64,
                    e.general_purpose_flags as i64,
                    e.crc32_expected as i64,
                    e.compressed_size as i64,
                    e.uncompressed_size as i64,
                    e.local_header_offset as i64,
                    e.is_encrypted as i64,
                    selected as i64,
                    status
                ],
            )?;
        }
        let selected_count = manifest.entries.iter().filter(|e| !e.is_symlink).count() as i64;
        tx.execute(
            "UPDATE jobs SET total_entries = ?2, selected_entries = ?3, compressed_total_bytes = ?4, uncompressed_total_bytes = ?5, selected_compressed_bytes = ?6, selected_uncompressed_bytes = ?7, updated_at_ms = ?8 WHERE id = ?1",
            params![
                job_id,
                manifest.total_entries as i64,
                selected_count,
                manifest.content_length as i64,
                manifest.total_uncompressed_bytes as i64,
                manifest.total_compressed_bytes as i64,
                manifest.total_uncompressed_bytes as i64,
                now
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_manifest_fingerprint(
        &self,
        job_id: &str,
    ) -> Result<Option<(String, Option<u64>, Option<String>)>, DbError> {
        self.conn
            .query_row(
                "SELECT cd_fingerprint_sha256, content_length, etag FROM archive_manifests WHERE job_id = ?1",
                params![job_id],
                |r| {
                    let fp: String = r.get(0)?;
                    let cl: Option<i64> = r.get(1)?;
                    let etag: Option<String> = r.get(2)?;
                    Ok((fp, cl.map(|v| v as u64), etag))
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_entries(&self, job_id: &str) -> Result<Vec<StoredEntry>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, entry_index, normalized_path, entry_type, compression_method, crc32_expected, compressed_size, uncompressed_size, local_header_offset, is_selected, status, final_size_bytes
             FROM archive_entries WHERE job_id = ?1 ORDER BY entry_index ASC",
        )?;
        let rows = stmt.query_map(params![job_id], |r| {
            let et: String = r.get(3)?;
            Ok(StoredEntry {
                id: r.get(0)?,
                entry_index: r.get::<_, i64>(1)? as usize,
                normalized_path: r.get(2)?,
                is_directory: et == "directory",
                compression_method: r.get::<_, i64>(4)? as u16,
                crc32_expected: r.get::<_, i64>(5)? as u32,
                compressed_size: r.get::<_, i64>(6)? as u64,
                uncompressed_size: r.get::<_, i64>(7)? as u64,
                local_header_offset: r.get::<_, i64>(8)? as u64,
                is_selected: r.get::<_, i64>(9)? != 0,
                status: r.get(10)?,
                final_size_bytes: r.get::<_, Option<i64>>(11)?.map(|v| v as u64),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn mark_entry_committed(
        &self,
        job_id: &str,
        entry_id: i64,
        final_size: u64,
        crc32_hex: &str,
        reused: bool,
    ) -> Result<(), DbError> {
        let now = now_ms();
        let status = if reused { "reused" } else { "committed" };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE archive_entries SET status = ?2, final_size_bytes = ?3 WHERE id = ?1",
            params![entry_id, status, final_size as i64],
        )?;
        tx.execute(
            "INSERT INTO verification_records (job_id, entry_id, verified_at_ms, method, expected_digest, observed_digest, compressed_consumed_exact, decoder_eof_clean, passed)
             VALUES (?1, ?2, ?3, 'crc32', ?4, ?4, 1, 1, 1)",
            params![job_id, entry_id, now, crc32_hex],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_job_counters(
        &self,
        job_id: &str,
        net_lifetime: u64,
        verified: u64,
        reused: u64,
        completed_entries: u64,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE jobs SET net_payload_lifetime_bytes = ?2, verified_bytes = ?3, reused_bytes = ?4, completed_entries = ?5, updated_at_ms = ?6, last_progress_at_ms = ?6 WHERE id = ?1",
            params![
                job_id,
                net_lifetime as i64,
                verified as i64,
                reused as i64,
                completed_entries as i64,
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn log_event(
        &self,
        job_id: &str,
        severity: &str,
        event_type: &str,
        from_state: Option<&str>,
        to_state: Option<&str>,
        message: &str,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO job_events (job_id, created_at_ms, severity, event_type, from_state, to_state, message)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![job_id, now_ms(), severity, event_type, from_state, to_state, message],
        )?;
        Ok(())
    }

    pub fn list_jobs(&self) -> Result<Vec<JobRecord>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, label, redacted_source, destination_dir, staging_dir, mode, state,
                    total_entries, selected_entries, completed_entries,
                    compressed_total_bytes, uncompressed_total_bytes,
                    net_payload_lifetime_bytes, verified_bytes, reused_bytes,
                    error_code, error_message, created_at_ms, updated_at_ms
             FROM jobs ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(JobRecord {
                id: r.get(0)?,
                label: r.get(1)?,
                redacted_source: r.get(2)?,
                destination_dir: r.get(3)?,
                staging_dir: r.get(4)?,
                mode: r.get(5)?,
                state: JobState::from_db(&r.get::<_, String>(6)?),
                total_entries: r.get::<_, i64>(7)? as u64,
                selected_entries: r.get::<_, i64>(8)? as u64,
                completed_entries: r.get::<_, i64>(9)? as u64,
                compressed_total_bytes: r.get::<_, Option<i64>>(10)?.map(|v| v as u64),
                uncompressed_total_bytes: r.get::<_, Option<i64>>(11)?.map(|v| v as u64),
                net_payload_lifetime_bytes: r.get::<_, i64>(12)? as u64,
                verified_bytes: r.get::<_, i64>(13)? as u64,
                reused_bytes: r.get::<_, i64>(14)? as u64,
                error_code: r.get(15)?,
                error_message: r.get(16)?,
                created_at_ms: r.get(17)?,
                updated_at_ms: r.get(18)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_job(&self, job_id: &str) -> Result<JobRecord, DbError> {
        self.list_jobs()?
            .into_iter()
            .find(|j| j.id == job_id)
            .ok_or_else(|| DbError::NotFound(job_id.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_l_owner_lock_prevents_concurrent_writers() {
        let dir = std::env::temp_dir().join(format!("aue-lock-test-{}", uuid::Uuid::new_v4()));
        let lock_file = dir.join(".aue.lock");
        let _lock1 = OwnerLock::acquire(&lock_file).expect("first lock should succeed");
        let lock2 = OwnerLock::acquire(&lock_file);
        assert!(matches!(lock2, Err(DbError::LockHeld(_))));
        drop(_lock1);
        let _lock3 = OwnerLock::acquire(&lock_file).expect("lock succeeds after release");
        let _ = fs::remove_dir_all(&dir);
    }
}
