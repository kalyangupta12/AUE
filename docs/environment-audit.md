# Environment & Dependency Audit (2026-12-19)

Observed directly on this Windows host — **no fabricated checks**.

## 1. Host Toolchain Status

| Tool | Status | Version / Path | Impact |
| --- | --- | --- | --- |
| `node` | Installed | `v24.13.0` | Ready for website, desktop UI, shared types, tooling |
| `npm` | Installed | `11.6.2` | Ready |
| `pnpm` | Installed | `10.15.0` | Ready for JS workspace |
| `git` | Installed | `2.43.0.windows.1` | Ready |
| `python` | Installed | `Python 3.10.4` | Available for auxiliary fixture scripts if needed |
| `rustc` / `cargo` / `rustup` | **Missing** | Not installed | **Blocker** for compiling/testing Rust crates (`aue-core`, `aue-network`, `aue-archive`, `aue-storage`, `aue-security`, `aue-cli`) and Tauri v2 backend |
| MSVC Build Tools (`vswhere` / `cl.exe` / Windows SDK) | **Missing** | Not installed | **Blocker** for `x86_64-pc-windows-msvc` Rust linking and Tauri v2 builds |
| `gcc.exe` | Legacy 32-bit | `MinGW.org GCC-6.3.0-1` (2016) | **Not suitable** for modern 64-bit Rust/Tauri builds |

## 2. Host Disk Space (Scale Test Constraint)

| Drive | Free GiB | Total GiB |
| --- | --- | --- |
| `C:` | `22.45` | `203.66` |
| `D:` | `34.18` | `146.48` |
| `E:` | `31.88` | `125.54` |

- Largest single local volume: **`D:` (`34.18 GiB` free)**.
- The target acceptance scale test (`~71 GiB` compressed / `~75 GiB` extracted on `105 GB` free) **cannot** run on these internal drives without an external volume or CI runner with ≥ `105 GB` free.

## 3. Hallmark Skill Verification
- Repository inspected locally (`https://github.com/nutlope/hallmark.git`, `HEAD` `04977e15f3dfd6ee4b74c887dac3eb52665d6c92`).
- Scripts audited for unexpected network/shell access (`SKILL.md`, `install.mjs`, `install-hook.mjs`, regex scan over `scripts/*.mjs`). Only expected endpoints (`api.together.xyz` when `TOGETHER_API_KEY` set; `upload.wikimedia.org` for library photos).
- Installed globally via `npx --yes skills add nutlope/hallmark -g -y --no-telemetry` to `~\.agents\skills\hallmark` (symlinked to Antigravity). Optional edit-time hook **not** installed.
- Theme dealt via `theme.mjs deal`: **Console** (`console`, genre `modern-minimal`, dark graphite + paper light colourway).

## 4. Live Crates.io Version & SPDX License Audit

| Crate | Latest Non-Yanked Stable | SPDX License | MIT OR Apache-2.0 Compatible? |
| --- | --- | --- | --- |
| `tokio` | `1.54.2` | `MIT` | Yes |
| `tokio-util` | `0.7.20` | `MIT` | Yes |
| `futures-util` | `0.3.34` | `MIT OR Apache-2.0` | Yes |
| `reqwest` | `0.13.5` | `MIT OR Apache-2.0` | Yes |
| `async-compression` | `0.4.54` | Verify on Cargo build | Pending Cargo.lock audit |
| `zstd` | `0.13.6` | `BSD-3-Clause` | Yes |
| `flate2` | `1.1.11` | `MIT OR Apache-2.0` | Yes |
| `zip` | `9.10.0` | `MIT` | Yes |
| `crc32fast` | `1.5.6` | `MIT OR Apache-2.0` | Yes |
| `sha2` | `0.11.3` | `MIT OR Apache-2.0` | Yes |
| `rusqlite` | `0.44.0` | `MIT` | Yes |
| `clap` | `4.6.10` | `MIT OR Apache-2.0` | Yes |
| `keyring` | `4.2.0` | `MIT OR Apache-2.0` | Yes |
| `serde` | `1.0.230` | `MIT OR Apache-2.0` | Yes |
| `serde_json` | `1.0.157` | `MIT OR Apache-2.0` | Yes |
| `uuid` | `1.29.3` | `Apache-2.0 OR MIT` | Yes |
| `encoding_rs` | `0.8.44` | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | Yes |
| `url` | `2.5.9` | `MIT OR Apache-2.0` | Yes |
| `thiserror` | `2.0.21` | `MIT OR Apache-2.0` | Yes |
| `tracing` | `0.1.45` | `MIT` | Yes |
| `fs2` | `0.4.3` | `MIT/Apache-2.0` | Yes |

Note: Verify exact API compatibility of major versions (e.g., `reqwest 0.13`, `rusqlite 0.44`, `sha2 0.11`, `keyring 4.2`) when `cargo check` first runs; pin minor/major versions cleanly in `Cargo.toml` + commit `Cargo.lock`.
