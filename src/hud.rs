//! Enterprise-grade GPU 2D vector + anti-aliased TrueType HUD & UI system.
//! Renders rounded glassmorphic panels, gradients, biome silhouettes, visual keycaps,
//! live frame-time diagnostics histogram, and full mouse hit-testing in ONE draw call!

use crate::catalog::{upgrade_cost, weapon_def, BiomeId, GameScreen, WeaponId, BIKES, TRACKS, UPGRADES};
use crate::font_atlas::{FontAtlas, FontFace};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct HudVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    StartCareer,
    OpenTracks,
    OpenGarage,
    OpenControls,
    OpenSettings,
    ExitApp,
    BackToTitle,
    SelectTrack(usize),
    StartTrack(usize),
    GaragePrevBike,
    GarageNextBike,
    GarageBuyOrEquip,
    BuyUpgrade(usize),
    SettingToggleFullscreen,
    SettingCycleFramePacing,
    SettingCycleBackend,
    SettingCycleRenderScale,
    SettingVolumeDelta(i8),
    SettingToggleMusic,
    SettingToggleAutoGas,
    SettingSteerDelta(i8),
    SettingToggleTelemetry,
    SettingToggleReduceMotion,
    SettingResetDefaults,
    PauseResume,
    PauseRestart,
    PauseQuitToTitle,
    ResultNextTrack,
    ResultRetry,
}

#[derive(Clone, Copy, Debug)]
pub struct UiHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: UiAction,
}

impl UiHit {
    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct HudSnapshot {
    pub screen: GameScreen,
    pub app_version: &'static str,
    pub save_status: &'static str,
    pub track_idx: usize,
    pub garage_idx: usize,
    pub menu_idx: usize,
    pub settings_idx: usize,
    pub cash: u32,
    pub wins: u32,
    pub total_kos: u32,
    pub owned_mask: u8,
    pub selected_bike: usize,
    pub upgrades: [u8; 4],
    pub best_times_ms: [u32; 6],
    pub best_places: [u8; 6],

    // Settings
    pub fullscreen: bool,
    pub frame_pacing: u8,
    pub backend_pref: u8,
    pub render_scale_pct: u8,
    pub master_volume: f32,
    pub music_enabled: bool,
    pub auto_gas: bool,
    pub steer_sens: f32,
    pub show_telemetry: bool,
    pub reduce_motion: bool,

    // Runtime diagnostics
    pub backend_name: &'static str,
    pub adapter_name: String,
    pub fps: f32,
    pub frame_ms: f32,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub frame_history: Vec<f32>,
    pub draw_calls: u32,
    pub total_instances: u32,
    pub ai_bikers: usize,
    pub ragdoll_count: usize,
    pub render_w: u32,
    pub render_h: u32,

    // Gameplay
    pub speed_kmh: f32,
    pub rpm_norm: f32,
    pub gear: u8,
    pub place: usize,
    pub total_racers: usize,
    pub progress: f32,
    pub race_time: f32,
    pub countdown: f32,
    pub health: f32,
    pub max_health: f32,
    pub nitro_fuel: f32, // 0..1
    pub nitro_tanks: u32,
    pub nitro_active: bool,
    pub weapon: WeaponId,
    pub weapon_dur: u32,
    pub weapon_max_dur: u32,
    pub heat: u8,
    pub cop_active: bool,
    pub cop_prox: f32,
    pub bust_progress: f32, // 0..1
    pub race_kos: u32,
    pub bounty: u32,
    pub near_misses: u32,
    pub last_prize: u32,
    pub hit_l: bool,
    pub hit_r: bool,
    pub banner: String,
    pub banner_color: [f32; 3],
    pub banner_alpha: f32,
    pub damage_flash: f32,
    pub focused_name: Option<String>,
    pub focused_hp: f32,
    pub focused_max_hp: f32,
    pub focused_is_cop: bool,
    pub racer_progress: Vec<(f32, [f32; 3], bool)>,
    pub mirror_blips: Vec<(f32, f32, [f32; 3], bool)>,
    pub popups: Vec<(f32, f32, String, [f32; 3], f32)>,
    pub ui_time: f32,

    // Mouse
    pub mouse_x: f32,
    pub mouse_y: f32,
}

pub struct HudBuilder {
    pub vertices: Vec<HudVertex>,
    pub hits: Vec<UiHit>,
    white_uv: [f32; 2],
    mouse_x: f32,
    mouse_y: f32,
}

impl HudBuilder {
    pub fn new() -> Self {
        Self {
            vertices: Vec::with_capacity(24_576),
            hits: Vec::with_capacity(48),
            white_uv: [0.002, 0.002],
            mouse_x: -100.0,
            mouse_y: -100.0,
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<UiAction> {
        for h in self.hits.iter().rev() {
            if h.contains(x, y) {
                return Some(h.action);
            }
        }
        None
    }

    pub fn build(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32) {
        self.vertices.clear();
        self.hits.clear();
        self.white_uv = atlas.white_uv;
        self.mouse_x = s.mouse_x;
        self.mouse_y = s.mouse_y;
        let sc = (h / 1080.0).min(w / 1550.0).clamp(0.2, 2.4);

        // Screen edge feedback during racing
        if matches!(s.screen, GameScreen::Racing | GameScreen::Countdown) {
            if !s.reduce_motion && s.damage_flash > 0.02 {
                let a = s.damage_flash * 0.38;
                self.rect(0.0, 0.0, w, 34.0 * sc, [1.0, 0.14, 0.10, a]);
                self.rect(0.0, h - 34.0 * sc, w, 34.0 * sc, [1.0, 0.14, 0.10, a]);
                self.rect(0.0, 0.0, 34.0 * sc, h, [1.0, 0.14, 0.10, a]);
                self.rect(w - 34.0 * sc, 0.0, 34.0 * sc, h, [1.0, 0.14, 0.10, a]);
            }
            if s.nitro_active {
                let a = 0.22;
                self.rect_grad_h(0.0, 0.0, 42.0 * sc, h, [0.05, 0.88, 1.0, a], [0.05, 0.88, 1.0, 0.0]);
                self.rect_grad_h(w - 42.0 * sc, 0.0, 42.0 * sc, h, [0.05, 0.88, 1.0, 0.0], [0.05, 0.88, 1.0, a]);
            }
        }

        match s.screen {
            GameScreen::Title => self.draw_title(s, atlas, w, h, sc),
            GameScreen::Tracks => self.draw_tracks(s, atlas, w, h, sc),
            GameScreen::Garage => self.draw_garage(s, atlas, w, h, sc),
            GameScreen::Controls => self.draw_controls(s, atlas, w, h, sc),
            GameScreen::Settings => self.draw_settings(s, atlas, w, h, sc),
            GameScreen::Countdown | GameScreen::Racing => self.draw_race(s, atlas, w, h, sc, false),
            GameScreen::Paused => {
                self.draw_race(s, atlas, w, h, sc, true);
                self.draw_modal_bg(w, h);
                self.draw_pause(s, atlas, w, h, sc);
            }
            GameScreen::Results => {
                self.draw_race(s, atlas, w, h, sc, true);
                self.draw_modal_bg(w, h);
                self.draw_results(s, atlas, w, h, sc);
            }
            GameScreen::Wrecked | GameScreen::Busted => {
                self.draw_race(s, atlas, w, h, sc, true);
                self.draw_modal_bg(w, h);
                self.draw_fail(s, atlas, w, h, sc, s.screen == GameScreen::Busted);
            }
        }

        // Enterprise F3 diagnostics overlay (always available!)
        if s.show_telemetry {
            self.draw_telemetry_overlay(s, atlas, w, h, sc);
        }
    }

    // =========================================================================
    // 1. TITLE SCREEN
    // =========================================================================
    fn draw_title(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        // Sleek smooth left gradient scrim leaving the 120-biker highway bright & dramatic
        self.rect_grad_h(0.0, 0.0, 680.0 * sc, h, [0.02, 0.03, 0.07, 0.90], [0.02, 0.03, 0.07, 0.0]);

        // Top career summary pill
        let bar_x = 34.0 * sc;
        let bar_y = 26.0 * sc;
        self.glass_card(bar_x, bar_y, 700.0 * sc, 52.0 * sc, 10.0 * sc, [0.04, 0.06, 0.12, 0.80], [1.0, 0.72, 0.24, 0.55]);
        let stats = format!(
            "${}   |   {} WINS   |   {} KO   |   {}   ·   {}",
            fmt_num(s.cash),
            s.wins,
            s.total_kos,
            BIKES[s.selected_bike].name,
            TRACKS[s.track_idx].name
        );
        self.text(atlas, FontFace::Ui, &stats, bar_x + 22.0 * sc, bar_y + 15.0 * sc, 20.0 * sc, [0.98, 0.91, 0.68, 1.0]);

        // Top-right runtime pill
        self.draw_runtime_pill(s, atlas, w - 340.0 * sc, 26.0 * sc, sc);

        // Metallic Display Brand Logo
        self.text_shadow(atlas, FontFace::Display, "ROAD", 46.0 * sc, 118.0 * sc, 128.0 * sc, [1.0, 0.96, 0.86, 1.0], [0.02, 0.02, 0.05, 0.90], 5.0 * sc);
        self.text_shadow(atlas, FontFace::Display, "THRASH", 46.0 * sc, 224.0 * sc, 128.0 * sc, [1.0, 0.44, 0.14, 1.0], [0.02, 0.02, 0.05, 0.90], 5.0 * sc);

        // Razor cyan-to-orange accent bar
        self.rect_grad_h(48.0 * sc, 358.0 * sc, 412.0 * sc, 5.0 * sc, [0.08, 0.90, 1.0, 0.95], [1.0, 0.46, 0.14, 0.95]);
        let subtitle = format!("WGSL {}  ·  120 AI BIKERS  ·  PHYSICS RAGDOLLS  ·  v{}", s.backend_name, s.app_version);
        self.text(atlas, FontFace::Mono, &subtitle, 48.0 * sc, 374.0 * sc, 15.5 * sc, [0.72, 0.90, 1.0, 0.92]);

        // Interactive navigation rail (keyboard + mouse hover!)
        let items: [(&str, &str, UiAction); 6] = [
            ("CAREER RACE",       "ENTER", UiAction::StartCareer),
            ("HIGHWAYS & TRACKS", "T",     UiAction::OpenTracks),
            ("GARAGE & TUNING",   "G",     UiAction::OpenGarage),
            ("CONTROLS",          "C",     UiAction::OpenControls),
            ("SETTINGS",          "O",     UiAction::OpenSettings),
            ("EXIT TO DESKTOP",   "ESC",   UiAction::ExitApp),
        ];

        for (i, (label, badge, action)) in items.iter().enumerate() {
            let y = (430.0 + i as f32 * 66.0) * sc;
            let bw = 420.0 * sc;
            let bh = 54.0 * sc;
            let hovered = self.is_hovered(48.0 * sc, y, bw, bh);
            let sel = s.menu_idx == i || hovered;
            let x = (48.0 + if sel { 12.0 } else { 0.0 }) * sc;

            if sel {
                self.rect_grad_h(x, y, bw, bh, [1.0, 0.48, 0.14, 0.96], [0.92, 0.24, 0.12, 0.90]);
                self.rect(x, y, 5.0 * sc, bh, [1.0, 0.94, 0.62, 1.0]);
                self.rect(x, y + bh - 2.0 * sc, bw, 2.0 * sc, [1.0, 0.92, 0.56, 0.85]);
            } else {
                self.glass_card(x, y, bw, bh, 8.0 * sc, [0.05, 0.07, 0.14, 0.78], [0.36, 0.46, 0.64, 0.42]);
            }
            let tc = if sel { [1.0, 1.0, 1.0, 1.0] } else { [0.88, 0.92, 0.98, 0.96] };
            self.text(atlas, FontFace::Ui, label, x + 24.0 * sc, y + 15.0 * sc, 21.0 * sc, tc);
            // Keycap hint on right edge of button
            let kw = atlas.measure(FontFace::Mono, badge, 13.0 * sc) + 18.0 * sc;
            let kx = x + bw - kw - 14.0 * sc;
            self.rounded_rect(kx, y + 14.0 * sc, kw, 26.0 * sc, 5.0 * sc, if sel { [0.0, 0.0, 0.0, 0.30] } else { [0.14, 0.18, 0.28, 0.85] });
            self.text_centered(atlas, FontFace::Mono, badge, kx + kw * 0.5, y + 20.0 * sc, 13.0 * sc, [0.94, 0.96, 1.0, 0.92]);

            self.hits.push(UiHit { x, y, w: bw, h: bh, action: *action });
        }

        // Bottom status strip
        let b_w = 1160.0 * sc;
        let b_x = (w - b_w) * 0.5;
        let b_y = h - 58.0 * sc;
        self.glass_card(b_x, b_y, b_w, 38.0 * sc, 8.0 * sc, [0.03, 0.05, 0.10, 0.78], [0.38, 0.52, 0.74, 0.40]);
        self.text_centered(
            atlas,
            FontFace::Mono,
            "WASD/ARROWS DRIVE   ·   J/L PUNCH   ·   K KICK   ·   Q BLOCK   ·   SHIFT/SPACE NITRO   ·   F3 DIAGNOSTICS   ·   F11 FULLSCREEN",
            w * 0.5,
            b_y + 11.0 * sc,
            13.5 * sc,
            [0.84, 0.91, 1.0, 0.95],
        );

        if matches!(s.save_status, "RECOVERED" | "WRITE FAILED") {
            self.text(atlas, FontFace::Ui, s.save_status, 48.0 * sc, h - 110.0 * sc, 18.0 * sc, [1.0, 0.81, 0.48, 1.0]);
        }
    }

    // =========================================================================
    // 2. TRACKS SELECTOR (with distinct biome silhouettes & personal bests!)
    // =========================================================================
    fn draw_tracks(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        self.rect(0.0, 0.0, w, h, [0.02, 0.04, 0.08, 0.84]);
        self.text_shadow(atlas, FontFace::Display, "SELECT HIGHWAY", 48.0 * sc, 30.0 * sc, 56.0 * sc, [1.0, 0.88, 0.34, 1.0], [0.0, 0.0, 0.0, 0.85], 3.0 * sc);
        self.text(atlas, FontFace::Ui, "Choose a biome  ·  Click or A/D to select  ·  Enter to race", 50.0 * sc, 94.0 * sc, 18.0 * sc, [0.74, 0.84, 0.96, 0.92]);
        self.draw_back_button(atlas, w - 196.0 * sc, 38.0 * sc, sc);

        let gap = 24.0 * sc;
        let cw = (w - 96.0 * sc - gap * 2.0) / 3.0;
        let ch = 382.0 * sc;
        for (i, tr) in TRACKS.iter().enumerate() {
            let col = (i % 3) as f32;
            let row = (i / 3) as f32;
            let x = 48.0 * sc + col * (cw + gap);
            let y = 148.0 * sc + row * (ch + 28.0 * sc);
            let hovered = self.is_hovered(x, y, cw, ch);
            let sel = i == s.track_idx;
            let bd = if sel {
                [1.0, 0.88, 0.28, 1.0]
            } else if hovered {
                [tr.accent[0], tr.accent[1], tr.accent[2], 0.95]
            } else {
                [tr.accent[0], tr.accent[1], tr.accent[2], 0.40]
            };
            self.glass_card(x, y, cw, ch, 12.0 * sc, [0.05, 0.07, 0.13, 0.92], bd);
            if sel {
                self.rect(x + 12.0 * sc, y, cw - 24.0 * sc, 4.0 * sc, [1.0, 0.88, 0.28, 1.0]);
            }

            // Rich sky + biome silhouette preview header
            let px = x + 10.0 * sc;
            let py = y + 10.0 * sc;
            let pw = cw - 20.0 * sc;
            let ph = 158.0 * sc;
            self.rect_grad_v(px, py, pw, ph * 0.58, [tr.palette.sky_top[0], tr.palette.sky_top[1], tr.palette.sky_top[2], 1.0], [tr.palette.sky_mid[0], tr.palette.sky_mid[1], tr.palette.sky_mid[2], 1.0]);
            self.rect_grad_v(px, py + ph * 0.58, pw, ph * 0.42, [tr.palette.sky_mid[0], tr.palette.sky_mid[1], tr.palette.sky_mid[2], 1.0], [tr.palette.sky_horizon[0], tr.palette.sky_horizon[1], tr.palette.sky_horizon[2], 1.0]);
            self.draw_biome_silhouette(tr.biome, px, py, pw, ph, tr.accent, sc);
            // Road trapezoid in foreground
            let cx = px + pw * 0.5;
            self.quad(
                [cx - 18.0 * sc, py + ph * 0.66],
                [cx + 18.0 * sc, py + ph * 0.66],
                [cx + 105.0 * sc, py + ph],
                [cx - 105.0 * sc, py + ph],
                [tr.palette.asphalt[0], tr.palette.asphalt[1], tr.palette.asphalt[2], 1.0],
            );
            self.quad(
                [cx - 1.5 * sc, py + ph * 0.66],
                [cx + 1.5 * sc, py + ph * 0.66],
                [cx + 4.0 * sc, py + ph],
                [cx - 4.0 * sc, py + ph],
                [tr.palette.lane_line[0], tr.palette.lane_line[1], tr.palette.lane_line[2], 0.9],
            );

            // Weather / Heat badges on top of preview
            let w_label = format!("{:?}", tr.weather).to_uppercase();
            self.pill(px + 10.0 * sc, py + 10.0 * sc, &w_label, atlas, 12.0 * sc, [0.02, 0.04, 0.09, 0.78], [tr.accent[0], tr.accent[1], tr.accent[2], 1.0], sc);
            let h_label = format!("HEAT {}", tr.heat_base);
            self.pill(px + pw - 84.0 * sc, py + 10.0 * sc, &h_label, atlas, 12.0 * sc, [0.18, 0.05, 0.06, 0.85], [1.0, 0.42, 0.36, 1.0], sc);

            // Track name, location, stats
            self.text(atlas, FontFace::Display, tr.name, x + 20.0 * sc, y + 182.0 * sc, 34.0 * sc, [1.0, 1.0, 1.0, 1.0]);
            self.text(atlas, FontFace::Ui, tr.location, x + 20.0 * sc, y + 220.0 * sc, 16.0 * sc, [tr.accent[0], tr.accent[1], tr.accent[2], 1.0]);

            let meta = format!("{:.1} KM   ·   {} BIKERS   ·   PRIZE ${}", tr.length_m / 1000.0, tr.ai_bikers, fmt_num(tr.prize));
            self.text(atlas, FontFace::Mono, &meta, x + 20.0 * sc, y + 252.0 * sc, 14.5 * sc, [0.86, 0.92, 0.98, 0.94]);

            // Personal best badge
            let bt = s.best_times_ms[i];
            let bp = s.best_places[i];
            let best_str = if bt > 0 {
                format!("BEST: P{}  ·  {}", bp, fmt_time_ms(bt))
            } else {
                "BEST: UNRACED".to_string()
            };
            self.text(atlas, FontFace::Mono, &best_str, x + 20.0 * sc, y + 280.0 * sc, 13.5 * sc, if bt > 0 { [0.42, 1.0, 0.62, 0.95] } else { [0.56, 0.64, 0.78, 0.82] });

            // Difficulty bar pips
            self.text(atlas, FontFace::Ui, "DIFFICULTY", x + 20.0 * sc, y + 314.0 * sc, 12.5 * sc, [0.68, 0.76, 0.88, 0.88]);
            for p in 0..6u8 {
                let pc = if p < tr.difficulty { [tr.accent[0], tr.accent[1], tr.accent[2], 1.0] } else { [0.18, 0.22, 0.30, 0.95] };
                self.rounded_rect(x + 20.0 * sc + p as f32 * 30.0 * sc, y + 334.0 * sc, 24.0 * sc, 12.0 * sc, 3.0 * sc, pc);
            }

            // Launch CTA chip
            let cta_w = 132.0 * sc;
            let cta_x = x + cw - cta_w - 20.0 * sc;
            let cta_y = y + ch - 52.0 * sc;
            let cta_bg = if sel { [tr.accent[0], tr.accent[1], tr.accent[2], 0.96] } else { [0.14, 0.19, 0.30, 0.92] };
            let cta_tc = if sel { [0.05, 0.06, 0.10, 1.0] } else { [0.92, 0.95, 1.0, 0.95] };
            self.rounded_rect(cta_x, cta_y, cta_w, 34.0 * sc, 7.0 * sc, cta_bg);
            self.text_centered(atlas, FontFace::Ui, if sel { "RACE NOW" } else { "SELECT" }, cta_x + cta_w * 0.5, cta_y + 8.0 * sc, 15.0 * sc, cta_tc);

            self.hits.push(UiHit {
                x,
                y,
                w: cw,
                h: ch,
                action: if sel { UiAction::StartTrack(i) } else { UiAction::SelectTrack(i) },
            });
        }
    }

    // =========================================================================
    // 3. GARAGE SHOWROOM & TUNING UPGRADES
    // =========================================================================
    fn draw_garage(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        let bike = &BIKES[s.garage_idx];
        let owned = (s.owned_mask & (1 << s.garage_idx)) != 0;
        let eq = s.selected_bike == s.garage_idx;

        self.text_shadow(atlas, FontFace::Display, "GARAGE & TUNING", 46.0 * sc, 28.0 * sc, 54.0 * sc, [1.0, 0.88, 0.34, 1.0], [0.0, 0.0, 0.0, 0.85], 3.0 * sc);
        self.glass_card(46.0 * sc, 94.0 * sc, 240.0 * sc, 42.0 * sc, 8.0 * sc, [0.05, 0.14, 0.10, 0.85], [0.28, 0.94, 0.54, 0.72]);
        self.text(atlas, FontFace::Mono, &format!("CASH  ${}", fmt_num(s.cash)), 64.0 * sc, 104.0 * sc, 20.0 * sc, [0.36, 1.0, 0.58, 1.0]);

        self.draw_back_button(atlas, w - 196.0 * sc, 34.0 * sc, sc);

        // Prev / Next bike buttons beneath showroom turntable
        let nav_y = h - 102.0 * sc;
        self.button(atlas, 46.0 * sc, nav_y, 160.0 * sc, 46.0 * sc, "< PREV (A)", false, [0.28, 0.72, 1.0], sc);
        self.hits.push(UiHit { x: 46.0 * sc, y: nav_y, w: 160.0 * sc, h: 46.0 * sc, action: UiAction::GaragePrevBike });
        self.text_centered(atlas, FontFace::Mono, &format!("{}/{}", s.garage_idx + 1, BIKES.len()), 260.0 * sc, nav_y + 14.0 * sc, 18.0 * sc, [0.82, 0.88, 0.98, 0.92]);
        self.button(atlas, 314.0 * sc, nav_y, 160.0 * sc, 46.0 * sc, "NEXT (D) >", false, [0.28, 0.72, 1.0], sc);
        self.hits.push(UiHit { x: 314.0 * sc, y: nav_y, w: 160.0 * sc, h: 46.0 * sc, action: UiAction::GarageNextBike });

        // Right glassmorphic spec + upgrades panel
        let px = w * 0.52;
        let py = 96.0 * sc;
        let pw = w - px - 46.0 * sc;
        let ph = h - py - 38.0 * sc;
        self.glass_card(px, py, pw, ph, 14.0 * sc, [0.05, 0.06, 0.12, 0.92], [bike.primary[0], bike.primary[1], bike.primary[2], 0.88]);

        // Bike header + status pill
        self.text(atlas, FontFace::Display, bike.name, px + 30.0 * sc, py + 24.0 * sc, 52.0 * sc, [1.0, 1.0, 1.0, 1.0]);
        self.text(atlas, FontFace::Ui, &format!("{} CLASS", bike.class_name), px + 32.0 * sc, py + 82.0 * sc, 16.0 * sc, [bike.accent[0], bike.accent[1], bike.accent[2], 1.0]);
        if eq {
            self.pill(px + pw - 140.0 * sc, py + 32.0 * sc, "EQUIPPED", atlas, 13.0 * sc, [0.06, 0.24, 0.14, 0.95], [0.34, 1.0, 0.58, 1.0], sc);
        } else if owned {
            self.pill(px + pw - 122.0 * sc, py + 32.0 * sc, "OWNED", atlas, 13.0 * sc, [0.08, 0.18, 0.30, 0.95], [0.32, 0.86, 1.0, 1.0], sc);
        }

        // Effective bike stats (including tuning upgrades!)
        let eng = s.upgrades[0] as f32;
        let arm = s.upgrades[1] as f32;
        let nit = s.upgrades[2] as u32;
        let hnd = s.upgrades[3] as f32;
        let eff_spd = bike.top_speed_kmh * (1.0 + eng * 0.04);
        let eff_acc = bike.accel * (1.0 + eng * 0.07) * 100.0;
        let eff_hnd = bike.handling * (1.0 + hnd * 0.06) * 100.0;
        let eff_hp = bike.max_health * (1.0 + arm * 0.12);
        let eff_nit = bike.max_nitro + nit / 2;

        let stats: [(&str, f32, String, [f32; 3]); 5] = [
            ("TOP SPEED", (eff_spd / 425.0).clamp(0.1, 1.0), format!("{:.0} KM/H", eff_spd), [1.0, 0.46, 0.16]),
            ("ACCELERATION", (eff_acc / 220.0).clamp(0.1, 1.0), format!("{:.0}%", eff_acc), [1.0, 0.84, 0.24]),
            ("HANDLING", (eff_hnd / 185.0).clamp(0.1, 1.0), format!("{:.0}%", eff_hnd), [0.16, 0.88, 1.0]),
            ("CHASSIS ARMOR", (eff_hp / 280.0).clamp(0.1, 1.0), format!("{:.0} HP", eff_hp), [0.28, 0.94, 0.54]),
            ("NITRO RESERVE", (eff_nit as f32 / 8.0).clamp(0.1, 1.0), format!("{} TANKS", eff_nit), [0.76, 0.42, 1.0]),
        ];

        for (i, (label, frac, val, col)) in stats.iter().enumerate() {
            let sy = py + (122.0 + i as f32 * 56.0) * sc;
            self.text(atlas, FontFace::Ui, label, px + 32.0 * sc, sy, 14.5 * sc, [0.78, 0.85, 0.96, 0.94]);
            let vw = atlas.measure(FontFace::Mono, val, 15.0 * sc);
            self.text(atlas, FontFace::Mono, val, px + pw - 32.0 * sc - vw, sy, 15.0 * sc, [1.0, 1.0, 1.0, 1.0]);
            self.rounded_rect(px + 32.0 * sc, sy + 24.0 * sc, pw - 64.0 * sc, 12.0 * sc, 6.0 * sc, [0.13, 0.16, 0.24, 0.95]);
            self.rounded_rect(px + 32.0 * sc, sy + 24.0 * sc, (pw - 64.0 * sc) * frac, 12.0 * sc, 6.0 * sc, [col[0], col[1], col[2], 1.0]);
        }

        // Primary buy/equip button
        let cta_y = py + 412.0 * sc;
        let cta_label = if eq {
            "EQUIPPED  ·  READY TO RACE".to_string()
        } else if owned {
            "EQUIP SUPERBIKE (ENTER)".to_string()
        } else if s.cash >= bike.price {
            format!("BUY FOR ${} (ENTER)", fmt_num(bike.price))
        } else {
            format!("NEED ${} MORE", fmt_num(bike.price - s.cash))
        };
        let cta_col = if eq {
            [0.20, 0.72, 0.42]
        } else if owned {
            [0.16, 0.74, 0.98]
        } else if s.cash >= bike.price {
            [1.0, 0.56, 0.14]
        } else {
            [0.46, 0.18, 0.20]
        };
        let cta_hov = self.is_hovered(px + 30.0 * sc, cta_y, pw - 60.0 * sc, 52.0 * sc);
        self.button(atlas, px + 30.0 * sc, cta_y, pw - 60.0 * sc, 52.0 * sc, &cta_label, cta_hov || owned || s.cash >= bike.price, cta_col, sc);
        self.hits.push(UiHit { x: px + 30.0 * sc, y: cta_y, w: pw - 60.0 * sc, h: 52.0 * sc, action: UiAction::GarageBuyOrEquip });

        // Workshop Tuning Upgrades section (4 interactive upgrade cards!)
        let up_y0 = py + 492.0 * sc;
        self.rect(px + 30.0 * sc, up_y0 - 12.0 * sc, pw - 60.0 * sc, 1.5 * sc, [0.30, 0.38, 0.54, 0.45]);
        self.text(atlas, FontFace::Display, "TUNING UPGRADES", px + 32.0 * sc, up_y0, 28.0 * sc, [1.0, 0.88, 0.34, 1.0]);
        self.text(atlas, FontFace::Mono, "APPLIED ACROSS ALL OWNED BIKES", px + 260.0 * sc, up_y0 + 10.0 * sc, 12.5 * sc, [0.64, 0.74, 0.88, 0.85]);

        let ugap = 14.0 * sc;
        let uw = (pw - 60.0 * sc - ugap) * 0.5;
        let uh = 128.0 * sc;
        for (i, u) in UPGRADES.iter().enumerate() {
            let ux = px + 30.0 * sc + (i % 2) as f32 * (uw + ugap);
            let uy = up_y0 + 44.0 * sc + (i / 2) as f32 * (uh + ugap);
            let lv = s.upgrades[i];
            let maxed = lv >= 4;
            let cost = upgrade_cost(i, lv);
            let can_buy = !maxed && s.cash >= cost;
            let hov = self.is_hovered(ux, uy, uw, uh);

            self.glass_card(ux, uy, uw, uh, 10.0 * sc, [0.08, 0.10, 0.18, 0.94], if hov && can_buy { [u.color[0], u.color[1], u.color[2], 1.0] } else { [0.28, 0.36, 0.52, 0.55] });
            self.text(atlas, FontFace::Ui, u.name, ux + 16.0 * sc, uy + 14.0 * sc, 18.0 * sc, [1.0, 1.0, 1.0, 1.0]);
            self.text(atlas, FontFace::Mono, &format!("LVL {}/4", lv), ux + uw - 84.0 * sc, uy + 16.0 * sc, 13.5 * sc, [u.color[0], u.color[1], u.color[2], 1.0]);
            self.text(atlas, FontFace::Ui, u.desc, ux + 16.0 * sc, uy + 38.0 * sc, 13.0 * sc, [0.68, 0.78, 0.90, 0.88]);

            // 4 level pips
            for p in 0..4u8 {
                let pc = if p < lv { [u.color[0], u.color[1], u.color[2], 1.0] } else { [0.18, 0.22, 0.32, 0.95] };
                self.rounded_rect(ux + 16.0 * sc + p as f32 * 44.0 * sc, uy + 62.0 * sc, 38.0 * sc, 8.0 * sc, 3.0 * sc, pc);
            }

            let ulbl = if maxed {
                "MAXED OUT".to_string()
            } else {
                format!("[{}] UPGRADE  ${}", i + 1, fmt_num(cost))
            };
            let ucol = if maxed {
                [0.24, 0.30, 0.38]
            } else if can_buy {
                u.color
            } else {
                [0.34, 0.20, 0.24]
            };
            self.rounded_rect(ux + 16.0 * sc, uy + 82.0 * sc, uw - 32.0 * sc, 32.0 * sc, 6.0 * sc, [ucol[0], ucol[1], ucol[2], if can_buy { 0.95 } else { 0.65 }]);
            let tc = if can_buy { [0.05, 0.06, 0.10, 1.0] } else { [0.85, 0.90, 0.96, 0.9] };
            self.text_centered(atlas, FontFace::Ui, &ulbl, ux + uw * 0.5, uy + 90.0 * sc, 13.5 * sc, tc);

            if !maxed {
                self.hits.push(UiHit { x: ux, y: uy, w: uw, h: uh, action: UiAction::BuyUpgrade(i) });
            }
        }
    }

    // =========================================================================
    // 4. CONTROLS REFERENCE SCREEN (Visual Keycaps!)
    // =========================================================================
    fn draw_controls(&mut self, _s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        self.rect(0.0, 0.0, w, h, [0.02, 0.04, 0.08, 0.88]);
        self.text_shadow(atlas, FontFace::Display, "CONTROLS & INPUT", 48.0 * sc, 30.0 * sc, 56.0 * sc, [0.28, 0.90, 1.0, 1.0], [0.0, 0.0, 0.0, 0.85], 3.0 * sc);
        self.text(atlas, FontFace::Ui, "Verified live bindings  ·  Zero-latency 120 Hz buffered input", 50.0 * sc, 94.0 * sc, 18.0 * sc, [0.74, 0.84, 0.96, 0.92]);
        self.draw_back_button(atlas, w - 196.0 * sc, 38.0 * sc, sc);

        let groups: [(&str, [f32; 3], &[(&str, &str)]); 4] = [
            (
                "DRIVING & STEERING",
                [1.0, 0.56, 0.16],
                &[
                    ("W / UP", "Accelerate (optional Auto-Gas in Settings)"),
                    ("S / DOWN", "Brake (slows bike; cancels coast)"),
                    ("A / LEFT", "Lean & steer left into apex"),
                    ("D / RIGHT", "Lean & steer right into apex"),
                ],
            ),
            (
                "COMBAT & WEAPONS",
                [1.0, 0.30, 0.32],
                &[
                    ("J / Z / LMB", "Strike Left (fist / chain / bat / katana)"),
                    ("L / X / RMB", "Strike Right (shove rivals into traffic!)"),
                    ("K / C", "Heavy Side Kick (high knockback)"),
                    ("Q / B / I", "Guard / Parry (steals rival weapon bare-handed)"),
                ],
            ),
            (
                "BOOST & RACE FLOW",
                [0.16, 0.90, 1.0],
                &[
                    ("SHIFT / SPACE", "Fire Nitro Afterburner (2.2s boost)"),
                    ("ESC / P", "Pause race (preserves countdown state)"),
                    ("ENTER", "Select / confirm menu action"),
                    ("R", "Instant restart from Pause / Results"),
                ],
            ),
            (
                "ENTERPRISE & SYSTEM",
                [0.34, 1.0, 0.56],
                &[
                    ("F3", "Toggle Live Diagnostics & Frame Histogram"),
                    ("F11", "Toggle Borderless Fullscreen"),
                    ("--diag", "CLI GPU, Audio & Save self-test report"),
                    ("--backend dx12|vulkan", "CLI explicit graphics API override"),
                ],
            ),
        ];

        let gap = 28.0 * sc;
        let cw = (w - 96.0 * sc - gap) * 0.5;
        let ch = 360.0 * sc;
        for (idx, (title, accent, rows)) in groups.iter().enumerate() {
            let x = 48.0 * sc + (idx % 2) as f32 * (cw + gap);
            let y = 152.0 * sc + (idx / 2) as f32 * (ch + gap);
            self.glass_card(x, y, cw, ch, 14.0 * sc, [0.05, 0.07, 0.13, 0.92], [accent[0], accent[1], accent[2], 0.55]);
            self.rect(x + 24.0 * sc, y, cw - 48.0 * sc, 4.0 * sc, [accent[0], accent[1], accent[2], 0.95]);
            self.text(atlas, FontFace::Display, title, x + 28.0 * sc, y + 24.0 * sc, 30.0 * sc, [accent[0], accent[1], accent[2], 1.0]);

            for (r, (key, desc)) in rows.iter().enumerate() {
                let ry = y + (88.0 + r as f32 * 64.0) * sc;
                self.rounded_rect(x + 24.0 * sc, ry, 250.0 * sc, 44.0 * sc, 8.0 * sc, [0.12, 0.16, 0.25, 0.95]);
                self.rect(x + 24.0 * sc, ry + 41.0 * sc, 250.0 * sc, 3.0 * sc, [accent[0], accent[1], accent[2], 0.72]);
                self.text_centered(atlas, FontFace::Mono, key, x + 149.0 * sc, ry + 13.0 * sc, 15.0 * sc, [1.0, 1.0, 1.0, 1.0]);
                self.text(atlas, FontFace::Ui, desc, x + 296.0 * sc, ry + 12.0 * sc, 17.5 * sc, [0.84, 0.90, 0.98, 0.95]);
            }
        }
    }

    // =========================================================================
    // 5. SETTINGS SCREEN (Persisted Atomically to %LOCALAPPDATA%)
    // =========================================================================
    fn draw_settings(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        self.rect(0.0, 0.0, w, h, [0.02, 0.04, 0.08, 0.88]);
        self.text_shadow(atlas, FontFace::Display, "SETTINGS", 48.0 * sc, 30.0 * sc, 56.0 * sc, [1.0, 0.88, 0.34, 1.0], [0.0, 0.0, 0.0, 0.85], 3.0 * sc);
        self.text(atlas, FontFace::Ui, "Use Up / Down to choose a setting, Left / Right to change it", 50.0 * sc, 94.0 * sc, 17.5 * sc, [0.74, 0.84, 0.96, 0.92]);
        self.draw_back_button(atlas, w - 196.0 * sc, 38.0 * sc, sc);

        let px = 48.0 * sc;
        let py = 148.0 * sc;
        let pw = w - 96.0 * sc;
        let ph = h - py - 96.0 * sc;
        self.glass_card(px, py, pw, ph, 14.0 * sc, [0.05, 0.07, 0.13, 0.92], [0.36, 0.50, 0.72, 0.55]);

        let pacing_name = match s.frame_pacing {
            0 => "LOW LATENCY",
            1 => "VSYNC",
            2 => "CAP 120 FPS",
            3 => "CAP 180 FPS",
            _ => "UNCAPPED",
        };
        let backend_name = match s.backend_pref {
            0 => "AUTO (VULKAN/DX12)",
            1 => "VULKAN (NEXT LAUNCH)",
            _ => "DX12 (NEXT LAUNCH)",
        };

        let rows: [(&str, &str, String, UiAction, bool); 10] = [
            ("DISPLAY MODE",         "Borderless fullscreen or 1080p window",          if s.fullscreen { "FULLSCREEN".into() } else { "WINDOWED".into() },       UiAction::SettingToggleFullscreen, s.fullscreen),
            ("FRAME PACING",         "Balances smoothness, input latency & power",     pacing_name.into(),                                                        UiAction::SettingCycleFramePacing, true),
            ("GRAPHICS API",         "Preferred wgpu hardware backend",                backend_name.into(),                                                       UiAction::SettingCycleBackend,     true),
            ("RENDER SCALE",         "Internal 3D resolution (75% boost / 125% sharp)",format!("{}%", s.render_scale_pct),                                        UiAction::SettingCycleRenderScale, true),
            ("MASTER VOLUME",        "Inline-4 engine, combat SFX & siren bus",        format!("{:.0}%", s.master_volume * 100.0),                              UiAction::SettingVolumeDelta(1),   s.master_volume > 0.01),
            ("SYNTH-ROCK MUSIC",     "128 BPM procedural FM soundtrack",               if s.music_enabled { "ENABLED".into() } else { "MUTED".into() },           UiAction::SettingToggleMusic,      s.music_enabled),
            ("AUTO-GAS",             "Automatically hold throttle (S brakes)",         if s.auto_gas { "ON".into() } else { "OFF".into() },                       UiAction::SettingToggleAutoGas,    s.auto_gas),
            ("STEERING SENSITIVITY", "Lateral lean responsiveness multiplier",         format!("{:.1}x", s.steer_sens),                                           UiAction::SettingSteerDelta(1),    true),
            ("DIAGNOSTICS OVERLAY",  "Show live F3 frame-time histogram & telemetry",  if s.show_telemetry { "SHOWN".into() } else { "HIDDEN".into() },           UiAction::SettingToggleTelemetry,  s.show_telemetry),
            ("REDUCED MOTION", "Steady camera and reduced screen effects", if s.reduce_motion { "ON".into() } else { "OFF".into() }, UiAction::SettingToggleReduceMotion, s.reduce_motion),
        ];

        let row_h = ((ph - 44.0 * sc) / rows.len() as f32).min(80.0 * sc);
        for (i, (title, desc, val, action, active)) in rows.iter().enumerate() {
            let ry = py + 22.0 * sc + i as f32 * row_h;
            let is_sel = s.settings_idx == i;
            let hov = self.is_hovered(px + 20.0 * sc, ry, pw - 40.0 * sc, row_h - 8.0 * sc);
            if is_sel || hov {
                self.rounded_rect(px + 20.0 * sc, ry, pw - 40.0 * sc, row_h - 8.0 * sc, 8.0 * sc, [0.11, 0.16, 0.28, 0.90]);
                self.rect(px + 20.0 * sc, ry + 8.0 * sc, 4.0 * sc, row_h - 24.0 * sc, [1.0, 0.56, 0.16, 1.0]);
            }
            self.text(atlas, FontFace::Ui, title, px + 44.0 * sc, ry + 12.0 * sc, 18.5 * sc, [1.0, 1.0, 1.0, 1.0]);
            self.text(atlas, FontFace::Ui, desc, px + 44.0 * sc, ry + 38.0 * sc, 13.5 * sc, [0.66, 0.76, 0.90, 0.88]);

            // Interactive value control on right
            let vx = px + pw - 360.0 * sc;
            let vw = 316.0 * sc;
            let vh = row_h - 26.0 * sc;
            let vy = ry + 9.0 * sc;
            if matches!(i, 4 | 7) {
                // - [value] + stepper
                let minus_act = if i == 4 { UiAction::SettingVolumeDelta(-1) } else { UiAction::SettingSteerDelta(-1) };
                let plus_act = if i == 4 { UiAction::SettingVolumeDelta(1) } else { UiAction::SettingSteerDelta(1) };
                self.button(atlas, vx, vy, 58.0 * sc, vh, "-", false, [0.35, 0.70, 1.0], sc);
                self.hits.push(UiHit { x: vx, y: vy, w: 58.0 * sc, h: vh, action: minus_act });
                self.rounded_rect(vx + 68.0 * sc, vy, vw - 136.0 * sc, vh, 7.0 * sc, [0.09, 0.13, 0.22, 0.96]);
                self.text_centered(atlas, FontFace::Mono, val, vx + vw * 0.5, vy + vh * 0.5 - 8.0 * sc, 17.0 * sc, [1.0, 1.0, 1.0, 1.0]);
                self.button(atlas, vx + vw - 58.0 * sc, vy, 58.0 * sc, vh, "+", false, [0.35, 0.70, 1.0], sc);
                self.hits.push(UiHit { x: vx + vw - 58.0 * sc, y: vy, w: 58.0 * sc, h: vh, action: plus_act });
            } else {
                let col = if *active { [0.16, 0.82, 0.98] } else { [0.38, 0.44, 0.56] };
                self.button(atlas, vx, vy, vw, vh, val, *active, col, sc);
                self.hits.push(UiHit { x: vx, y: vy, w: vw, h: vh, action: *action });
            }
        }

        // Bottom reset defaults + save confirmation bar
        let rst_y = h - 74.0 * sc;
        self.button(atlas, 48.0 * sc, rst_y, 260.0 * sc, 44.0 * sc, "RESET DEFAULTS", s.settings_idx == rows.len(), [1.0, 0.38, 0.32], sc);
        self.hits.push(UiHit { x: 48.0 * sc, y: rst_y, w: 260.0 * sc, h: 44.0 * sc, action: UiAction::SettingResetDefaults });
        let foot = format!("ACTIVE: {} ({})   ·   RESOLUTION: {}x{}   ·   SAVE: {}", s.backend_name, s.adapter_name, s.render_w, s.render_h, s.save_status);
        self.text(atlas, FontFace::Mono, &foot, 340.0 * sc, rst_y + 13.0 * sc, 14.0 * sc, [0.68, 0.80, 0.94, 0.88]);
    }

    // =========================================================================
    // 6. RACING HUD
    // =========================================================================
    fn draw_race(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32, hide_overlays: bool) {
        // ---------- TOP-LEFT: Position, KOs, Bounty & Police Heat ----------
        self.glass_card(24.0 * sc, 20.0 * sc, 286.0 * sc, 122.0 * sc, 10.0 * sc, [0.03, 0.05, 0.11, 0.82], [1.0, 0.62, 0.18, 0.72]);
        self.text(atlas, FontFace::Display, &format!("{}/{}", s.place, s.total_racers), 42.0 * sc, 26.0 * sc, 54.0 * sc, [1.0, 1.0, 1.0, 1.0]);
        self.text(atlas, FontFace::Mono, "POS", 240.0 * sc, 44.0 * sc, 13.0 * sc, [1.0, 0.76, 0.32, 0.9]);
        self.text(atlas, FontFace::Mono, &format!("KO {}   +${}", s.race_kos, fmt_num(s.bounty)), 44.0 * sc, 82.0 * sc, 16.0 * sc, [0.42, 1.0, 0.60, 1.0]);

        // Heat pips + live flashing police badge
        for i in 0..3u8 {
            let on = i < s.heat;
            let strobe = s.cop_active && ((s.ui_time * 12.0).sin() > 0.0);
            let col = if on && strobe {
                [1.0, 0.18, 0.22, 1.0]
            } else if on {
                [0.24, 0.56, 1.0, 1.0]
            } else {
                [0.18, 0.22, 0.30, 0.9]
            };
            self.rounded_rect(44.0 * sc + i as f32 * 30.0 * sc, 110.0 * sc, 24.0 * sc, 12.0 * sc, 3.0 * sc, col);
        }
        if s.cop_active {
            let sc_col = if (s.ui_time * 10.0).sin() > 0.0 { [1.0, 0.24, 0.24, 1.0] } else { [0.24, 0.64, 1.0, 1.0] };
            self.text(atlas, FontFace::Mono, &format!("CHASE {:.0}%", s.cop_prox * 100.0), 144.0 * sc, 108.0 * sc, 13.0 * sc, sc_col);
        }
        if s.bust_progress > 0.02 {
            self.rounded_rect(44.0 * sc, 128.0 * sc, 246.0 * sc, 6.0 * sc, 3.0 * sc, [0.2, 0.06, 0.08, 0.9]);
            self.rounded_rect(44.0 * sc, 128.0 * sc, 246.0 * sc * s.bust_progress.clamp(0.0, 1.0), 6.0 * sc, 3.0 * sc, [1.0, 0.16, 0.18, 1.0]);
        }

        // ---------- TOP-CENTER: Digital Rearview Mirror ----------
        let mw = 300.0 * sc;
        let mx = (w - mw) * 0.5;
        let my = 20.0 * sc;
        self.glass_card(mx, my, mw, 70.0 * sc, 10.0 * sc, [0.02, 0.04, 0.09, 0.84], [0.42, 0.58, 0.80, 0.65]);
        self.text_centered(atlas, FontFace::Mono, "REAR VIEW", w * 0.5, my + 7.0 * sc, 11.5 * sc, [0.68, 0.80, 0.96, 0.85]);
        self.rect(mx + mw * 0.5 - 1.0 * sc, my + 24.0 * sc, 2.0 * sc, 38.0 * sc, [0.96, 0.78, 0.24, 0.55]);
        for &(rx, dist, rgb, is_cop) in &s.mirror_blips {
            let bx = mx + mw * 0.5 + rx * (mw * 0.44);
            let by = my + 56.0 * sc - dist * 24.0 * sc;
            let sz = (8.5 - dist * 3.5).max(3.5) * sc;
            let col = if is_cop && (s.ui_time * 16.0).sin() > 0.0 { [1.0, 0.18, 0.18, 1.0] } else { [rgb[0], rgb[1], rgb[2], 0.95] };
            self.rounded_rect(bx - sz * 0.5, by - sz * 0.5, sz, sz, sz * 0.3, col);
        }

        // ---------- TOP-RIGHT: 120-Biker Progress Bar + Runtime Pill ----------
        let pw = 360.0 * sc;
        let px = w - pw - 24.0 * sc;
        self.glass_card(px, 20.0 * sc, pw, 72.0 * sc, 10.0 * sc, [0.03, 0.05, 0.11, 0.82], [0.42, 0.58, 0.82, 0.65]);
        self.text(atlas, FontFace::Mono, &format!("{:.0}%   {} AI   {}", s.progress * 100.0, s.ai_bikers, fmt_time_s(s.race_time)), px + 18.0 * sc, 31.0 * sc, 15.0 * sc, [0.92, 0.95, 1.0, 0.96]);
        let bx = px + 18.0 * sc;
        let by = 60.0 * sc;
        let bw = pw - 36.0 * sc;
        self.rounded_rect(bx, by, bw, 10.0 * sc, 5.0 * sc, [0.14, 0.18, 0.28, 0.95]);
        self.rounded_rect(bx, by, bw * s.progress, 10.0 * sc, 5.0 * sc, [0.16, 0.84, 1.0, 0.55]);
        for &(rp, rgb, is_cop) in &s.racer_progress {
            let dot_c = if is_cop { [1.0, 0.22, 0.26, 0.95] } else { [rgb[0], rgb[1], rgb[2], 0.80] };
            self.rect(bx + bw * rp - 1.5 * sc, by - 2.0 * sc, 3.0 * sc, 14.0 * sc, dot_c);
        }
        self.rounded_rect(bx + bw * s.progress - 4.0 * sc, by - 6.0 * sc, 8.0 * sc, 22.0 * sc, 3.0 * sc, [1.0, 0.90, 0.28, 1.0]);

        self.draw_runtime_pill(s, atlas, w - 340.0 * sc, 102.0 * sc, sc);

        // ---------- BOTTOM-LEFT: Armor, Weapon & Focused Rival ----------
        let by0 = h - 122.0 * sc;
        self.glass_card(24.0 * sc, by0, 344.0 * sc, 98.0 * sc, 10.0 * sc, [0.03, 0.05, 0.11, 0.84], [0.42, 0.58, 0.82, 0.65]);
        let hp_frac = (s.health / s.max_health.max(1.0)).clamp(0.0, 1.0);
        self.text(atlas, FontFace::Mono, &format!("ARMOR  {:.0}/{:.0}", s.health, s.max_health), 44.0 * sc, by0 + 13.0 * sc, 14.5 * sc, [0.88, 0.93, 1.0, 1.0]);
        self.rounded_rect(44.0 * sc, by0 + 36.0 * sc, 304.0 * sc, 14.0 * sc, 6.0 * sc, [0.14, 0.17, 0.25, 0.95]);
        self.rounded_rect(44.0 * sc, by0 + 36.0 * sc, 304.0 * sc * hp_frac, 14.0 * sc, 6.0 * sc, if hp_frac > 0.35 { [0.26, 0.94, 0.48, 1.0] } else { [1.0, 0.24, 0.20, 1.0] });
        let wd = weapon_def(s.weapon);
        let wl = if s.weapon_max_dur > 0 { format!("{}   {}/{}", wd.name, s.weapon_dur, s.weapon_max_dur) } else { wd.name.to_string() };
        self.text(atlas, FontFace::Ui, &wl, 44.0 * sc, by0 + 62.0 * sc, 17.5 * sc, [wd.color[0], wd.color[1], wd.color[2], 1.0]);

        if !hide_overlays {
            if let Some(ref fname) = s.focused_name {
                let fy = by0 - 76.0 * sc;
                let border = if s.focused_is_cop { [1.0, 0.28, 0.28, 0.9] } else { [1.0, 0.62, 0.22, 0.85] };
                self.glass_card(24.0 * sc, fy, 344.0 * sc, 64.0 * sc, 10.0 * sc, [0.06, 0.04, 0.08, 0.86], border);
                self.text(atlas, FontFace::Ui, fname, 44.0 * sc, fy + 10.0 * sc, 16.0 * sc, border);
                let ff = (s.focused_hp / s.focused_max_hp.max(1.0)).clamp(0.0, 1.0);
                self.rounded_rect(44.0 * sc, fy + 38.0 * sc, 304.0 * sc, 12.0 * sc, 5.0 * sc, [0.16, 0.14, 0.20, 0.95]);
                self.rounded_rect(44.0 * sc, fy + 38.0 * sc, 304.0 * sc * ff, 12.0 * sc, 5.0 * sc, [1.0, 0.36, 0.22, 1.0]);
            }
        }

        // ---------- BOTTOM-RIGHT: Analog Tachometer & Nitro ----------
        let cx = w - 132.0 * sc;
        let cy = h - 118.0 * sc;
        let r = 88.0 * sc;
        self.circle_filled(cx, cy, r + 6.0 * sc, 40, [0.03, 0.05, 0.11, 0.86]);
        let segs = 32usize;
        let a0 = 135.0_f32.to_radians();
        let sweep = 270.0_f32.to_radians();
        for i in 0..segs {
            let t0 = i as f32 / segs as f32;
            let t1 = (i + 1) as f32 / segs as f32;
            let ang0 = a0 + sweep * t0;
            let ang1 = a0 + sweep * t1;
            let col = if t0 > 0.80 {
                [1.0, 0.22, 0.20, 0.95]
            } else if s.nitro_active {
                [0.18, 0.94, 1.0, 0.96]
            } else if t0 <= s.rpm_norm {
                [1.0, 0.72 - t0 * 0.30, 0.16, 0.96]
            } else {
                [0.20, 0.24, 0.34, 0.80]
            };
            self.arc_seg(cx, cy, r - 11.0 * sc, r, ang0, ang1, col);
        }
        let na = a0 + sweep * s.rpm_norm.clamp(0.0, 1.0);
        self.thick_line(cx, cy, cx + na.cos() * (r - 18.0 * sc), cy + na.sin() * (r - 18.0 * sc), 4.0 * sc, [1.0, 0.26, 0.16, 1.0]);
        self.text_centered(atlas, FontFace::Display, &format!("{:.0}", s.speed_kmh), cx, cy - 8.0 * sc, 48.0 * sc, if s.nitro_active { [0.28, 0.96, 1.0, 1.0] } else { [1.0, 1.0, 1.0, 1.0] });
        self.text_centered(atlas, FontFace::Mono, "KM/H", cx, cy + 40.0 * sc, 12.0 * sc, [0.76, 0.84, 0.96, 0.92]);
        self.rounded_rect(cx - 24.0 * sc, cy + 58.0 * sc, 48.0 * sc, 22.0 * sc, 5.0 * sc, [0.14, 0.18, 0.28, 0.96]);
        self.text_centered(atlas, FontFace::Mono, &format!("G{}", s.gear), cx, cy + 62.0 * sc, 14.0 * sc, [1.0, 0.88, 0.32, 1.0]);

        // Nitro bar left of tach
        let nx = cx - 304.0 * sc;
        let ny = h - 82.0 * sc;
        self.glass_card(nx, ny, 196.0 * sc, 58.0 * sc, 10.0 * sc, [0.03, 0.05, 0.11, 0.84], [0.16, 0.86, 1.0, 0.72]);
        self.text(atlas, FontFace::Mono, "NITRO", nx + 16.0 * sc, ny + 12.0 * sc, 14.0 * sc, [0.46, 0.94, 1.0, 1.0]);
        for t in 0..s.nitro_tanks.min(6) {
            self.rounded_rect(nx + 82.0 * sc + t as f32 * 16.0 * sc, ny + 12.0 * sc, 12.0 * sc, 13.0 * sc, 3.0 * sc, [0.16, 0.90, 1.0, 1.0]);
        }
        self.rounded_rect(nx + 16.0 * sc, ny + 34.0 * sc, 164.0 * sc, 12.0 * sc, 5.0 * sc, [0.12, 0.18, 0.28, 0.95]);
        self.rounded_rect(nx + 16.0 * sc, ny + 34.0 * sc, 164.0 * sc * s.nitro_fuel.clamp(0.0, 1.0), 12.0 * sc, 5.0 * sc, [0.18, 0.92, 1.0, 1.0]);

        if hide_overlays {
            return;
        }

        // Combat target prompts
        if s.hit_l {
            self.rounded_rect(w * 0.34 - 56.0 * sc, h * 0.52, 112.0 * sc, 38.0 * sc, 8.0 * sc, [1.0, 0.36, 0.14, 0.94]);
            self.text_centered(atlas, FontFace::Ui, "J  ·  HIT", w * 0.34, h * 0.52 + 10.0 * sc, 17.0 * sc, [1.0, 1.0, 1.0, 1.0]);
        }
        if s.hit_r {
            self.rounded_rect(w * 0.66 - 56.0 * sc, h * 0.52, 112.0 * sc, 38.0 * sc, 8.0 * sc, [1.0, 0.36, 0.14, 0.94]);
            self.text_centered(atlas, FontFace::Ui, "L  ·  HIT", w * 0.66, h * 0.52 + 10.0 * sc, 17.0 * sc, [1.0, 1.0, 1.0, 1.0]);
        }

        // World-space popups
        for (sx, sy, txt, rgb, alpha) in &s.popups {
            self.text_shadow(atlas, FontFace::Display, txt, *sx * w - atlas.measure(FontFace::Display, txt, 28.0 * sc) * 0.5, *sy * h, 28.0 * sc, [rgb[0], rgb[1], rgb[2], *alpha], [0.0, 0.0, 0.0, *alpha * 0.85], 2.0 * sc);
        }

        if s.screen == GameScreen::Countdown && s.countdown > 0.0 && s.banner.is_empty() {
            let number = format!("{:.0}", s.countdown.ceil());
            self.text_centered(atlas, FontFace::Display, &number, w * 0.5, h * 0.26, 68.0 * sc, [1.0, 0.88, 0.28, 1.0]);
        }
        // Center banner
        if s.banner_alpha > 0.02 && !s.banner.is_empty() {
            let a = s.banner_alpha.clamp(0.0, 1.0);
            self.text_shadow(
                atlas,
                FontFace::Display,
                &s.banner,
                (w - atlas.measure(FontFace::Display, &s.banner, 68.0 * sc)) * 0.5,
                h * 0.25,
                68.0 * sc,
                [s.banner_color[0], s.banner_color[1], s.banner_color[2], a],
                [0.0, 0.0, 0.0, a * 0.88],
                4.0 * sc,
            );
        }
    }

    // =========================================================================
    // 7. ENTERPRISE F3 DIAGNOSTICS OVERLAY (Live Frame-Time Histogram!)
    // =========================================================================
    fn draw_telemetry_overlay(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, _h: f32, sc: f32) {
        let ow = 410.0 * sc;
        let oh = 248.0 * sc;
        let ox = w - ow - 24.0 * sc;
        let oy = 158.0 * sc;
        self.glass_card(ox, oy, ow, oh, 10.0 * sc, [0.02, 0.04, 0.09, 0.90], [0.18, 0.92, 0.58, 0.72]);
        self.text(atlas, FontFace::Mono, "DIAGNOSTICS  [F3]", ox + 16.0 * sc, oy + 12.0 * sc, 13.5 * sc, [0.34, 1.0, 0.62, 1.0]);
        self.text(atlas, FontFace::Mono, &format!("v{}", s.app_version), ox + ow - 68.0 * sc, oy + 12.0 * sc, 12.5 * sc, [0.68, 0.80, 0.94, 0.85]);

        let lines = [
            format!("API / GPU : {}  ·  {}", s.backend_name, truncate(&s.adapter_name, 22)),
            format!("RES / SCL : {}x{} ({}%)", s.render_w, s.render_h, s.render_scale_pct),
            format!("FRAME MS  : {:.2}  (p50 {:.1} / p95 {:.1} / p99 {:.1})", s.frame_ms, s.p50_ms, s.p95_ms, s.p99_ms),
            format!("SCENE     : {} DRAWS  ·  {} INST  ·  {} AI  ·  {} RD", s.draw_calls, s.total_instances, s.ai_bikers, s.ragdoll_count),
            format!("STORAGE   : {}  ·  PACING {}", s.save_status, s.frame_pacing),
        ];
        for (i, line) in lines.iter().enumerate() {
            self.text(atlas, FontFace::Mono, line, ox + 16.0 * sc, oy + (36.0 + i as f32 * 20.0) * sc, 12.0 * sc, [0.84, 0.92, 0.98, 0.94]);
        }

        // Frame-time sparkline histogram (target 5.5ms = 180 FPS, 16.6ms = 60 FPS)
        let gx = ox + 16.0 * sc;
        let gy = oy + 148.0 * sc;
        let gw = ow - 32.0 * sc;
        let gh = 84.0 * sc;
        self.rounded_rect(gx, gy, gw, gh, 6.0 * sc, [0.05, 0.08, 0.14, 0.95]);
        // Reference lines
        let y_60 = gy + gh - (16.6 / 24.0) * gh;
        let y_180 = gy + gh - (5.55 / 24.0) * gh;
        self.rect(gx, y_60, gw, 1.0 * sc, [1.0, 0.34, 0.28, 0.45]);
        self.rect(gx, y_180, gw, 1.0 * sc, [0.28, 1.0, 0.56, 0.45]);
        if !s.frame_history.is_empty() {
            let bw = gw / s.frame_history.len().max(1) as f32;
            for (i, &ms) in s.frame_history.iter().enumerate() {
                let fh = ((ms / 24.0).clamp(0.03, 1.0)) * gh;
                let col = if ms <= 6.5 {
                    [0.24, 0.96, 0.56, 0.92]
                } else if ms <= 16.8 {
                    [1.0, 0.80, 0.24, 0.92]
                } else {
                    [1.0, 0.26, 0.22, 0.95]
                };
                self.rect(gx + i as f32 * bw, gy + gh - fh, (bw - 0.5).max(1.0), fh, col);
            }
        }
        self.text(atlas, FontFace::Mono, "60Hz", gx + 6.0 * sc, y_60 - 13.0 * sc, 10.5 * sc, [1.0, 0.52, 0.48, 0.85]);
        self.text(atlas, FontFace::Mono, "180Hz", gx + 6.0 * sc, y_180 - 13.0 * sc, 10.5 * sc, [0.42, 1.0, 0.68, 0.85]);
    }

    // =========================================================================
    // 8. MODALS (Pause, Results, Wrecked, Busted)
    // =========================================================================
    fn draw_modal_bg(&mut self, w: f32, h: f32) {
        self.rect(0.0, 0.0, w, h, [0.02, 0.03, 0.07, 0.74]);
    }

    fn draw_pause(&mut self, _s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        let bw = 480.0 * sc;
        let bh = 380.0 * sc;
        let bx = (w - bw) * 0.5;
        let by = (h - bh) * 0.5;
        self.glass_card(bx, by, bw, bh, 16.0 * sc, [0.05, 0.07, 0.14, 0.96], [1.0, 0.78, 0.26, 0.88]);
        self.text_centered(atlas, FontFace::Display, "PAUSED", w * 0.5, by + 28.0 * sc, 54.0 * sc, [1.0, 0.88, 0.34, 1.0]);

        let btns: [(&str, [f32; 3], UiAction); 4] = [
            ("RESUME  (ESC)",        [0.24, 0.90, 0.52], UiAction::PauseResume),
            ("SETTINGS  (O)",        [0.24, 0.78, 1.00], UiAction::OpenSettings),
            ("RESTART RACE  (R)",    [1.00, 0.56, 0.18], UiAction::PauseRestart),
            ("RETURN TO TITLE  (M)", [0.52, 0.58, 0.72], UiAction::PauseQuitToTitle),
        ];
        for (i, (label, col, act)) in btns.iter().enumerate() {
            let y = by + (112.0 + i as f32 * 62.0) * sc;
            let hov = self.is_hovered(bx + 44.0 * sc, y, bw - 88.0 * sc, 48.0 * sc);
            self.button(atlas, bx + 44.0 * sc, y, bw - 88.0 * sc, 48.0 * sc, label, hov || i == 0, *col, sc);
            self.hits.push(UiHit { x: bx + 44.0 * sc, y, w: bw - 88.0 * sc, h: 48.0 * sc, action: *act });
        }
    }

    fn draw_results(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32) {
        let bw = 580.0 * sc;
        let bh = 440.0 * sc;
        let bx = (w - bw) * 0.5;
        let by = (h - bh) * 0.5;
        let col = if s.place == 1 { [1.0, 0.84, 0.24] } else { [0.22, 0.86, 1.0] };
        self.glass_card(bx, by, bw, bh, 16.0 * sc, [0.05, 0.07, 0.14, 0.96], [col[0], col[1], col[2], 0.92]);
        self.text_centered(atlas, FontFace::Display, if s.place == 1 { "VICTORY!" } else { "RACE COMPLETE" }, w * 0.5, by + 28.0 * sc, 56.0 * sc, [col[0], col[1], col[2], 1.0]);

        let rows = [
            ("FINISH POSITION", format!("P{}  /  {}", s.place, s.total_racers), [1.0, 1.0, 1.0, 1.0]),
            ("RACE TIME", fmt_time_s(s.race_time), [0.88, 0.94, 1.0, 1.0]),
            ("KNOCKOUTS", format!("{}", s.race_kos), [1.0, 0.58, 0.28, 1.0]),
            ("PRIZE + BOUNTY", format!("+${}   (+${})", fmt_num(s.last_prize), fmt_num(s.bounty)), [0.34, 1.0, 0.56, 1.0]),
            ("CLOSE CALLS", format!("{}", s.near_misses), [0.42, 0.90, 1.0, 1.0]),
        ];
        for (i, (k, v, vc)) in rows.iter().enumerate() {
            let ry = by + (116.0 + i as f32 * 44.0) * sc;
            self.text(atlas, FontFace::Ui, k, bx + 48.0 * sc, ry, 17.5 * sc, [0.74, 0.82, 0.94, 0.92]);
            let vw = atlas.measure(FontFace::Mono, v, 19.0 * sc);
            self.text(atlas, FontFace::Mono, v, bx + bw - 48.0 * sc - vw, ry, 19.0 * sc, *vc);
        }

        let ny = by + bh - 82.0 * sc;
        let hw = (bw - 112.0 * sc) * 0.5;
        self.button(atlas, bx + 48.0 * sc, ny, hw, 50.0 * sc, "NEXT HIGHWAY (N)", true, [0.24, 0.92, 0.54], sc);
        self.hits.push(UiHit { x: bx + 48.0 * sc, y: ny, w: hw, h: 50.0 * sc, action: UiAction::ResultNextTrack });
        self.button(atlas, bx + 64.0 * sc + hw, ny, hw, 50.0 * sc, "RETRY (R)", false, [1.0, 0.56, 0.18], sc);
        self.hits.push(UiHit { x: bx + 64.0 * sc + hw, y: ny, w: hw, h: 50.0 * sc, action: UiAction::ResultRetry });
    }

    fn draw_fail(&mut self, s: &HudSnapshot, atlas: &FontAtlas, w: f32, h: f32, sc: f32, busted: bool) {
        let bw = 540.0 * sc;
        let bh = 320.0 * sc;
        let bx = (w - bw) * 0.5;
        let by = (h - bh) * 0.5;
        let col = if busted { [0.28, 0.58, 1.0] } else { [1.0, 0.24, 0.22] };
        self.glass_card(bx, by, bw, bh, 16.0 * sc, [0.06, 0.04, 0.09, 0.96], [col[0], col[1], col[2], 0.95]);
        self.text_centered(atlas, FontFace::Display, if busted { "BUSTED!" } else { "WRECKED!" }, w * 0.5, by + 34.0 * sc, 64.0 * sc, [col[0], col[1], col[2], 1.0]);
        self.text_centered(atlas, FontFace::Mono, &format!("KOS: {}   ·   BOUNTY BANKED: ${}", s.race_kos, fmt_num(s.bounty)), w * 0.5, by + 132.0 * sc, 18.0 * sc, [0.92, 0.95, 1.0, 0.95]);
        let ny = by + bh - 84.0 * sc;
        let hw = (bw - 112.0 * sc) * 0.5;
        self.button(atlas, bx + 48.0 * sc, ny, hw, 50.0 * sc, "RETRY (ENTER)", true, col, sc);
        self.hits.push(UiHit { x: bx + 48.0 * sc, y: ny, w: hw, h: 50.0 * sc, action: UiAction::ResultRetry });
        self.button(atlas, bx + 64.0 * sc + hw, ny, hw, 50.0 * sc, "TITLE (ESC)", false, [0.54, 0.60, 0.74], sc);
        self.hits.push(UiHit { x: bx + 64.0 * sc + hw, y: ny, w: hw, h: 50.0 * sc, action: UiAction::BackToTitle });
    }

    // =========================================================================
    // REUSABLE UI PRIMITIVES
    // =========================================================================
    fn draw_runtime_pill(&mut self, s: &HudSnapshot, atlas: &FontAtlas, x: f32, y: f32, sc: f32) {
        self.glass_card(x, y, 316.0 * sc, 44.0 * sc, 9.0 * sc, [0.03, 0.05, 0.11, 0.84], [0.18, 0.92, 0.56, 0.72]);
        let col = if s.fps >= 120.0 {
            [0.35, 1.0, 0.56, 1.0]
        } else if s.fps >= 55.0 {
            [1.0, 0.86, 0.30, 1.0]
        } else {
            [1.0, 0.34, 0.28, 1.0]
        };
        let txt = if s.fps <= 0.0 {
            s.backend_name.to_string()
        } else if s.ragdoll_count > 0 {
            format!("{}  ·  {:.0} FPS  {:.1}ms  ·  {}RD", s.backend_name, s.fps, s.frame_ms, s.ragdoll_count)
        } else {
            format!("{}  ·  {:.0} FPS  {:.1}ms", s.backend_name, s.fps, s.frame_ms)
        };
        self.text_centered(atlas, FontFace::Mono, &txt, x + 158.0 * sc, y + 14.0 * sc, 15.0 * sc, col);
    }

    fn draw_back_button(&mut self, atlas: &FontAtlas, x: f32, y: f32, sc: f32) {
        let hov = self.is_hovered(x, y, 148.0 * sc, 42.0 * sc);
        self.button(atlas, x, y, 148.0 * sc, 42.0 * sc, "< BACK (ESC)", hov, [0.55, 0.68, 0.88], sc);
        self.hits.push(UiHit { x, y, w: 148.0 * sc, h: 42.0 * sc, action: UiAction::BackToTitle });
    }

    fn button(&mut self, atlas: &FontAtlas, x: f32, y: f32, w: f32, h: f32, label: &str, primary: bool, accent: [f32; 3], sc: f32) {
        let hov = self.is_hovered(x, y, w, h);
        let bg = if primary {
            [accent[0], accent[1], accent[2], if hov { 1.0 } else { 0.90 }]
        } else if hov {
            [accent[0] * 0.32, accent[1] * 0.32, accent[2] * 0.32, 0.92]
        } else {
            [0.09, 0.13, 0.22, 0.92]
        };
        self.rounded_rect(x, y, w, h, 8.0 * sc, bg);
        if !primary {
            self.rounded_border(x, y, w, h, 8.0 * sc, 1.5 * sc, [accent[0], accent[1], accent[2], if hov { 0.95 } else { 0.55 }]);
        }
        let tc = if primary { [0.04, 0.05, 0.09, 1.0] } else { [0.94, 0.97, 1.0, 1.0] };
        self.text_centered(atlas, FontFace::Ui, label, x + w * 0.5, y + h * 0.5 - 8.5 * sc, 16.0 * sc, tc);
    }

    fn pill(&mut self, x: f32, y: f32, label: &str, atlas: &FontAtlas, px: f32, bg: [f32; 4], fg: [f32; 4], sc: f32) {
        let w = atlas.measure(FontFace::Mono, label, px * sc) + 22.0 * sc;
        let h = 24.0 * sc;
        self.rounded_rect(x, y, w, h, h * 0.5, bg);
        self.rounded_border(x, y, w, h, h * 0.5, 1.2 * sc, [fg[0], fg[1], fg[2], 0.72]);
        self.text_centered(atlas, FontFace::Mono, label, x + w * 0.5, y + 6.0 * sc, px * sc, fg);
    }

    fn draw_biome_silhouette(&mut self, biome: BiomeId, x: f32, y: f32, w: f32, h: f32, accent: [f32; 3], sc: f32) {
        let hy = y + h * 0.66;
        match biome {
            BiomeId::Sierra => {
                let c = [0.46, 0.20, 0.12, 1.0];
                self.quad([x + w * 0.08, hy], [x + w * 0.28, hy], [x + w * 0.24, y + h * 0.26], [x + w * 0.12, y + h * 0.26], c);
                self.quad([x + w * 0.72, hy], [x + w * 0.94, hy], [x + w * 0.90, y + h * 0.20], [x + w * 0.76, y + h * 0.20], c);
            }
            BiomeId::Pacific => {
                self.rect(x, y + h * 0.62, w * 0.5, h * 0.38, [0.06, 0.44, 0.68, 1.0]);
                self.tri([x + w * 0.62, hy], [x + w * 0.98, hy], [x + w * 0.84, y + h * 0.28], [0.22, 0.44, 0.24, 1.0]);
                self.circle_filled(x + w * 0.25, y + h * 0.30, 18.0 * sc, 16, [1.0, 0.96, 0.76, 0.9]);
            }
            BiomeId::Redwood => {
                for i in 0..7 {
                    let tx = x + (0.06 + i as f32 * 0.14) * w;
                    let tw = 16.0 * sc;
                    self.rect(tx, y + h * 0.16, tw, h * 0.50, [0.10, 0.20, 0.11, 1.0]);
                    self.tri([tx - 16.0 * sc, y + h * 0.48], [tx + tw + 16.0 * sc, y + h * 0.48], [tx + tw * 0.5, y + h * 0.08], [0.14, 0.28, 0.14, 1.0]);
                }
            }
            BiomeId::Neon => {
                let heights = [0.46, 0.64, 0.36, 0.52, 0.70, 0.44, 0.58];
                for (i, &bh) in heights.iter().enumerate() {
                    let bx = x + (0.04 + i as f32 * 0.135) * w;
                    let bw = w * 0.11;
                    self.rect(bx, hy - h * bh, bw, h * bh, [0.05, 0.04, 0.10, 1.0]);
                    let nc = if i % 2 == 0 { [0.0, 0.92, 1.0, 0.9] } else { [accent[0], accent[1], accent[2], 0.9] };
                    self.rect(bx + 2.0 * sc, hy - h * bh + 8.0 * sc, bw - 4.0 * sc, 3.0 * sc, nc);
                }
            }
            BiomeId::Alpine => {
                let pks = [(0.18, 0.14), (0.38, 0.28), (0.64, 0.22), (0.84, 0.10)];
                for &(pxf, pyt) in &pks {
                    let cx = x + w * pxf;
                    self.tri([cx - 62.0 * sc, hy], [cx + 62.0 * sc, hy], [cx, y + h * pyt], [0.34, 0.42, 0.54, 1.0]);
                    self.tri([cx - 22.0 * sc, y + h * (pyt + 0.18)], [cx + 22.0 * sc, y + h * (pyt + 0.18)], [cx, y + h * pyt], [0.94, 0.96, 1.0, 0.95]);
                }
            }
            BiomeId::Storm => {
                self.tri([x, hy], [x + w * 0.42, hy], [x + w * 0.16, y + h * 0.24], [0.10, 0.12, 0.16, 1.0]);
                self.tri([x + w * 0.56, hy], [x + w, hy], [x + w * 0.82, y + h * 0.20], [0.10, 0.12, 0.16, 1.0]);
                // Stylized lightning bolt
                self.thick_line(x + w * 0.50, y + h * 0.08, x + w * 0.44, y + h * 0.34, 2.5 * sc, [0.90, 0.96, 1.0, 0.95]);
                self.thick_line(x + w * 0.44, y + h * 0.34, x + w * 0.52, y + h * 0.36, 2.5 * sc, [0.90, 0.96, 1.0, 0.95]);
                self.thick_line(x + w * 0.52, y + h * 0.36, x + w * 0.46, y + h * 0.58, 2.5 * sc, [0.90, 0.96, 1.0, 0.95]);
            }
        }
    }

    #[inline]
    fn is_hovered(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.mouse_x >= x && self.mouse_x <= x + w && self.mouse_y >= y && self.mouse_y <= y + h
    }

    fn glass_card(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, bg: [f32; 4], bd: [f32; 4]) {
        self.rounded_rect(x + 2.0, y + 4.0, w, h, r, [0.0, 0.0, 0.0, 0.32]);
        self.rounded_rect(x, y, w, h, r, bg);
        self.rounded_border(x, y, w, h, r, 1.5, bd);
    }

    fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, c: [f32; 4]) {
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
        if r < 1.0 {
            self.rect(x, y, w, h, c);
            return;
        }
        // Center + side bars
        self.rect(x + r, y, w - 2.0 * r, h, c);
        self.rect(x, y + r, r, h - 2.0 * r, c);
        self.rect(x + w - r, y + r, r, h - 2.0 * r, c);
        // 4 smooth corner fans
        let segs = 5;
        let corners = [
            (x + r, y + r, std::f32::consts::PI, std::f32::consts::FRAC_PI_2 * 3.0),
            (x + w - r, y + r, std::f32::consts::FRAC_PI_2 * 3.0, std::f32::consts::TAU),
            (x + w - r, y + h - r, 0.0, std::f32::consts::FRAC_PI_2),
            (x + r, y + h - r, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        ];
        for (cx, cy, a0, a1) in corners {
            for i in 0..segs {
                let t0 = a0 + (a1 - a0) * (i as f32 / segs as f32);
                let t1 = a0 + (a1 - a0) * ((i + 1) as f32 / segs as f32);
                self.tri([cx, cy], [cx + t0.cos() * r, cy + t0.sin() * r], [cx + t1.cos() * r, cy + t1.sin() * r], c);
            }
        }
    }

    fn rounded_border(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, t: f32, c: [f32; 4]) {
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
        self.rect(x + r, y, w - 2.0 * r, t, c);
        self.rect(x + r, y + h - t, w - 2.0 * r, t, c);
        self.rect(x, y + r, t, h - 2.0 * r, c);
        self.rect(x + w - t, y + r, t, h - 2.0 * r, c);
    }

    #[inline]
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
        self.quad([x, y], [x + w, y], [x + w, y + h], [x, y + h], c);
    }

    #[inline]
    fn rect_grad_h(&mut self, x: f32, y: f32, w: f32, h: f32, cl: [f32; 4], cr: [f32; 4]) {
        let uv = self.white_uv;
        self.vertices.extend_from_slice(&[
            HudVertex { pos: [x, y], uv, color: cl },
            HudVertex { pos: [x + w, y], uv, color: cr },
            HudVertex { pos: [x + w, y + h], uv, color: cr },
            HudVertex { pos: [x, y], uv, color: cl },
            HudVertex { pos: [x + w, y + h], uv, color: cr },
            HudVertex { pos: [x, y + h], uv, color: cl },
        ]);
    }

    #[inline]
    fn rect_grad_v(&mut self, x: f32, y: f32, w: f32, h: f32, ct: [f32; 4], cb: [f32; 4]) {
        let uv = self.white_uv;
        self.vertices.extend_from_slice(&[
            HudVertex { pos: [x, y], uv, color: ct },
            HudVertex { pos: [x + w, y], uv, color: ct },
            HudVertex { pos: [x + w, y + h], uv, color: cb },
            HudVertex { pos: [x, y], uv, color: ct },
            HudVertex { pos: [x + w, y + h], uv, color: cb },
            HudVertex { pos: [x, y + h], uv, color: cb },
        ]);
    }

    #[inline]
    fn quad(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2], col: [f32; 4]) {
        let uv = self.white_uv;
        self.vertices.extend_from_slice(&[
            HudVertex { pos: a, uv, color: col },
            HudVertex { pos: b, uv, color: col },
            HudVertex { pos: c, uv, color: col },
            HudVertex { pos: a, uv, color: col },
            HudVertex { pos: c, uv, color: col },
            HudVertex { pos: d, uv, color: col },
        ]);
    }

    #[inline]
    fn tri(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], col: [f32; 4]) {
        let uv = self.white_uv;
        self.vertices.extend_from_slice(&[
            HudVertex { pos: a, uv, color: col },
            HudVertex { pos: b, uv, color: col },
            HudVertex { pos: c, uv, color: col },
        ]);
    }

    fn circle_filled(&mut self, cx: f32, cy: f32, r: f32, segs: usize, col: [f32; 4]) {
        let uv = self.white_uv;
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            self.vertices.extend_from_slice(&[
                HudVertex { pos: [cx, cy], uv, color: col },
                HudVertex { pos: [cx + a0.cos() * r, cy + a0.sin() * r], uv, color: col },
                HudVertex { pos: [cx + a1.cos() * r, cy + a1.sin() * r], uv, color: col },
            ]);
        }
    }

    fn arc_seg(&mut self, cx: f32, cy: f32, r_in: f32, r_out: f32, a0: f32, a1: f32, col: [f32; 4]) {
        self.quad(
            [cx + a0.cos() * r_in, cy + a0.sin() * r_in],
            [cx + a0.cos() * r_out, cy + a0.sin() * r_out],
            [cx + a1.cos() * r_out, cy + a1.sin() * r_out],
            [cx + a1.cos() * r_in, cy + a1.sin() * r_in],
            col,
        );
    }

    fn thick_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, col: [f32; 4]) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let nx = -dy / len * w * 0.5;
        let ny = dx / len * w * 0.5;
        self.quad([x0 + nx, y0 + ny], [x0 - nx, y0 - ny], [x1 - nx, y1 - ny], [x1 + nx, y1 + ny], col);
    }

    // ---------- Anti-Aliased TrueType Glyph Rendering ----------
    fn text(&mut self, atlas: &FontAtlas, face: FontFace, s: &str, x: f32, y: f32, target_px: f32, col: [f32; 4]) {
        let scale = target_px / atlas.line_height(face).max(1.0);
        let mut cx = x;
        for ch in s.chars() {
            let g = atlas.glyph(face, ch);
            if g.w > 0.0 && g.h > 0.0 {
                let x0 = cx + g.xoff * scale;
                let y0 = y + g.yoff * scale;
                let x1 = x0 + g.w * scale;
                let y1 = y0 + g.h * scale;
                self.vertices.extend_from_slice(&[
                    HudVertex { pos: [x0, y0], uv: [g.u0, g.v0], color: col },
                    HudVertex { pos: [x1, y0], uv: [g.u1, g.v0], color: col },
                    HudVertex { pos: [x1, y1], uv: [g.u1, g.v1], color: col },
                    HudVertex { pos: [x0, y0], uv: [g.u0, g.v0], color: col },
                    HudVertex { pos: [x1, y1], uv: [g.u1, g.v1], color: col },
                    HudVertex { pos: [x0, y1], uv: [g.u0, g.v1], color: col },
                ]);
            }
            cx += g.adv * scale;
        }
    }

    fn text_shadow(&mut self, atlas: &FontAtlas, face: FontFace, s: &str, x: f32, y: f32, target_px: f32, col: [f32; 4], sh: [f32; 4], off: f32) {
        self.text(atlas, face, s, x + off, y + off, target_px, sh);
        self.text(atlas, face, s, x, y, target_px, col);
    }

    fn text_centered(&mut self, atlas: &FontAtlas, face: FontFace, s: &str, cx: f32, y: f32, target_px: f32, col: [f32; 4]) {
        let tw = atlas.measure(face, s, target_px);
        self.text(atlas, face, s, cx - tw * 0.5, y, target_px, col);
    }
}

fn fmt_num(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn fmt_time_s(t: f32) -> String {
    let mins = (t / 60.0) as u32;
    let secs = t - (mins * 60) as f32;
    format!("{:02}:{:04.1}", mins, secs)
}

fn fmt_time_ms(ms: u32) -> String {
    fmt_time_s(ms as f32 / 1000.0)
}

fn truncate(s: &str, max_chars: usize) -> &str {
    let end = s.char_indices().nth(max_chars).map_or(s.len(), |(index, _)| index);
    &s[..end]
}
