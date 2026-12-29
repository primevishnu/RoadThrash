# Architecture Overview — ROAD THRASH: WGSL

This document defines the runtime architecture, module boundaries, simulation timing model, GPU rendering pipeline, audio threading model, persistence/crash-recovery design, and performance budget for **ROAD THRASH: WGSL**.

---

## 1. High-Level System Diagram

```mermaid
flowchart TD
    subgraph UI["Windowing & Input (Main Thread)"]
        Winit["winit 0.30 EventLoop"]
        Input["InputState + Edge Buffers"]
    end

    subgraph Sim["Fixed-Timestep Simulation (120 Hz)"]
        Game["GameState (src/physics.rs)"]
        World["WorldData & Spline (src/world.rs)"]
        Catalog["TRACKS / BIKES / WEAPONS (src/catalog.rs)"]
        HudSnap["HudSnapshot"]
    end

    subgraph Render["GPU Pipeline (wgpu 31: DX12 / Vulkan)"]
        Renderer["Renderer (src/renderer.rs)"]
        Meshes["MeshLibrary (src/meshes.rs)"]
        Shaders["WGSL Shaders (src/shaders.wgsl)"]
        Hud["HudBuilder (src/hud.rs)"]
        Png["Headless PNG Readback"]
    end

    subgraph Audio["Real-Time Audio Thread (WinMM)"]
        Atm["AtomicTelemetry (Lock-Free)"]
        Ring["SfxRing (32-slot Mutex)"]
        Mixer["PCM Synth & 128 BPM FM Music"]
        WaveOut["WinMM waveOutOpen (4x256 @ 22050 Hz)"]
    end

    Winit --> Input
    Input --> Game
    Catalog --> Game
    Catalog --> World
    World --> Game
    Game -->|"interp_alpha"| Renderer
    Game --> HudSnap
    HudSnap --> Hud
    Hud --> Renderer
    Meshes --> Renderer
    Shaders --> Renderer
    Renderer --> Png
    Game -->|"store (Relaxed)"| Atm
    Game -->|"push Sfx"| Ring
    Atm --> Mixer
    Ring --> Mixer
    Mixer --> WaveOut
```

---

## 2. Module Boundaries

The crate (`road_thrash_wgpu`) is intentionally flat and dependency-minimal (`wgpu`, `winit`, `glam`, `bytemuck`, `pollster`). Each module owns a distinct domain:

| Module | Owns | Must Not Depend On |
| :--- | :--- | :--- |
| `catalog.rs` | Immutable data definitions (`TrackDef`, `BikeDef`, `WeaponDef`), enums, deterministic `Rng` | Rendering, audio, windowing |
| `world.rs` | Road spline sampling, static road/terrain/ocean mesh generation, batched biome scenery, 512x512 RGBA road texture | Audio, windowing, gameplay state |
| `meshes.rs` | Procedural 3D mesh builders (right-handed CCW, `-Z` forward, `+Y` up) producing `MeshData` | GPU device handles, audio, physics |
| `physics.rs` | `GameState`, 120 Hz step, AI biker pack, traffic, combat, ragdoll physics, camera smoothing, `HudSnapshot` generation | `wgpu`, `winit` |
| `hud.rs` | Zero-allocation 2D vector vertex generation from `HudSnapshot` | `GameState`, `wgpu`, `winit` |
| `audio.rs` | Background WinMM audio thread, lock-free telemetry snapshot, bounded SFX ring, synthesis | Rendering, `winit`, gameplay mutation |
| `renderer.rs` | `wgpu` device/surface/pipelines, instance buffer uploads, draw passes, headless PNG encoder | Window event handling |
| `shaders.wgsl` | Sky dome, PBR wet/dry road/terrain, instanced lit/emissive geometry, HUD overlay shaders | — |
| `main.rs` | Process entry, CLI dispatch, `winit::ApplicationHandler`, frame accumulator, fullscreen toggle | Low-level shader/audio internals |
| `build.rs` | Compile-time Windows resource embedding (`app.rc` → `app.res`) via SDK `rc.exe` | External build crates |

---

## 3. Simulation Timing & Interpolation (120 Hz)

- **Fixed timestep**: `FIXED_DT = 1.0 / 120.0` seconds (`8.33 ms`).
- **Frame delta clamp**: Raw frame delta is clamped to `[0.0, 0.1]` seconds to prevent spiral-of-death stalls when dragging windows or resuming from suspend.
- **Accumulator cap**: `accum` is capped at `FIXED_DT * 6.0` (at most 6 physics ticks per rendered frame).
- **Time scaling**: Active slow-motion (`slowmo > 0.0`) scales accumulated time by `0.36`, delivering dramatic KO cinematics without changing `FIXED_DT`.
- **Render interpolation**: After stepping physics, `interp_alpha = (accum / FIXED_DT).clamp(0.0, 1.0)` interpolates between `prev_*` and current state (`prev_player_s`/`player_s`, `prev_player_lat`/`player_lat`, `prev_player_h`/`player_h`, `prev_player_lean`/`player_lean`, and equivalent fields on AI bikers and traffic) for tear-free smoothness at any monitor refresh rate.
- **Camera smoothing**: Updated in road-space coordinates after simulation stepping, with speed-dependent FOV scaling and impact shake.

---

## 4. DX12 / Vulkan Rendering Pipeline

Executed once per frame inside `Renderer` (`src/renderer.rs` + `src/shaders.wgsl`):

```mermaid
flowchart LR
    P0["1. Sky Dome\n(Full-screen tri,\nRayleigh/Mie, clouds,\nstars, lightning)"]
    P1["2. Static World\n(Single-draw road,\nterrain, ocean,\nbiome scenery)"]
    P2["3. Hardware Instancing\n(120+ AI bikers, hero,\ntraffic, lightbars,\nweapons, ragdolls)"]
    P3["4. Translucent FX\n(Nitro flames, sparks,\nweather streaks,\npickup glows)"]
    P4["5. 2D Vector HUD\n(Zero-alloc vertex\nbuffer overlay)"]
    P0 --> P1 --> P2 --> P3 --> P4
```

- **Backend selection**: `wgpu 31` compiled with `default-features = false` and `features = ["std", "dx12", "vulkan", "wgsl"]`, targeting native DX12 on Windows with Vulkan fallback.
- **Uniforms**: `Globals` uniform buffer (`@group(0) @binding(0)`) carries `view_proj`, `inv_view_proj`, camera position/time, sun direction/lightning, sun light/wetness, 3-band sky palette, fog parameters, screen dimensions, and speed pulse.
- **Material encoding**: `StaticVertex.color.a` encodes material kind (`0` = road, `1` = terrain, `2` = scenery/solid, `3` = emissive, `4` = ocean). On instanced meshes, vertices with `max(r, g, b) >= 0.80` are tinted by `InstanceRaw.tint.rgb`, allowing 120+ unique bike liveries in a single draw call.
- **Tone mapping**: ACES Filmic curve with `±0.5/255` anti-banding dither in the sky dome shader.
- **Headless readback**: `--snapshot` renders directly to a `1920x1080` offscreen texture and writes valid PNGs using a zero-dependency stored-block PNG encoder.

---

## 5. Audio Thread Model

`AudioEngine` (`src/audio.rs`) runs a dedicated OS thread named `road-thrash-audio` so audio never stalls rendering or simulation:

- **Format**: 22,050 Hz, 16-bit signed PCM, stereo (`2` channels).
- **Buffering**: 4 buffers × 256 frames (~46 ms total round-trip latency) via WinMM `waveOutOpen`.
- **Telemetry handoff**: Lock-free `AtomicTelemetry` struct using `AtomicBool` and bit-cast `AtomicU32` with `Ordering::Relaxed` (no mutexes, no allocations on either side). Values are sanitized and clamped on read.
- **Event queue**: Fixed-capacity 32-slot `SfxRing` protected by a brief `Mutex`. Protected SFX (`Ko`, `Victory`, `Busted`, `Crash`) bypass overflow drops and cannot be stolen by lower-priority voices.
- **Synthesis**:
  - Dual-harmonic inline-4 engine synth with 5-speed gearbox cuts and rev-matching.
  - Exhaust deceleration pops, turbo nitro whine, road/off-road noise, and Doppler stereo police siren.
  - 128 BPM FM synth-rock soundtrack (kick, snare, hi-hat, bass, power chords, lead) with smooth ~40 ms pause and music cross-fades.
  - Exact stereo panning (`left = mix - side; right = mix + side`) and soft-knee limiter.
- **Fallback**: Graceful no-op when no audio output device exists or on non-Windows targets.

---

## 6. Persistence & Crash-Recovery Design

User data and diagnostics are scoped strictly to per-user storage (`%LOCALAPPDATA%\RoadThrashWGSL`) with zero elevated permissions:

- **Atomic writes**: Save updates follow a write-to-temp → flush/sync → atomic rename pattern to keep partially written data out of the live save.
- **Validation & recovery**: On load, the reader checks maximum file size, field types, and supported value ranges. Corrupt saves are copied to a backup when possible and replaced in memory with defaults.
- **Graceful shutdown & logging**: Unhandled errors exit with explicit non-zero status codes and sanitized stderr/log messages without leaking user filesystem paths or environment secrets.
- **No network state**: There are no online sync queues, telemetry uploads, or remote update checks.

---

## 7. Performance Budget (1920×1080 FHD)

Target budget on mid-range DX12/Vulkan hardware for 120 AI bikers + active traffic + weather + ragdolls:

| Stage | Target Budget | Notes |
| :--- | :--- | :--- |
| **Simulation (`120 Hz` step)** | `< 1.0 ms / tick` | Flat `Vec` storage, pre-allocated capacities (`140` bikers, `64` traffic, `96` ragdolls, `256` sparks) |
| **HUD vertex build** | `< 0.3 ms / frame` | Reused `Vec<HudVertex>` pre-allocated to `24,576` vertices. Labels and visible race data are rebuilt each frame. |
| **GPU frame (DX12 / Vulkan)** | `< 5.0 ms / frame` | Single-draw world + instanced dynamic entities + lightweight analytic shaders |
| **Audio thread mix (`256` frames)** | `< 0.5 ms / block` | Zero allocations in render loop; lock-free telemetry read |
| **Total frame time** | **`< 8.3 ms` (120+ FPS)** | Measured offscreen with `--snapshot` 120-frame benchmark |

---

## 8. Windows Packaging & Build Pipeline

- **Icon (`assets/road_thrash.ico`)**: Multi-resolution PNG-compressed `.ico` containing 6 frames (`256, 128, 64, 48, 32, 16`), generated by `scripts/generate_icon.ps1`.
- **Manifest (`assets/app.manifest`)**: Side-by-side XML declaring `asInvoker`, `Common-Controls` v6, Windows 10/11 compatibility, `PerMonitorV2` DPI awareness, `longPathAware`, and `UTF-8` active code page.
- **Resource script (`assets/app.rc`)**: Embeds icon ID `1`, manifest ID `1` (`RT_MANIFEST = 24`), and full `VERSIONINFO`.
- **Resource build (`build.rs`)**: Discovers `rc.exe` on `PATH` or newest Windows 10/11 SDK directory, compiles to `$OUT_DIR/app.res`, and links via `cargo:rustc-link-arg-bins`. Skips gracefully with a warning when absent.
- **Release gate (`scripts/Verify-Release.ps1`)**: Automates test, release build, CLI probes, PE metadata/icon verification, staging to `dist\`, and `SHA256SUMS.txt` generation.
