# Security Policy

Road Thrash runs as the current Windows user and stores game data locally.

---

## Security Posture

### 1. Least-Privilege / Zero-Admin Execution
- The embedded Win32 manifest (`assets/app.manifest`) enforces `requestedExecutionLevel level="asInvoker"` with `uiAccess="false"`.
- The per-user installer (`scripts/install.ps1`) and uninstaller (`scripts/uninstall.ps1`) write exclusively to user-owned locations:
  - Binaries: `%LOCALAPPDATA%\Programs\RoadThrashWGSL`
  - Shortcuts: `%APPDATA%\Microsoft\Windows\Start Menu\Programs` (and user Desktop only when `-Desktop` is specified)
  - Registry: `HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RoadThrashWGSL`
  - User data (optional): `%LOCALAPPDATA%\RoadThrashWGSL`
- No writes are made to `Program Files`, `HKLM`, system directories, or Windows services.

### 2. Zero Network Telemetry & Offline-First Design
- The application opens **no network sockets**, performs **no HTTP/HTTPS requests**, embeds **no analytics or crash-reporting SDKs**, and transmits **no telemetry**.
- Gameplay, rendering, audio synthesis, and headless snapshot export operate 100% locally.

### 3. Minimal Dependency Footprint
- Runtime dependencies are restricted to well-known Rust crates (`wgpu`, `winit`, `glam`, `bytemuck`, `pollster`).
- Audio (`src/audio.rs`), PNG snapshot encoding (`src/renderer.rs`), and Windows resource compilation (`build.rs`) use zero external third-party crates.

### 4. PII Redaction in Logs & Diagnostics
- Diagnostic output and error messages are designed to avoid logging personally identifiable information (usernames, full user-profile paths, hostnames, or environment variables).
- File paths printed in diagnostics should be redacted or expressed relative to logical roots (e.g., `%LOCALAPPDATA%\RoadThrashWGSL`).

### 5. Atomic Save Validation & Crash Safety
- Persistent save state (under `%LOCALAPPDATA%\RoadThrashWGSL`) follows an atomic write-temp-and-replace pattern to prevent partial writes and file corruption.
- Save and settings readers enforce a size limit and validate known fields. Malformed files trigger a backup attempt and a return to defaults.

### 6. Build & Release Integrity
- The local executable is unsigned. Release artifacts staged by `scripts/Verify-Release.ps1` include cryptographic checksums in `dist\SHA256SUMS.txt`.
- Verify downloaded or distributed binaries using:

```powershell
Get-FileHash .\dist\road_thrash_wgpu.exe -Algorithm SHA256
```

Compare the output against the corresponding entry in `dist\SHA256SUMS.txt`.

---

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `1.0.x` | Yes |
| `< 1.0.0` | No (pre-release) |

---

## Reporting a Vulnerability

If you discover a security issue (e.g., memory safety bug, manifest/installer privilege issue, or save-parsing defect):

1. **Do not** disclose exploit details publicly before a fix is available.
2. Report the finding privately to the project maintainer with:
   - Affected version and SHA-256 hash of `road_thrash_wgpu.exe`
   - OS version and GPU backend (`DX12` / `Vulkan`)
   - Minimal reproduction steps or proof-of-concept input
   - Expected vs. actual behavior

