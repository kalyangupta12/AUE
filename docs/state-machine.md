# Job State Machine & Lifecycle

## Canonical Job States

Every job persisted in SQLite (`jobs.state`) is strictly one of:

| State | Meaning | Active Network | Active Disk/CPU | Terminal? |
| --- | --- | --- | --- | --- |
| `queued` | Waiting for global/per-host concurrency slot | No | No | No |
| `connecting` | Establishing TLS/HTTP connection and probing redirect chain | Yes (metadata) | No | No |
| `inspecting` | Probing HTTP Range support, reading EOCD/ZIP64/Central Directory manifest | Yes (metadata) | Metadata DB write | No |
| `checking_existing` | Reconciling DB commit metadata with existing final & staged files | No | Yes (stat/hash) | No |
| `downloading` | Actively receiving entry payload chunks from origin | Yes | Buffered | No |
| `decompressing` | Codec decoding compressed chunks (Deflate/ZSTD/Stored passthrough) | Concurrent/Idle | Yes (CPU) | No |
| `writing` | Streaming decoded bytes to job-owned staging file | Concurrent/Idle | Yes (Disk) | No |
| `verifying` | Checking exact compressed boundary consumption, decoder EOF, uncompressed size, CRC32 / optional SHA-256 before atomic commit | Idle or pipelined | Yes (CPU/Disk) | No |
| `retrying` | Waiting out jittered exponential backoff after retryable error | Waiting | No | No |
| `waiting_for_server` | Honoring HTTP `429` / `503` `Retry-After` or server stall timeout | Waiting | No | No |
| `waiting_for_network` | OS/socket offline or repeated transient disconnect | Waiting | No | No |
| `waiting_for_fresh_url` | Probable expired/invalidated signed URL (`401`/`403`/`404` during transfer); verified files preserved | No | No | No |
| `paused` | User-paused or Ctrl+C safe pause; partial/verified state durable | No | No | No |
| `storage_blocked` | Free space below reserve threshold, FAT32 limit, read-only volume, or ejected drive | No | No | No |
| `canceled` | User canceled; explicit choice applied (keep partials vs. delete job-owned data only) | No | Cleanup only | Yes |
| `failed` | Irrecoverable error (malformed ZIP, unsafe entry, CRC mismatch after retries, changed resource) | No | No | Yes (retryable manually where typed error permits) |
| `completed` | All selected required entries fully verified and atomically committed | No | No | Yes |

## Allowed Transitions

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> connecting: scheduler slot acquired
    connecting --> inspecting: HTTP/TLS ready
    inspecting --> checking_existing: manifest accepted & user started
    checking_existing --> downloading: pending entries remain
    checking_existing --> completed: all selected entries verified

    downloading --> decompressing: chunk received
    decompressing --> writing: decoded output
    writing --> verifying: entry EOF & boundary met
    verifying --> downloading: next entry
    verifying --> completed: final selected entry committed

    downloading --> retrying: transient network/5xx
    downloading --> waiting_for_server: 429 / Retry-After
    downloading --> waiting_for_network: offline / tether drop
    downloading --> waiting_for_fresh_url: 401 / 403 / 404
    retrying --> downloading: backoff elapsed
    waiting_for_server --> downloading: retry_after elapsed
    waiting_for_network --> downloading: connectivity restored
    waiting_for_fresh_url --> inspecting: user supplied fresh URL (identity check)

    queued --> paused: user pause
    connecting --> paused: user pause
    inspecting --> paused: user pause
    checking_existing --> paused: user pause
    downloading --> paused: user pause / Ctrl+C
    retrying --> paused: user pause
    waiting_for_server --> paused: user pause
    waiting_for_network --> paused: user pause
    paused --> queued: user resume

    downloading --> storage_blocked: low disk / ejected / read-only
    writing --> storage_blocked: ENOSPC / I/O error
    storage_blocked --> checking_existing: space freed / relocated

    queued --> canceled: user cancel
    paused --> canceled: user cancel
    storage_blocked --> canceled: user cancel
    waiting_for_fresh_url --> canceled: user cancel
    failed --> canceled: user cancel

    inspecting --> failed: invalid archive / unsafe entries / range rejected without Mode C consent
    downloading --> failed: truncated stream after max retries / irrecoverable codec error
    verifying --> failed: CRC or size mismatch after max retries
    waiting_for_fresh_url --> failed: replacement resource mismatch rejected
    failed --> queued: explicit user retry
```

## Concurrency & Single-Owner Invariants
1. **Single job owner:** Only one process may hold the exclusive OS lock (`.aue.lock` + SQLite single-writer lock) for a given job or destination target.
2. **UI + CLI coordination:** Authenticated user-local IPC (Windows named pipe with user-only ACL / Unix domain socket `0600`) routes control commands to the active owner, OR CLI runs in documented foreground-only mode when no owner is running. Never open an unauthenticated HTTP control port.
3. **Independent network vs. extraction telemetry:** The UI state badge reflects the dominant job state, while sub-states track `network_state`, `decoder_state`, and `disk_state` independently so verification at 0 MiB/s network is never falsely reported as stalled.
4. **Atomic transition logging:** Every state transition executes in a single SQLite transaction alongside a sanitized `job_events` row and updates `updated_at_ms`.
