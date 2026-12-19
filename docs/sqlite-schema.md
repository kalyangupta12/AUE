# SQLite Persistence Schema (v1)

Engine: SQLite 3 with WAL mode, `PRAGMA foreign_keys = ON`, `PRAGMA busy_timeout = 5000`, `PRAGMA synchronous = NORMAL` (or `FULL` on commit boundaries). All timestamps are integer Unix milliseconds UTC (`i64`). All byte sizes and offsets are checked `u64` stored as `INTEGER` (valid up to `i64::MAX` ≈ 8 EiB — enforced at parse time).

> Security invariant: **Never** store signed URL query tokens, `Authorization` headers, cookies, or passwords in plaintext SQLite tables or logs. Store only redacted origin/path + `credential_ref_id` pointing to OS credential storage (`keyring`).

## Schema Version Table
```sql
CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at_ms INTEGER NOT NULL,
    description TEXT NOT NULL
);
```

## Core Entities

### 1. `jobs`
```sql
CREATE TABLE jobs (
    id TEXT PRIMARY KEY,                    -- UUID v4
    label TEXT NOT NULL,                    -- User-visible archive label
    redacted_source TEXT NOT NULL,          -- scheme://host/path (query/tokens stripped)
    credential_ref_id TEXT,                 -- FK -> credential_references.id (nullable)
    destination_dir TEXT NOT NULL,          -- Normalized absolute user destination
    staging_dir TEXT NOT NULL,              -- Job-owned same-volume staging directory
    mode TEXT NOT NULL CHECK (mode IN ('range_direct','sequential_stream','download_then_extract')),
    state TEXT NOT NULL,                    -- Canonical state machine value
    priority INTEGER NOT NULL DEFAULT 0,
    max_concurrency INTEGER NOT NULL DEFAULT 4,
    bandwidth_limit_bps INTEGER,            -- NULL = unlimited
    conflict_policy TEXT NOT NULL DEFAULT 'ask' CHECK (conflict_policy IN ('ask','skip_verified','overwrite','rename')),
    total_entries INTEGER NOT NULL DEFAULT 0,
    selected_entries INTEGER NOT NULL DEFAULT 0,
    completed_entries INTEGER NOT NULL DEFAULT 0,
    compressed_total_bytes INTEGER,         -- NULL if unknown
    uncompressed_total_bytes INTEGER,       -- NULL if unknown
    selected_uncompressed_bytes INTEGER NOT NULL DEFAULT 0,
    selected_compressed_bytes INTEGER NOT NULL DEFAULT 0,
    net_payload_lifetime_bytes INTEGER NOT NULL DEFAULT 0,   -- Includes metadata & retries
    net_useful_compressed_bytes INTEGER NOT NULL DEFAULT 0,  -- Excludes retried duplicate bytes
    output_written_bytes INTEGER NOT NULL DEFAULT 0,
    verified_bytes INTEGER NOT NULL DEFAULT 0,
    reused_bytes INTEGER NOT NULL DEFAULT 0,
    error_code TEXT,                        -- Typed error code
    error_message TEXT,                     -- Sanitized human explanation
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    last_progress_at_ms INTEGER,
    completed_at_ms INTEGER
);
CREATE INDEX idx_jobs_state_priority ON jobs(state, priority DESC, created_at_ms ASC);
```

### 2. `archive_manifests`
```sql
CREATE TABLE archive_manifests (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    format TEXT NOT NULL,                   -- 'zip', 'zip64'
    content_length INTEGER,
    etag TEXT,
    etag_is_strong INTEGER NOT NULL DEFAULT 0,
    last_modified TEXT,
    cd_offset INTEGER NOT NULL,
    cd_size INTEGER NOT NULL,
    cd_fingerprint_sha256 TEXT NOT NULL,    -- SHA-256 of raw central directory bytes
    entry_count INTEGER NOT NULL,
    has_encryption INTEGER NOT NULL DEFAULT 0,
    has_unsupported_method INTEGER NOT NULL DEFAULT 0,
    has_unsafe_entries INTEGER NOT NULL DEFAULT 0,
    inspected_at_ms INTEGER NOT NULL
);
```

### 3. `archive_entries`
```sql
CREATE TABLE archive_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    entry_index INTEGER NOT NULL,           -- 0-based order in Central Directory
    normalized_path TEXT NOT NULL,          -- Validated relative forward-slash path
    entry_type TEXT NOT NULL CHECK (entry_type IN ('file','directory','rejected_link','unsafe')),
    compression_method INTEGER NOT NULL,    -- 0=Stored, 8=Deflate, 93=ZSTD, etc.
    general_purpose_flags INTEGER NOT NULL,
    crc32_expected INTEGER NOT NULL,
    compressed_size INTEGER NOT NULL,
    uncompressed_size INTEGER NOT NULL,
    local_header_offset INTEGER NOT NULL,
    data_offset INTEGER,                    -- Resolved after local header validation
    is_encrypted INTEGER NOT NULL DEFAULT 0,
    is_selected INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL CHECK (status IN ('pending','staging','verifying','committed','reused','skipped','failed','rejected')),
    staging_rel_path TEXT,                  -- Job-owned staging filename (no user collision)
    final_mtime_ns INTEGER,
    final_size_bytes INTEGER,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    last_error_code TEXT,
    UNIQUE(job_id, entry_index)
);
CREATE INDEX idx_entries_job_status ON archive_entries(job_id, status, is_selected);
CREATE INDEX idx_entries_job_path ON archive_entries(job_id, normalized_path);
```

### 4. `attempts`
```sql
CREATE TABLE attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    entry_id INTEGER REFERENCES archive_entries(id) ON DELETE CASCADE,
    attempt_number INTEGER NOT NULL,
    started_at_ms INTEGER NOT NULL,
    ended_at_ms INTEGER,
    http_status INTEGER,
    bytes_received INTEGER NOT NULL DEFAULT 0,
    bytes_rolled_back INTEGER NOT NULL DEFAULT 0,
    outcome TEXT,                           -- 'ok','retryable_error','expired_url','permanent_error','canceled'
    error_code TEXT,
    sanitized_detail TEXT
);
CREATE INDEX idx_attempts_job_started ON attempts(job_id, started_at_ms DESC);
```

### 5. `checkpoints`
```sql
CREATE TABLE checkpoints (
    entry_id INTEGER PRIMARY KEY REFERENCES archive_entries(id) ON DELETE CASCADE,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    resume_level TEXT NOT NULL CHECK (resume_level IN ('entry_boundary','stored_byte_offset')),
    compressed_offset INTEGER NOT NULL,
    uncompressed_offset INTEGER NOT NULL,
    partial_crc32 INTEGER,
    validator_etag TEXT,
    cd_fingerprint_sha256 TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
```

### 6. `verification_records`
```sql
CREATE TABLE verification_records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    entry_id INTEGER NOT NULL REFERENCES archive_entries(id) ON DELETE CASCADE,
    verified_at_ms INTEGER NOT NULL,
    method TEXT NOT NULL CHECK (method IN ('crc32','sha256_supplied','fast_stat_recheck')),
    expected_digest TEXT,
    observed_digest TEXT,
    compressed_consumed_exact INTEGER NOT NULL,
    decoder_eof_clean INTEGER NOT NULL,
    passed INTEGER NOT NULL
);
CREATE INDEX idx_verifications_entry ON verification_records(entry_id, verified_at_ms DESC);
```

### 7. `job_events`
```sql
CREATE TABLE job_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    created_at_ms INTEGER NOT NULL,
    severity TEXT NOT NULL CHECK (severity IN ('debug','info','warn','error')),
    event_type TEXT NOT NULL,
    from_state TEXT,
    to_state TEXT,
    message TEXT NOT NULL                   -- Always redacted (no URLs with tokens/auth)
);
CREATE INDEX idx_job_events_job_time ON job_events(job_id, created_at_ms DESC);
```

### 8. `preferences`
```sql
CREATE TABLE preferences (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
```

### 9. `credential_references`
```sql
CREATE TABLE credential_references (
    id TEXT PRIMARY KEY,                    -- UUID v4
    kind TEXT NOT NULL CHECK (kind IN ('signed_url','bearer','basic','header','cookie','password')),
    keyring_service TEXT NOT NULL,
    keyring_account TEXT NOT NULL,
    origin_hint TEXT NOT NULL,              -- Redacted scheme://host only
    created_at_ms INTEGER NOT NULL,
    last_used_at_ms INTEGER
);
```

## Crash Recovery Reconciliation Protocol
1. On startup for any non-terminal job, inspect `archive_entries` in `staging` or `verifying` state.
2. If final target exists with matching size + commit metadata (and optional quick re-verify or CRC if dubious), mark `committed` and insert `verification_records` — handles crashes between atomic `rename` and SQLite commit (**Regression M**).
3. If only staging file exists:
   - Stored (`0`) entry with valid checkpoint and matching resource identity: verify partial CRC32 up to `compressed_offset` and resume from byte offset.
   - Compressed (`8` / `93`) entry: discard partial staging bytes, roll back unverified progress counter accurately, restart entry from offset 0.
4. Incremental counters on `jobs` are recomputed transactionally during reconciliation so UI never scans the entire directory on refresh.
