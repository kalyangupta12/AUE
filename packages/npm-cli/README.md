# @kalyangupta12/aue

Thin Node CLI wrapper for **AUE (Airborne Unpacking Engine)** — *Unpack before it lands.*

```bash
npm install -g @kalyangupta12/aue
aue doctor
aue inspect "https://example.com/archive.zip" --output ./unpacked
aue extract "https://example.com/archive.zip" --output ./unpacked
```

## Security Model
This wrapper locates a local, version-pinned native `aue` binary (or `AUE_BINARY_PATH`). It does not require Python or compile Rust on install, and it never executes arbitrary remote installer scripts.

## Pre-Release Note
Until the first signed public GitHub Release ships platform binaries, build the native binary with `cargo build --release --bin aue` from https://github.com/kalyangupta12/AUE.
