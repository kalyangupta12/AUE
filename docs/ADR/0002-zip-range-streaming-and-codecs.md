# ADR-0002: Remote ZIP/ZIP64 Range Strategy & Mandatory Codecs

- **Status:** Accepted
- **Date:** 2026-12-19

## Context
AUE's motivating failure modes in prior prototypes included unsupported Zstandard method `93`, silent continuation after truncated ZSTD bodies, full-body downloads when servers ignore HTTP `Range`, and inaccurate chunk accounting.

## Decision
1. **Strict Range Probing (Mode A):**
   - `HEAD` is optional. Always confirm range support with a small bounded `GET` (`Range: bytes=0-0` or bounded tail probe).
   - Require exact HTTP `206 Partial Content`, valid `Content-Range` matching requested bytes and total size, matching body length, and `identity` `Content-Encoding`.
   - Abort immediately if the server responds `200 OK` or exceeds requested byte count; never buffer the full archive.
2. **Custom Async ZIP/ZIP64 Parser & Validator:**
   - Parse EOCD, ZIP64 EOCD locator/record, and Central Directory under strict bounded metadata limits using checked `u64` arithmetic.
   - Validate local file headers against central directory metadata (offsets, flags, methods, compressed/uncompressed sizes, filenames, extra fields/data descriptors, overlap detection).
   - Do not blindly rely on sync/seekable high-level archive readers for remote range streams.
3. **Mandatory Codecs (M1):**
   - Method `0` (Stored): passthrough streaming with CRC32 + exact length + validated byte-offset resume checkpointing.
   - Method `8` (Deflate): `flate2` streaming decoder with exact compressed boundary enforcement and clean EOF check.
   - Method `93` (Zstandard): `zstd` streaming decoder with bounded window limit (`windowLog`), immediate abort on truncated frame/stream error, exact compressed boundary consumption, and clean EOF check.
4. **No Silent Fallback to Mode C:**
   - Conventional download-then-extract (`Mode C`) requires explicit user consent after calculating `compressed + extracted + overhead` vs. available free space.

## Consequences
- Fixes Regressions A, B, and I structurally at the parser/transport boundary.
- Range coalescing for adjacent tiny files reduces HTTP round-trips without inflating memory.
