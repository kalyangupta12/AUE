# Format, Codec & Mode Compatibility Matrix

Status: **Design specification (v0.1 target).** Features not yet implemented and verified by automated tests MUST be disabled or labeled *Planned / Unavailable* in UI, CLI, and website docs.

## Extraction Modes

| Mode | Name | Requirement | Disk Peak Estimate | Selective Extraction | Resume Level | Status |
| --- | --- | --- | --- | --- | --- | --- |
| **Mode A** | HTTP Range Direct (Preferred) | Server returns exact `206 Partial Content` with valid `Content-Range`, total length, and `identity` `Content-Encoding` for ZIP/ZIP64 | Selected output + largest incomplete entry staging + small metadata/DB overhead + safety reserve | Yes (file/folder/all) | File boundary + validated Stored byte resume; restart entry for compressed unless validated independent frame checkpoint | Target M1 |
| **Mode B** | Sequential Stream | Range unavailable/unreliable; sequential-compatible format with backpressure | Output + largest incomplete entry staging + overhead + safety reserve | Format-dependent (skip/discard bytes may be required) | Disclose replay cost honestly; **not** byte-level resume | Target M1/M2 |
| **Mode C** | Download Then Extract | Explicit user confirmation only after calculating compressed + extracted + overhead vs. free space | Full compressed archive + extracted files + overhead + safety reserve | Local post-download | Range-capable download resume where supported | Target M2 (never auto-fallback if short on disk) |

## Archive Format & Codec Support

| Format / Codec | Method ID | Mode A (Range) | Mode B (Stream) | Selective | Password | Split/Multipart | Resume | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| ZIP / ZIP64 — Stored | `0` | Yes | Yes | Yes | Detect & reject (M1) | Detect & label unsupported (M1) | Entry boundary + Stored byte resume | Mandatory (M1) |
| ZIP / ZIP64 — Deflate | `8` | Yes | Yes | Yes | Detect & reject (M1) | Detect & label unsupported (M1) | Entry boundary (restart incomplete entry) | Mandatory (M1) |
| ZIP / ZIP64 — Zstandard | `93` | Yes | Yes | Yes | Detect & reject (M1) | Detect & label unsupported (M1) | Entry boundary; multi-frame checkpoint optional future | Mandatory (M1) |
| ZIP — Legacy Deflate/PKZIP | `20` (appnote version) / `1-6` legacy | Investigate/test | Investigate/test | — | — | — | — | Only advertise after tests pass |
| ZIP — BZIP2 / LZMA / Deflate64 | `12` / `14` / `9` | Planned | Planned | Planned | Planned | Planned | Entry boundary | Unavailable (M7+) |
| TAR / TAR.GZ / TAR.ZST / TAR.XZ | — | No (sequential) | Planned (M7+) | Replay-based | N/A | N/A | Replay only | Unavailable (M7+) |
| RAR / 7z (incl. solid) | — | Limited/No | Limited | Depends on header/solid | Planned | Planned | No arbitrary byte-resume for solid | Unavailable (M7+) |
| True split ZIP / multipart solid | — | Planned | Planned | Planned | Planned | Distinct from multi-archive sets | — | Unavailable (M7+) |

## Important Honesty Disclosures
- Archive compressed bytes **always** travel over the network.
- Extracted files, staging for the active incomplete entry, SQLite database, and logs still occupy local disk.
- Real motivating benchmark case: `71.26 GiB` compressed / `72.91 GiB` extracted on `105 GB` (~`97.8 GiB`) free — ordinary download + extract requires ~`144.17 GiB`, while Mode A needs ~`72.91 GiB` + active entry + overhead. Always label **GB (decimal, 10^9)** vs **GiB (binary, 2^30)** distinctly.
