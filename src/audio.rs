//! Pure zero-dependency WinMM `waveOutOpen` audio engine for ROAD THRASH: WGSL.
//!
//! Features:
//! - Low-latency 4 x 256 stereo PCM playback at 22,050 Hz (16-bit, ~46 ms total)
//! - Exact stereo panning: `left = mix - side; right = mix + side`
//! - Dual-harmonic inline-4 sportbike engine with 5-speed gearbox cuts & rev-match
//! - Edge-triggered exhaust deceleration pops & turbo nitro jet turbine whine
//! - Distance-attenuated stereo police siren with Doppler/filter response
//! - 128 BPM FM synth-rock soundtrack (kick/snare/hi-hat/bass/power-chords/lead)
//! - Priority voice stealing (never steals Ko/Victory/Busted/Crash) + scrape limiter
//! - Smooth ~40 ms pause/music fades, soft-knee limiter, zero allocations in render loop
//! - Graceful no-op fallback when no audio device is present or on non-Windows targets

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const SAMPLE_RATE: u32 = 22_050;
const SAMPLE_RATE_F: f32 = SAMPLE_RATE as f32;
const INV_SR: f32 = 1.0 / SAMPLE_RATE_F;
const TAU: f32 = core::f32::consts::TAU;

const CHANNELS: u16 = 2;
const BITS_PER_SAMPLE: u16 = 16;
const NUM_BUFFERS: usize = 4;
const BUFFER_FRAMES: usize = 256;
const BUFFER_SAMPLES: usize = BUFFER_FRAMES * CHANNELS as usize;

const SFX_QUEUE_CAP: usize = 32;
const MAX_VOICES: usize = 16;
const SCRAPE_MIN_INTERVAL_SAMPLES: u64 = (SAMPLE_RATE as u64 * 90) / 1000; // ~90 ms

const PRIORITY_LOW: u8 = 0;
const PRIORITY_MED: u8 = 1;
const PRIORITY_HIGH: u8 = 2;
const PRIORITY_PROTECTED: u8 = 3; // Ko / Victory / Busted / Crash — never stolen

const PAUSE_FADE_STEP: f32 = 1.0 / (0.040 * SAMPLE_RATE_F); // ~40 ms
const MUSIC_FADE_STEP: f32 = 1.0 / (0.040 * SAMPLE_RATE_F); // ~40 ms
const VOLUME_SMOOTH_COEFF: f32 = 0.0045; // ~10 ms

// 128 BPM sixteenth-note duration in samples
const STEP_SAMPLES: f32 = SAMPLE_RATE_F * (60.0 / 128.0 / 4.0);

#[derive(Clone, Copy, Default)]
pub struct AudioTelemetry {
    pub active: bool,
    pub speed_norm: f32,    // 0..1.4
    pub throttle: f32,      // 0..1
    pub nitro: bool,
    pub off_road: bool,
    pub airborne: bool,
    pub braking: bool,
    pub cop_proximity: f32, // 0..1
    pub cop_pan: f32,       // -1..1
    pub master_volume: f32, // 0..1
    pub music_enabled: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Sfx {
    MenuTick,
    MenuConfirm,
    Countdown(i32),
    Swing,
    Hit(bool), // crit
    Kick,
    Block,
    ParrySteal,
    Scrape,
    Crash,
    Ko(bool),  // boss/cop
    Horn(f32), // pan
    NearMiss(f32),
    NitroStart,
    Pickup,
    Checkpoint,
    Thunder,
    Victory,
    Busted,
    Cash,
}

// ---------------------------------------------------------------------------
// Lock-free telemetry snapshot + fixed-capacity zero-alloc SFX ring buffer
// ---------------------------------------------------------------------------

struct AtomicTelemetry {
    active: AtomicBool,
    speed_norm: AtomicU32,
    throttle: AtomicU32,
    nitro: AtomicBool,
    off_road: AtomicBool,
    airborne: AtomicBool,
    braking: AtomicBool,
    cop_proximity: AtomicU32,
    cop_pan: AtomicU32,
    master_volume: AtomicU32,
    music_enabled: AtomicBool,
}

impl AtomicTelemetry {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            speed_norm: AtomicU32::new(0.0_f32.to_bits()),
            throttle: AtomicU32::new(0.0_f32.to_bits()),
            nitro: AtomicBool::new(false),
            off_road: AtomicBool::new(false),
            airborne: AtomicBool::new(false),
            braking: AtomicBool::new(false),
            cop_proximity: AtomicU32::new(0.0_f32.to_bits()),
            cop_pan: AtomicU32::new(0.0_f32.to_bits()),
            master_volume: AtomicU32::new(0.8_f32.to_bits()),
            music_enabled: AtomicBool::new(true),
        }
    }

    #[inline]
    fn store(&self, t: AudioTelemetry) {
        self.active.store(t.active, Ordering::Relaxed);
        self.speed_norm.store(t.speed_norm.to_bits(), Ordering::Relaxed);
        self.throttle.store(t.throttle.to_bits(), Ordering::Relaxed);
        self.nitro.store(t.nitro, Ordering::Relaxed);
        self.off_road.store(t.off_road, Ordering::Relaxed);
        self.airborne.store(t.airborne, Ordering::Relaxed);
        self.braking.store(t.braking, Ordering::Relaxed);
        self.cop_proximity.store(t.cop_proximity.to_bits(), Ordering::Relaxed);
        self.cop_pan.store(t.cop_pan.to_bits(), Ordering::Relaxed);
        self.master_volume.store(t.master_volume.to_bits(), Ordering::Relaxed);
        self.music_enabled.store(t.music_enabled, Ordering::Relaxed);
    }

    #[inline]
    fn load(&self) -> AudioTelemetry {
        AudioTelemetry {
            active: self.active.load(Ordering::Relaxed),
            speed_norm: sanitize(f32::from_bits(self.speed_norm.load(Ordering::Relaxed)), 0.0, 1.6),
            throttle: sanitize(f32::from_bits(self.throttle.load(Ordering::Relaxed)), 0.0, 1.0),
            nitro: self.nitro.load(Ordering::Relaxed),
            off_road: self.off_road.load(Ordering::Relaxed),
            airborne: self.airborne.load(Ordering::Relaxed),
            braking: self.braking.load(Ordering::Relaxed),
            cop_proximity: sanitize(f32::from_bits(self.cop_proximity.load(Ordering::Relaxed)), 0.0, 1.0),
            cop_pan: sanitize(f32::from_bits(self.cop_pan.load(Ordering::Relaxed)), -1.0, 1.0),
            master_volume: sanitize(f32::from_bits(self.master_volume.load(Ordering::Relaxed)), 0.0, 1.0),
            music_enabled: self.music_enabled.load(Ordering::Relaxed),
        }
    }
}

struct SfxRing {
    buf: [Sfx; SFX_QUEUE_CAP],
    head: usize,
    tail: usize,
    len: usize,
}

impl SfxRing {
    fn new() -> Self {
        Self {
            buf: [Sfx::MenuTick; SFX_QUEUE_CAP],
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    #[inline]
    fn push(&mut self, sfx: Sfx) {
        if self.len == SFX_QUEUE_CAP {
            // Prefer keeping protected SFX over oldest queued item.
            if sfx_priority(sfx) >= PRIORITY_PROTECTED {
                self.buf[self.tail] = sfx;
                self.tail = (self.tail + 1) % SFX_QUEUE_CAP;
                self.head = (self.head + 1) % SFX_QUEUE_CAP;
            }
            return;
        }
        self.buf[self.tail] = sfx;
        self.tail = (self.tail + 1) % SFX_QUEUE_CAP;
        self.len += 1;
    }

    #[inline]
    fn pop(&mut self) -> Option<Sfx> {
        if self.len == 0 {
            return None;
        }
        let sfx = self.buf[self.head];
        self.head = (self.head + 1) % SFX_QUEUE_CAP;
        self.len -= 1;
        Some(sfx)
    }
}

struct SharedState {
    stop: AtomicBool,
    telemetry: AtomicTelemetry,
    sfx_queue: Mutex<SfxRing>,
}

// ---------------------------------------------------------------------------
// Public AudioEngine
// ---------------------------------------------------------------------------

pub struct AudioEngine {
    shared: Arc<SharedState>,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        Self::with_output(true)
    }

    pub fn silent() -> Self {
        Self::with_output(false)
    }

    fn with_output(output: bool) -> Self {
        let shared = Arc::new(SharedState {
            stop: AtomicBool::new(false),
            telemetry: AtomicTelemetry::new(),
            sfx_queue: Mutex::new(SfxRing::new()),
        });

        #[cfg(windows)]
        let thread = if output {
            let shared_bg = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("road-thrash-audio".to_string())
                .spawn(move || winmm::audio_thread(shared_bg))
                .ok()
        } else { None };
        #[cfg(not(windows))]
        let _ = output;

        Self {
            shared,
            #[cfg(windows)]
            thread,
        }
    }

    #[inline]
    pub fn update(&self, t: AudioTelemetry) {
        self.shared.telemetry.store(t);
    }

    #[inline]
    pub fn play(&self, sfx: Sfx) {
        if let Ok(mut q) = self.shared.sfx_queue.lock() {
            q.push(sfx);
        }
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        #[cfg(windows)]
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

// ---------------------------------------------------------------------------
// DSP Helpers
// ---------------------------------------------------------------------------

#[inline]
fn sanitize(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_finite() {
        x.clamp(lo, hi)
    } else {
        0.0
    }
}

/// Exact stereo pan polarity: `left = mix - side; right = mix + side;`
#[inline]
fn add_panned(left: &mut f32, right: &mut f32, sample: f32, pan: f32) {
    let p = pan.clamp(-1.0, 1.0);
    let mix = sample * 0.6;
    let side = mix * p;
    *left += mix - side;
    *right += mix + side;
}

/// C1-continuous soft-knee limiter approaching +/-1.0 asymptotically.
#[inline]
fn soft_limit(x: f32) -> f32 {
    let ax = x.abs();
    if ax <= 0.72 {
        x
    } else {
        let over = (ax - 0.72) / 0.28;
        x.signum() * (0.72 + 0.28 * (over / (1.0 + over)))
    }
}

#[inline]
fn wrap_phase(p: f32) -> f32 {
    if p >= 1.0 {
        p - p.floor()
    } else if p < 0.0 {
        p - p.floor()
    } else {
        p
    }
}

#[inline]
fn sfx_priority(sfx: Sfx) -> u8 {
    match sfx {
        Sfx::Ko(_) | Sfx::Victory | Sfx::Busted | Sfx::Crash => PRIORITY_PROTECTED,
        Sfx::ParrySteal | Sfx::Thunder | Sfx::Checkpoint | Sfx::NitroStart | Sfx::Countdown(_) => {
            PRIORITY_HIGH
        }
        Sfx::Hit(_)
        | Sfx::Kick
        | Sfx::Block
        | Sfx::Horn(_)
        | Sfx::Pickup
        | Sfx::Cash
        | Sfx::NearMiss(_)
        | Sfx::MenuConfirm => PRIORITY_MED,
        Sfx::MenuTick | Sfx::Swing | Sfx::Scrape => PRIORITY_LOW,
    }
}

#[inline]
fn midi_to_hz(note: f32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69.0) * (1.0 / 12.0))
}

struct Rng {
    state: u32,
}

impl Rng {
    fn new(seed: u32) -> Self {
        Self { state: seed.max(1) }
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    /// Uniform white noise in [-1.0, 1.0].
    #[inline]
    fn next_f32(&mut self) -> f32 {
        let v = (self.next_u32() >> 8) as f32 * (1.0 / 16_777_215.0);
        v * 2.0 - 1.0
    }
}

// ---------------------------------------------------------------------------
// SFX Voices
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    sfx: Sfx,
    priority: u8,
    age: u32,
    t: f32,
    dur: f32,
    phase: f32,
    phase2: f32,
    phase3: f32,
    pan: f32,
    filter: f32,
    filter2: f32,
    ignore_pause: bool,
}

impl Voice {
    const fn empty() -> Self {
        Self {
            active: false,
            sfx: Sfx::MenuTick,
            priority: 0,
            age: 0,
            t: 0.0,
            dur: 0.1,
            phase: 0.0,
            phase2: 0.0,
            phase3: 0.0,
            pan: 0.0,
            filter: 0.0,
            filter2: 0.0,
            ignore_pause: false,
        }
    }

    fn init(&mut self, sfx: Sfx) {
        self.active = true;
        self.sfx = sfx;
        self.priority = sfx_priority(sfx);
        self.age = 0;
        self.t = 0.0;
        self.phase = 0.0;
        self.phase2 = 0.0;
        self.phase3 = 0.0;
        self.filter = 0.0;
        self.filter2 = 0.0;

        let (dur, pan, ignore_pause) = match sfx {
            Sfx::MenuTick => (0.045, 0.0, true),
            Sfx::MenuConfirm => (0.19, 0.0, true),
            Sfx::Countdown(n) => (if n <= 0 { 0.36 } else { 0.17 }, 0.0, true),
            Sfx::Swing => (0.17, 0.0, false),
            Sfx::Hit(crit) => (if crit { 0.30 } else { 0.21 }, 0.0, false),
            Sfx::Kick => (0.22, 0.0, false),
            Sfx::Block => (0.15, 0.0, false),
            Sfx::ParrySteal => (0.36, 0.0, false),
            Sfx::Scrape => (0.14, 0.0, false),
            Sfx::Crash => (0.92, 0.0, false),
            Sfx::Ko(boss) => (if boss { 1.05 } else { 0.72 }, 0.0, false),
            Sfx::Horn(p) => (0.36, p.clamp(-1.0, 1.0), false),
            Sfx::NearMiss(p) => (0.28, p.clamp(-1.0, 1.0), false),
            Sfx::NitroStart => (0.52, 0.0, false),
            Sfx::Pickup => (0.34, 0.0, false),
            Sfx::Checkpoint => (0.64, 0.0, false),
            Sfx::Thunder => (1.45, 0.0, false),
            Sfx::Victory => (1.50, 0.0, true),
            Sfx::Busted => (1.30, 0.0, true),
            Sfx::Cash => (0.42, 0.0, true),
        };

        self.dur = dur;
        self.pan = pan;
        self.ignore_pause = ignore_pause;
    }

    #[inline]
    fn render(&mut self, rng: &mut Rng) -> (f32, f32) {
        let t = self.t;
        let p = (t / self.dur).min(1.0);
        let inv = 1.0 - p;
        let noise = rng.next_f32();
        self.t += INV_SR;
        self.age = self.age.saturating_add(1);
        if self.t >= self.dur {
            self.active = false;
        }

        let mono: f32;
        let mut pan = self.pan;

        match self.sfx {
            Sfx::MenuTick => {
                let freq = 940.0 - 260.0 * p;
                self.phase = wrap_phase(self.phase + freq * INV_SR);
                let env = inv * inv * (t * 260.0).min(1.0);
                mono = (self.phase * TAU).sin() * env * 0.22;
            }
            Sfx::MenuConfirm => {
                let f1 = if t < 0.06 { 523.25 } else { 783.99 };
                let f2 = if t < 0.06 { 783.99 } else { 1046.50 };
                self.phase = wrap_phase(self.phase + f1 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + f2 * INV_SR);
                let env = inv * (t * 220.0).min(1.0);
                mono = ((self.phase * TAU).sin() * 0.65 + (self.phase2 * TAU).sin() * 0.45)
                    * env
                    * 0.28;
            }
            Sfx::Countdown(n) => {
                let (f1, f2, gain) = if n <= 0 {
                    (880.0, 1318.5, 0.34)
                } else if n == 1 {
                    (523.25, 1046.5, 0.28)
                } else {
                    (440.0, 659.25, 0.26)
                };
                self.phase = wrap_phase(self.phase + f1 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + f2 * INV_SR);
                let env = (t * 180.0).min(1.0) * (1.0 - p * 0.85) * inv.sqrt();
                let s1 = (self.phase * TAU).sin();
                let s2 = (self.phase2 * TAU).sin() * 0.35;
                mono = (s1 + s2) * env * gain;
            }
            Sfx::Swing => {
                // Swept filtered whoosh.
                let cutoff = 0.04 + 0.30 * (p * core::f32::consts::PI).sin();
                self.filter += (noise - self.filter) * cutoff;
                let hp = noise - self.filter;
                self.filter2 += (hp - self.filter2) * (cutoff * 1.4);
                let env = (p * core::f32::consts::PI).sin().powf(0.8);
                mono = self.filter2 * env * 0.36;
            }
            Sfx::Hit(crit) => {
                let f_drop = if crit { 190.0 } else { 155.0 } * (1.0 - p * 0.72) + 42.0;
                self.phase = wrap_phase(self.phase + f_drop * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + (if crit { 430.0 } else { 290.0 }) * INV_SR);
                let thump = (self.phase * TAU).sin() * (1.0 - p).powf(2.4);
                self.filter += (noise - self.filter) * (0.45 * inv + 0.08);
                let slap = self.filter * (-t * 42.0).exp();
                let crunch = if crit {
                    ((self.phase2 * TAU).sin() * 2.2).tanh() * (-t * 20.0).exp() * 0.45
                } else {
                    0.0
                };
                mono = (thump * 0.65 + slap * 0.65 + crunch) * (if crit { 0.78 } else { 0.58 });
            }
            Sfx::Kick => {
                let freq = 148.0 * (-t * 14.0).exp() + 46.0;
                self.phase = wrap_phase(self.phase + freq * INV_SR);
                let thud = (self.phase * TAU).sin() * (-t * 11.0).exp();
                self.filter += (noise - self.filter) * 0.32;
                let scuff = self.filter * (-t * 28.0).exp();
                mono = (thud * 0.8 + scuff * 0.5) * 0.64;
            }
            Sfx::Block => {
                self.phase = wrap_phase(self.phase + 220.0 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + 515.0 * INV_SR);
                self.filter += (noise - self.filter) * 0.36;
                let env = (-t * 26.0).exp();
                mono = ((self.phase * TAU).sin() * 0.55
                    + (self.phase2 * TAU).sin() * 0.35
                    + self.filter * 0.55)
                    * env
                    * 0.55;
            }
            Sfx::ParrySteal => {
                let chime_f = if t < 0.08 { 987.77 } else { 1479.98 };
                self.phase = wrap_phase(self.phase + 1180.0 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + 1720.0 * INV_SR);
                self.phase3 = wrap_phase(self.phase3 + chime_f * INV_SR);
                let clang = ((self.phase * TAU).sin() + (self.phase2 * TAU).sin() * 0.7)
                    * (-t * 16.0).exp();
                let shimmer = (self.phase3 * TAU).sin() * ((t - 0.03).max(0.0) * 60.0).min(1.0)
                    * (-t * 7.5).exp();
                mono = (clang * 0.35 + shimmer * 0.48) * 0.62;
            }
            Sfx::Scrape => {
                self.phase = wrap_phase(self.phase + (380.0 + 180.0 * (t * 90.0).sin()) * INV_SR);
                self.filter += (noise - self.filter) * 0.52;
                let hp = noise - self.filter;
                let buzz = (self.phase * TAU).sin().signum() * 0.25;
                let env = (t * 180.0).min(1.0) * inv.powf(0.8);
                mono = (hp * 0.75 + buzz) * env * 0.36;
            }
            Sfx::Crash => {
                // Multi-layer impact boom + metallic crunch + long skid debris.
                let boom_f = 120.0 * (-t * 6.5).exp() + 34.0;
                self.phase = wrap_phase(self.phase + boom_f * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + (280.0 + 140.0 * noise) * INV_SR);
                let boom = (self.phase * TAU).sin() * (-t * 4.2).exp();
                let cutoff = 0.06 + 0.55 * (-t * 4.0).exp();
                self.filter += (noise - self.filter) * cutoff;
                let crunch = ((self.phase2 * TAU).sin() * 2.5).tanh() * (-t * 6.8).exp() * 0.35;
                let skid = self.filter * (-t * 2.4).exp();
                mono = (boom * 0.78 + skid * 0.72 + crunch) * 0.85;
            }
            Sfx::Ko(boss) => {
                let impact_f = (if boss { 110.0 } else { 145.0 }) * (-t * 7.0).exp() + 32.0;
                let drop_f = (if boss { 520.0 } else { 420.0 }) * (1.0 - p * 0.78);
                self.phase = wrap_phase(self.phase + impact_f * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + drop_f * INV_SR);
                self.phase3 = wrap_phase(self.phase3 + (drop_f * 1.498) * INV_SR);
                let boom = (self.phase * TAU).sin() * (-t * 3.8).exp();
                let mod_sig = (self.phase3 * TAU).sin() * (2.6 * inv);
                let fm_down = (self.phase2 * TAU + mod_sig).sin() * inv.powf(1.3);
                self.filter += (noise - self.filter) * (0.28 * inv + 0.05);
                let debris = self.filter * (-t * 6.0).exp();
                let extra = if boss && t > 0.14 {
                    let s = ((t - 0.14) * 55.0).min(1.0) * (-(t - 0.14) * 3.2).exp();
                    (self.phase2 * TAU * 0.5).sin() * s * 0.38
                } else {
                    0.0
                };
                mono = (boom * 0.72 + fm_down * 0.42 + debris * 0.48 + extra) * 0.86;
            }
            Sfx::Horn(base_pan) => {
                pan = base_pan;
                self.phase = wrap_phase(self.phase + 338.0 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + 425.0 * INV_SR);
                let raw = ((self.phase * TAU).sin() + (self.phase2 * TAU).sin()) * 0.9;
                let honk = (raw * 1.8).tanh();
                let env = (t * 90.0).min(1.0) * (inv * 8.0).min(1.0);
                mono = honk * env * 0.30;
            }
            Sfx::NearMiss(base_pan) => {
                // Slight pan drift across the player for Doppler excitement.
                pan = (base_pan * (1.0 - p * 0.35)).clamp(-1.0, 1.0);
                let cutoff = 0.05 + 0.38 * (p * core::f32::consts::PI).sin();
                self.filter += (noise - self.filter) * cutoff;
                let hp = noise - self.filter;
                self.phase = wrap_phase(self.phase + (320.0 - 170.0 * p) * INV_SR);
                let air = (self.phase * TAU).sin() * 0.25;
                let env = (p * core::f32::consts::PI).sin();
                mono = (hp * 0.75 + air) * env * 0.42;
            }
            Sfx::NitroStart => {
                let jet_f = 280.0 + 1650.0 * p.powf(0.85);
                self.phase = wrap_phase(self.phase + jet_f * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + (62.0 + 48.0 * inv) * INV_SR);
                let turbine = (self.phase * TAU).sin() * p.min(1.0) * inv.sqrt();
                let boom = (self.phase2 * TAU).sin() * (-t * 7.5).exp();
                self.filter += (noise - self.filter) * (0.14 + 0.34 * p);
                let roar = self.filter * (t * 45.0).min(1.0) * inv.powf(0.6);
                mono = (boom * 0.55 + roar * 0.65 + turbine * 0.28) * 0.68;
            }
            Sfx::Pickup => {
                let note = if t < 0.09 {
                    587.33 // D5
                } else if t < 0.18 {
                    880.00 // A5
                } else {
                    1174.66 // D6
                };
                self.phase = wrap_phase(self.phase + note * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + note * 2.0 * INV_SR);
                let env = (t * 180.0).min(1.0) * inv.powf(0.9);
                mono = ((self.phase * TAU).sin() * 0.7 + (self.phase2 * TAU).sin() * 0.25)
                    * env
                    * 0.34;
            }
            Sfx::Checkpoint => {
                // Heroic synth-brass triad fanfare (E5 - G#5 - B5 - E6).
                let (f1, f2) = if t < 0.13 {
                    (659.25, 329.63)
                } else if t < 0.26 {
                    (830.61, 493.88)
                } else {
                    (987.77, 659.25)
                };
                self.phase = wrap_phase(self.phase + f1 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + f2 * INV_SR);
                self.phase3 = wrap_phase(self.phase3 + f1 * 2.0 * INV_SR);
                let env = (t * 110.0).min(1.0) * inv.powf(0.8);
                let sig = (self.phase * TAU).sin() * 0.55
                    + (self.phase2 * TAU).sin() * 0.45
                    + (self.phase3 * TAU).sin() * 0.15;
                mono = (sig * 1.3).tanh() * env * 0.36;
            }
            Sfx::Thunder => {
                // Sharp lightning snap + deep rolling storm rumble.
                let snap_env = (-t * 24.0).exp();
                let rumble_mod = 0.65 + 0.35 * (t * 9.0 + (t * 23.0).sin()).sin();
                let rumble_env = ((t * 18.0).min(1.0) * (-t * 1.9).exp()) * rumble_mod;
                self.filter += (noise - self.filter) * 0.045;
                self.filter2 += (noise - self.filter2) * 0.45;
                let rumble = self.filter * rumble_env * 2.6;
                let crack = self.filter2 * snap_env * 0.55;
                mono = (rumble + crack).clamp(-1.0, 1.0) * 0.72;
            }
            Sfx::Victory => {
                // Triumphant 4-note major arcade fanfare (E - G# - B - E).
                let step = (t / 0.19).floor() as i32;
                let (f1, f2) = match step {
                    0 => (329.63, 659.25),
                    1 => (415.30, 830.61),
                    2 => (493.88, 987.77),
                    _ => (659.25, 987.77),
                };
                self.phase = wrap_phase(self.phase + f1 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + f2 * INV_SR);
                self.phase3 = wrap_phase(self.phase3 + (f2 * 1.25) * INV_SR);
                let local_t = if step < 3 { t % 0.19 } else { t - 0.57 };
                let env = (local_t * 120.0).min(1.0) * inv.powf(0.75);
                let raw = (self.phase * TAU).sin() * 0.5
                    + (self.phase2 * TAU).sin() * 0.42
                    + (self.phase3 * TAU).sin() * (if step >= 3 { 0.25 } else { 0.08 });
                mono = (raw * 1.4).tanh() * env * 0.42;
            }
            Sfx::Busted => {
                // Descending jail-sting chord + cell slam thud.
                let f1 = if t < 0.35 {
                    392.0
                } else if t < 0.70 {
                    311.13
                } else {
                    233.08
                };
                let f2 = f1 * 1.1892; // minor third tension
                self.phase = wrap_phase(self.phase + f1 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + f2 * INV_SR);
                let env = (t * 80.0).min(1.0) * inv.powf(0.7);
                let sting = ((self.phase * TAU).sin() + (self.phase2 * TAU).sin() * 0.8) * 0.55;
                self.phase3 = wrap_phase(self.phase3 + (85.0 * (-t * 9.0).exp() + 36.0) * INV_SR);
                let slam = (self.phase3 * TAU).sin() * (-t * 5.5).exp() * 0.45;
                mono = ((sting * 1.5).tanh() * env + slam) * 0.46;
            }
            Sfx::Cash => {
                // Double metallic cha-ching!
                let (f1, f2, env) = if t < 0.09 {
                    (1318.5, 1975.5, (t * 250.0).min(1.0) * (-t * 18.0).exp())
                } else {
                    let lt = t - 0.09;
                    (1760.0, 2637.0, (lt * 250.0).min(1.0) * (-lt * 7.5).exp())
                };
                self.phase = wrap_phase(self.phase + f1 * INV_SR);
                self.phase2 = wrap_phase(self.phase2 + f2 * INV_SR);
                mono = ((self.phase * TAU).sin() * 0.55 + (self.phase2 * TAU).sin() * 0.45)
                    * env
                    * 0.34;
            }
        }

        let mut l = 0.0;
        let mut r = 0.0;
        add_panned(&mut l, &mut r, mono, pan);
        (l, r)
    }
}

// ---------------------------------------------------------------------------
// 128 BPM FM Synth-Rock Music Sequencer (8-bar Em driving loop)
// ---------------------------------------------------------------------------

// Bass MIDI notes per bar (E minor synth-rock progression).
// Em | Em | C | D | Em | G | D | C->B
const BAR_BASS_ROOT: [f32; 8] = [
    40.0, // E2
    40.0, // E2
    36.0, // C2
    38.0, // D2
    40.0, // E2
    43.0, // G2
    38.0, // D2
    36.0, // C2 (steps 8..15 drop to B1=35)
];

// 16th-note kick pattern (1 = hit, 2 = accented)
const KICK_PAT: [u8; 16] = [2, 0, 0, 0, 0, 0, 1, 0, 2, 0, 1, 0, 0, 0, 0, 0];
// 16th-note snare pattern
const SNARE_PAT: [u8; 16] = [0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 1];
// 16th-note hi-hat pattern (1 = soft ghost, 2 = strong 8th, 3 = open-ish accent)
const HAT_PAT: [u8; 16] = [2, 1, 3, 1, 2, 1, 2, 1, 2, 1, 3, 1, 2, 1, 2, 1];
// 16th-note power-chord accent pattern
const CHORD_PAT: [u8; 16] = [2, 0, 0, 1, 0, 0, 2, 0, 0, 0, 1, 0, 2, 0, 0, 0];
// 16th-note bass rhythm/octave offset (0 = root, 12 = octave, -1 = rest)
const BASS_OCT: [i8; 16] = [0, 0, 12, 0, 0, 0, 12, 0, 0, 0, 12, 0, 0, 12, 0, 12];
// Driving FM lead riff (bars 4..7, offset in semitones from E4 = 64, -1 = rest)
const LEAD_PAT_A: [i8; 16] = [0, -1, 3, -1, 7, -1, 5, 3, 0, -1, -1, 3, 2, -1, -1, -1];
const LEAD_PAT_B: [i8; 16] = [7, -1, 10, -1, 12, -1, 10, 7, 5, -1, 7, -1, 3, -1, 2, -1];

struct MusicSynth {
    step_accum: f32,
    step: usize, // 0..127 (8 bars x 16 steps)

    kick_phase: f32,
    kick_env: f32,
    kick_freq: f32,

    snare_phase: f32,
    snare_env: f32,
    snare_hp: f32,

    hat_env: f32,
    hat_decay: f32,
    hat_hp: f32,

    bass_c_phase: f32,
    bass_m_phase: f32,
    bass_freq: f32,
    bass_env: f32,

    chord_p1: f32,
    chord_p2: f32,
    chord_p3: f32,
    chord_freq: f32,
    chord_env: f32,
    chord_lp: f32,

    lead_c_phase: f32,
    lead_m_phase: f32,
    lead_freq: f32,
    lead_env: f32,
}

impl MusicSynth {
    fn new() -> Self {
        Self {
            step_accum: STEP_SAMPLES, // trigger step 0 immediately
            step: 0,
            kick_phase: 0.0,
            kick_env: 0.0,
            kick_freq: 50.0,
            snare_phase: 0.0,
            snare_env: 0.0,
            snare_hp: 0.0,
            hat_env: 0.0,
            hat_decay: 0.992,
            hat_hp: 0.0,
            bass_c_phase: 0.0,
            bass_m_phase: 0.0,
            bass_freq: 82.41,
            bass_env: 0.0,
            chord_p1: 0.0,
            chord_p2: 0.0,
            chord_p3: 0.0,
            chord_freq: 164.81,
            chord_env: 0.0,
            chord_lp: 0.0,
            lead_c_phase: 0.0,
            lead_m_phase: 0.0,
            lead_freq: 329.63,
            lead_env: 0.0,
        }
    }

    #[inline]
    fn trigger_step(&mut self, step: usize) {
        let bar = (step / 16) % 8;
        let sub = step % 16;

        let mut root = BAR_BASS_ROOT[bar];
        if bar == 7 && sub >= 8 {
            root = 35.0; // B1 turnaround
        }

        // Kick
        let k = KICK_PAT[sub];
        if k > 0 {
            self.kick_phase = 0.0;
            self.kick_env = if k == 2 { 1.0 } else { 0.78 };
            self.kick_freq = 165.0;
        }

        // Snare (plus bar-7 energetic fill)
        let mut s = SNARE_PAT[sub];
        if bar == 7 && (sub == 12 || sub == 14 || sub == 15) {
            s = 2;
        }
        if s > 0 && !(sub == 15 && bar != 3 && bar != 7) {
            self.snare_phase = 0.0;
            self.snare_env = if s == 2 { 0.95 } else { 0.55 };
        }

        // Hi-hat
        let h = HAT_PAT[sub];
        if h > 0 {
            self.hat_env = match h {
                3 => 0.42,
                2 => 0.30,
                _ => 0.14,
            };
            self.hat_decay = if h == 3 { 0.9965 } else { 0.9905 };
        }

        // FM driving bass
        let oct = BASS_OCT[sub];
        if oct >= 0 {
            self.bass_freq = midi_to_hz(root + oct as f32);
            self.bass_env = if sub % 4 == 0 { 1.0 } else { 0.76 };
        }

        // Power-chord stab (root + 5th + octave)
        let c = CHORD_PAT[sub];
        if c > 0 {
            self.chord_freq = midi_to_hz(root + 12.0);
            self.chord_env = if c == 2 { 0.85 } else { 0.55 };
        }

        // FM lead motif enters on bars 4..7 (and lightly on bar 2/3)
        let lead_note = if bar >= 4 {
            if bar % 2 == 0 {
                LEAD_PAT_A[sub]
            } else {
                LEAD_PAT_B[sub]
            }
        } else if bar >= 2 {
            LEAD_PAT_A[sub]
        } else {
            -1
        };
        if lead_note >= 0 {
            self.lead_freq = midi_to_hz(64.0 + lead_note as f32);
            self.lead_env = if bar >= 4 { 0.72 } else { 0.42 };
        }
    }

    #[inline]
    fn render(&mut self, rng: &mut Rng) -> (f32, f32) {
        self.step_accum += 1.0;
        if self.step_accum >= STEP_SAMPLES {
            self.step_accum -= STEP_SAMPLES;
            let s = self.step;
            self.step = (self.step + 1) % 128;
            self.trigger_step(s);
        }

        let noise = rng.next_f32();
        let mut left = 0.0_f32;
        let mut right = 0.0_f32;

        // 1. Kick
        if self.kick_env > 0.001 {
            self.kick_freq = 42.0 + (self.kick_freq - 42.0) * 0.9962;
            self.kick_phase = wrap_phase(self.kick_phase + self.kick_freq * INV_SR);
            let k = (self.kick_phase * TAU).sin() * self.kick_env;
            self.kick_env *= 0.9985;
            left += k * 0.28;
            right += k * 0.28;
        }

        // 2. Snare
        if self.snare_env > 0.001 {
            self.snare_phase = wrap_phase(self.snare_phase + 188.0 * INV_SR);
            self.snare_hp += (noise - self.snare_hp) * 0.22;
            let snap = noise - self.snare_hp;
            let body = (self.snare_phase * TAU).sin() * self.snare_env;
            let sn = (body * 0.42 + snap * 0.78 * self.snare_env) * 0.20;
            self.snare_env *= 0.9978;
            add_panned(&mut left, &mut right, sn, -0.08);
        }

        // 3. Hi-hat
        if self.hat_env > 0.001 {
            self.hat_hp += (noise - self.hat_hp) * 0.48;
            let metallic = (noise - self.hat_hp) * self.hat_env * 0.14;
            self.hat_env *= self.hat_decay;
            add_panned(&mut left, &mut right, metallic, 0.28);
        }

        // 4. FM slap-rock driving bass
        if self.bass_env > 0.001 {
            self.bass_c_phase = wrap_phase(self.bass_c_phase + self.bass_freq * INV_SR);
            self.bass_m_phase = wrap_phase(self.bass_m_phase + self.bass_freq * 2.0 * INV_SR);
            let mod_idx = 2.6 * self.bass_env * self.bass_env;
            let mod_sig = (self.bass_m_phase * TAU).sin() * mod_idx;
            let bass = ((self.bass_c_phase * TAU + mod_sig).sin() * 1.35).tanh() * self.bass_env;
            self.bass_env *= 0.9990;
            left += bass * 0.21;
            right += bass * 0.21;
        }

        // 5. Power-chord guitar-synth accent (detuned root + fifth + octave)
        if self.chord_env > 0.001 {
            self.chord_p1 = wrap_phase(self.chord_p1 + self.chord_freq * INV_SR);
            self.chord_p2 = wrap_phase(self.chord_p2 + (self.chord_freq * 1.4983) * INV_SR);
            self.chord_p3 = wrap_phase(self.chord_p3 + (self.chord_freq * 2.003) * INV_SR);
            // Soft saw-ish blend waveshaped like an overdrive amp.
            let raw = (self.chord_p1 * 2.0 - 1.0) * 0.45
                + (self.chord_p2 * 2.0 - 1.0) * 0.38
                + (self.chord_p3 * 2.0 - 1.0) * 0.25;
            let grit = (raw * 2.3).tanh();
            self.chord_lp += (grit - self.chord_lp) * (0.18 + 0.32 * self.chord_env);
            let ch = self.chord_lp * self.chord_env * 0.14;
            self.chord_env *= 0.9989;
            // Subtle stereo width while preserving left/right balance.
            add_panned(&mut left, &mut right, ch, -0.42);
            add_panned(&mut left, &mut right, ch * 0.95, 0.42);
        }

        // 6. FM lead motif
        if self.lead_env > 0.001 {
            self.lead_c_phase = wrap_phase(self.lead_c_phase + self.lead_freq * INV_SR);
            self.lead_m_phase = wrap_phase(self.lead_m_phase + (self.lead_freq * 3.0) * INV_SR);
            let mod_sig = (self.lead_m_phase * TAU).sin() * (1.5 * self.lead_env);
            let lead = (self.lead_c_phase * TAU + mod_sig).sin() * self.lead_env * 0.095;
            self.lead_env *= 0.9989;
            add_panned(&mut left, &mut right, lead, 0.22);
        }

        (left, right)
    }
}

// ---------------------------------------------------------------------------
// Complete Audio Mixer (Zero allocations in render_buffer!)
// ---------------------------------------------------------------------------

struct Mixer {
    rng: Rng,
    sample_counter: u64,

    // Smoothed telemetry & fades
    active_fade: f32,
    music_fade: f32,
    master_vol: f32,
    speed_s: f32,
    throttle_s: f32,
    prev_throttle: f32,
    nitro_fade: f32,
    duck_gain: f32,

    // Sportbike engine & 5-speed gearbox
    gear: u8,
    shift_cut_timer: f32,
    shift_blip_timer: f32,
    eng_phase: f32,
    eng_phase_sub: f32,
    eng_lp: f32,

    // Edge-triggered exhaust decel pops
    pops_remaining: u8,
    pop_cooldown: f32,
    pop_env: f32,
    pop_phase: f32,
    pop_lp: f32,

    // Turbo nitro turbine
    nitro_phase: f32,
    nitro_duration: f32,
    nitro_bp: f32,

    // Road / gravel / brake / wind
    road_lp: f32,
    brake_phase: f32,
    wind_lp: f32,

    // Stereo police siren
    siren_lfo: f32,
    siren_phase: f32,
    siren_lp: f32,

    // Music
    music: MusicSynth,

    // SFX pool + scrape rate limiter
    voices: [Voice; MAX_VOICES],
    last_scrape_sample: u64,
}

impl Mixer {
    fn new() -> Self {
        Self {
            rng: Rng::new(0x5A17_9C31),
            sample_counter: SCRAPE_MIN_INTERVAL_SAMPLES,
            active_fade: 0.0,
            music_fade: 1.0,
            master_vol: 0.8,
            speed_s: 0.0,
            throttle_s: 0.0,
            prev_throttle: 0.0,
            nitro_fade: 0.0,
            duck_gain: 1.0,
            gear: 1,
            shift_cut_timer: 0.0,
            shift_blip_timer: 0.0,
            eng_phase: 0.0,
            eng_phase_sub: 0.0,
            eng_lp: 0.0,
            pops_remaining: 0,
            pop_cooldown: 0.0,
            pop_env: 0.0,
            pop_phase: 0.0,
            pop_lp: 0.0,
            nitro_phase: 0.0,
            nitro_duration: 0.0,
            nitro_bp: 0.0,
            road_lp: 0.0,
            brake_phase: 0.0,
            wind_lp: 0.0,
            siren_lfo: 0.0,
            siren_phase: 0.0,
            siren_lp: 0.0,
            music: MusicSynth::new(),
            voices: [Voice::empty(); MAX_VOICES],
            last_scrape_sample: 0,
        }
    }

    #[inline]
    fn trigger_sfx(&mut self, sfx: Sfx) {
        // Scrape rate limiter (max 1 per ~90 ms)
        if matches!(sfx, Sfx::Scrape) {
            if self.sample_counter.saturating_sub(self.last_scrape_sample)
                < SCRAPE_MIN_INTERVAL_SAMPLES
            {
                return;
            }
            self.last_scrape_sample = self.sample_counter;
        }

        // Duck music smoothly on dramatic events
        match sfx {
            Sfx::Crash | Sfx::Ko(_) => self.duck_gain = self.duck_gain.min(0.22),
            Sfx::Victory | Sfx::Busted => self.duck_gain = self.duck_gain.min(0.18),
            Sfx::Thunder => self.duck_gain = self.duck_gain.min(0.45),
            _ => {}
        }

        // Find free slot first, else priority steal (NEVER steal protected voices!).
        let mut chosen: Option<usize> = None;
        for (i, v) in self.voices.iter().enumerate() {
            if !v.active {
                chosen = Some(i);
                break;
            }
        }

        if chosen.is_none() {
            let mut best_idx: Option<usize> = None;
            let mut best_pri = u8::MAX;
            let mut best_age = 0_u32;
            for (i, v) in self.voices.iter().enumerate() {
                if v.priority >= PRIORITY_PROTECTED {
                    continue; // never steal Ko/Victory/Busted/Crash
                }
                if v.priority < best_pri || (v.priority == best_pri && v.age >= best_age) {
                    best_idx = Some(i);
                    best_pri = v.priority;
                    best_age = v.age;
                }
            }
            chosen = best_idx;
        }

        if let Some(idx) = chosen {
            self.voices[idx].init(sfx);
        }
    }

    #[inline]
    fn update_gearbox(&mut self, speed: f32) -> f32 {
        // 5-speed sportbike gear windows with hysteresis to stop chatter.
        let (lo, hi) = match self.gear {
            1 => (0.00, 0.25),
            2 => (0.21, 0.49),
            3 => (0.45, 0.75),
            4 => (0.71, 1.03),
            _ => (0.99, 1.48),
        };

        if self.gear < 5 && speed > hi {
            self.gear += 1;
            self.shift_cut_timer = 0.055; // crisp quick-shifter ignition cut
            // Quick exhaust bark on upshift
            self.pop_env = 0.85;
            self.pop_phase = 0.0;
        } else if self.gear > 1 && speed < lo {
            self.gear -= 1;
            self.shift_blip_timer = 0.045; // crisp downshift rev-match blip
        }

        let (g_lo, g_hi) = match self.gear {
            1 => (0.00, 0.25),
            2 => (0.14, 0.49),
            3 => (0.36, 0.75),
            4 => (0.60, 1.03),
            _ => (0.86, 1.45),
        };
        ((speed - g_lo) / (g_hi - g_lo)).clamp(0.0, 1.15)
    }

    /// Renders `BUFFER_FRAMES` stereo frames directly into `out` (zero allocations).
    fn render_buffer(&mut self, shared: &SharedState, out: &mut [i16; BUFFER_SAMPLES]) {
        // Drain pending SFX commands without allocating.
        if let Ok(mut q) = shared.sfx_queue.lock() {
            while let Some(sfx) = q.pop() {
                self.trigger_sfx(sfx);
            }
        }

        let t = shared.telemetry.load();

        // Edge-triggered exhaust decel pops when rider chops throttle at speed.
        if t.active && !t.nitro && self.prev_throttle > 0.45 && t.throttle < 0.20 && t.speed_norm > 0.24 {
            let extra = ((self.rng.next_u32() % 3) + 2) as u8; // 2..=4 crackles
            self.pops_remaining = self.pops_remaining.max(extra);
            self.pop_cooldown = 0.025;
        }
        self.prev_throttle = t.throttle;

        let target_active = if t.active { 1.0 } else { 0.0 };
        let target_music = if t.music_enabled && t.active { 1.0 } else { 0.0 };
        let target_nitro = if t.nitro && t.active { 1.0 } else { 0.0 };

        for frame in 0..BUFFER_FRAMES {
            self.sample_counter = self.sample_counter.wrapping_add(1);

            // Smooth ~40 ms pause and music fades.
            if self.active_fade < target_active {
                self.active_fade = (self.active_fade + PAUSE_FADE_STEP).min(target_active);
            } else if self.active_fade > target_active {
                self.active_fade = (self.active_fade - PAUSE_FADE_STEP).max(target_active);
            }

            if self.music_fade < target_music {
                self.music_fade = (self.music_fade + MUSIC_FADE_STEP).min(target_music);
            } else if self.music_fade > target_music {
                self.music_fade = (self.music_fade - MUSIC_FADE_STEP).max(target_music);
            }

            self.master_vol += (t.master_volume - self.master_vol) * VOLUME_SMOOTH_COEFF;
            self.speed_s += (t.speed_norm - self.speed_s) * 0.004;
            self.throttle_s += (t.throttle - self.throttle_s) * 0.006;

            // Smooth duck recovery (~450 ms)
            self.duck_gain += (1.0 - self.duck_gain) * 0.00018;

            // Smooth nitro envelope
            if target_nitro > self.nitro_fade {
                self.nitro_fade = (self.nitro_fade + 1.0 / (0.035 * SAMPLE_RATE_F)).min(1.0);
                self.nitro_duration = (self.nitro_duration + INV_SR).min(3.5);
            } else {
                self.nitro_fade = (self.nitro_fade - 1.0 / (0.18 * SAMPLE_RATE_F)).max(0.0);
                self.nitro_duration *= 0.9994;
            }

            let noise = self.rng.next_f32();
            let mut game_l = 0.0_f32;
            let mut game_r = 0.0_f32;

            // Only advance world/engine synthesis when active or fading out.
            if self.active_fade > 0.0005 {
                let mut rpm = self.update_gearbox(self.speed_s);
                if t.airborne {
                    rpm = (rpm + 0.16 * self.throttle_s).min(1.22);
                }

                // Shift cut / rev-match blip
                let mut cut_gain = 1.0_f32;
                if self.shift_cut_timer > 0.0 {
                    self.shift_cut_timer -= INV_SR;
                    cut_gain = 0.22;
                }
                if self.shift_blip_timer > 0.0 {
                    self.shift_blip_timer -= INV_SR;
                    rpm = (rpm + 0.18).min(1.18);
                }

                // Dual-harmonic inline-4 sportbike roar
                let f0 = 60.0 + rpm * 165.0 + self.nitro_fade * 38.0;
                self.eng_phase = wrap_phase(self.eng_phase + f0 * INV_SR);
                self.eng_phase_sub = wrap_phase(self.eng_phase_sub + f0 * 0.5 * INV_SR);

                let sub_growl = (self.eng_phase_sub * TAU).sin() * 0.42;
                let fund = (self.eng_phase * TAU).sin() * 0.65;
                let harm2 = ((self.eng_phase * 2.0 * TAU).sin() * 1.4).tanh() * 0.48;
                let harm4 = (self.eng_phase * 4.0 * TAU).sin() * (0.14 + 0.20 * rpm);
                let raw_eng = (sub_growl + fund + harm2 + harm4) * (1.25 + 0.65 * self.throttle_s);
                let shaped_eng = raw_eng.tanh();

                let eng_cutoff = (0.09 + 0.26 * self.throttle_s + 0.20 * rpm).min(0.62);
                self.eng_lp += (shaped_eng - self.eng_lp) * eng_cutoff;

                let eng_vol = (0.10 + 0.11 * self.throttle_s + 0.05 * rpm + 0.06 * self.nitro_fade)
                    * cut_gain;
                let eng_sample = self.eng_lp * eng_vol;
                game_l += eng_sample;
                game_r += eng_sample;

                // Edge-triggered exhaust deceleration pops & upshift bark
                if self.pops_remaining > 0 {
                    self.pop_cooldown -= INV_SR;
                    if self.pop_cooldown <= 0.0 {
                        self.pops_remaining -= 1;
                        self.pop_cooldown =
                            0.048 + (self.rng.next_u32() % 50) as f32 * 0.001;
                        self.pop_env = 0.72 + (self.rng.next_u32() % 28) as f32 * 0.01;
                        self.pop_phase = 0.0;
                    }
                }
                if self.pop_env > 0.002 {
                    self.pop_phase = wrap_phase(self.pop_phase + 92.0 * INV_SR);
                    self.pop_lp += (noise - self.pop_lp) * 0.28;
                    let pop = ((self.pop_phase * TAU).sin() * 0.45 + self.pop_lp * 0.85)
                        * self.pop_env
                        * 0.24;
                    self.pop_env *= 0.9968;
                    game_l += pop;
                    game_r += pop;
                }

                // Turbo nitro jet turbine whine
                if self.nitro_fade > 0.002 {
                    let whine_f = 920.0 + self.speed_s * 680.0 + self.nitro_duration * 190.0;
                    self.nitro_phase = wrap_phase(self.nitro_phase + whine_f * INV_SR);
                    let whine = (self.nitro_phase * TAU).sin() * 0.085
                        + (self.nitro_phase * 2.0 * TAU).sin() * 0.032;
                    self.nitro_bp += (noise - self.nitro_bp) * 0.30;
                    let jet = (noise - self.nitro_bp) * 0.14;
                    let ns = (whine + jet) * self.nitro_fade;
                    game_l += ns;
                    game_r += ns;
                }

                // Wind rush (subtle stereo bed scaled by speed^2)
                if self.speed_s > 0.10 {
                    let wind_amt = (self.speed_s * self.speed_s).min(1.8) * 0.045;
                    self.wind_lp += (noise - self.wind_lp) * (0.07 + 0.12 * self.speed_s.min(1.0));
                    let w = self.wind_lp * wind_amt;
                    game_l += w;
                    game_r += w * 0.92;
                }

                // Off-road gravel rumble
                if !t.airborne && t.off_road && self.speed_s > 0.06 {
                    self.road_lp += (noise - self.road_lp) * 0.18;
                    let gravel = self.road_lp * (0.14 * self.speed_s.min(1.0));
                    game_l += gravel;
                    game_r += gravel;
                }

                // Tire brake scrub / screech
                if !t.airborne && t.braking && self.speed_s > 0.22 {
                    self.brake_phase =
                        wrap_phase(self.brake_phase + (1120.0 + 180.0 * self.speed_s) * INV_SR);
                    let chirp = (self.brake_phase * TAU).sin() * 0.045;
                    let scrub = noise * 0.04;
                    let br = (chirp + scrub) * ((self.speed_s - 0.20) * 1.4).min(1.0);
                    game_l += br;
                    game_r += br;
                }

                // Distance-attenuated stereo police siren
                if t.cop_proximity > 0.01 {
                    let prox = t.cop_proximity;
                    let lfo_rate = 1.4 + prox * 1.8; // wail -> faster urgent yelp up close
                    self.siren_lfo = wrap_phase(self.siren_lfo + lfo_rate * INV_SR);
                    let sweep = 0.5 - 0.5 * (self.siren_lfo * TAU).cos();
                    let siren_f = 640.0 + sweep * 620.0;
                    self.siren_phase = wrap_phase(self.siren_phase + siren_f * INV_SR);
                    let raw_s = (self.siren_phase * TAU).sin() * 0.78
                        + ((self.siren_phase * 2.0 * TAU).sin() * 0.22);
                    // Distance low-pass: darker far away, piercing up close
                    self.siren_lp += (raw_s - self.siren_lp) * (0.12 + 0.55 * prox);
                    let siren_amp = (prox * prox * 0.20 + prox * 0.06) * 0.95;
                    add_panned(&mut game_l, &mut game_r, self.siren_lp * siren_amp, t.cop_pan);
                }
            }

            // Music layer (audible + balanced beneath SFX, ducked on crashes/KOs)
            let mut mus_l = 0.0_f32;
            let mut mus_r = 0.0_f32;
            if self.music_fade > 0.0005 {
                let (ml, mr) = self.music.render(&mut self.rng);
                let mg = self.music_fade * self.duck_gain * 0.85;
                mus_l = ml * mg;
                mus_r = mr * mg;
            }

            // SFX voices
            let mut sfx_l = 0.0_f32;
            let mut sfx_r = 0.0_f32;
            for v in &mut self.voices {
                if v.active {
                    let (vl, vr) = v.render(&mut self.rng);
                    let g = if v.ignore_pause { 1.0 } else { self.active_fade };
                    sfx_l += vl * g;
                    sfx_r += vr * g;
                }
            }

            // Combine layers with exact mid/side stereo polarity:
            // left = mix - side; right = mix + side;
            let raw_l = game_l * self.active_fade + mus_l + sfx_l;
            let raw_r = game_r * self.active_fade + mus_r + sfx_r;
            let mix = (raw_l + raw_r) * 0.5;
            let side = (raw_r - raw_l) * 0.5;
            let left = soft_limit((mix - side) * self.master_vol);
            let right = soft_limit((mix + side) * self.master_vol);

            out[frame * 2] = (left * 32_760.0) as i16;
            out[frame * 2 + 1] = (right * 32_760.0) as i16;
        }
    }
}

// ---------------------------------------------------------------------------
// Pure zero-dependency WinMM `waveOutOpen` backend (Windows only)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod winmm {
    use super::*;
    use core::ffi::c_void;
    use core::ptr::{null, null_mut};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    type HWAVEOUT = isize;
    type HANDLE = *mut c_void;

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_MAPPER: u32 = u32::MAX;
    const CALLBACK_EVENT: u32 = 0x0005_0000;
    const MMSYSERR_NOERROR: u32 = 0;
    const WHDR_DONE: u32 = 0x0000_0001;

    const BLOCK_ALIGN: u16 = CHANNELS * (BITS_PER_SAMPLE / 8);
    const AVG_BYTES_PER_SEC: u32 = SAMPLE_RATE * BLOCK_ALIGN as u32;
    const BUFFER_BYTES: u32 = (BUFFER_SAMPLES * core::mem::size_of::<i16>()) as u32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WAVEFORMATEX {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WAVEHDR {
        lp_data: *mut i8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WAVEHDR,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutOpen(
            phwo: *mut HWAVEOUT,
            u_device_id: u32,
            pwfx: *const WAVEFORMATEX,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: HWAVEOUT, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
        fn waveOutUnprepareHeader(hwo: HWAVEOUT, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: HWAVEOUT, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
        fn waveOutReset(hwo: HWAVEOUT) -> u32;
        fn waveOutClose(hwo: HWAVEOUT) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateEventW(
            lp_event_attributes: *mut c_void,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> HANDLE;
        fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: u32) -> u32;
        fn CloseHandle(h_object: HANDLE) -> i32;
    }

    pub(super) fn audio_thread(shared: Arc<SharedState>) {
        // SAFETY: WinMM event + waveOut lifecycle is strictly contained within this thread.
        unsafe {
            let event = CreateEventW(null_mut(), 0, 0, null());
            if event.is_null() {
                return;
            }

            let wfx = WAVEFORMATEX {
                w_format_tag: WAVE_FORMAT_PCM,
                n_channels: CHANNELS,
                n_samples_per_sec: SAMPLE_RATE,
                n_avg_bytes_per_sec: AVG_BYTES_PER_SEC,
                n_block_align: BLOCK_ALIGN,
                w_bits_per_sample: BITS_PER_SAMPLE,
                cb_size: 0,
            };

            let mut hwo: HWAVEOUT = 0;
            let open_res = waveOutOpen(
                &mut hwo,
                WAVE_MAPPER,
                &wfx,
                event as usize,
                0,
                CALLBACK_EVENT,
            );
            if open_res != MMSYSERR_NOERROR || hwo == 0 {
                let _ = CloseHandle(event);
                return;
            }

            let hdr_size = core::mem::size_of::<WAVEHDR>() as u32;

            let mut buf_ptrs: [*mut [i16; BUFFER_SAMPLES]; NUM_BUFFERS] =
                core::array::from_fn(|_| Box::into_raw(Box::new([0_i16; BUFFER_SAMPLES])));
            let mut headers: [Box<WAVEHDR>; NUM_BUFFERS] = core::array::from_fn(|i| {
                Box::new(WAVEHDR {
                    lp_data: buf_ptrs[i] as *mut i8,
                    dw_buffer_length: BUFFER_BYTES,
                    dw_bytes_recorded: 0,
                    dw_user: i,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: null_mut(),
                    reserved: 0,
                })
            });
            let mut prepared = [false; NUM_BUFFERS];

            let mut mixer = Mixer::new();
            let mut device_error = false;

            // Prepare and prime all 4 low-latency buffers.
            for i in 0..NUM_BUFFERS {
                if waveOutPrepareHeader(hwo, &mut *headers[i], hdr_size) != MMSYSERR_NOERROR {
                    device_error = true;
                    break;
                }
                prepared[i] = true;
                mixer.render_buffer(&shared, &mut *buf_ptrs[i]);
                if waveOutWrite(hwo, &mut *headers[i], hdr_size) != MMSYSERR_NOERROR {
                    device_error = true;
                    break;
                }
            }

            // Main low-latency streaming loop (zero heap allocations).
            while !device_error && !shared.stop.load(Ordering::Acquire) {
                for i in 0..NUM_BUFFERS {
                    if !prepared[i] {
                        continue;
                    }
                    let flags = core::ptr::read_volatile(&headers[i].dw_flags);
                    if (flags & WHDR_DONE) != 0 {
                        mixer.render_buffer(&shared, &mut *buf_ptrs[i]);
                        if waveOutWrite(hwo, &mut *headers[i], hdr_size) != MMSYSERR_NOERROR {
                            device_error = true;
                            break;
                        }
                    }
                }

                if !device_error && !shared.stop.load(Ordering::Acquire) {
                    let _ = WaitForSingleObject(event, 15);
                }
            }

            // Safe shutdown order: reset -> unprepare -> close -> close event -> free boxes.
            let _ = waveOutReset(hwo);
            for i in 0..NUM_BUFFERS {
                if prepared[i] {
                    let _ = waveOutUnprepareHeader(hwo, &mut *headers[i], hdr_size);
                }
            }
            let _ = waveOutClose(hwo);
            let _ = CloseHandle(event);

            // Free headers and raw PCM buffers only after WinMM has released them.
            drop(headers);
            for ptr in &mut buf_ptrs {
                drop(Box::from_raw(*ptr));
                *ptr = null_mut();
            }
        }
    }
}
