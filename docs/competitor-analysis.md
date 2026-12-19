# Competitor & Reference Project Analysis

Status: **Live GitHub metadata verified 2026-12-19.** Source-level deep audits pending before borrowing any design pattern or licensed snippet.

> Policy: AUE must not copy proprietary UI, cite unauthorized content sources, or claim unsupported superiority. Every license obligation must be reviewed before reusing any code.

## Reference Projects Surveyed

| Project | Repository | Primary Language | License (GitHub SPDX) | GitHub Stars (2026-12-19) | Summary | Notes for AUE |
| --- | --- | --- | --- | --- | --- | --- |
| runzip | `Ylarod/runzip` | Rust | **MIT** | 13 | Rust Remote UnZip Tool over HTTP Range requests; local + remote ZIP64, Stored & Deflate | Good reference for EOCD + CD HTTP Range probing. Missing ZSTD (93), durable resume, GUI, expired-URL replacement, storage planning. |
| netzip | `danpashin/netzip` | Rust | **LGPL-3.0** | 3 | Library & CLI for remote ZIP files over HTTP without downloading entire archive | **License warning:** LGPL-3.0. Do **not** vendor or statically link code into an MIT/Apache-2.0 binary without full LGPL compliance review. Study concepts only. |
| netzip (mirror/fork) | `sysrqmagician/netzip` | Rust | **LGPL-3.0** | 1 | Same description as `danpashin/netzip` | Same LGPL-3.0 caution. |
| zipwire | `tiran/zipwire` | Python | **Apache-2.0** | 0 | Read and extract files from remote ZIP archives over HTTP range requests | Clean concept reference; Python runtime conflicts with AUE native-binary goal. |
| marianne | `wesraph/marianne` | Go | **MIT** | 1 | Stream-extract large archives while downloading chunks in parallel | Relevant design ideas for concurrent chunk handling & backpressure. |
| Gui_AkgXtract | `medoomem/Gui_AkgXtract` | Tcl | **MIT** | 0 | Direct file downloader (specific third-party site) | **Do not** integrate site-specific scrapers, unauthorized source links, or bypasses. Reference UX lessons only (general progress clarity). |

## Fair Capability Matrix (Planned AUE vs. Observed Reference Focus)

A full feature-by-feature table with verified test results will replace this preliminary scoping matrix only once AUE's test suite and source-level audits of each project are complete. Never publish unverified superiority claims.

| Capability | AUE (Target) | `Ylarod/runzip` | `danpashin/netzip` | `tiran/zipwire` | `wesraph/marianne` |
| --- | --- | --- | --- | --- | --- |
| Native HTTP Range ZIP/ZIP64 | Yes (Mode A) | Yes | Yes | Yes | Sequential/parallel stream |
| Stored (0) & Deflate (8) | Yes | Yes | Unverified in source | Unverified in source | Unverified in source |
| Zstandard (93) | Yes (Mandatory) | Not listed in docs | Unverified | Unverified | Unverified |
| Desktop GUI + CLI (single engine) | Yes (Tauri v2 + Clap) | CLI only | Library + CLI | Python lib/CLI | CLI/TUI |
| SQLite durable state & crash recovery | Yes | Not listed | Not listed | Not listed | Not listed |
| Expired signed-URL replacement | Yes | Not listed | Not listed | Not listed | Not listed |
| Safe staging + atomic commit + ZIP Slip defense | Yes | Partial/unverified | Unverified | Unverified | Unverified |
| License compatibility with MIT/Apache-2.0 | MIT OR Apache-2.0 | MIT | **LGPL-3.0 (caution)** | Apache-2.0 | MIT |
