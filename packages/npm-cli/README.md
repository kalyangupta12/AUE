# airborne-unpacking-engine

Thin Node CLI wrapper for **AUE (Airborne Unpacking Engine)** — *Unpack before it lands.* The installed command name is **`aue`**.

```bash
npm install -g airborne-unpacking-engine@alpha
aue doctor
aue inspect "https://example.com/archive.zip" --output ./unpacked
aue extract "https://example.com/archive.zip" --output ./unpacked
```

Or run directly with `npx`:

```bash
npx airborne-unpacking-engine@alpha doctor
```

## Security & Platform Support
- On first run on **Windows x64**, downloads the exact pinned release binary (`v0.1.0-alpha.0`) from [GitHub Releases](https://github.com/kalyangupta12/Airborne-Unpacking-Engine/releases/tag/v0.1.0-alpha.0) over HTTPS and verifies its SHA-256 digest (`8e08d49a4ec5da2fd2bbe00ee928d143fb189ec95511f02f05bd198bb86fe200`) before executing.
- Never runs arbitrary remote scripts, does not require Python, and never compiles Rust on install.
- macOS and Linux pre-built binaries will be added in future releases after device testing. Set `AUE_BINARY_PATH` or build from source (`cargo build --release --bin aue`) on those platforms.
