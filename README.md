<p align="center">
  <img src="assets/road_thrash_256.png" width="112" alt="ROAD THRASH: WGSL icon" />
</p>

<h1 align="center">ROAD THRASH: WGSL</h1>

<p align="center">
  Offline, standalone Windows 3D arcade motorcycle combat racer built in <strong>Rust</strong> with <strong>wgpu 31</strong> (Vulkan / DirectX 12), <strong>winit 0.30</strong>, <strong>glam</strong>, custom <strong>WGSL</strong> shaders, and a zero-dependency <strong>WinMM</strong> stereo audio engine.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square" />
  <img alt="Graphics" src="https://img.shields.io/badge/graphics-Vulkan%20%7C%20DX12-00B8D4?style=flat-square" />
  <img alt="Rust" src="https://img.shields.io/badge/rust-2021%20edition-DEA584?style=flat-square" />
  <img alt="License" src="https://img.shields.io/badge/license-MIT-green?style=flat-square" />
</p>

---

## Screenshots

| Title Screen | Track Selection |
| :---: | :---: |
| ![Title Screen](docs/screenshots/01_title.jpg) | ![Track Selection](docs/screenshots/02_tracks.jpg) |

| Garage & Tuning | Sierra Canyon |
| :---: | :---: |
| ![Garage](docs/screenshots/03_garage.jpg) | ![Sierra Canyon](docs/screenshots/04_sierra_race.jpg) |

| Metro Neon | Alpine Summit |
| :---: | :---: |
| ![Metro Neon](docs/screenshots/05_metro_neon.jpg) | ![Alpine Summit](docs/screenshots/06_alpine_summit.jpg) |

---

## Highlights

- **Native Vulkan & Direct3D 12 renderer (`wgpu 31` + custom WGSL)**
  - Atmospheric sky dome with Rayleigh/Mie scattering, drifting procedural clouds, twinkling night stars, and lightning flashes.
  - Wet/dry PBR asphalt with Fresnel sky reflections, neon curb shimmer, animated ocean waves, ACES Filmic tone mapping, and anti-banding dither.
  - Frustum-culled 128 m static track/scenery tiles plus hardware-instanced rendering for **120+ AI bikers**, traffic vehicles, police lightbars, weapons, pickups, weather particles, and tumbling ragdolls.
  - Single-draw 2D GPU vector HUD paired with a runtime Win32 GDI **TrueType font atlas** rendered at full window resolution.
- **120 Hz fixed-timestep simulation**
  - Deterministic `1/120 s` physics with render interpolation, hitstop, and slow-motion KO cinematics.
  - Up to **120 AI rivals**, dynamic highway traffic (sedan, muscle, van, semi, police cruiser), and multi-level police pursuit.
  - **6 weapons** (`Fists`, `Steel Chain`, `Slugger Bat`, `Lead Pipe`, `Crowbar`, `Katana`) with durability, reach, knockback, blocking, and parry/steal mechanics, plus multi-body tumbling ragdoll debris.
- **6 procedural biomes & 6 unlockable superbikes**
  - **Tracks:** Sierra Canyon · Pacific Coast · Redwood Ridge · Metro Neon · Alpine Summit · Stormfront Pass.
  - **Bikes:** Rat 400 · Kamikaze 600 · Ironhog 900 · Diablo 990 · Apex 1100 RR · Valkyrie X, with **4 upgrade categories** (`Engine`, `Armor`, `Nitro`, `Handling`).
- **Zero-dependency WinMM stereo audio**
  - `4 × 256` stereo PCM ring at 22,050 Hz (16-bit, ~46 ms latency) with exact L/R panning.
  - Dual-harmonic inline-4 engine synth, 5-speed gearbox cuts, decel pops, nitro turbine whine, Doppler police siren, and a 128 BPM FM synth-rock soundtrack with priority voice stealing.
- **Enterprise-grade local reliability**
  - Atomic `.tmp` writes with backup/recovery for career saves and settings in `%LOCALAPPDATA%\RoadThrashWGSL`.
  - Rotating log files, panic hook with PII path redaction, embedded Win32 `VERSIONINFO`, `PerMonitorV2` DPI manifest, and multi-resolution app icon.
  - Offline by design: no accounts, no telemetry upload, no admin rights required.

---

## Performance (1920 × 1080 Offscreen Benchmark)

Measured via `road_thrash_wgpu.exe --snapshot` on **Intel(R) Graphics (Vulkan)**, 120 frames, 120 AI bikers, full simulation + rendering + GPU synchronization:

| Metric | Result |
| :--- | :--- |
| Average frame time | **4.03 ms/frame** (~**248 FPS** offscreen) |
| p95 frame time | **4.73 ms** |
| p99 frame time | **4.93 ms** (under the 5.56 ms budget for 180 FPS) |
| Release executable size | **~7.07 MB** (standalone, zero runtime dependencies) |

> Windowed frame rate and pacing also depend on your GPU, display refresh rate, VSync/FPS cap, and render scale settings.

---

## Play & Install

### Portable

Extract the Windows release ZIP and launch **`road_thrash_wgpu.exe`**. The game opens in a `1920 × 1080` window (`F11` toggles borderless fullscreen). Both mouse and keyboard are supported across menus.

### Optional Per-User Install (No Admin Required)

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
```

- Installs to `%LOCALAPPDATA%\Programs\RoadThrashWGSL`
- Adds a Start menu shortcut (pass `-Desktop` for a Desktop shortcut, `-Silent` for unattended runs)
- Registers a per-user entry in **Windows Settings → Apps → Installed apps**
- Uninstalling preserves career saves and settings unless `-PurgeData` is passed:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\uninstall.ps1
```

Career saves, settings, and local logs live in **`%LOCALAPPDATA%\RoadThrashWGSL`**.

---

## Controls

| Action | Keys |
| :--- | :--- |
| Accelerate / Brake / Steer | `W` / `S` / `A` / `D` or Arrow keys |
| Strike Left / Right | `J` / `L` or `Z` / `X` |
| Kick | `K` or `C` |
| Block / Parry | `Q`, `B`, or `I` |
| Nitro Boost | `Shift` or `Space` |
| Pause / Resume | `Esc` or `P` |
| Borderless Fullscreen | `F11` |
| Frame-Time Diagnostics Overlay | `F3` |
| Title Shortcuts | `T` Tracks · `G` Garage · `C` Controls · `O` Settings |
| Garage | `Left`/`Right` browse · `Enter` buy/equip · `1`–`4` upgrades |
| Settings | `Up`/`Down` select · `Left`/`Right` change · `Esc` back |
| Results | `R` retry · `M` title · `N` next track |

---

## Display & Accessibility

- **Presentation & pacing:** VSync, low-latency mode, **120** and **180 FPS** caps, graphics API selection (`Auto`, `Vulkan`, `Direct3D 12`), and **75% / 100% / 125%** 3D render scaling (HUD stays crisp at native window resolution). API preference applies on next launch.
- **Reduced Motion:** Disables title flyby motion, camera shake, boost FOV kicks, lightning flashes, alternating police lights, and garage turntable rotation.
- **Comfort & audio:** Auto-Gas, adjustable steering sensitivity, master volume, and independent music toggle. Leaving the window automatically pauses an active race or countdown.
- **Diagnostics (`F3`):** Displays live GPU adapter, backend API, internal render resolution, FPS, and frame-time histogram (`p50`/`p95`/`p99`).

---

## Build & Verify

### Prerequisites

- Rust stable toolchain (`rustc` / `cargo`, 2021 edition, `x86_64-pc-windows-msvc`)
- Windows 10/11 SDK (`rc.exe` is auto-discovered by `build.rs` to embed icon, manifest, and `VERSIONINFO`; gracefully skipped if missing)
- DirectX 12 or Vulkan 1.2 capable GPU and driver

### Build

```powershell
cargo build --release --locked
```

### Automated Release Verification

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Verify-Release.ps1
```

Runs `cargo test --release --locked`, builds the release binary, validates `--version`, `--diag`, and `--snapshot`, inspects embedded PE `VERSIONINFO` and icon resources, stages the portable ZIP + SHA-256 checksums into `dist\`, and prints a pass/fail summary. Pass `-SnapshotDir <path>` to keep the 12 Full HD verification renders.

### CLI Arguments

| Argument | Description |
| :--- | :--- |
| `--help` | Print command reference |
| `--version` | Print product name and version |
| `--diag [auto\|vulkan\|dx12]` | Run GPU adapter & backend initialization probe |
| `--snapshot [folder] [auto\|vulkan\|dx12]` | Render 12 Full HD captures and run the 120-frame offscreen benchmark |

---

## Project Structure

```text
├── assets/
│   ├── app.manifest           # PerMonitorV2 DPI & asInvoker UAC manifest
│   ├── app.rc                 # Win32 icon, manifest & VERSIONINFO script
│   ├── road_thrash.ico        # Multi-resolution application icon
│   └── road_thrash_256.png    # 256×256 PNG icon
├── docs/screenshots/          # Showcase screenshots for README
├── scripts/
│   ├── generate_icon.ps1      # Pure System.Drawing icon generator
│   ├── install.ps1            # Zero-admin per-user installer
│   ├── uninstall.ps1          # Clean uninstaller (preserves saves by default)
│   └── Verify-Release.ps1     # Automated release gate & packager
├── src/
│   ├── main.rs                # Entry point, CLI flags, winit loop & snapshots
│   ├── catalog.rs             # Biomes, bikes, weapons, upgrades & RNG
│   ├── physics.rs             # 120 Hz simulation, AI pack, combat & ragdolls
│   ├── world.rs               # Procedural spline highways, scenery & road tex
│   ├── meshes.rs              # Procedural 3D bikes, riders, weapons & traffic
│   ├── renderer.rs            # wgpu 31 Vulkan/DX12 renderer & PNG encoder
│   ├── shaders.wgsl           # Sky dome, wet/dry PBR, instancing & HUD WGSL
│   ├── font_atlas.rs          # Runtime Win32 GDI TrueType font atlas
│   ├── hud.rs                 # Single-draw 2D vector HUD, menus & F3 overlay
│   ├── audio.rs               # Zero-dep WinMM stereo synth & music engine
│   └── platform.rs            # Logging, panic hook, PII redaction & atomic saves
├── build.rs                   # Auto-discovers rc.exe to embed PE resources
├── ARCHITECTURE.md            # System architecture & threading model
├── RELEASE.md                 # 1.0 release notes, research & verification scope
├── CHANGELOG.md               # Version history
├── SECURITY.md                # Security posture & local data handling
└── LICENSE                    # MIT License
```

---

## Documentation

- [ARCHITECTURE.md](ARCHITECTURE.md) — Engine architecture, data flow, and performance budget
- [RELEASE.md](RELEASE.md) — Release scope, accessibility/distribution research, and verification boundaries
- [CHANGELOG.md](CHANGELOG.md) — Version history
- [SECURITY.md](SECURITY.md) — Security posture, least-privilege design, and vulnerability reporting
- [LICENSE](LICENSE) — MIT License
