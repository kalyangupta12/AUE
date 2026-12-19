# Threat Model & Security Controls

## Scope & Assets Protected
1. **User local filesystem:** Prevent arbitrary write, overwrite, deletion, traversal, symlink escape, or disk exhaustion.
2. **User credentials & privacy:** Signed URL tokens, `Authorization` headers, cookies, proxy passwords, private local paths.
3. **Host integrity & availability:** Prevent zip/decompression bombs, unbounded RAM/metadata allocations, SSRF, code execution, and unauthenticated local IPC takeover.
4. **Data integrity:** Detect network truncation, bit corruption, mismatched mirrors, and swapped archive versions (distinguishing CRC32 corruption detection from cryptographic authenticity).

## Trust Boundaries
- **Untrusted:** Remote HTTP servers, redirects, headers, archive EOCD/Central Directory/local headers, filenames, compressed payloads, DNS responses.
- **Semi-trusted:** Local destination directories (may contain pre-existing user files, symlinks, FAT32/network/removable mounts).
- **Trusted:** Authenticated user-local IPC client (same OS user ACL), OS credential store (`keyring`), signed AUE release binary.

## Threats & Mandatory Mitigations

| Threat | Mitigation | Verification |
| --- | --- | --- |
| **ZIP Slip / Path traversal** (`../`, leading `/`, Windows `C:\`, `\\server\share`) | Strict relative path normalizer rejecting `..`, drive prefixes, UNC paths, NUL bytes, control chars, trailing dots/spaces. Validate **both** at manifest parse time and at write time. | Unit + property/fuzz + Regression J |
| **Symlink / Hardlink / Junction / Reparse-point escape** | Reject symlink/special file entries by default. Open directories/files with relative no-follow semantics where OS supports (`O_NOFOLLOW` / Windows handle checks verifying no reparse point in ancestor chain). | Integration test with crafted symlink entries & junction directory |
| **Windows ADS & Reserved Device Names** (`CON`, `PRN`, `AUX`, `NUL`, `COM1-9`, `LPT1-9`, `file:stream`) | Reject colon-containing segments and case-insensitive reserved DOS names (with or without extension). | Unit tests |
| **Unicode / Case Collisions & Duplicate Paths** | Detect normalized case-folded collisions (`NFC` + ASCII/Unicode lowercase) before writing; flag and block unsafe duplicate paths unless user explicitly resolves. | Unit + integration |
| **Decompression / Metadata Bombs** | Hard bounded EOCD/CD read caps (configurable limit), entry count cap, max decompression ratio warning/pause, codec window size cap (especially ZSTD `windowLog`), streaming writes with periodic free-space checks. | Bomb fixture tests |
| **Integer Overflow / Truncation** | Checked `u64` arithmetic everywhere for offsets, `compressed_size`, `uncompressed_size`, range lengths, and free-space estimates. | Unit + fuzz |
| **Ignored Range / Full-Body Flood** | Strict `206` status + `Content-Range` + body length check on range probe. Abort HTTP stream immediately if server returns `200` or oversized response; never buffer full body. | Mock server + Regression I |
| **Truncated ZSTD / Deflate Stream** | Require exact compressed byte consumption + clean codec EOF + expected uncompressed size + CRC32 match before commit. Abort immediately on codec truncation error. | Mock server + Regression B |
| **Cross-Origin Credential Leak on Redirect** | Strip `Authorization`, `Cookie`, and proxy-auth headers on scheme/host/port change. Validate permitted schemes (`http`/`https` only). | Mock server redirect tests |
| **SSRF / Localhost Redirect Abuse** | Public website/analytics **never** fetch user archive URLs. In native client, warn/block remote-to-private/loopback redirects unless user explicitly enables local-only exception (e.g., localhost testing). | Unit + mock server |
| **Plaintext Credential Exposure** | Store tokens/headers/cookies in OS keyring (`credential_references`). Redact query strings/userinfo from SQLite, logs, diagnostics export, and UI screenshots. | Secret-redaction unit tests |
| **Concurrent Dual-Writer Corruption** | Single-owner lock file + SQLite locking + authenticated user-local IPC (named pipe DACL / Unix socket `0600`). No unauthenticated HTTP control port. | Regression L |
| **Tauri Frontend Privilege Escalation** | Minimal Tauri v2 capabilities; no broad shell/FS access exposed to WebView. Schema-validated commands/events only. | Capability audit in CI |
| **Unsafe Cancellation Cleanup** | Never recursively delete user destination. Delete only tracked job-owned staging files/empty job-owned dirs when user explicitly opts to discard partials. | Regression J & integration tests |

## Integrity vs. Authenticity Disclosure
- CRC32 detects accidental corruption and truncation; it does **not** prove cryptographic authenticity or absence of malware.
- When a user supplies an expected per-file SHA-256, AUE verifies it during extraction.
- When a full-archive SHA-256 is requested under Mode A (range extraction), AUE **never** claims to have verified the full archive hash unless a complete sequential stream was actually hashed.
