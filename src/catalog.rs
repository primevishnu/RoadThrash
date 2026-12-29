//! Shared game catalog, types, 6 biomes, 6 superbikes, 6 weapons, save helpers.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameScreen {
    Title,
    Tracks,
    Garage,
    Controls,
    Settings,
    Countdown,
    Racing,
    Paused,
    Results,
    Wrecked,
    Busted,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WeaponId {
    Fists,
    Chain,
    Bat,
    Pipe,
    Crowbar,
    Katana,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BiomeId {
    Sierra,
    Pacific,
    Redwood,
    Neon,
    Alpine,
    Storm,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WeatherKind {
    Clear,
    Fog,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Copy, Debug)]
pub struct TrackPalette {
    pub sky_top: [f32; 3],
    pub sky_mid: [f32; 3],
    pub sky_horizon: [f32; 3],
    #[allow(dead_code)]
    pub sun_color: [f32; 3],
    pub sun_glow: [f32; 3],
    pub sun_dir: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    pub sun_light: [f32; 3],
    pub asphalt: [f32; 3],
    pub lane_line: [f32; 3],
    pub shoulder: [f32; 3],
    pub rumble_a: [f32; 3],
    pub rumble_b: [f32; 3],
    pub ground_a: [f32; 3],
    pub ground_b: [f32; 3],
    pub is_night: bool,
    pub wetness: f32, // 0..1 specular wet road reflection
    pub has_ocean_left: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct TrackDef {
    #[allow(dead_code)]
    pub id: &'static str,
    pub biome: BiomeId,
    pub name: &'static str,
    pub location: &'static str,
    pub length_m: f32,
    pub road_width: f32,
    pub difficulty: u8,
    pub prize: u32,
    pub ai_bikers: usize,
    pub traffic_count: usize,
    pub grip: f32,
    pub weather: WeatherKind,
    pub has_guardrails: bool,
    pub heat_base: u8,
    pub accent: [f32; 3],
    pub seed: u64,
    pub palette: TrackPalette,
}

#[derive(Clone, Copy, Debug)]
pub struct BikeDef {
    #[allow(dead_code)]
    pub id: &'static str,
    pub name: &'static str,
    pub class_name: &'static str,
    pub price: u32,
    pub top_speed_kmh: f32,
    pub accel: f32,
    pub handling: f32,
    pub max_health: f32,
    pub max_nitro: u32,
    pub primary: [f32; 3],
    pub accent: [f32; 3],
    pub suit: [f32; 3],
    #[allow(dead_code)]
    pub helmet: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct WeaponDef {
    #[allow(dead_code)]
    pub id: WeaponId,
    pub name: &'static str,
    pub damage: f32,
    pub reach: f32,
    pub cooldown: f32,
    pub knockback: f32,
    pub durability: u32,
    pub color: [f32; 3],
}

pub struct UpgradeDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub base_cost: u32,
    pub step_cost: u32,
    pub color: [f32; 3],
}

pub const UPGRADES: [UpgradeDef; 4] = [
    UpgradeDef { name: "ENGINE",   desc: "TOP SPEED & ACCEL",  base_cost: 650, step_cost: 700, color: [1.00, 0.48, 0.16] },
    UpgradeDef { name: "ARMOR",    desc: "CHASSIS STRENGTH",   base_cost: 550, step_cost: 600, color: [0.28, 0.94, 0.54] },
    UpgradeDef { name: "NITRO",    desc: "RESERVE & RECHARGE", base_cost: 600, step_cost: 650, color: [0.16, 0.88, 1.00] },
    UpgradeDef { name: "HANDLING", desc: "GRIP & LEAN SPEED",  base_cost: 500, step_cost: 550, color: [0.98, 0.82, 0.24] },
];

pub fn upgrade_cost(slot: usize, current_level: u8) -> u32 {
    let u = &UPGRADES[slot.min(3)];
    u.base_cost + u.step_cost * (current_level as u32)
}

pub const WEAPONS: [WeaponDef; 6] = [
    WeaponDef { id: WeaponId::Fists,   name: "FISTS",       damage: 20.0, reach: 2.5, cooldown: 0.28, knockback: 5.5,  durability: 0,  color: [0.90, 0.92, 0.96] },
    WeaponDef { id: WeaponId::Chain,   name: "STEEL CHAIN", damage: 32.0, reach: 3.3, cooldown: 0.36, knockback: 8.5,  durability: 14, color: [0.62, 0.91, 1.00] },
    WeaponDef { id: WeaponId::Bat,     name: "SLUGGER BAT", damage: 36.0, reach: 3.1, cooldown: 0.42, knockback: 11.0, durability: 12, color: [0.96, 0.72, 0.38] },
    WeaponDef { id: WeaponId::Pipe,    name: "LEAD PIPE",   damage: 40.0, reach: 3.0, cooldown: 0.44, knockback: 9.8,  durability: 12, color: [0.78, 0.82, 0.88] },
    WeaponDef { id: WeaponId::Crowbar, name: "CROWBAR",     damage: 44.0, reach: 2.9, cooldown: 0.38, knockback: 9.2,  durability: 10, color: [1.00, 0.40, 0.32] },
    WeaponDef { id: WeaponId::Katana,  name: "KATANA",      damage: 58.0, reach: 3.5, cooldown: 0.30, knockback: 10.5, durability: 9,  color: [0.46, 0.96, 1.00] },
];

pub fn weapon_def(id: WeaponId) -> &'static WeaponDef {
    match id {
        WeaponId::Fists => &WEAPONS[0],
        WeaponId::Chain => &WEAPONS[1],
        WeaponId::Bat => &WEAPONS[2],
        WeaponId::Pipe => &WEAPONS[3],
        WeaponId::Crowbar => &WEAPONS[4],
        WeaponId::Katana => &WEAPONS[5],
    }
}

pub const BIKES: [BikeDef; 6] = [
    BikeDef { id: "rat400",      name: "RAT 400",      class_name: "STREET",  price: 0,     top_speed_kmh: 230.0, accel: 1.00, handling: 1.00, max_health: 100.0, max_nitro: 3, primary: [0.85, 0.22, 0.16], accent: [1.00, 0.78, 0.23], suit: [0.16, 0.17, 0.20], helmet: [0.90, 0.92, 0.95] },
    BikeDef { id: "kamikaze600", name: "KAMIKAZE 600", class_name: "SPORT",   price: 1800,  top_speed_kmh: 262.0, accel: 1.18, handling: 1.14, max_health: 120.0, max_nitro: 3, primary: [0.09, 0.64, 0.86], accent: [1.00, 1.00, 1.00], suit: [0.10, 0.15, 0.26], helmet: [0.12, 0.78, 1.00] },
    BikeDef { id: "ironhog900",  name: "IRONHOG 900",  class_name: "CRUISER", price: 3200,  top_speed_kmh: 274.0, accel: 1.24, handling: 1.08, max_health: 165.0, max_nitro: 4, primary: [0.22, 0.23, 0.28], accent: [0.89, 0.66, 0.23], suit: [0.14, 0.11, 0.10], helmet: [0.28, 0.30, 0.35] },
    BikeDef { id: "diablo990",   name: "DIABLO 990",   class_name: "SUPER",   price: 5400,  top_speed_kmh: 300.0, accel: 1.38, handling: 1.24, max_health: 145.0, max_nitro: 4, primary: [0.96, 0.48, 0.08], accent: [1.00, 0.89, 0.37], suit: [0.19, 0.11, 0.09], helmet: [1.00, 0.55, 0.14] },
    BikeDef { id: "apex1100rr",  name: "APEX 1100 RR", class_name: "FACTORY", price: 8500,  top_speed_kmh: 332.0, accel: 1.54, handling: 1.35, max_health: 160.0, max_nitro: 5, primary: [0.18, 0.85, 0.40], accent: [0.10, 0.12, 0.14], suit: [0.09, 0.13, 0.11], helmet: [0.26, 1.00, 0.51] },
    BikeDef { id: "valkyrie",    name: "VALKYRIE X",   class_name: "HYPER",   price: 13500, top_speed_kmh: 368.0, accel: 1.72, handling: 1.45, max_health: 190.0, max_nitro: 6, primary: [0.64, 0.26, 1.00], accent: [0.00, 0.94, 1.00], suit: [0.10, 0.07, 0.16], helmet: [1.00, 0.82, 0.29] },
];

pub const TRACKS: [TrackDef; 6] = [
    TrackDef {
        id: "sierra", biome: BiomeId::Sierra, name: "SIERRA CANYON", location: "NEVADA DESERT",
        length_m: 4400.0, road_width: 18.0, difficulty: 1, prize: 1800, ai_bikers: 120, traffic_count: 34,
        grip: 1.00, weather: WeatherKind::Clear, has_guardrails: false, heat_base: 1,
        accent: [1.00, 0.59, 0.22], seed: 101,
        palette: TrackPalette {
            sky_top: [0.09, 0.14, 0.40], sky_mid: [0.58, 0.22, 0.42], sky_horizon: [1.00, 0.62, 0.30],
            sun_color: [1.00, 0.95, 0.72], sun_glow: [1.00, 0.48, 0.18], sun_dir: [0.16, 0.21, -0.96],
            fog_color: [0.90, 0.56, 0.34], fog_start: 110.0, fog_end: 560.0, sun_light: [1.00, 0.82, 0.55],
            asphalt: [0.18, 0.16, 0.18], lane_line: [1.00, 0.85, 0.34], shoulder: [0.58, 0.39, 0.24],
            rumble_a: [0.85, 0.24, 0.18], rumble_b: [0.95, 0.91, 0.82], ground_a: [0.76, 0.50, 0.26], ground_b: [0.62, 0.38, 0.18],
            is_night: false, wetness: 0.08, has_ocean_left: false,
        },
    },
    TrackDef {
        id: "pacific", biome: BiomeId::Pacific, name: "PACIFIC COAST", location: "CALIFORNIA HWY 1",
        length_m: 4800.0, road_width: 18.0, difficulty: 2, prize: 2800, ai_bikers: 120, traffic_count: 38,
        grip: 1.00, weather: WeatherKind::Clear, has_guardrails: true, heat_base: 1,
        accent: [0.13, 0.78, 0.91], seed: 202,
        palette: TrackPalette {
            sky_top: [0.10, 0.38, 0.82], sky_mid: [0.34, 0.66, 0.94], sky_horizon: [0.82, 0.93, 0.99],
            sun_color: [1.00, 0.99, 0.88], sun_glow: [1.00, 0.88, 0.54], sun_dir: [-0.26, 0.42, -0.87],
            fog_color: [0.72, 0.87, 0.95], fog_start: 130.0, fog_end: 600.0, sun_light: [1.00, 0.96, 0.86],
            asphalt: [0.20, 0.21, 0.24], lane_line: [1.00, 0.88, 0.32], shoulder: [0.82, 0.77, 0.60],
            rumble_a: [0.86, 0.20, 0.20], rumble_b: [0.97, 0.97, 0.97], ground_a: [0.40, 0.68, 0.32], ground_b: [0.28, 0.54, 0.22],
            is_night: false, wetness: 0.12, has_ocean_left: true,
        },
    },
    TrackDef {
        id: "redwood", biome: BiomeId::Redwood, name: "REDWOOD RIDGE", location: "NORTHERN TIMBERLANDS",
        length_m: 5200.0, road_width: 17.5, difficulty: 3, prize: 4000, ai_bikers: 120, traffic_count: 40,
        grip: 0.96, weather: WeatherKind::Fog, has_guardrails: false, heat_base: 2,
        accent: [0.26, 0.83, 0.43], seed: 303,
        palette: TrackPalette {
            sky_top: [0.16, 0.30, 0.38], sky_mid: [0.44, 0.58, 0.56], sky_horizon: [0.82, 0.88, 0.78],
            sun_color: [1.00, 0.94, 0.76], sun_glow: [0.90, 0.86, 0.65], sun_dir: [0.30, 0.32, -0.90],
            fog_color: [0.72, 0.80, 0.71], fog_start: 75.0, fog_end: 420.0, sun_light: [1.00, 0.94, 0.78],
            asphalt: [0.15, 0.16, 0.15], lane_line: [0.95, 0.81, 0.30], shoulder: [0.44, 0.31, 0.20],
            rumble_a: [0.92, 0.72, 0.16], rumble_b: [0.16, 0.18, 0.16], ground_a: [0.19, 0.38, 0.17], ground_b: [0.14, 0.29, 0.12],
            is_night: false, wetness: 0.18, has_ocean_left: false,
        },
    },
    TrackDef {
        id: "neon", biome: BiomeId::Neon, name: "METRO NEON", location: "MIDNIGHT EXPRESSWAY",
        length_m: 5600.0, road_width: 18.5, difficulty: 4, prize: 5800, ai_bikers: 120, traffic_count: 46,
        grip: 0.95, weather: WeatherKind::Rain, has_guardrails: true, heat_base: 2,
        accent: [1.00, 0.26, 0.78], seed: 404,
        palette: TrackPalette {
            sky_top: [0.02, 0.03, 0.10], sky_mid: [0.11, 0.06, 0.25], sky_horizon: [0.42, 0.13, 0.38],
            sun_color: [0.90, 0.94, 1.00], sun_glow: [0.72, 0.24, 0.72], sun_dir: [0.02, 0.28, -0.96],
            fog_color: [0.14, 0.07, 0.22], fog_start: 80.0, fog_end: 460.0, sun_light: [0.62, 0.76, 1.00],
            asphalt: [0.09, 0.08, 0.13], lane_line: [1.00, 0.85, 0.32], shoulder: [0.24, 0.20, 0.28],
            rumble_a: [1.00, 0.18, 0.60], rumble_b: [0.00, 0.90, 1.00], ground_a: [0.09, 0.08, 0.16], ground_b: [0.07, 0.06, 0.12],
            is_night: true, wetness: 0.95, has_ocean_left: false,
        },
    },
    TrackDef {
        id: "alpine", biome: BiomeId::Alpine, name: "ALPINE SUMMIT", location: "HIGH PASS",
        length_m: 6000.0, road_width: 17.5, difficulty: 5, prize: 8000, ai_bikers: 120, traffic_count: 42,
        grip: 0.89, weather: WeatherKind::Snow, has_guardrails: true, heat_base: 2,
        accent: [0.55, 0.83, 1.00], seed: 505,
        palette: TrackPalette {
            sky_top: [0.09, 0.20, 0.42], sky_mid: [0.33, 0.50, 0.72], sky_horizon: [0.86, 0.91, 0.97],
            sun_color: [1.00, 0.98, 0.94], sun_glow: [0.74, 0.85, 1.00], sun_dir: [-0.18, 0.30, -0.94],
            fog_color: [0.78, 0.85, 0.94], fog_start: 95.0, fog_end: 490.0, sun_light: [0.95, 0.97, 1.00],
            asphalt: [0.22, 0.24, 0.28], lane_line: [1.00, 0.86, 0.28], shoulder: [0.72, 0.76, 0.83],
            rumble_a: [0.88, 0.21, 0.19], rumble_b: [0.96, 0.97, 1.00], ground_a: [0.86, 0.90, 0.95], ground_b: [0.76, 0.82, 0.89],
            is_night: false, wetness: 0.58, has_ocean_left: false,
        },
    },
    TrackDef {
        id: "storm", biome: BiomeId::Storm, name: "STORMFRONT PASS", location: "DEADMAN RIDGE",
        length_m: 6600.0, road_width: 18.0, difficulty: 6, prize: 12000, ai_bikers: 120, traffic_count: 48,
        grip: 0.90, weather: WeatherKind::Storm, has_guardrails: true, heat_base: 3,
        accent: [1.00, 0.28, 0.28], seed: 606,
        palette: TrackPalette {
            sky_top: [0.04, 0.06, 0.11], sky_mid: [0.14, 0.17, 0.25], sky_horizon: [0.38, 0.25, 0.26],
            sun_color: [0.85, 0.89, 0.94], sun_glow: [1.00, 0.38, 0.22], sun_dir: [0.08, 0.15, -0.98],
            fog_color: [0.22, 0.25, 0.32], fog_start: 78.0, fog_end: 420.0, sun_light: [0.78, 0.84, 0.96],
            asphalt: [0.11, 0.12, 0.15], lane_line: [1.00, 0.75, 0.23], shoulder: [0.32, 0.28, 0.27],
            rumble_a: [1.00, 0.23, 0.19], rumble_b: [0.91, 0.91, 0.91], ground_a: [0.16, 0.18, 0.19], ground_b: [0.11, 0.13, 0.14],
            is_night: true, wetness: 0.92, has_ocean_left: false,
        },
    },
];

pub struct Rng {
    state: u64,
}
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15) }
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
}
