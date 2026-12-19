# AUE — Airborne Unpacking Engine

**Unpack before it lands.** *Unzip in the air. Not on your drive.*

AUE is an open-source, local-first archive download and extraction manager. Using existing HTTP capabilities (primarily HTTP Range requests for remote ZIP/ZIP64 archives), AUE decompresses and verifies files incrementally directly to your chosen local folder without storing the full compressed archive in compatible modes.

> **Important disclosure:** Compressed archive bytes still travel over your network. Extracted files, active entry staging, SQLite state, and logs still occupy local disk. Server and archive compatibility determine supported modes.

## Project Status

**Active pre-release (`v0.1.0-alpha.0`, 2026-12-19):**
- **Native Rust engine & CLI (`aue.exe`):** Compiles cleanly with **0 warnings** (`target/release/aue.exe`, `SHA256: 8E08D49A4EC5DA2FD2BBE00EE928D143FB189EC95511F02F05BD198BB86FE200`). Passed **17/17** unit/regression tests and live mock-server ZIP64/Stored/Deflate/ZSTD 93 E2E verification.
- **Desktop app (`apps/desktop`):** Working React + TypeScript + Vite desktop shell connected to the real `aue.exe` binary through a local loopback bridge (`127.0.0.1:47821`).
- **Website (`apps/website`):** Rebuilt Hallmark Console site with 3 custom illustrations, Download/GitHub/npm buttons, interactive GB/GiB calculator, live stats hook (private/pre-release fallback), and developer info (`sloplint`: `0 FAIL`).
- **npm wrapper (`packages/npm-cli`):** `@kalyangupta12/aue` (verified available; `aue` and `aue-cli` are taken on npm). Ready to publish once repo visibility is public and GitHub Releases ships platform binaries.

See [docs/test-report.md](docs/test-report.md) for measured test evidence and open items (71 GiB scale test, native Tauri MSI/EXE packaging, Mode B/C, OS keyring wiring).

## Quick Start

```powershell
# 1. Build optimized native engine
cargo build --release --bin aue

# 2. Run CLI directly
.\target\release\aue.exe doctor
.\target\release\aue.exe inspect "https://example.com/archive.zip" --output .\out
.\target\release\aue.exe extract "https://example.com/archive.zip" --output .\out

# 3. Launch Desktop App (UI + local native engine bridge)
node .\apps\desktop\server\bridge.mjs
pnpm --filter @aue/desktop dev

# 4. Preview Website locally
python -m http.server 4173 --bind 127.0.0.1 --directory .\apps\website
```

## Key Documents
- [DESIGN.md](DESIGN.md) — Hallmark Console design system (dark/light/system parity, typography, tokens, states)
- [docs/compatibility-matrix.md](docs/compatibility-matrix.md) — Modes A/B/C, ZIP/ZIP64 codecs (0, 8, 93), planned formats
- [docs/state-machine.md](docs/state-machine.md) — Canonical 17-state lifecycle and single-owner IPC model
- [docs/sqlite-schema.md](docs/sqlite-schema.md) — Versioned persistence schema and crash reconciliation protocol
- [docs/threat-model.md](docs/threat-model.md) — ZIP Slip, symlinks, bombs, SSRF, credential redaction, integrity vs. authenticity
- [docs/test-plan.md](docs/test-plan.md) — Regression suite (A–M), mock server specs, and scale test constraints
- [docs/competitor-analysis.md](docs/competitor-analysis.md) — Verified GitHub metadata and license review
- [docs/naming-and-distribution.md](docs/naming-and-distribution.md) — Live crates.io & npm checks (`aue` is taken on npm; `@aue/cli` is available)
- [docs/ADR/](docs/ADR/) — Architecture Decision Records (0001–0003)

## Repository Layout
- `crates/` — Shared native Rust engine (`core`, `network`, `archive`, `storage`, `security`, `cli`)
- `apps/desktop` — Tauri v2 + React + TypeScript desktop app
- `apps/website` — Static SEO/documentation and distribution website
- `packages/shared-types` — Canonical shared TypeScript/JSON schemas
- `packages/npm-cli` — Thin optional npm wrapper for checksummed native CLI binaries
- `tests/` — Synthetic fixtures, mock HTTP range server, integration, performance, E2E

## License
Dual-licensed under **MIT OR Apache-2.0** (pending final `Cargo.lock` dependency license check).
