# Naming, Registry & Distribution Verification

Status: **Verified on 2026-12-19** (point-in-time registry and GitHub API checks; re-verify immediately before publishing or purchasing domains).

## Working Identity
- **Product Name:** AUE — Airborne Unpacking Engine
- **Tagline:** Unpack before it lands.
- **Campaign Headline:** Unzip in the air. Not on your drive.
- **Series:** Open-source developer project series alongside DLP (Database Lookup Protocol).

## Registry Checks (Live API Results, 2026-12-19)

| Target | Name Checked | Status | Observed Evidence | Recommendation |
| --- | --- | --- | --- | --- |
| crates.io | `aue` | Available (404 NotFound) | No published crate at time of check | Reserve only when publishing v0.1; keep workspace crate names explicit (`aue-core`, `aue-network`, `aue-archive`, `aue-storage`, `aue-security`, `aue-cli`) |
| crates.io | `aue-core` | Available (404 NotFound) | No published crate at time of check | Use for core library crate |
| npm | `aue` | **Taken** | Published as `"UI Framework, Based on Vue."` (`0.0.0-alpha2`) | **Do NOT use unscoped `aue`.** |
| npm | `@aue/cli` | Available (404 NotFound) | Scope `@aue` package not found on npm | Verify npm org `@aue` availability before release; fallback `@airborne-unpacking/cli` or `aue-cli` (check prior to publish) |
| GitHub | `aue` + `archive`/`unpacking` search | No direct namesake match | Top results unrelated (`AIOVTUE/AueXUE`, `IRCVLab/AUE8088-PA1`, `Nikoloutsos/Aueb-projects`, `nlpaueb/aueb-absa`, `IRCVLab/AUE8088`) | Verify exact target GitHub org/repo slug prior to creation |

## Trademark & Domain Note
- Formal trademark clearance and domain availability checks have **not** been performed and require owner review before public launch or domain purchase.
- Do not purchase domains, register orgs, or publish packages without explicit owner authorization.

## Distribution Strategy
1. **Windows x64 (primary):** Native setup EXE/MSI and portable binary built with Tauri v2 + Rust CLI.
2. **npm CLI wrapper (`packages/npm-cli`):** Thin Node wrapper resolving checksummed, version-pinned platform binaries without compiling Rust or requiring Python. Never silently execute arbitrary remote installers.
3. **macOS (Intel/Apple Silicon) & Linux (AppImage/DEB/RPM):** Only advertise/ship after real testing on each target OS.
4. **ARM64:** Only after genuine hardware/CI testing.
