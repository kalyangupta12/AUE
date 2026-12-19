# ADR-0001: Monorepo Architecture & Native Engine Toolchain

- **Status:** Accepted
- **Date:** 2026-12-19

## Context
AUE requires a single trustworthy archive download and extraction engine shared across a native desktop application (Windows primary, macOS/Linux later), a standalone CLI (distributed directly and via a thin npm wrapper), and a static SEO/documentation website. End users must not need Rust, Python, or Node (except Node for the optional npm CLI wrapper).

## Decision
1. **Single Rust Workspace** under `crates/`:
   - `aue-core`: job orchestration, state machine, typed errors, progress/ETA estimators, SQLite persistence.
   - `aue-network`: Reqwest/Tokio HTTP client, connection pooling, range probing, retry/backoff, bandwidth limiter, chunk-level byte accounting.
   - `aue-archive`: ZIP/ZIP64 EOCD & Central Directory parser, local header validator, codecs (Stored `0`, Deflate `8`, Zstandard `93`), exact boundary & CRC32 verifier.
   - `aue-storage`: volume free-space & filesystem constraint checks (incl. FAT32 4 GiB-1), job-owned staging, atomic commit, crash reconciliation.
   - `aue-security`: path normalization, ZIP Slip/ADS/reserved-name/collision checks, symlink/reparse defenses, secret redaction, keyring integration, SSRF/redirect boundary rules.
   - `aue-cli`: Clap CLI with live TTY dashboard, non-TTY line output, `--json`, and single-owner lock/IPC client.
2. **Desktop App (`apps/desktop`):** Tauri v2 + React + TypeScript + Vite + Tailwind CSS + customized primitives implementing `DESIGN.md` (Hallmark Console theme). Minimal Tauri permissions; no broad shell/FS exposed to WebView.
3. **Public Website (`apps/website`):** Static prerendered site (Astro or Vite SSG / Next.js static export — to be finalized at M5 for minimal hosting complexity and crawlable SEO HTML). Never proxies user archive URLs.
4. **Licensing:** Dual **MIT OR Apache-2.0**, verified against crates.io SPDX licenses (all chosen crates are MIT, Apache-2.0, or BSD-3-Clause; LGPL-3.0 code such as `netzip` is excluded from reuse).

## Consequences
- Native binary performance and `<= 256 MiB` working memory target.
- Requires Rust toolchain + MSVC Build Tools on Windows to compile and run native tests.
