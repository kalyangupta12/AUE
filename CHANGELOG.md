# Changelog

All notable changes to AUE are documented here. Format follows Keep a Changelog; versioning follows SemVer.

## [Unreleased]

### Added (v0.2.0-alpha.0 — 2026-12-21)
- Built real native Windows GUI Desktop app (`apps/desktop/src-tauri`, **Tauri v2**, `windows_subsystem = "windows"`, **40.5 MB** RSS idle, no console flash, no Node bridge needed).
- Wired React Hallmark Console UI directly to in-process native Rust engine commands (`aue_doctor`, `aue_list_jobs`, `aue_inspect`, `aue_start_extract`, `aue_cancel_job`) with live SQLite persistence and telemetry events.
- Packaged portable `AUE-Desktop-v0.2.0-alpha.0-win32-x64.zip` (`9.45 MB`, `AUE-Desktop.exe` + `WebView2Loader.dll`); Microsoft Defender scan confirmed `found no threats`.
- Generated minimal app icons (`icon.png`, `icon.ico`) and verified clean launch (`MainWindowTitle='AUE — Airborne Unpacking Engine'`, `Responding=True`).

### Fixed (v0.1.0-alpha.1 — 2026-12-21)
- Added interactive console launcher menu when `aue.exe` is run with no arguments (fixes double-clicking appearing to do nothing).
- Embedded Windows PE `VERSIONINFO` metadata (`ProductName`, `CompanyName`, `FileDescription`, `FileVersion`, `LegalCopyright`) via `crates/cli/build.rs` and `aue.rc` (zero linker warnings).
- Added `.github/workflows/release.yml` with `SHA256SUMS` and `actions/attest-build-provenance@v2`.
- Added `docs/windows-verification.md` explaining unsigned SmartScreen warnings (verified `found no threats` via Microsoft Defender scan) and safe SHA-256 verification without disabling Defender.

### Added (Desktop App, Website Illustrations, Release Binary & npm Wrapper — 2026-12-19)
- Rebuilt `apps/website` with 3 custom Swiss editorial illustrations matching Hallmark Console palette (`hero-air-unzip.jpg`, `disk-space-comparison.jpg`, `range-extraction.jpg`), tighter copy, Download/GitHub/npm buttons, live GitHub stats hook, GB/GiB interactive storage calculator, and Kalyan Gupta / DLP developer section (`sloplint`: `0 FAIL, 2 WARN`).
- Built `apps/desktop` (React + TypeScript + Vite) + loopback native engine bridge (`apps/desktop/server/bridge.mjs`) wired directly to `target/release/aue.exe` with Downloads/Queue/History/Settings/Help views, New Download preflight modal, Replace Expired URL modal, and light/dark themes.
- Built `packages/npm-cli` (`@kalyangupta12/aue`, verified available on npm; `aue` and `aue-cli` are taken) — dry-run pack verified (`1.7 kB`), executes local release binary cleanly.
- Compiled optimized release binary `target/release/aue.exe` (`15.4 MB`, `SHA256=8E08D49A4EC5DA2FD2BBE00EE928D143FB189EC95511F02F05BD198BB86FE200`).
- Added MIT `LICENSE`.

### Added (Milestone 1 + 2 Vertical Slice — 2026-12-19)
- Implemented 6-crate Rust workspace: `aue-security`, `aue-archive` (ZIP/ZIP64 + Stored 0, Deflate 8, Zstandard 93 + synthetic fixture builder), `aue-network` (strict 206 range probe aborting 200 OK, Content-Range/identity verification, cross-origin redirect downgrade guard), `aue-storage` (GB/GiB planning, job-owned staging, atomic commit, safe cleanup), `aue-core` (17-state machine, SQLite v1 schema, single-owner `.aue.lock`, rolling EMA metrics/ETA tracker, Mode A engine), and `aue-cli` (`inspect`, `extract`, `replace-url`, `list`, `status`, `doctor`, `make-fixture`).
- Added deterministic HTTP Range mock server (`tests/mock-server/server.mjs`), CI workflow (`.github/workflows/ci.yml`), and verified test report (`docs/test-report.md`).
- Built Hallmark Console static landing page + interactive GB/GiB storage calculator (`apps/website/`, `sloplint`: `0 FAIL`).
- Installed per-user `rustc 1.100.1` + `WinLibs GCC 16.2.0`, passed `17/17` Rust unit/regression tests and live E2E CLI extraction against local mock server.

### Added (Milestone 0 — 2026-12-19)
- Verified crates.io/npm naming availability and live competitor GitHub metadata/licenses.
- Audited and installed Hallmark v2.0.0 design skill; dealt `Console` theme and locked `DESIGN.md` with dark/light/system parity.
- Authored ADRs `0001`–`0003`, `compatibility-matrix.md`, `state-machine.md`, `sqlite-schema.md`, `threat-model.md`, `test-plan.md`, `environment-audit.md`, `SECURITY.md`, and `README.md`.
- Scaffolded monorepo configuration (`Cargo.toml`, `package.json`, `pnpm-workspace.yaml`, `.gitignore`) and canonical `packages/shared-types`.
