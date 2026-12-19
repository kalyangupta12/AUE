# @kalyangupta12/aue

Thin Node CLI wrapper for **AUE (Airborne Unpacking Engine)** — *Unpack before it lands.*

```bash
npm install -g @kalyangupta12/aue
aue doctor
aue inspect "https://example.com/archive.zip" --output ./unpacked
aue extract "https://example.com/archive.zip" --output ./unpacked
```

Or run directly with `npx`:

```bash
npx @kalyangupta12/aue doctor
```

## Security & Platform Support
- On first run on **Windows x64**, downloads the exact pinned release binary (`v0.1.0-alpha.0`) from [GitHub Releases](https://github.com/kalyangupta12/AUE/releases/tag/v0.1.0-alpha.0) over HTTPS and verifies its SHA-256 digest (`8e08d49a4ec5da2fd2bbe00ee928d143fb189ec95511f02f05bd198bb86fe200`) before executing.
- Never runs arbitrary remote scripts, does not require Python, and never compiles Rust on install.
- macOS and Linux pre-built binaries will be added in future releases after device testing. Set `AUE_BINARY_PATH` or build from source (`cargo build --release --bin aue`) on those platforms.
