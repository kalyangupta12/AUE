# Changelog

All notable changes to AUE are documented here. Format follows Keep a Changelog; versioning follows SemVer.

## [Unreleased]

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
