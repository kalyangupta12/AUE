# Verified Test & Live E2E Report (2026-12-19)

Observed directly on Windows (`x86_64-pc-windows-gnu`, `rustc 1.100.1`, `cargo 1.100.1`, `WinLibs GCC 16.2.0`, `Node v24.13.0`). No fabricated measurements.

## 1. Rust Workspace Unit & Regression Tests (`cargo test --workspace`)
- **Result:** **17 passed, 0 failed** (`0.01s` max crate runtime).
  - `aue-archive` (3/3):
    - `regression_a_zip_and_zip64_stored_deflate_zstd` — pass
    - `regression_b_truncated_zstd_aborts_immediately` — pass
    - `rejects_zip_slip_manifest` — pass
  - `aue-core` (2/2):
    - `regression_d_and_f_metrics_persist_across_entries_and_rollback` — pass
    - `regression_l_owner_lock_prevents_concurrent_writers` — pass
  - `aue-network` (3/3):
    - `parses_valid_content_range` — pass
    - `rejects_invalid_content_range` — pass
    - `coalesces_nearby_ranges_within_limits` — pass
  - `aue-security` (7/7):
    - `normalizes_safe_paths`, `rejects_zip_slip_and_windows_hazards`, `detects_case_and_unicode_collisions`, `redacts_signed_url_tokens`, `blocks_disallowed_schemes_and_private_targets`, `detects_cross_origin_redirects`, `detects_unix_symlink_entries` — all pass
  - `aue-storage` (2/2):
    - `storage_plan_matches_71_75_scenario` — pass (`71.26 GiB` / `72.91 GiB` on `105 GB` free: Mode A fits, Mode C rejected)
    - `rejects_escape_in_destination_resolution` — pass

## 2. Live CLI E2E Run Against Local Mock HTTP Range Server (`tests/mock-server/server.mjs`)
Fixture: synthetic ZIP64 generated via `aue make-fixture --zip64 --scale 20` (`719.8 KiB` / `737,029` bytes compressed, `6.25 MiB` uncompressed, 7 entries including directories, zero-byte marker, Stored `0`, Deflate `8`, and Zstandard `93`).

| Step | Observed Output | Result |
| --- | --- | --- |
| `aue doctor` | `AUE v0.1.0-alpha.0`, codecs `0/8/93`, free space `30.57 GiB (32.83 GB)` on `e:\AUE` | Pass |
| `aue inspect` (Mode A) | `ZIP64`, `7` entries, **`64.7 KiB` metadata read** (no payload fetched), CD SHA-256 `25fcdf1414346d51a9d627d4ad76fe70f32685696ad611d618b084eb28aea22e` | Pass |
| `aue extract` (Mode A) | `completed`, `7/7 entries`, `net 783.6 KiB`, `verified 6.25 MiB`, `reused 0 B`; exact output file sizes verified | Pass |
| `aue extract` re-run (**Regression G**) | `completed`, `7/7 entries`, `net 64.7 KiB`, `verified 0 B`, **`reused 6.25 MiB`** | Pass |
| Mock server stats | `{"requests":23,"rangeRequests":23,"bytesSent":934889,"totalSize":737029}` (100% HTTP Range) | Pass |
| `?mode=ignore-range` (**Regression I**) | Aborted immediately on HTTP `200`, exit `1`, recovery hint shown | Pass |
| `?mode=truncate` (**Regression B**) | Aborted immediately on truncated response body, exit `1` | Pass |
| `?mode=expired` (**Regression H**) | HTTP `403`, exit `1`, persisted state `waiting_for_fresh_url`, source redacted (`?[redacted]`) | Pass |

## 3. Website & Tooling Checks
- `node UserProfile/.agents/skills/hallmark/scripts/sloplint.mjs apps/website/index.html --genre modern-minimal`: **`0 FAIL, 3 WARN` (exit `0`)**. Remaining WARNs are campaign headline length and informative page word count from the Master System Prompt.
- `node --check apps/website/src/calculator.js`: pass.
- `node --check tests/mock-server/server.mjs`: pass.

## 4. Known Unmet Criteria / Open Work
- **71 GiB / 75 GiB real-scale test:** Not yet executed (largest local drive `D:` has `34.18 GiB` free; requires a volume/runner with ≥ `105 GB` free).
- **Desktop app (`apps/desktop` Tauri v2):** Not yet implemented (Milestone 3).
- **Mode B sequential stream & Mode C explicit fallback:** Not yet implemented.
- **Stored-entry byte-offset resume & OS keyring integration:** Schema ready; runtime wiring pending Milestone 2 completion.
- **Windows MSI/EXE installers & `@aue/cli` npm wrapper:** Not yet packaged/published (Milestone 4).
- **macOS/Linux native tests & CI run:** GitHub Actions workflow `.github/workflows/ci.yml` added; awaiting first CI run.
