//! ROAD THRASH: WGSL — Standalone Zero-Runtime DX12 / Vulkan 3D Motorcycle Combat Game.
//! Built with Rust + wgpu 31 + winit 0.30 + glam + zero-dep WinMM stereo audio.

#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod audio;
mod catalog;
mod font_atlas;
mod hud;
mod meshes;
mod physics;
mod platform;
mod renderer;
mod world;

use audio::{AudioEngine, Sfx};
use catalog::{upgrade_cost, GameScreen, BIKES, TRACKS};
use hud::{HudBuilder, UiAction};
use physics::{GameState, InputState, FIXED_DT};
use platform::{SaveData, SettingsData, APP_NAME, APP_VERSION};
use renderer::Renderer;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Icon, Window, WindowId};

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let headless = !args.is_empty();
    platform::set_headless(headless);
    if headless {
        platform::attach_parent_console();
    } else {
        platform::init_logging();
        platform::log_info(&format!("Starting {APP_NAME} {APP_VERSION}"));
    }
    platform::install_panic_hook();
    let result = if headless { run_cli(&args) } else { run_game() };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            platform::log_error(&error);
            platform::show_error_dialog(APP_NAME, &error);
            std::process::ExitCode::FAILURE
        }
    }
}

fn run_cli(args: &[std::ffi::OsString]) -> Result<(), String> {
    match args.first().and_then(|arg| arg.to_str()) {
        Some("--help" | "-h") if args.len() == 1 => {
            println!("{APP_NAME} {APP_VERSION}\n  --version\n  --diag [auto|vulkan|dx12]\n  --snapshot [folder] [auto|vulkan|dx12]");
            Ok(())
        }
        Some("--version" | "-V") if args.len() == 1 => {
            println!("{APP_NAME} {APP_VERSION}");
            Ok(())
        }
        Some("--diag") if args.len() <= 2 => {
            let backend = parse_backend(args.get(1))?;
            let state = GameState::new();
            let mut state = state;
            let mut renderer = Renderer::new_headless(64, 64, &state.world, backend)?;
            let mut hud = HudBuilder::new();
            for scale in [75, 125, 100] {
                renderer.apply_display_settings(0, scale);
                renderer.render_headless_bench(&mut state, &mut hud, 0.0, 0.0)?;
            }
            println!("{APP_NAME} {APP_VERSION}");
            println!("GPU: {} ({})", renderer.adapter_name, renderer.backend_name);
            println!("Audio engine: WinMM stereo on Windows; playback is disabled in this probe");
            Ok(())
        }
        Some("--snapshot") if args.len() <= 3 => {
            let dir = args
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("shots"));
            run_snapshots(&dir, parse_backend(args.get(2))?)
        }
        _ => Err("Unknown command. Use --help for available options.".into()),
    }
}

fn parse_backend(arg: Option<&std::ffi::OsString>) -> Result<u8, String> {
    match arg.map(|value| value.to_str()) {
        None | Some(Some("auto")) => Ok(0),
        Some(Some("vulkan")) => Ok(1),
        Some(Some("dx12")) => Ok(2),
        _ => Err("Choose auto, vulkan, or dx12 for the graphics API.".into()),
    }
}

fn run_game() -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|error| format!("Window system failed: {error}"))?;
    let mut app = App::new();
    event_loop
        .run_app(&mut app)
        .map_err(|error| format!("Event loop failed: {error}"))?;
    app.error.map_or(Ok(()), Err)
}

fn run_snapshots(out_dir: &std::path::Path, backend: u8) -> Result<(), String> {
    let mut state = GameState::new();
    let audio = AudioEngine::silent();
    let mut hud = HudBuilder::new();
    let mut renderer = Renderer::new_headless(1920, 1080, &state.world, backend)?;
    println!(
        "ROAD THRASH: WGSL | Backend: {} | Adapter: {} | Resolution: 1920x1080 FHD",
        renderer.backend_name, renderer.adapter_name
    );

    let drive = InputState {
        up: true,
        ..Default::default()
    };

    // 1. Title screen (live 120-biker chase!)
    state.screen = GameScreen::Title;
    state.load_track(0, true);
    for _ in 0..80 {
        state.ui_time += FIXED_DT;
        state.step(FIXED_DT, &drive, &audio);
    }
    state.update_camera(FIXED_DT);
    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        0.0,
        0.0,
        &out_dir.join("01_title.png"),
    )?;
    println!("Saved 01_title.png");

    // 2. Tracks selector
    state.screen = GameScreen::Tracks;
    state.track_idx = 3; // highlight Metro Neon
    state.ui_time += 0.2;
    state.update_camera(FIXED_DT);
    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        0.0,
        0.0,
        &out_dir.join("02_tracks.png"),
    )?;
    println!("Saved 02_tracks.png");

    // 3. Garage showroom
    state.screen = GameScreen::Garage;
    state.garage_idx = 5; // showcase Valkyrie X
    state.ui_time = 0.8;
    state.update_camera(FIXED_DT);
    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        0.0,
        0.0,
        &out_dir.join("03_garage.png"),
    )?;
    println!("Saved 03_garage.png");

    for (screen, file) in [
        (GameScreen::Controls, "07_controls.png"),
        (GameScreen::Settings, "08_settings.png"),
    ] {
        state.screen = screen;
        state.update_camera(FIXED_DT);
        renderer.render_headless_to_png(&mut state, &mut hud, 0.0, 0.0, &out_dir.join(file))?;
    }

    // 4. Sierra Canyon Race (full 120-biker pack + nitro + combat ragdolls!)
    state.load_track(0, false);
    state.screen = GameScreen::Racing;
    state.player_speed = 68.0;
    state.player_s = 120.0;
    state.prev_player_s = 119.5;
    state.nitro_active = 1.6;
    state.nitro_fuel = 72.0;
    state.weapon = catalog::WeaponId::Katana;
    state.weapon_dur = 8;
    state.weapon_max_dur = 9;
    // Pack a dense group of bikers right ahead for epic action shot
    for (i, b) in state.bikers.iter_mut().take(36).enumerate() {
        b.s = state.player_s + 8.0 + (i as f32) * 3.8;
        b.prev_s = b.s - 0.5;
        b.lat = ((i % 7) as f32 - 3.0) * 2.1;
        b.prev_lat = b.lat;
        b.speed = 62.0;
    }
    let race_inp = InputState {
        up: true,
        nitro: true,
        strike_r_pressed: true,
        ..Default::default()
    };
    for _ in 0..24 {
        state.ui_time += FIXED_DT;
        state.step(FIXED_DT, &race_inp, &audio);
    }
    state.update_camera(FIXED_DT);
    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        0.0,
        0.0,
        &out_dir.join("04_sierra_race.png"),
    )?;
    println!("Saved 04_sierra_race.png");

    // 5. Metro Neon Night (wet PBR reflections + neon portals + rain!)
    state.load_track(3, false);
    state.screen = GameScreen::Racing;
    state.player_speed = 74.0;
    state.player_s = 260.0;
    state.prev_player_s = 259.4;
    state.heat = 2;
    for (i, b) in state.bikers.iter_mut().take(30).enumerate() {
        b.s = state.player_s + 7.0 + (i as f32) * 4.4;
        b.prev_s = b.s - 0.5;
        b.lat = ((i % 6) as f32 - 2.5) * 2.5;
        b.prev_lat = b.lat;
        b.speed = 64.0;
    }
    for _ in 0..20 {
        state.ui_time += FIXED_DT;
        state.step(FIXED_DT, &drive, &audio);
    }
    state.update_camera(FIXED_DT);
    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        0.0,
        0.0,
        &out_dir.join("05_metro_neon.png"),
    )?;
    println!("Saved 05_metro_neon.png");

    // 6. Alpine Summit (snow + 4-tier evergreens + 120-frame GPU benchmark!)
    state.load_track(4, false);
    state.screen = GameScreen::Racing;
    state.player_speed = 66.0;
    state.player_s = 300.0;
    state.prev_player_s = 299.4;
    for (i, b) in state.bikers.iter_mut().take(40).enumerate() {
        b.s = state.player_s + 9.0 + (i as f32) * 4.0;
        b.prev_s = b.s - 0.5;
        b.lat = ((i % 6) as f32 - 2.5) * 2.4;
        b.prev_lat = b.lat;
        b.speed = 62.0;
    }
    for _ in 0..20 {
        state.ui_time += FIXED_DT;
        state.step(FIXED_DT, &drive, &audio);
    }
    state.update_camera(FIXED_DT);

    // Warmup 10 frames then time 120 full frames (sim + HUD + GPU draw + submit + sync)
    for _ in 0..10 {
        renderer.render_headless_bench(&mut state, &mut hud, 0.0, 0.0)?;
    }
    let mut samples = [0.0_f64; 120];
    let bench_frames = samples.len();
    let mut gpu_wait_ms = 0.0;
    for sample in &mut samples {
        let start = Instant::now();
        state.ui_time += FIXED_DT;
        state.step(FIXED_DT, &drive, &audio);
        state.update_camera(FIXED_DT);
        gpu_wait_ms += renderer
            .render_headless_bench(&mut state, &mut hud, 0.0, 0.0)?
            .as_secs_f64()
            * 1000.0;
        *sample = start.elapsed().as_secs_f64() * 1000.0;
    }
    samples.sort_unstable_by(f64::total_cmp);
    let avg_ms = samples.iter().sum::<f64>() / bench_frames as f64;
    let p95_ms = samples[113];
    let p99_ms = samples[118];
    let est_fps = 1000.0 / avg_ms.max(0.001);

    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        est_fps as f32,
        avg_ms as f32,
        &out_dir.join("06_alpine_summit.png"),
    )?;
    println!("Saved 06_alpine_summit.png");
    println!(
        "BENCHMARK (1920x1080 FHD, {} frames, 120 AI bikers, {} active ragdoll pieces): {:.2} ms/frame (~{:.0} FPS) on {}",
        bench_frames,
        state.ragdolls.len(),
        avg_ms,
        est_fps,
        renderer.backend_name
    );

    println!(
        "Frame times: p95 {p95_ms:.2} ms | p99 {p99_ms:.2} ms | average post-submit wait {:.2} ms",
        gpu_wait_ms / bench_frames as f64
    );
    state.screen = GameScreen::Paused;
    renderer.render_headless_to_png(
        &mut state,
        &mut hud,
        est_fps as f32,
        avg_ms as f32,
        &out_dir.join("09_pause.png"),
    )?;
    for (track, file) in [
        (1, "10_pacific_coast.png"),
        (2, "11_redwood_ridge.png"),
        (5, "12_stormfront_pass.png"),
    ] {
        state.load_track(track, false);
        state.screen = GameScreen::Racing;
        state.update_camera(FIXED_DT);
        renderer.render_headless_to_png(
            &mut state,
            &mut hud,
            est_fps as f32,
            avg_ms as f32,
            &out_dir.join(file),
        )?;
    }
    Ok(())
}

const TITLE_ACTIONS: [UiAction; 6] = [
    UiAction::StartCareer,
    UiAction::OpenTracks,
    UiAction::OpenGarage,
    UiAction::OpenControls,
    UiAction::OpenSettings,
    UiAction::ExitApp,
];

const SETTINGS_ACTIONS: [UiAction; 11] = [
    UiAction::SettingToggleFullscreen,
    UiAction::SettingCycleFramePacing,
    UiAction::SettingCycleBackend,
    UiAction::SettingCycleRenderScale,
    UiAction::SettingVolumeDelta(1),
    UiAction::SettingToggleMusic,
    UiAction::SettingToggleAutoGas,
    UiAction::SettingSteerDelta(1),
    UiAction::SettingToggleTelemetry,
    UiAction::SettingToggleReduceMotion,
    UiAction::SettingResetDefaults,
];

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    state: GameState,
    hud: HudBuilder,
    audio: AudioEngine,
    keys: HashSet<KeyCode>,
    edges: InputState,
    settings_return: GameScreen,
    last_frame: Instant,
    next_frame: Instant,
    accum: f32,
    fps_timer: f32,
    fps_frames: u32,
    fps_val: f32,
    frame_ms: f32,
    focused: bool,
    visible: bool,
    career_dirty: bool,
    settings_dirty: bool,
    error: Option<String>,
}

impl App {
    fn new() -> Self {
        let (career, status) = SaveData::load();
        let mut state = GameState::new();
        state.restore_career(career, status);
        state.settings = SettingsData::load();
        let now = Instant::now();
        Self {
            window: None,
            renderer: None,
            state,
            hud: HudBuilder::new(),
            audio: AudioEngine::new(),
            keys: HashSet::new(),
            edges: InputState::default(),
            settings_return: GameScreen::Title,
            last_frame: now,
            next_frame: now,
            accum: 0.0,
            fps_timer: 0.0,
            fps_frames: 0,
            fps_val: 0.0,
            frame_ms: 0.0,
            focused: true,
            visible: true,
            career_dirty: false,
            settings_dirty: false,
            error: None,
        }
    }

    fn save_career(&mut self) {
        self.career_dirty = true;
        match self.state.career().save() {
            Ok(()) => {
                self.state.save_status = "OK";
                self.career_dirty = false;
            }
            Err(error) => {
                self.state.save_status = "WRITE FAILED";
                platform::log_error(&error);
            }
        }
    }

    fn apply_settings(&mut self) {
        let settings = &self.state.settings;
        if let Some(w) = &self.window {
            if w.fullscreen().is_some() != settings.fullscreen {
                w.set_fullscreen(settings.fullscreen.then_some(Fullscreen::Borderless(None)));
            }
        }
        if let Some(r) = &mut self.renderer {
            r.apply_display_settings(settings.frame_pacing, settings.render_scale_pct);
        }
        self.next_frame = Instant::now();
    }

    fn save_settings(&mut self) {
        self.settings_dirty = true;
        match self.state.settings.save() {
            Ok(()) => self.settings_dirty = false,
            Err(error) => platform::log_error(&error),
        }
    }

    fn return_to_title(&mut self) {
        if matches!(
            self.state.screen,
            GameScreen::Results | GameScreen::Wrecked | GameScreen::Busted | GameScreen::Paused
        ) {
            self.state.load_track(self.state.track_idx, true);
        }
        self.state.screen = GameScreen::Title;
    }

    fn dispatch(&mut self, action: UiAction, direction: i8, event_loop: &ActiveEventLoop) {
        let screen = self.state.screen;
        let previous_settings = self.state.settings.clone();
        match action {
            UiAction::ExitApp => event_loop.exit(),
            UiAction::StartCareer => self.state.start_race(self.state.track_idx, &self.audio),
            UiAction::StartTrack(track) => self.state.start_race(track, &self.audio),
            UiAction::OpenTracks => self.state.screen = GameScreen::Tracks,
            UiAction::OpenGarage => {
                self.state.garage_idx = self.state.selected_bike;
                self.state.screen = GameScreen::Garage;
            }
            UiAction::OpenControls => self.state.screen = GameScreen::Controls,
            UiAction::OpenSettings => {
                self.settings_return = screen;
                self.state.settings_idx = 0;
                self.state.screen = GameScreen::Settings;
            }
            UiAction::BackToTitle if screen == GameScreen::Settings => {
                self.state.screen = self.settings_return
            }
            UiAction::BackToTitle | UiAction::PauseQuitToTitle => self.return_to_title(),
            UiAction::SelectTrack(track) => self.state.load_track(track, true),
            UiAction::GaragePrevBike => {
                self.state.garage_idx = (self.state.garage_idx + BIKES.len() - 1) % BIKES.len()
            }
            UiAction::GarageNextBike => {
                self.state.garage_idx = (self.state.garage_idx + 1) % BIKES.len()
            }
            UiAction::GarageBuyOrEquip => {
                let idx = self.state.garage_idx;
                let mask = 1 << idx;
                if self.state.owned_mask & mask == 0 {
                    let price = BIKES[idx].price;
                    if self.state.cash < price {
                        return;
                    }
                    self.state.cash -= price;
                    self.state.owned_mask |= mask;
                    self.audio.play(Sfx::Cash);
                }
                if self.state.selected_bike != idx {
                    self.state.selected_bike = idx;
                    self.save_career();
                }
            }
            UiAction::BuyUpgrade(slot) => {
                let level = self.state.upgrades[slot];
                let cost = upgrade_cost(slot, level);
                if level < 4 && self.state.cash >= cost {
                    self.state.upgrades[slot] += 1;
                    self.state.cash -= cost;
                    self.audio.play(Sfx::Cash);
                    self.save_career();
                }
            }
            UiAction::SettingToggleFullscreen => self.state.settings.fullscreen ^= true,
            UiAction::SettingCycleFramePacing => {
                let mode = self.state.settings.frame_pacing as i8;
                self.state.settings.frame_pacing = (mode + direction).rem_euclid(5) as u8;
            }
            UiAction::SettingCycleBackend => {
                let backend = self.state.settings.backend_pref as i8;
                self.state.settings.backend_pref = (backend + direction).rem_euclid(3) as u8;
            }
            UiAction::SettingCycleRenderScale => {
                let current = (self.state.settings.render_scale_pct as i16 - 75) / 25;
                self.state.settings.render_scale_pct =
                    (75 + (current + i16::from(direction)).rem_euclid(3) * 25) as u8;
            }
            UiAction::SettingVolumeDelta(step) => {
                let volume = self.state.settings.master_volume;
                self.state.settings.master_volume =
                    (volume + f32::from(step * direction) * 0.05).clamp(0.0, 1.0);
            }
            UiAction::SettingToggleMusic => self.state.settings.music_enabled ^= true,
            UiAction::SettingToggleAutoGas => self.state.settings.auto_gas ^= true,
            UiAction::SettingSteerDelta(step) => {
                let sensitivity = self.state.settings.steer_sens;
                self.state.settings.steer_sens =
                    (sensitivity + f32::from(step * direction) * 0.1).clamp(0.6, 1.5);
            }
            UiAction::SettingToggleTelemetry => self.state.settings.show_telemetry ^= true,
            UiAction::SettingToggleReduceMotion => self.state.settings.reduce_motion ^= true,
            UiAction::SettingResetDefaults => self.state.settings = SettingsData::default(),
            UiAction::PauseResume => self.state.screen = self.state.paused_from,
            UiAction::PauseRestart | UiAction::ResultRetry => {
                self.state.start_race(self.state.track_idx, &self.audio)
            }
            UiAction::ResultNextTrack => self
                .state
                .start_race((self.state.track_idx + 1) % TRACKS.len(), &self.audio),
        }
        if self.state.screen != screen {
            self.keys.clear();
            self.edges = InputState::default();
            self.hud.hits.clear();
            self.accum = 0.0;
        }
        if self.state.settings != previous_settings {
            self.apply_settings();
            self.save_settings();
        }
        if !matches!(
            action,
            UiAction::ExitApp
                | UiAction::BuyUpgrade(_)
                | UiAction::StartCareer
                | UiAction::StartTrack(_)
                | UiAction::PauseRestart
                | UiAction::ResultRetry
                | UiAction::ResultNextTrack
        ) {
            self.audio.play(Sfx::MenuTick);
        }
    }

    fn pause(&mut self) {
        if matches!(
            self.state.screen,
            GameScreen::Countdown | GameScreen::Racing
        ) {
            self.state.paused_from = self.state.screen;
            self.state.screen = GameScreen::Paused;
            self.edges = InputState::default();
            self.keys.clear();
            self.hud.hits.clear();
            self.accum = 0.0;
            self.audio.update(audio::AudioTelemetry {
                master_volume: self.state.settings.master_volume,
                ..Default::default()
            });
        }
    }

    fn key_down(&mut self, code: KeyCode, event_loop: &ActiveEventLoop) {
        use KeyCode::*;
        let direction = if matches!(code, ArrowLeft | KeyA) {
            -1
        } else {
            1
        };
        let action = match (self.state.screen, code) {
            (_, F11) => UiAction::SettingToggleFullscreen,
            (_, F3) => UiAction::SettingToggleTelemetry,
            (GameScreen::Title, ArrowUp | KeyW | ArrowDown | KeyS) => {
                let offset = if matches!(code, ArrowUp | KeyW) {
                    TITLE_ACTIONS.len() - 1
                } else {
                    1
                };
                self.state.menu_idx = (self.state.menu_idx + offset) % TITLE_ACTIONS.len();
                self.audio.play(Sfx::MenuTick);
                return;
            }
            (GameScreen::Title, Enter | Space) => TITLE_ACTIONS[self.state.menu_idx],
            (GameScreen::Title, Escape) => UiAction::ExitApp,
            (GameScreen::Title, KeyT) => UiAction::OpenTracks,
            (GameScreen::Title, KeyG) => UiAction::OpenGarage,
            (GameScreen::Title, KeyC) => UiAction::OpenControls,
            (GameScreen::Title | GameScreen::Paused, KeyO) => UiAction::OpenSettings,
            (GameScreen::Tracks, ArrowLeft | KeyA | ArrowRight | KeyD) => {
                let next = (self.state.track_idx as i8 + direction).rem_euclid(TRACKS.len() as i8);
                UiAction::SelectTrack(next as usize)
            }
            (GameScreen::Tracks, Enter | Space) => UiAction::StartTrack(self.state.track_idx),
            (GameScreen::Garage, ArrowLeft | KeyA) => UiAction::GaragePrevBike,
            (GameScreen::Garage, ArrowRight | KeyD) => UiAction::GarageNextBike,
            (GameScreen::Garage, Enter | Space) => UiAction::GarageBuyOrEquip,
            (GameScreen::Garage, Digit1) => UiAction::BuyUpgrade(0),
            (GameScreen::Garage, Digit2) => UiAction::BuyUpgrade(1),
            (GameScreen::Garage, Digit3) => UiAction::BuyUpgrade(2),
            (GameScreen::Garage, Digit4) => UiAction::BuyUpgrade(3),
            (
                GameScreen::Tracks
                | GameScreen::Garage
                | GameScreen::Controls
                | GameScreen::Settings,
                Escape | Backspace,
            ) => UiAction::BackToTitle,
            (GameScreen::Settings, ArrowUp | KeyW | ArrowDown | KeyS) => {
                let end = SETTINGS_ACTIONS.len() - 1;
                let offset = if matches!(code, ArrowUp | KeyW) {
                    end
                } else {
                    1
                };
                self.state.settings_idx = (self.state.settings_idx + offset) % (end + 1);
                return;
            }
            (GameScreen::Settings, Enter | Space | ArrowLeft | KeyA | ArrowRight | KeyD) => {
                let action = SETTINGS_ACTIONS[self.state.settings_idx];
                if action == UiAction::SettingResetDefaults && !matches!(code, Enter | Space) {
                    return;
                }
                action
            }
            (GameScreen::Countdown | GameScreen::Racing, _) => {
                match code {
                    Escape | KeyP => self.pause(),
                    KeyJ | KeyZ => self.edges.strike_l_pressed = true,
                    KeyL | KeyX => self.edges.strike_r_pressed = true,
                    KeyK | KeyC => self.edges.kick_pressed = true,
                    ShiftLeft | ShiftRight | Space => self.edges.nitro_pressed = true,
                    _ => {}
                }
                return;
            }
            (GameScreen::Paused, Escape | KeyP | Enter) => UiAction::PauseResume,
            (GameScreen::Paused, KeyR) => UiAction::PauseRestart,
            (GameScreen::Paused, KeyM | KeyT) => UiAction::PauseQuitToTitle,
            (
                GameScreen::Results | GameScreen::Wrecked | GameScreen::Busted,
                Enter | Space | KeyR,
            ) => UiAction::ResultRetry,
            (GameScreen::Results, KeyN) => UiAction::ResultNextTrack,
            (GameScreen::Results | GameScreen::Wrecked | GameScreen::Busted, Escape | KeyM) => {
                UiAction::BackToTitle
            }
            _ => return,
        };
        self.dispatch(action, direction, event_loop);
    }

    fn read_input(&mut self) -> InputState {
        use KeyCode::*;
        let held = |key| self.keys.contains(&key);
        let brake = held(KeyS) || held(ArrowDown);
        InputState {
            up: !brake && (held(KeyW) || held(ArrowUp) || self.state.settings.auto_gas),
            down: brake,
            left: held(KeyA) || held(ArrowLeft),
            right: held(KeyD) || held(ArrowRight),
            block: held(KeyQ) || held(KeyB) || held(KeyI),
            nitro: held(ShiftLeft) || held(ShiftRight) || held(Space),
            ..std::mem::take(&mut self.edges)
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if !self.visible {
            return;
        }
        let now = Instant::now();
        let elapsed = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        let dt = elapsed.min(0.1);
        self.fps_timer += elapsed;
        self.fps_frames += 1;
        let sample_ready = self.fps_timer >= 0.5;
        if sample_ready {
            self.fps_val = self.fps_frames as f32 / self.fps_timer;
            self.frame_ms = 1000.0 / self.fps_val;
            self.fps_timer = 0.0;
            self.fps_frames = 0;
        }
        let racing = matches!(
            self.state.screen,
            GameScreen::Racing | GameScreen::Countdown
        );
        if racing || !self.state.settings.reduce_motion {
            self.state.ui_time += dt;
        }
        self.state.slowmo = (self.state.slowmo - dt).max(0.0);
        let time_scale = if self.state.slowmo > 0.0 { 0.36 } else { 1.0 };
        self.accum = (self.accum + dt * time_scale).min(FIXED_DT * 6.0);
        let previous_screen = self.state.screen;
        while self.accum >= FIXED_DT {
            let input = self.read_input();
            self.state.step(FIXED_DT, &input, &self.audio);
            self.accum -= FIXED_DT;
        }
        if self.state.screen != previous_screen
            && matches!(
                self.state.screen,
                GameScreen::Results | GameScreen::Wrecked | GameScreen::Busted
            )
        {
            self.save_career();
        }
        self.state.interp_alpha = self.accum / FIXED_DT;
        self.state.update_camera(dt);

        if let Some(renderer) = &mut self.renderer {
            renderer.record_frame(elapsed * 1000.0, sample_ready);
            if !renderer.render_windowed(
                &mut self.state,
                &mut self.hud,
                self.fps_val,
                self.frame_ms,
            ) {
                self.error = Some("The graphics surface failed. Restart the game or change the graphics API in Settings.".into());
                event_loop.exit();
            }
        }

        let cap = if !self.focused {
            15
        } else if !racing {
            60
        } else {
            match self.state.settings.frame_pacing {
                2 => 120,
                3 => 180,
                _ => 0,
            }
        };
        self.next_frame = if cap == 0 {
            now
        } else {
            now + Duration::from_secs_f64(1.0 / f64::from(cap))
        };
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(APP_NAME)
            .with_visible(false)
            .with_inner_size(PhysicalSize::new(1920, 1080))
            .with_min_inner_size(PhysicalSize::new(960, 540))
            .with_window_icon(Icon::from_rgba(platform::generate_app_icon_rgba(64), 64, 64).ok());
        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.error = Some(format!("Could not open the game window: {error}"));
                event_loop.exit();
                return;
            }
        };
        let preferred = self.state.settings.backend_pref;
        let renderer = Renderer::new_windowed(window.clone(), &self.state.world, preferred)
            .or_else(|error| {
                if preferred == 0 {
                    return Err(error);
                }
                platform::log_warn(&format!(
                    "Preferred graphics API failed: {error}. Trying Auto."
                ));
                Renderer::new_windowed(window.clone(), &self.state.world, 0)
            });
        match renderer {
            Ok(renderer) => {
                platform::log_info(&format!(
                    "Renderer: {} on {}",
                    renderer.backend_name, renderer.adapter_name
                ));
                self.window = Some(window.clone());
                self.renderer = Some(renderer);
                self.apply_settings();
                window.set_visible(true);
                self.last_frame = Instant::now();
                self.next_frame = self.last_frame;
            }
            Err(error) => {
                self.error = Some(format!("Could not start Vulkan or Direct3D 12. Check your graphics drivers.\n\n{error}"));
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.visible = size.width > 0 && size.height > 0;
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
                self.next_frame = Instant::now();
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.next_frame = Instant::now();
                if !focused {
                    self.pause();
                    self.keys.clear();
                    self.edges = InputState::default();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.state.pointer = (position.x as f32, position.y as f32)
            }
            WindowEvent::CursorLeft { .. } => self.state.pointer = (-1.0, -1.0),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = self.state.pointer;
                if let Some(action) = self.hud.hit_test(x, y) {
                    self.dispatch(action, 1, event_loop);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if event.state == ElementState::Pressed && self.focused && !event.repeat {
                        self.keys.insert(code);
                        self.key_down(code, event_loop);
                        self.next_frame = Instant::now();
                    } else if event.state == ElementState::Released {
                        self.keys.remove(&code);
                    }
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.visible {
            event_loop.set_control_flow(ControlFlow::Wait);
        } else if Instant::now() >= self.next_frame {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if self.career_dirty {
            self.save_career();
        }
        if self.settings_dirty {
            self.save_settings();
        }
    }
}
