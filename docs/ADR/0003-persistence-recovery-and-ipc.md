# ADR-0003: Single-Owner Persistence, Recovery & Local IPC

- **Status:** Accepted
- **Date:** 2026-12-19

## Context
Multiple processes (Desktop UI + CLI) must never write to the same job or destination concurrently (Regression L). Crashes between atomic rename and DB commit must recover cleanly without losing verified files or re-downloading gigabytes (Regressions G & M). Signed URLs and credentials must never leak into plaintext SQLite or logs.

## Decision
1. **SQLite WAL persistence (`rusqlite`):** Schema-versioned migrations in `crates/core` using the 9 entities specified in `docs/sqlite-schema.md`.
2. **Single-Owner Locking:** Exclusive OS file lock (`.aue.lock`) per job/destination acquired before writing.
3. **Authenticated User-Local IPC:**
   - When the Desktop app (or active owner) holds a job, CLI control commands connect over OS-authenticated user-local IPC (Windows named pipe with current-user DACL / Unix domain socket with `0600`).
   - No open unauthenticated HTTP control server.
   - When no owner is running, CLI runs in documented foreground-only mode.
4. **OS Credential Storage (`keyring`):** Signed URL query tokens, `Authorization` headers, cookies, and passwords reside only in Windows Credential Manager / macOS Keychain / Linux Secret Service. SQLite stores only `credential_references` + redacted `scheme://host/path`.
5. **Startup Reconciliation:** Always reconcile `staging`/`verifying` entries against filesystem before resuming downloads. Verified entries are never re-downloaded unless user requests full re-verification or fast stat check fails.

## Consequences
- Guarantees safe coexistence of GUI and CLI and zero credential leakage in database dumps or diagnostic exports.
