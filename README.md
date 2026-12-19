# AUE — Airborne Unpacking Engine

**Unpack before it lands.** *Unzip in the air. Not on your drive.*

AUE is an open-source, local-first archive download and extraction manager. Using existing HTTP capabilities (primarily HTTP Range requests for remote ZIP/ZIP64 archives), AUE decompresses and verifies files incrementally directly to your chosen local folder without storing the full compressed archive in compatible modes.

> **Important disclosure:** Compressed archive bytes still travel over your network. Extracted files, active entry staging, SQLite state, and logs still occupy local disk. Server and archive compatibility determine supported modes.

## Project Status

**Milestone 0 complete (2026-12-19)** — architecture, security threat model, SQLite schema, state machine, compatibility matrix, Hallmark `DESIGN.md` (`Console` theme), naming/registry checks, competitor license review, and monorepo scaffold.

**Current build blocker:** This development host does not yet have Rust (`rustc`/`cargo`/`rustup`) or 64-bit MSVC Build Tools installed. See [docs/environment-audit.md](docs/environment-audit.md) for verified host facts and disk space constraints.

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
