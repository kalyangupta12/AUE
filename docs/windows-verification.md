# Windows SmartScreen, Verification & Release Provenance

## Why Double-Clicking `v0.1.0-alpha.0` Looked Like "Nothing Happened"
`aue-v0.1.0-alpha.0-win32-x64.exe` was a strict CLI binary requiring a subcommand (`doctor`, `inspect`, `extract`). Double-clicking it in Windows Explorer printed usage text and immediately exited, closing the console window before it could be read.

**Fixed in `v0.1.0-alpha.1`:** Running `aue.exe` with no arguments now opens an **interactive console menu** (`doctor`, inspect URL, extract URL, list jobs, CLI examples) and stays open until you choose Exit (`0`).

## Why Microsoft Defender SmartScreen Shows "Unverified App"
- **Not a malware detection:** Local Microsoft Defender quick scan (`MpCmdRun.exe -Scan -ScanType 3`) on `aue.exe` reports **`found no threats`**.
- **Missing Authenticode signature:** `Get-AuthenticodeSignature` reports `NotSigned`. Windows SmartScreen warns *"Windows protected your PC / Unknown publisher"* on any newly released, unsigned executable downloaded from the internet until it either:
  1. Is signed with an **Authenticode / EV / OV code-signing certificate** (or **Azure Trusted Signing** / **SignPath Foundation** free OSS code signing), **and/or**
  2. Builds sufficient SmartScreen download reputation over time.

> **Security policy:** AUE never asks users to disable Microsoft Defender or bypass SmartScreen.

## How Users Can Verify `aue.exe` Safely Today
1. **Verify SHA-256 checksum** against `SHA256SUMS.txt` attached to the [GitHub Release](https://github.com/kalyangupta12/Airborne-Unpacking-Engine/releases):
   ```powershell
   Get-FileHash .\aue-v0.1.0-alpha.1-win32-x64.exe -Algorithm SHA256
   ```
2. **Use the npm wrapper** (`airborne-unpacking-engine`), which downloads the pinned GitHub Release binary over HTTPS and verifies its SHA-256 hash automatically before running:
   ```powershell
   npm install -g airborne-unpacking-engine@alpha
   aue doctor
   ```
3. **Build directly from public source:**
   ```powershell
   git clone https://github.com/kalyangupta12/Airborne-Unpacking-Engine.git
   cd Airborne-Unpacking-Engine
   cargo build --release --bin aue
   ```
4. **PE metadata & least privilege (`v0.1.0-alpha.1+`):** The Windows binary now embeds proper `VERSIONINFO` metadata (`ProductName`, `CompanyName`, `FileDescription`, `FileVersion`, `LegalCopyright`) and an `asInvoker` manifest (never requests administrator rights).

## Roadmap to Remove the SmartScreen Prompt Permanently
- Apply to **SignPath Foundation** (free Authenticode signing for qualifying open-source projects) or configure **Azure Trusted Signing** inside `.github/workflows/release.yml`.
- GitHub Actions release builds now include `actions/attest-build-provenance@v2` so users can verify binaries were built directly from the tagged public repository.
