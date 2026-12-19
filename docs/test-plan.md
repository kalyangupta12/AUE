# Test Plan & Regression Suite

## Test Tiers
1. **Unit tests (`cargo test` / `vitest`):** Path normalization, checked `u64` math, EOCD/ZIP64 parsing, Content-Range validation, redaction, state-machine transitions, ETA/EMA estimator, storage planning (incl. FAT32 4 GiB-1 limit).
2. **Property / Fuzz tests:** Malformed EOCD/CD/local headers, extra fields, data descriptors, filenames, Content-Range headers, ZSTD truncated frames.
3. **Mock HTTP Range Server (`tests/mock-server`):** Deterministic server with real byte ranges, request counters, configurable throttling, delays, short reads/body truncation, corrupted `Content-Length`/`Content-Range`, redirects/auth checks, ignored ranges (`200 OK`), misleading `Accept-Ranges`, `429`/`Retry-After`, `5xx`, changed ETag/resources, and forced socket termination.
4. **Integration tests (`tests/integration`):** End-to-end extraction against mock server using synthetic on-demand fixtures (no giant repo blobs!).
5. **CLI & IPC tests:** `--json`, `--no-progress`, non-TTY line output, Ctrl+C safe pause, single-owner lock enforcement.
6. **Desktop UI & E2E tests:** Real Tauri commands, theme parity (light/dark/system), keyboard navigation, focus-visible, screen-reader labels, screenshot QA across desktop/tablet/mobile.
7. **Performance & Memory tests (`tests/performance`):** Working memory target `<= 256 MiB` (excluding unavoidable codec window/WebView), thousands of small entries, large Stored/Deflate/ZSTD entries, SSD/HDD behavior.

## Mandatory Regression Suite (A–M)

| ID | Scenario | Assertion |
| --- | --- | --- |
| **A** | ZIP compression method `93` (Zstandard) | Parses and extracts cleanly with exact CRC32 and byte-for-byte hash match |
| **B** | Truncated ZSTD file body mid-stream | Aborts/retries immediately; does **not** continue downloading remaining GBs invisibly |
| **C** | Slow reads / mobile tethering interruption | Chunk-level accounting increments network bytes/speed during active reads across two successive entries; distinguishes buffering vs. verification |
| **D** | Metrics across file transitions & restarts | Progress, verified bytes, and remaining work persist accurately without resetting to zero at file boundaries |
| **E** | CLI terminal output under high event rate | Fixed live dashboard on TTY; logs separated; non-TTY line-oriented with no ANSI flood |
| **F** | ETA estimator | Deducts active entry progress; uses rolling effective throughput; shows `estimating`/`unavailable` honestly rather than false precision |
| **G** | Process crash / restart / reboot | Verified entries are never re-downloaded; Stored entries resume safely at validated byte offset; compressed entries restart cleanly with honest rollback |
| **H** | Expiring signed URL (`401`/`403`/`404`) | Pauses in `waiting_for_fresh_url`; replacement URL validates identity against manifest fingerprint before reusing verified files |
| **I** | Server ignores `Range` header (`200 OK`) | Immediately aborts probe stream; never silently downloads full archive; Mode C requires explicit consent + disk space |
| **J** | Low disk / output corruption / unsafe ZIP entry | No escaped writes, no false completion, recoverable job state, clear typed error |
| **K** | Previously verified file modified externally | Fast/full re-verification detects change and refuses silent reuse |
| **L** | Two concurrent job owners (CLI vs. Desktop) | Lock/IPC prevents duplicate writers or corrupt state |
| **M** | Crash between atomic rename and SQLite commit | Startup reconciliation detects valid final file and recovers `committed` state without losing data |

## Scale Test Status (Honest Environment Disclosure)
- Target acceptance: Synthetic `~71 GiB` compressed / `~75 GiB` extracted ZIP on `105 GB` free space (measuring actual peak disk, RSS, bytes transferred, final hashes).
- **Current host constraint (2026-12-19):** Largest single local volume is `D:` with `34.18 GiB` free (`E:` `31.88 GiB`, `C:` `22.45 GiB`). Full 71/75 GiB scale verification **cannot** run locally until executed on a volume/runner with ≥ `105 GB` free. Do **not** claim tested at 71 GiB scale before that run is recorded with real measurements.
