//! 120 Hz fixed-timestep simulation with 120+ AI bikers & multi-body physics ragdolls!

use crate::audio::{AudioEngine, AudioTelemetry, Sfx};
use crate::catalog::{weapon_def, GameScreen, Rng, WeatherKind, WeaponId, BIKES, TRACKS};
use crate::hud::HudSnapshot;
use crate::platform::{SaveData, SettingsData, APP_VERSION};
use crate::world::{RoadSample, WorldData};
use glam::{Mat4, Quat, Vec3};

pub const FIXED_DT: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Default)]
pub struct InputState {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub block: bool,
    #[allow(dead_code)]
    pub nitro: bool,
    pub strike_l_pressed: bool,
    pub strike_r_pressed: bool,
    pub kick_pressed: bool,
    pub nitro_pressed: bool,
}

#[derive(Clone)]
pub struct AiBiker {
    pub name: &'static str,
    pub is_cop: bool,
    pub s: f32,
    pub prev_s: f32,
    pub lat: f32,
    pub prev_lat: f32,
    pub target_lat: f32,
    pub speed: f32,
    pub lean: f32,
    pub prev_lean: f32,
    pub health: f32,
    pub max_health: f32,
    pub color: [f32; 3],
    pub weapon: WeaponId,
    pub skill: f32,
    pub aggression: f32,
    pub ai_timer: f32,
    pub atk_cd: f32,
    pub windup: f32,
    pub strike_timer: f32,
    pub strike_dir: i8,
    pub hit_flash: f32,
    pub lat_vel: f32,
    pub knocked_out: bool,
    pub last_hit_player: f32,
}

#[derive(Clone)]
pub struct TrafficCar {
    pub kind: u8, // 0=sedan, 1=muscle, 2=van, 3=semi, 4=police
    pub color: [f32; 3],
    pub s: f32,
    pub prev_s: f32,
    pub lat: f32,
    pub speed: f32,
    pub oncoming: bool,
    pub length: f32,
    pub width: f32,
    pub near_missed: bool,
    pub honked: bool,
}

/// Real tumbling rigid-body ragdoll piece (bike frame, torso, helmet, limbs)!
#[derive(Clone)]
pub struct RagdollBody {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    pub ang_vel: Vec3,
    pub scale: Vec3,
    pub color: [f32; 3],
    pub ground_y: f32,
    pub life: f32,
    pub bounces: u8,
}

#[derive(Clone)]
pub struct Spark {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color: [f32; 3],
    pub life: f32,
    pub max_life: f32,
    pub size: f32,
}

#[derive(Clone)]
pub struct Popup {
    pub text: String,
    pub world_pos: Vec3,
    pub color: [f32; 3],
    pub life: f32,
    pub max_life: f32,
}

pub struct GameState {
    pub screen: GameScreen,
    pub paused_from: GameScreen,
    pub track_idx: usize,
    pub garage_idx: usize,
    pub menu_idx: usize,
    pub selected_bike: usize,
    pub owned_mask: u8,
    pub cash: u32,
    pub wins: u32,
    pub total_kos: u32,
    pub total_races: u32,
    pub upgrades: [u8; 4],
    pub best_times_ms: [u32; 6],
    pub best_places: [u8; 6],
    pub save_status: &'static str,
    pub settings: SettingsData,
    pub settings_idx: usize,
    pub pointer: (f32, f32),

    pub world: WorldData,
    pub bikers: Vec<AiBiker>,
    pub traffic: Vec<TrafficCar>,
    pub ragdolls: Vec<RagdollBody>,
    pub sparks: Vec<Spark>,
    pub popups: Vec<Popup>,

    // Player
    pub player_s: f32,
    pub prev_player_s: f32,
    pub player_lat: f32,
    pub prev_player_lat: f32,
    pub player_h: f32,
    pub prev_player_h: f32,
    pub player_lean: f32,
    pub prev_player_lean: f32,
    pub player_lat_vel: f32,
    pub player_speed: f32,
    pub player_jump_vel: f32,
    pub prev_slope: f32,
    pub health: f32,
    pub max_health: f32,
    pub nitro_fuel: f32, // 0..100
    pub nitro_tanks: u32,
    pub nitro_active: f32,
    pub weapon: WeaponId,
    pub weapon_dur: u32,
    pub weapon_max_dur: u32,
    pub strike_dir: i8,
    pub strike_timer: f32,
    pub strike_dur: f32,
    pub strike_hit_done: bool,
    pub block_timer: f32,
    pub hit_flash: f32,
    pub ragdoll_timer: f32,
    pub invuln: f32,
    pub buf_l: f32,
    pub buf_r: f32,
    pub buf_kick: f32,
    pub buf_nitro: f32,

    // Race / Combat
    pub focused_idx: Option<usize>,
    pub focused_timer: f32,
    pub heat: u8,
    pub cop_prox: f32,
    pub cop_pan: f32,
    pub cop_active: bool,
    pub bust_timer: f32,
    pub rail_cd: f32,
    pub bump_cd: f32,
    pub race_time: f32,
    pub countdown: f32,
    pub last_beep: i32,
    pub checkpoint: bool,
    pub race_kos: u32,
    pub bounty: u32,
    pub near_misses: u32,
    pub last_prize: u32,
    pub place: usize,
    pub hitstop: f32,
    pub slowmo: f32,
    pub shake: f32,
    pub damage_flash: f32,
    pub lightning: f32,
    pub lightning_timer: f32,
    pub ui_time: f32,
    pub demo_time: f32,
    pub banner: String,
    pub banner_color: [f32; 3],
    pub banner_timer: f32,
    pub banner_max: f32,
    pub interp_alpha: f32,

    // Road-space camera smoothing
    pub cam_pos: Vec3,
    pub cam_target: Vec3,
    pub cam_up: Vec3,
    pub cam_fov: f32,
    cam_lat: f32,
    cam_back: f32,
    cam_h: f32,
    cam_ready: bool,

    pub rng: Rng,
    pub world_dirty: bool,
}

const NAMES: [&str; 12] = [
    "VIPER", "SLEDGE", "AXEL", "BANSHEE", "ROCCO", "GRINDER",
    "VIXEN", "KNOX", "RAZOR", "TORQUE", "DIABLO", "WARDEN",
];
const PACK_COLORS: [[f32; 3]; 10] = [
    [0.18, 0.85, 0.35], [0.85, 0.20, 0.42], [0.95, 0.65, 0.10], [0.55, 0.26, 1.00], [0.20, 0.50, 0.96],
    [0.72, 0.76, 0.82], [1.00, 0.30, 0.16], [0.10, 0.82, 0.74], [1.00, 0.18, 0.78], [0.96, 0.48, 0.08],
];

impl GameState {
    pub fn restore_career(&mut self, save: SaveData, status: &'static str) {
        self.cash = save.cash;
        self.wins = save.wins;
        self.total_kos = save.total_kos;
        self.total_races = save.total_races;
        self.owned_mask = save.owned_mask;
        self.selected_bike = save.selected_bike;
        self.garage_idx = self.selected_bike;
        self.upgrades = save.upgrades;
        self.best_times_ms = save.best_times_ms;
        self.best_places = save.best_places;
        self.save_status = status;
    }

    pub fn career(&self) -> SaveData {
        SaveData {
            cash: self.cash,
            wins: self.wins,
            total_kos: self.total_kos,
            owned_mask: self.owned_mask,
            selected_bike: self.selected_bike,
            upgrades: self.upgrades,
            best_times_ms: self.best_times_ms,
            best_places: self.best_places,
            ..SaveData::default()
        }
    }

    pub fn new() -> Self {
        let mut s = Self {
            screen: GameScreen::Title,
            paused_from: GameScreen::Racing,
            track_idx: 0,
            garage_idx: 0,
            menu_idx: 0,
            selected_bike: 0,
            owned_mask: 1,
            cash: 1500,
            wins: 0,
            total_kos: 0,
            total_races: 0,
            upgrades: [0; 4],
            best_times_ms: [0; 6],
            best_places: [0; 6],
            save_status: "NEW",
            settings: SettingsData::default(),
            settings_idx: 0,
            pointer: (-1.0, -1.0),
            world: WorldData::build(TRACKS[0]),
            bikers: Vec::with_capacity(140),
            traffic: Vec::with_capacity(64),
            ragdolls: Vec::with_capacity(96),
            sparks: Vec::with_capacity(256),
            popups: Vec::with_capacity(24),
            player_s: 24.0, prev_player_s: 24.0,
            player_lat: 1.6, prev_player_lat: 1.6,
            player_h: 0.0, prev_player_h: 0.0,
            player_lean: 0.0, prev_player_lean: 0.0,
            player_lat_vel: 0.0, player_speed: 50.0, player_jump_vel: 0.0, prev_slope: 0.0,
            health: 100.0, max_health: 100.0,
            nitro_fuel: 100.0, nitro_tanks: 3, nitro_active: 0.0,
            weapon: WeaponId::Fists, weapon_dur: 0, weapon_max_dur: 0,
            strike_dir: 0, strike_timer: 0.0, strike_dur: 0.28, strike_hit_done: false,
            block_timer: 0.0, hit_flash: 0.0, ragdoll_timer: 0.0, invuln: 0.0,
            buf_l: 0.0, buf_r: 0.0, buf_kick: 0.0, buf_nitro: 0.0,
            focused_idx: None, focused_timer: 0.0,
            heat: 1, cop_prox: 0.0, cop_pan: 0.0, cop_active: false, bust_timer: 0.0,
            rail_cd: 0.0, bump_cd: 0.0, race_time: 0.0, countdown: 0.0, last_beep: 4,
            checkpoint: false, race_kos: 0, bounty: 0, near_misses: 0, last_prize: 0, place: 1,
            hitstop: 0.0, slowmo: 0.0, shake: 0.0, damage_flash: 0.0,
            lightning: 0.0, lightning_timer: 5.0, ui_time: 0.0, demo_time: 0.0,
            banner: String::new(), banner_color: [1.0, 0.85, 0.25], banner_timer: 0.0, banner_max: 1.0,
            interp_alpha: 1.0,
            cam_pos: Vec3::new(0.0, 3.0, 8.0), cam_target: Vec3::new(0.0, 1.5, -20.0), cam_up: Vec3::Y,
            cam_fov: 62.0, cam_lat: 0.0, cam_back: 5.4, cam_h: 2.3, cam_ready: false,
            rng: Rng::new(777),
            world_dirty: true,
        };
        s.load_track(0, true);
        s
    }

    pub fn load_track(&mut self, idx: usize, demo: bool) {
        let clamped = idx.min(TRACKS.len() - 1);
        let track = TRACKS[clamped];
        if self.track_idx != clamped || self.world.track.id != track.id {
            self.track_idx = clamped;
            self.world = WorldData::build(track);
            self.world_dirty = true;
        }
        for p in &mut self.world.pickups { p.taken = false; }

        let bike = BIKES[self.selected_bike];
        let half = track.road_width * 0.5;
        self.bikers.clear();
        for i in 0..track.ai_bikers {
            let start_s = if demo { 38.0 + (i as f32) * 4.8 } else { 24.0 + (i as f32) * 3.8 };
            let lat = self.rng.range(-half + 1.8, half - 1.8);
            let wpn = match i % 10 { 2 => WeaponId::Bat, 5 => WeaponId::Chain, 8 => WeaponId::Pipe, 9 => WeaponId::Katana, _ => WeaponId::Fists };
            let skill = 0.82 + (i as f32 / track.ai_bikers as f32) * 0.34;
            self.bikers.push(AiBiker {
                name: NAMES[i % NAMES.len()],
                is_cop: false,
                s: start_s, prev_s: start_s,
                lat, prev_lat: lat, target_lat: lat,
                speed: if demo { 48.0 + skill * 10.0 } else { 0.0 },
                lean: 0.0, prev_lean: 0.0,
                health: 90.0 + track.difficulty as f32 * 8.0,
                max_health: 90.0 + track.difficulty as f32 * 8.0,
                color: PACK_COLORS[i % PACK_COLORS.len()],
                weapon: wpn,
                skill,
                aggression: 0.45 + self.rng.f32() * 0.45,
                ai_timer: self.rng.range(0.3, 1.4),
                atk_cd: self.rng.range(0.8, 2.0),
                windup: 0.0, strike_timer: 0.0, strike_dir: 0,
                hit_flash: 0.0, lat_vel: 0.0, knocked_out: false, last_hit_player: 0.0,
            });
        }

        self.traffic.clear();
        let car_colors = [[0.82, 0.18, 0.18], [0.90, 0.88, 0.82], [0.18, 0.48, 0.82], [0.94, 0.68, 0.14], [0.85, 0.88, 0.92]];
        for i in 0..track.traffic_count {
            let kind = (i % 4) as u8;
            let oncoming = self.rng.f32() < 0.34;
            let lat = if oncoming { if i % 2 == 0 { -half * 0.62 } else { -half * 0.25 } } else { if i % 2 == 0 { half * 0.25 } else { half * 0.62 } };
            let (length, width) = match kind { 3 => (12.0, 2.6), 2 => (5.2, 2.1), _ => (4.5, 1.95) };
            let ts = 190.0 + (i as f32 / track.traffic_count as f32) * (track.length_m - 360.0);
            self.traffic.push(TrafficCar {
                kind, color: car_colors[(i + i / 4) % car_colors.len()],
                s: ts, prev_s: ts, lat, speed: self.rng.range(20.0, 31.0),
                oncoming, length, width, near_missed: false, honked: false,
            });
        }

        self.ragdolls.clear();
        self.sparks.clear();
        self.popups.clear();

        self.player_s = if demo { 24.0 } else { 18.0 };
        self.prev_player_s = self.player_s;
        self.player_lat = 1.6;
        self.prev_player_lat = 1.6;
        self.player_h = 0.0;
        self.prev_player_h = 0.0;
        self.player_lean = 0.0;
        self.prev_player_lean = 0.0;
        self.player_lat_vel = 0.0;
        self.player_speed = if demo { 54.0 } else { 0.0 };
        self.player_jump_vel = 0.0;
        self.prev_slope = 0.0;
        self.health = self.max_health;
        self.max_health = bike.max_health * (1.0 + f32::from(self.upgrades[1]) * 0.12);
        self.nitro_tanks = bike.max_nitro + u32::from(self.upgrades[2]) / 2;
        self.nitro_fuel = 100.0;
        self.nitro_active = 0.0;
        self.weapon = WeaponId::Fists;
        self.weapon_dur = 0;
        self.weapon_max_dur = 0;
        self.strike_dir = 0;
        self.strike_timer = 0.0;
        self.block_timer = 0.0;
        self.hit_flash = 0.0;
        self.ragdoll_timer = 0.0;
        self.invuln = 0.0;
        self.buf_l = 0.0;
        self.buf_r = 0.0;
        self.buf_kick = 0.0;
        self.buf_nitro = 0.0;
        self.focused_idx = None;
        self.focused_timer = 0.0;
        self.heat = if demo { 0 } else { track.heat_base };
        self.cop_prox = 0.0;
        self.cop_active = false;
        self.bust_timer = 0.0;
        self.race_time = 0.0;
        self.checkpoint = false;
        self.race_kos = 0;
        self.bounty = 0;
        self.near_misses = 0;
        self.last_prize = 0;
        self.place = track.ai_bikers + 1;
        self.hitstop = 0.0;
        self.slowmo = 0.0;
        self.shake = 0.0;
        self.damage_flash = 0.0;
        self.lightning = 0.0;
        self.banner_timer = 0.0;
        self.cam_ready = false;
    }

    pub fn start_race(&mut self, track_idx: usize, audio: &AudioEngine) {
        audio.play(Sfx::MenuConfirm);
        self.load_track(track_idx, false);
        self.screen = GameScreen::Countdown;
        self.countdown = 3.2;
        self.last_beep = 4;
        self.show_banner(TRACKS[track_idx].name, TRACKS[track_idx].accent, 1.8);
    }

    pub fn show_banner(&mut self, text: &str, col: [f32; 3], dur: f32) {
        self.banner = text.to_string();
        self.banner_color = col;
        self.banner_timer = dur;
        self.banner_max = dur.max(0.2);
    }

    pub fn step(&mut self, dt: f32, inp: &InputState, audio: &AudioEngine) {
        if inp.strike_l_pressed { self.buf_l = 0.16; }
        if inp.strike_r_pressed { self.buf_r = 0.16; }
        if inp.kick_pressed { self.buf_kick = 0.16; }
        if inp.nitro_pressed { self.buf_nitro = 0.16; }
        self.buf_l = (self.buf_l - dt).max(0.0);
        self.buf_r = (self.buf_r - dt).max(0.0);
        self.buf_kick = (self.buf_kick - dt).max(0.0);
        self.buf_nitro = (self.buf_nitro - dt).max(0.0);

        self.damage_flash = (self.damage_flash - dt * 2.5).max(0.0);
        self.shake = (self.shake - dt * 26.0).max(0.0);
        self.rail_cd = (self.rail_cd - dt).max(0.0);
        self.bump_cd = (self.bump_cd - dt).max(0.0);
        self.banner_timer = (self.banner_timer - dt).max(0.0);
        if self.focused_timer > 0.0 {
            self.focused_timer -= dt;
            if self.focused_timer <= 0.0 { self.focused_idx = None; }
        }

        if matches!(self.screen, GameScreen::Paused | GameScreen::Garage | GameScreen::Settings | GameScreen::Controls | GameScreen::Results | GameScreen::Wrecked | GameScreen::Busted) {
            audio.update(AudioTelemetry { master_volume: self.settings.master_volume, ..Default::default() });
            return;
        }
        if self.hitstop > 0.0 {
            self.hitstop = (self.hitstop - dt).max(0.0);
            return;
        }

        self.save_prev();

        if self.world.track.weather == WeatherKind::Storm {
            self.lightning = (self.lightning - dt * 3.8).max(0.0);
            self.lightning_timer -= dt;
            if self.lightning_timer <= 0.0 {
                self.lightning_timer = self.rng.range(4.0, 11.0);
                self.lightning = 1.0;
                audio.play(Sfx::Thunder);
            }
        }

        if matches!(self.screen, GameScreen::Title | GameScreen::Tracks) {
            if self.settings.reduce_motion {
                audio.update(AudioTelemetry { master_volume: self.settings.master_volume, ..Default::default() });
                return;
            }
            self.demo_time += dt;
            self.player_speed = 54.0;
            self.player_s += self.player_speed * dt;
            if self.player_s > self.world.track.length_m - 260.0 {
                self.player_s = 24.0;
                self.prev_player_s = 24.0;
                self.cam_ready = false;
            }
            self.player_lat = (self.demo_time * 0.55).sin() * 3.4;
            self.player_lean = (self.demo_time * 0.55).cos() * 0.42;
            for b in &mut self.bikers {
                b.s += (55.0 + (b.skill - 1.0) * 8.0) * dt;
                if b.s > self.world.track.length_m - 120.0 || b.s < self.player_s - 25.0 {
                    b.s = self.player_s + self.rng.range(18.0, 180.0);
                    b.prev_s = b.s;
                }
                b.lean = (self.demo_time * 1.1 + b.skill * 7.0).sin() * 0.30;
            }
            self.update_traffic(dt, true, audio);
            self.update_ragdolls(dt);
            self.update_sparks(dt);
            audio.update(AudioTelemetry { master_volume: self.settings.master_volume, music_enabled: false, ..Default::default() });
            return;
        }

        if self.screen == GameScreen::Countdown {
            self.countdown -= dt;
            let ceil = self.countdown.ceil() as i32;
            if ceil < self.last_beep && (1..=3).contains(&ceil) {
                self.last_beep = ceil;
                audio.play(Sfx::Countdown(ceil));
                self.show_banner(&ceil.to_string(), [1.0, 0.88, 0.28], 0.85);
            }
            if self.countdown <= 0.0 {
                self.screen = GameScreen::Racing;
                audio.play(Sfx::Countdown(0));
                self.show_banner("GO! GO! GO!", [0.32, 1.0, 0.52], 1.0);
            }
            audio.update(AudioTelemetry { active: true, speed_norm: 0.0, throttle: if inp.up { 0.85 } else { 0.1 }, master_volume: self.settings.master_volume, music_enabled: self.settings.music_enabled, ..Default::default() });
            return;
        }

        self.race_time += dt;
        self.step_player(dt, inp, audio);
        if self.screen != GameScreen::Racing { return; }
        self.update_traffic(dt, false, audio);
        if self.screen != GameScreen::Racing { return; }
        self.update_bikers(dt, audio);
        self.check_pickups(audio);
        self.update_ragdolls(dt);
        self.update_sparks(dt);
        self.update_popups(dt);
        self.update_place_and_finish(audio);

        let bike = BIKES[self.selected_bike];
        let max_mps = bike.top_speed_kmh * (1.0 + f32::from(self.upgrades[0]) * 0.04) / 3.6;
        audio.update(AudioTelemetry {
            active: true,
            speed_norm: self.player_speed / max_mps.max(1.0),
            throttle: if inp.up && !inp.down && self.ragdoll_timer <= 0.0 { 1.0 } else { 0.0 },
            nitro: self.nitro_active > 0.0,
            off_road: self.player_lat.abs() > self.world.track.road_width * 0.5 - 0.5,
            airborne: self.player_h > 0.2,
            braking: inp.down,
            cop_proximity: self.cop_prox,
            cop_pan: self.cop_pan,
            master_volume: self.settings.master_volume,
            music_enabled: self.settings.music_enabled,
        });
    }

    fn save_prev(&mut self) {
        self.prev_player_s = self.player_s;
        self.prev_player_lat = self.player_lat;
        self.prev_player_h = self.player_h;
        self.prev_player_lean = self.player_lean;
        for b in &mut self.bikers {
            b.prev_s = b.s;
            b.prev_lat = b.lat;
            b.prev_lean = b.lean;
        }
        for c in &mut self.traffic { c.prev_s = c.s; }
    }

    fn step_player(&mut self, dt: f32, inp: &InputState, audio: &AudioEngine) {
        let track = self.world.track;
        let bike = BIKES[self.selected_bike];
        let engine = f32::from(self.upgrades[0]);
        let max_mps = bike.top_speed_kmh * (1.0 + engine * 0.04) / 3.6;
        let half = track.road_width * 0.5;
        let sample = self.world.sample_road(self.player_s);
        let off_road = self.player_lat.abs() > half - 0.35;

        self.invuln = (self.invuln - dt).max(0.0);
        self.hit_flash = (self.hit_flash - dt * 5.0).max(0.0);

        // Gravity always runs (even mid-crash!)
        if self.player_h > 0.0 || self.player_jump_vel > 0.0 {
            self.player_h += self.player_jump_vel * dt;
            self.player_jump_vel -= 26.0 * dt;
            if self.player_h <= 0.0 {
                self.player_h = 0.0;
                self.player_jump_vel = 0.0;
                self.shake = self.shake.max(4.0);
            }
        }

        if self.ragdoll_timer > 0.0 {
            self.ragdoll_timer -= dt;
            self.player_speed = (self.player_speed - 28.0 * dt).max(0.0);
            self.player_s += self.player_speed * dt;
            self.player_lat = (self.player_lat + self.player_lat_vel * dt).clamp(-half - 2.0, half + 2.0);
            self.player_lat_vel *= (-dt * 3.5).exp();
            if self.ragdoll_timer <= 0.0 {
                self.player_lat = self.player_lat.clamp(-half + 2.0, half - 2.0);
                self.invuln = 2.0;
                if self.health <= 0.0 { self.trigger_fail(false, audio); }
            }
            return;
        }

        if self.buf_nitro > 0.0 && self.nitro_tanks > 0 && self.nitro_active <= 0.0 && self.player_speed > 12.0 {
            self.buf_nitro = 0.0;
            self.nitro_tanks -= 1;
            self.nitro_active = 2.2;
            self.nitro_fuel = 100.0;
            audio.play(Sfx::NitroStart);
            self.shake = self.shake.max(5.5);
            let wp = self.player_world_pos() + Vec3::Y * 2.3;
            self.push_popup(wp, "NITRO!", [0.38, 0.96, 1.0]);
        }
        if self.nitro_active > 0.0 {
            self.nitro_active -= dt;
            self.nitro_fuel = (self.nitro_active / 2.2 * 100.0).max(0.0);
        } else if self.nitro_tanks < bike.max_nitro + u32::from(self.upgrades[2]) / 2 {
            self.nitro_fuel += 3.5 * dt;
            if self.nitro_fuel >= 100.0 {
                self.nitro_fuel = 0.0;
                self.nitro_tanks += 1;
            }
        }

        let nitro = self.nitro_active > 0.0;
        let boost = if nitro { 1.32 } else { 1.0 };
        let surf = if off_road && !nitro { 0.58 } else { 1.0 };
        let cap = max_mps * boost * surf;

        if inp.down && !nitro {
            self.player_speed -= 44.0 * dt;
        } else if self.player_speed > cap {
            self.player_speed = (self.player_speed - if off_road { 38.0 } else { 14.0 } * dt).max(cap);
        } else if inp.up || nitro {
            let accel = 22.0 * bike.accel * (1.0 + engine * 0.07) * if nitro { 1.85 } else { 1.0 };
            self.player_speed = (self.player_speed + accel * dt * (1.0 - 0.35 * (self.player_speed / cap.max(1.0)))).min(cap);
        } else {
            self.player_speed -= 10.0 * dt;
        }
        self.player_speed = self.player_speed.max(0.0);

        let steer_in = (if inp.right { 1.0 } else { 0.0 }) - (if inp.left { 1.0 } else { 0.0 });
        self.player_lean += (steer_in * 0.85 - self.player_lean) * (dt * 10.0).min(1.0);
        let spd_fac = if self.player_speed < 0.5 { 0.0 } else { (self.player_speed / 25.0).clamp(0.28, 1.15) };
        let air_mul = if self.player_h > 0.25 { 0.32 } else { 1.0 };
        self.player_lat += (steer_in * self.settings.steer_sens * 9.8 * bike.handling * (1.0 + f32::from(self.upgrades[3]) * 0.06) * track.grip * spd_fac * air_mul + self.player_lat_vel) * dt;
        self.player_lat_vel *= (-dt * 8.0).exp();
        self.player_lat += -sample.curvature * self.player_speed * self.player_speed * 0.045 * dt;

        let wall_lim = if sample.in_tunnel { half + 1.5 } else if track.has_guardrails { half + 0.55 } else { half + 3.4 };
        if (track.has_guardrails || sample.in_tunnel) && self.player_lat.abs() > wall_lim {
            self.player_lat = self.player_lat.signum() * wall_lim;
            if self.rail_cd <= 0.0 {
                self.rail_cd = 0.18;
                self.player_speed *= 0.94;
                self.player_lat_vel = -self.player_lat.signum() * 5.0;
                self.shake = self.shake.max(4.5);
                audio.play(Sfx::Scrape);
                let wp = self.player_world_pos();
                self.spawn_sparks(wp, 8, [1.0, 0.78, 0.25]);
            }
        } else {
            self.player_lat = self.player_lat.clamp(-wall_lim, wall_lim);
        }

        self.player_s += self.player_speed * dt;
        let next = self.world.sample_road(self.player_s);
        let slope_drop = self.prev_slope - next.slope;
        if self.player_h <= 0.01 && slope_drop > 0.042 && self.player_speed > max_mps * 0.68 {
            self.player_jump_vel = (slope_drop * self.player_speed * 2.1).clamp(5.5, 13.5);
            let wp = self.player_world_pos() + Vec3::Y * 2.5;
            self.push_popup(wp, "AIRTIME!", [1.0, 0.88, 0.28]);
        }
        self.prev_slope = next.slope;

        if !self.checkpoint && self.player_s >= track.length_m * 0.5 {
            self.checkpoint = true;
            audio.play(Sfx::Checkpoint);
            self.nitro_tanks += 1;
            self.show_banner("CHECKPOINT +1 NITRO", [0.28, 0.92, 1.0], 2.0);
            self.spawn_cops(self.heat as usize);
        }

        self.block_timer = if inp.block && self.strike_timer <= 0.0 { self.block_timer + dt } else { 0.0 };

        if self.strike_timer <= 0.0 {
            let wd = weapon_def(self.weapon);
            if self.buf_l > 0.0 {
                self.buf_l = 0.0; self.strike_dir = -1; self.strike_dur = wd.cooldown; self.strike_timer = wd.cooldown; self.strike_hit_done = false;
                audio.play(Sfx::Swing);
            } else if self.buf_r > 0.0 {
                self.buf_r = 0.0; self.strike_dir = 1; self.strike_dur = wd.cooldown; self.strike_timer = wd.cooldown; self.strike_hit_done = false;
                audio.play(Sfx::Swing);
            } else if self.buf_kick > 0.0 {
                self.buf_kick = 0.0; self.strike_dir = 1; self.strike_dur = 0.40; self.strike_timer = 0.40; self.strike_hit_done = false;
                audio.play(Sfx::Kick);
            }
        } else {
            self.strike_timer -= dt;
            if !self.strike_hit_done && self.strike_timer < self.strike_dur * 0.62 {
                self.strike_hit_done = true;
                self.resolve_player_strike(audio);
            }
            if self.strike_timer <= 0.0 { self.strike_timer = 0.0; self.strike_dir = 0; }
        }
    }

    fn resolve_player_strike(&mut self, audio: &AudioEngine) {
        let wd = weapon_def(self.weapon);
        let mut best: Option<usize> = None;
        let mut best_d = 999.0;
        for (i, b) in self.bikers.iter().enumerate() {
            if b.knocked_out { continue; }
            let ds = (b.s - self.player_s).abs();
            let dl = b.lat - self.player_lat;
            if ds < 4.4 && dl.abs() < wd.reach + 0.5 && (dl.signum() as i8 == self.strike_dir || dl.abs() < 1.5) && ds < best_d {
                best_d = ds;
                best = Some(i);
            }
        }
        let Some(idx) = best else { return; };

        let crit = self.rng.f32() < 0.22;
        let dmg = wd.damage * if crit { 1.5 } else { 1.0 };
        let kb = self.strike_dir as f32 * wd.knockback;
        let pos;
        let color;
        let is_ko;
        {
            let b = &mut self.bikers[idx];
            if self.weapon == WeaponId::Fists && b.weapon != WeaponId::Fists && !b.is_cop && b.windup > 0.0 {
                self.weapon = b.weapon;
                let nw = weapon_def(b.weapon);
                self.weapon_dur = nw.durability;
                self.weapon_max_dur = nw.durability;
                b.weapon = WeaponId::Fists;
                audio.play(Sfx::ParrySteal);
            }
            b.health -= dmg;
            b.hit_flash = 1.0;
            b.windup = 0.0;
            b.atk_cd = b.atk_cd.max(0.6);
            b.lat_vel = kb;
            b.last_hit_player = 2.0;
            color = b.color;
            is_ko = b.health <= 0.0;
            pos = self.world.sample_road(b.s).pos + self.world.sample_road(b.s).right * b.lat + Vec3::Y * 1.25;
        }
        self.focused_idx = Some(idx);
        self.focused_timer = 4.0;
        self.hitstop = if crit { 0.055 } else { 0.036 };
        self.shake = self.shake.max(if crit { 9.5 } else { 6.0 });
        self.spawn_sparks(pos, if crit { 20 } else { 12 }, [1.0, 0.85, 0.30]);
        audio.play(Sfx::Hit(crit));

        if is_ko {
            self.knock_out_biker(idx, kb, true, audio, color);
        } else {
            self.push_popup(pos + Vec3::Y * 0.5, if crit { "CRIT!" } else { "SMACK!" }, [1.0, 0.86, 0.28]);
        }
    }

    fn knock_out_biker(&mut self, idx: usize, push_vel: f32, by_player: bool, audio: &AudioEngine, color: [f32; 3]) {
        let b_pos;
        let is_cop;
        let speed;
        let credit;
        {
            let b = &mut self.bikers[idx];
            credit = by_player || b.last_hit_player > 0.0;
            b.knocked_out = true;
            is_cop = b.is_cop;
            speed = b.speed;
            let rs = self.world.sample_road(b.s);
            b_pos = rs.pos + rs.right * b.lat;
            self.spawn_ragdoll(b_pos, rs.tangent * (speed * 0.85) + rs.right * push_vel * 1.4, color, is_cop);
        }
        if !credit { return; }

        self.race_kos += 1;
        self.total_kos = self.total_kos.saturating_add(1);
        let pay = if is_cop { 500 } else { 300 };
        self.bounty += pay;
        self.nitro_tanks += 1;
        self.slowmo = 0.28;
        self.shake = self.shake.max(12.0);
        audio.play(Sfx::Ko(is_cop));
        self.spawn_sparks(b_pos + Vec3::Y * 1.2, 26, [1.0, 0.72, 0.22]);
        self.push_popup(b_pos + Vec3::Y * 2.0, &format!("KO! +${}", pay), [0.32, 1.0, 0.54]);

        if self.race_kos >= 3 && self.heat < 2 {
            self.heat = 2;
            self.spawn_cops(2);
            self.show_banner("HEAT LEVEL 2", [1.0, 0.36, 0.34], 2.0);
        } else if self.race_kos >= 6 && self.heat < 3 {
            self.heat = 3;
            self.spawn_cops(3);
            self.show_banner("HEAT LEVEL 3", [1.0, 0.22, 0.20], 2.2);
        }
    }

    /// Spawns 5 independent tumbling physics rigid-body ragdoll pieces!
    fn spawn_ragdoll(&mut self, origin: Vec3, base_vel: Vec3, color: [f32; 3], is_cop: bool) {
        let ground_y = origin.y;
        let body_col = if is_cop { [0.10, 0.14, 0.24] } else { color };
        let helmet_col = if is_cop { [0.95, 0.96, 0.98] } else { [0.92, 0.85, 0.30] };
        let pieces: [(Vec3, Vec3, [f32; 3]); 5] = [
            (Vec3::new(0.0, 0.55, 0.0), Vec3::new(0.65, 0.55, 1.95), body_col),     // tumbling bike chassis
            (Vec3::new(0.0, 1.25, 0.0), Vec3::new(0.55, 0.72, 0.38), [0.14, 0.14, 0.18]), // rider torso
            (Vec3::new(0.0, 1.80, 0.0), Vec3::new(0.32, 0.34, 0.34), helmet_col),   // helmet
            (Vec3::new(-0.35, 1.15, 0.0), Vec3::new(0.22, 0.65, 0.22), body_col),   // arm/leg L
            (Vec3::new(0.35, 1.15, 0.0), Vec3::new(0.22, 0.65, 0.22), body_col),    // arm/leg R
        ];
        for (off, scale, col) in pieces {
            if self.ragdolls.len() >= 120 { self.ragdolls.remove(0); }
            let jx = self.rng.range(-5.5, 5.5);
            let jy = self.rng.range(4.5, 9.5);
            let jz = self.rng.range(-3.0, 3.0);
            self.ragdolls.push(RagdollBody {
                pos: origin + off,
                vel: base_vel + Vec3::new(jx, jy, jz),
                rot: Quat::IDENTITY,
                ang_vel: Vec3::new(self.rng.range(-12.0, 12.0), self.rng.range(-10.0, 10.0), self.rng.range(-14.0, 14.0)),
                scale,
                color: col,
                ground_y,
                life: 5.5,
                bounces: 0,
            });
        }
    }

    fn spawn_cops(&mut self, target: usize) {
        let live = self.bikers.iter().filter(|b| b.is_cop && !b.knocked_out).count();
        for i in 0..target.saturating_sub(live) {
            let cs = (self.player_s - 42.0 - i as f32 * 16.0).max(2.0);
            let lat = if (live + i) % 2 == 0 { -3.0 } else { 3.0 };
            self.bikers.push(AiBiker {
                name: "HIGHWAY PATROL",
                is_cop: true,
                s: cs, prev_s: cs, lat, prev_lat: lat, target_lat: 0.0,
                speed: self.player_speed.max(52.0) + 6.0,
                lean: 0.0, prev_lean: 0.0,
                health: 150.0, max_health: 150.0,
                color: [0.10, 0.14, 0.24],
                weapon: WeaponId::Pipe,
                skill: 1.15, aggression: 0.96, ai_timer: 0.4, atk_cd: 1.0,
                windup: 0.0, strike_timer: 0.0, strike_dir: 0,
                hit_flash: 0.0, lat_vel: 0.0, knocked_out: false, last_hit_player: 0.0,
            });
        }
    }

    fn damage_player(&mut self, raw: f32, push_lat: f32, label: &str, from_cop: bool, audio: &AudioEngine) {
        if self.invuln > 0.0 || self.ragdoll_timer > 0.0 { return; }
        self.health = (self.health - raw).max(0.0);
        self.damage_flash = 0.85;
        self.shake = self.shake.max(12.0);
        self.player_lat_vel = push_lat;
        self.hit_flash = 1.0;
        if raw >= 22.0 || self.health <= 0.0 {
            self.ragdoll_timer = 1.4;
            self.nitro_active = 0.0;
            self.strike_timer = 0.0;
            let wp = self.player_world_pos();
            self.spawn_ragdoll(wp, Vec3::new(push_lat, 3.0, -self.player_speed * 0.5), BIKES[self.selected_bike].primary, false);
            self.spawn_sparks(wp, 22, [1.0, 0.55, 0.18]);
            self.push_popup(wp + Vec3::Y * 2.2, label, [1.0, 0.34, 0.28]);
            audio.play(Sfx::Crash);
            if from_cop && self.health <= 0.0 { self.trigger_fail(true, audio); }
        } else {
            audio.play(Sfx::Scrape);
        }
    }

    fn trigger_fail(&mut self, busted: bool, audio: &AudioEngine) {
        if self.screen != GameScreen::Racing { return; }
        self.total_races = self.total_races.saturating_add(1);
        self.cash = self.cash.saturating_add(self.bounty);
        self.screen = if busted { GameScreen::Busted } else { GameScreen::Wrecked };
        audio.play(if busted { Sfx::Busted } else { Sfx::Crash });
    }

    fn update_traffic(&mut self, dt: f32, demo: bool, audio: &AudioEngine) {
        let len = self.world.track.length_m;
        for i in 0..self.traffic.len() {
            let mut c = self.traffic[i].clone();
            c.s += if c.oncoming { -c.speed } else { c.speed } * dt;
            if c.s < self.player_s - 90.0 || (c.oncoming && c.s < 20.0) {
                let cand = self.player_s + 350.0 + self.rng.f32() * 420.0;
                if cand < len - 100.0 { c.s = cand; c.prev_s = cand; c.near_missed = false; c.honked = false; }
            } else if !c.oncoming && c.s > len - 40.0 {
                c.s = 90.0; c.prev_s = 90.0;
            }
            if !demo {
                let ds = (c.s - self.player_s).abs();
                let dl = (c.lat - self.player_lat).abs();
                if c.oncoming && !c.honked && c.s > self.player_s && ds < 70.0 && dl < 3.4 {
                    c.honked = true;
                    audio.play(Sfx::Horn(((c.lat - self.player_lat) / 6.0).clamp(-1.0, 1.0)));
                }
                if self.player_h < 1.8 && ds < c.length * 0.5 + 1.0 && dl < c.width * 0.5 + 0.55 {
                    if self.ragdoll_timer <= 0.0 && self.invuln <= 0.0 {
                        let dmg = if c.oncoming { 36.0 } else { 24.0 };
                        let push = if self.player_lat < c.lat { -8.5 } else { 8.5 };
                        self.damage_player(dmg, push, if c.oncoming { "HEAD-ON!" } else { "SMASH!" }, false, audio);
                        self.player_speed *= if c.oncoming { 0.25 } else { 0.45 };
                    }
                } else if !c.near_missed && ds < 4.5 && dl >= c.width * 0.5 + 0.55 && dl < c.width * 0.5 + 2.1 && self.player_speed > 36.0 {
                    c.near_missed = true;
                    self.near_misses += 1;
                    self.bounty += 60;
                    self.nitro_fuel = (self.nitro_fuel + 25.0).min(100.0);
                    audio.play(Sfx::NearMiss(((c.lat - self.player_lat) / 6.0).clamp(-1.0, 1.0)));
                    let wp = self.player_world_pos() + Vec3::Y * 2.2;
                    self.push_popup(wp, "CLOSE CALL +$60", [0.42, 0.94, 1.0]);
                }
            }
            self.traffic[i] = c;
        }
    }

    fn update_bikers(&mut self, dt: f32, audio: &AudioEngine) {
        let half = self.world.track.road_width * 0.5;
        let mut live_cops = 0;
        let mut closest_cop = 999.0f32;
        let mut cop_pan = 0.0f32;
        let mut near_cop = false;

        for i in 0..self.bikers.len() {
            let mut ko_now = None;
            let mut hit_player = None;
            {
                let b = &mut self.bikers[i];
                if b.knocked_out { continue; }
                b.hit_flash = (b.hit_flash - dt * 5.0).max(0.0);
                b.last_hit_player = (b.last_hit_player - dt).max(0.0);

                if b.is_cop {
                    live_cops += 1;
                    let d = (b.s - self.player_s).abs();
                    if d < closest_cop { closest_cop = d; cop_pan = ((b.lat - self.player_lat) / 6.0).clamp(-1.0, 1.0); }
                    if d < 7.0 && (b.lat - self.player_lat).abs() < 4.5 { near_cop = true; }
                }

                b.ai_timer -= dt;
                if b.ai_timer <= 0.0 {
                    b.ai_timer = self.rng.range(0.55, 1.45);
                    b.target_lat = self.rng.range(-half + 1.8, half - 1.8);
                    if b.is_cop || ((b.s - self.player_s).abs() < 55.0 && self.rng.f32() < b.aggression) {
                        b.target_lat = (self.player_lat + if b.lat < self.player_lat { -2.2 } else { 2.2 }).clamp(-half + 1.8, half - 1.8);
                    }
                }

                let gap = self.player_s - b.s;
                let base = 44.0 + b.skill * 20.0;
                let want = if b.is_cop {
                    self.player_speed + (gap * 0.8).clamp(-14.0, 14.0)
                } else if gap > 140.0 { base * 1.24 } else if gap < -180.0 { base * 0.82 } else { base };
                b.speed += (want - b.speed) * (dt * 2.4).min(1.0);
                b.s += b.speed * dt;

                let lat_m = ((b.target_lat - b.lat) * 2.8).clamp(-6.5, 6.5);
                b.lat = (b.lat + (lat_m + b.lat_vel) * dt).clamp(-half - 1.5, half + 1.5);
                b.lat_vel *= (-dt * 6.0).exp();
                b.lean += (lat_m * 0.14 - b.lean) * (dt * 8.0).min(1.0);

                // Near-player shoulder bump
                if self.ragdoll_timer <= 0.0 && self.bump_cd <= 0.0 && (b.s - self.player_s).abs() < 2.2 && (b.lat - self.player_lat).abs() < 1.2 {
                    self.bump_cd = 0.16;
                    let sep = if b.lat >= self.player_lat { 1.0 } else { -1.0 };
                    b.lat_vel += sep * 5.2;
                    self.player_lat_vel -= sep * 3.4;
                    audio.play(Sfx::Scrape);
                }

                // Cop/Rival attacks
                if b.atk_cd > 0.0 { b.atk_cd -= dt; }
                if b.windup > 0.0 {
                    b.windup -= dt;
                    if b.windup <= 0.0 { b.strike_timer = 0.34; b.strike_dir = if self.player_lat < b.lat { -1 } else { 1 }; }
                } else if b.strike_timer > 0.0 {
                    b.strike_timer -= dt;
                    if b.strike_timer < 0.18 && (b.s - self.player_s).abs() < 3.4 && (b.lat - self.player_lat).abs() < 2.75 && self.ragdoll_timer <= 0.0 {
                        b.strike_timer = 0.0;
                        if self.block_timer > 0.0 {
                            audio.play(Sfx::Block);
                            self.player_lat_vel = b.strike_dir as f32 * 3.0;
                        } else {
                            let dmg = if b.is_cop { 20.0 } else { 14.0 };
                            let col_dir = b.strike_dir as f32 * 5.8;
                            hit_player = Some((dmg, col_dir, b.is_cop));
                        }
                    }
                } else if b.atk_cd <= 0.0 && (b.s - self.player_s).abs() < 3.8 && (b.lat - self.player_lat).abs() < 3.0 && self.ragdoll_timer <= 0.0 {
                    if self.rng.f32() < if b.is_cop { 0.04 } else { 0.015 * b.aggression } {
                        b.windup = 0.42;
                        b.atk_cd = if b.is_cop { 1.2 } else { 2.0 };
                    }
                }

                // Shoved rivals crash into nearby traffic
                if (b.s - self.player_s).abs() < 120.0 && b.last_hit_player > 0.0 {
                    for c in &self.traffic {
                        if (b.s - c.s).abs() < c.length * 0.5 + 1.0 && (b.lat - c.lat).abs() < c.width * 0.5 + 0.5 {
                            ko_now = Some((if b.lat < c.lat { -10.0 } else { 10.0 }, b.color));
                            break;
                        }
                    }
                }
            }
            if let Some((dmg, col_dir, is_cop)) = hit_player {
                self.damage_player(dmg, col_dir, if is_cop { "BATON!" } else { "HIT!" }, is_cop, audio);
                self.focused_idx = Some(i);
                self.focused_timer = 4.0;
            }
            if let Some((push, col)) = ko_now {
                self.knock_out_biker(i, push, true, audio, col);
            }
        }

        self.bust_timer = if near_cop && (self.ragdoll_timer > 0.25 || self.player_speed < 6.0) {
            self.bust_timer + dt
        } else {
            (self.bust_timer - dt * 2.0).max(0.0)
        };
        if self.bust_timer >= 2.2 { self.trigger_fail(true, audio); }

        self.cop_active = live_cops > 0;
        self.cop_prox = if live_cops > 0 { (1.0 - closest_cop / 120.0).clamp(0.0, 1.0) } else { 0.0 };
        self.cop_pan = cop_pan;
    }

    fn check_pickups(&mut self, audio: &AudioEngine) {
        let mut got = Vec::new();
        for p in &mut self.world.pickups {
            if p.taken || (p.s - self.player_s).abs() > 3.5 || (p.lateral - self.player_lat).abs() > 2.3 { continue; }
            p.taken = true;
            got.push((p.kind, p.weapon));
        }
        for (kind, wpn) in got {
            audio.play(Sfx::Pickup);
            let wp = self.player_world_pos() + Vec3::Y * 2.3;
            match kind {
                0 => {
                    self.weapon = wpn;
                    let wd = weapon_def(wpn);
                    self.weapon_dur = wd.durability;
                    self.weapon_max_dur = wd.durability;
                    self.push_popup(wp, wd.name, wd.color);
                }
                1 => { self.bounty += 200; self.push_popup(wp, "+$200", [0.35, 1.0, 0.54]); }
                2 => { self.nitro_tanks += 1; self.push_popup(wp, "+1 NITRO", [0.38, 0.96, 1.0]); }
                _ => { self.health = (self.health + 45.0).min(self.max_health); self.push_popup(wp, "+45 HP", [0.45, 1.0, 0.62]); }
            }
        }
    }

    fn update_ragdolls(&mut self, dt: f32) {
        let mut spark_pts = Vec::new();
        self.ragdolls.retain_mut(|r| {
            r.life -= dt;
            if r.life <= 0.0 { return false; }
            r.vel.y -= 24.0 * dt;
            r.pos += r.vel * dt;
            let spin = Quat::from_scaled_axis(r.ang_vel * dt);
            r.rot = (spin * r.rot).normalize();
            let floor = r.ground_y + r.scale.y * 0.45;
            if r.pos.y < floor {
                r.pos.y = floor;
                if r.vel.y < -2.2 && r.bounces < 4 {
                    r.vel.y = -r.vel.y * 0.42;
                    r.bounces += 1;
                    spark_pts.push(r.pos);
                } else {
                    r.vel.y = 0.0;
                }
                r.vel.x *= (-dt * 4.2).exp();
                r.vel.z *= (-dt * 4.2).exp();
                r.ang_vel *= (-dt * 4.5).exp();
            }
            true
        });
        for p in spark_pts { self.spawn_sparks(p, 5, [1.0, 0.72, 0.25]); }
    }

    fn spawn_sparks(&mut self, pos: Vec3, count: usize, color: [f32; 3]) {
        for _ in 0..count {
            if self.sparks.len() >= 240 { self.sparks.remove(0); }
            let vel = Vec3::new(self.rng.range(-12.0, 12.0), self.rng.range(3.0, 11.0), self.rng.range(-12.0, 12.0));
            let life = self.rng.range(0.22, 0.50);
            self.sparks.push(Spark { pos, vel, color, life, max_life: life, size: self.rng.range(0.08, 0.16) });
        }
    }

    fn push_popup(&mut self, pos: Vec3, text: &str, color: [f32; 3]) {
        if self.popups.len() >= 16 { self.popups.remove(0); }
        self.popups.push(Popup { text: text.to_string(), world_pos: pos, color, life: 1.0, max_life: 1.0 });
    }

    fn update_sparks(&mut self, dt: f32) {
        self.sparks.retain_mut(|s| {
            s.life -= dt;
            if s.life <= 0.0 { return false; }
            s.vel.y -= 24.0 * dt;
            s.pos += s.vel * dt;
            true
        });
    }

    fn update_popups(&mut self, dt: f32) {
        self.popups.retain_mut(|p| {
            p.life -= dt;
            p.world_pos.y += dt * 1.4;
            p.life > 0.0
        });
    }

    fn update_place_and_finish(&mut self, audio: &AudioEngine) {
        let mut ahead = 0;
        for b in &self.bikers {
            if !b.is_cop && !b.knocked_out && b.s > self.player_s { ahead += 1; }
        }
        self.place = 1 + ahead;
        if self.player_s >= self.world.track.length_m {
            let mult = match self.place { 1 => 1.0, 2 => 0.65, 3 => 0.40, _ => 0.15 };
            self.last_prize = (self.world.track.prize as f32 * mult) as u32;
            self.cash = self.cash.saturating_add(self.last_prize).saturating_add(self.bounty);
            self.total_races = self.total_races.saturating_add(1);
            let ms = (self.race_time * 1000.0).round() as u32;
            let best = &mut self.best_times_ms[self.track_idx];
            if *best == 0 || ms < *best {
                *best = ms;
            }
            let place = &mut self.best_places[self.track_idx];
            if *place == 0 || self.place < usize::from(*place) {
                *place = self.place as u8;
            }
            if self.place == 1 { self.wins = self.wins.saturating_add(1); }
            self.screen = GameScreen::Results;
            audio.play(if self.place <= 3 { Sfx::Victory } else { Sfx::Checkpoint });
        }
    }

    pub fn update_camera(&mut self, dt: f32) {
        if self.screen == GameScreen::Garage {
            self.cam_pos = Vec3::new(1.55, 1.65, 5.25);
            self.cam_target = Vec3::new(0.85, 0.72, 0.0);
            self.cam_up = Vec3::Y;
            self.cam_fov = 40.0;
            return;
        }
        let a = self.interp_alpha;
        let is = mix(self.prev_player_s, self.player_s, a);
        let ilat = mix(self.prev_player_lat, self.player_lat, a);
        let ih = mix(self.prev_player_h, self.player_h, a);
        let ilean = mix(self.prev_player_lean, self.player_lean, a);
        let ps = self.world.sample_road(is);
        let spd_f = (self.player_speed / (BIKES[self.selected_bike].top_speed_kmh / 3.6)).clamp(0.0, 1.25);

        if matches!(self.screen, GameScreen::Title | GameScreen::Tracks) {
            self.cam_pos = ps.pos + ps.right * (ilat + (self.demo_time * 0.42).sin() * 2.0) - ps.tangent * 7.6 + ps.up * 2.7;
            self.cam_target = ps.pos + ps.right * (ilat * 0.5) + ps.tangent * 28.0 + ps.up * 1.4;
            self.cam_up = ps.up.lerp(Vec3::Y, 0.5).normalize();
            self.cam_fov = 62.0;
            return;
        }

        let want_lat = ilat * 0.92;
        let want_back = 4.9 + spd_f * 0.95 + if self.nitro_active > 0.0 { 0.7 } else { 0.0 };
        let want_h = 2.3 + ih * 0.4;
        let want_fov = if self.settings.reduce_motion {
            64.0
        } else {
            60.0 + spd_f * 12.0 + if self.nitro_active > 0.0 { 8.0 } else { 0.0 }
        };
        if !self.cam_ready {
            self.cam_lat = want_lat; self.cam_back = want_back; self.cam_h = want_h; self.cam_fov = want_fov; self.cam_ready = true;
        } else {
            let k = 1.0 - (-14.0 * dt).exp();
            self.cam_lat += (want_lat - self.cam_lat) * k;
            self.cam_back += (want_back - self.cam_back) * k;
            self.cam_h += (want_h - self.cam_h) * k;
            self.cam_fov += (want_fov - self.cam_fov) * (1.0 - (-8.0 * dt).exp());
        }
        let sh = if self.settings.reduce_motion { 0.0 } else { self.shake * 0.03 };
        let sx = (self.ui_time * 91.0).sin() * sh;
        let sy = (self.ui_time * 73.0).cos() * sh;
        self.cam_pos = ps.pos + ps.right * (self.cam_lat + sx) - ps.tangent * self.cam_back + ps.up * (self.cam_h + sy);
        self.cam_target = ps.pos + ps.right * (ilat * 0.85) + ps.tangent * 22.0 + ps.up * (1.25 + ih * 0.35);
        self.cam_up = (ps.up.lerp(Vec3::Y, 0.35) + ps.right * (-ilean * 0.055)).normalize();
    }

    pub fn player_world_pos(&self) -> Vec3 {
        let s = self.world.sample_road(self.player_s);
        s.pos + s.right * self.player_lat + s.up * self.player_h
    }

    pub fn road_mat(s: &RoadSample, lat: f32, y_off: f32, lean: f32) -> Mat4 {
        let neg_t = -s.tangent;
        let pos = s.pos + s.right * lat + s.up * y_off;
        let base = Mat4::from_cols(
            s.right.extend(0.0),
            s.up.extend(0.0),
            neg_t.extend(0.0),
            pos.extend(1.0),
        );
        if lean.abs() > 0.001 { base * Mat4::from_rotation_z(-lean) } else { base }
    }

    pub fn snapshot(&self, backend_name: &'static str, fps: f32, frame_ms: f32, view_proj: Mat4) -> HudSnapshot {
        let bike = BIKES[self.selected_bike];
        let kmh = self.player_speed * 3.6;
        let gp = (kmh / bike.top_speed_kmh.max(1.0)).clamp(0.0, 1.35) * 4.2;
        let gear = (1 + gp as u8).clamp(1, 5);
        let rpm_norm = (0.22 + (gp - gp.floor()) * 0.72 + if self.nitro_active > 0.0 { 0.14 } else { 0.0 }).clamp(0.14, 1.0);
        let half = self.world.track.road_width * 0.5;
        let wd = weapon_def(self.weapon);

        let mut hit_l = false;
        let mut hit_r = false;
        let mut racer_progress = Vec::with_capacity(self.bikers.len());
        let mut mirror_blips = Vec::with_capacity(14);
        for b in &self.bikers {
            if b.knocked_out { continue; }
            racer_progress.push(((b.s / self.world.track.length_m).clamp(0.0, 1.0), b.color, b.is_cop));
            let ds = b.s - self.player_s;
            let dl = b.lat - self.player_lat;
            if ds.abs() < 4.2 && dl.abs() < wd.reach + 0.5 {
                if dl < 0.0 { hit_l = true; } else { hit_r = true; }
            }
            if ds < -1.0 && ds > -110.0 && mirror_blips.len() < 12 {
                mirror_blips.push(((dl / half).clamp(-1.0, 1.0), (-ds / 110.0).clamp(0.0, 1.0), b.color, b.is_cop));
            }
        }
        for c in &self.traffic {
            let ds = c.s - self.player_s;
            if ds < -2.0 && ds > -90.0 && mirror_blips.len() < 16 {
                mirror_blips.push((((c.lat - self.player_lat) / half).clamp(-1.0, 1.0), (-ds / 90.0).clamp(0.0, 1.0), [1.0, 0.90, 0.55], false));
            }
        }
        let mut popups = Vec::with_capacity(self.popups.len());
        for p in &self.popups {
            let clip = view_proj * p.world_pos.extend(1.0);
            if clip.w > 0.1 {
                let ndc = clip.truncate() / clip.w;
                popups.push((ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5, p.text.clone(), p.color, (p.life / p.max_life).clamp(0.0, 1.0)));
            }
        }
        let (fnm, fhp, fmh, fic) = if let Some(i) = self.focused_idx {
            let b = &self.bikers[i];
            if !b.knocked_out { (Some(b.name.to_string()), b.health.max(0.0), b.max_health, b.is_cop) } else { (None, 0.0, 1.0, false) }
        } else { (None, 0.0, 1.0, false) };

        HudSnapshot {
            screen: self.screen,
            app_version: APP_VERSION,
            save_status: self.save_status,
            settings_idx: self.settings_idx,
            upgrades: self.upgrades,
            best_times_ms: self.best_times_ms,
            best_places: self.best_places,
            fullscreen: self.settings.fullscreen,
            frame_pacing: self.settings.frame_pacing,
            backend_pref: self.settings.backend_pref,
            render_scale_pct: self.settings.render_scale_pct,
            master_volume: self.settings.master_volume,
            music_enabled: self.settings.music_enabled,
            auto_gas: self.settings.auto_gas,
            steer_sens: self.settings.steer_sens,
            show_telemetry: self.settings.show_telemetry,
            reduce_motion: self.settings.reduce_motion,
            mouse_x: self.pointer.0,
            mouse_y: self.pointer.1,
            adapter_name: String::new(),
            render_w: 0,
            render_h: 0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            frame_history: Vec::new(),
            draw_calls: 0,
            total_instances: 0,
            track_idx: self.track_idx,
            garage_idx: self.garage_idx,
            menu_idx: self.menu_idx,
            cash: self.cash,
            wins: self.wins,
            total_kos: self.total_kos,
            owned_mask: self.owned_mask,
            selected_bike: self.selected_bike,
            backend_name,
            fps,
            frame_ms,
            ai_bikers: self.world.track.ai_bikers,
            ragdoll_count: self.ragdolls.len(),
            speed_kmh: kmh,
            rpm_norm,
            gear,
            place: self.place,
            total_racers: self.world.track.ai_bikers + 1,
            progress: (self.player_s / self.world.track.length_m).clamp(0.0, 1.0),
            race_time: self.race_time,
            countdown: self.countdown,
            health: self.health,
            max_health: self.max_health,
            nitro_fuel: self.nitro_fuel / 100.0,
            nitro_tanks: self.nitro_tanks,
            nitro_active: self.nitro_active > 0.0,
            weapon: self.weapon,
            weapon_dur: self.weapon_dur,
            weapon_max_dur: self.weapon_max_dur,
            heat: self.heat,
            cop_active: self.cop_active,
            cop_prox: self.cop_prox,
            race_kos: self.race_kos,
            bounty: self.bounty,
            near_misses: self.near_misses,
            last_prize: self.last_prize,
            hit_l,
            hit_r,
            banner: self.banner.clone(),
            banner_color: self.banner_color,
            banner_alpha: (self.banner_timer / (self.banner_max * 0.35)).clamp(0.0, 1.0),
            damage_flash: self.damage_flash,
            bust_progress: self.bust_timer / 2.2,
            focused_name: fnm,
            focused_hp: fhp,
            focused_max_hp: fmh,
            focused_is_cop: fic,
            racer_progress,
            mirror_blips,
            popups,
            ui_time: self.ui_time,
        }
    }
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    if (b - a).abs() > 8.0 { b } else { a + (b - a) * t }
}
