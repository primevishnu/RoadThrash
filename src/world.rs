//! Procedural 3D track spline, single-draw road/terrain/ocean mesh,
//! batched biome scenery mesh, pickups, obstacles, and 512x512 RGBA road texture.

use crate::catalog::{BiomeId, Rng, TrackDef, WeaponId};
use glam::Vec3;
use std::f32::consts::{PI, TAU};

const SAMPLE_STEP: f32 = 4.0;
const ROAD_UV_SCALE: f32 = 14.0;
const ASPHALT_FRAC: f32 = 0.72; // u in [0.14, 0.86]
const RUN_OUT_M: f32 = 160.0;

const MAT_ROAD: f32 = 0.0;
const MAT_TERRAIN: f32 = 1.0;
const MAT_SCENERY: f32 = 2.0;
const MAT_EMISSIVE: f32 = 3.0;
const MAT_OCEAN: f32 = 4.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StaticVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4], // rgb + mat_kind encoded in a (0=road, 1=terrain, 2=scenery, 3=emissive, 4=ocean)
}

pub struct MeshData {
    pub vertices: Vec<StaticVertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    #[inline]
    fn push_vert(&mut self, pos: Vec3, normal: Vec3, uv: [f32; 2], rgb: [f32; 3], mat: f32) -> u32 {
        let idx = self.vertices.len() as u32;
        self.vertices.push(StaticVertex {
            pos: pos.to_array(),
            normal: normal.to_array(),
            uv,
            color: [rgb[0], rgb[1], rgb[2], mat],
        });
        idx
    }

    #[inline]
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.indices.push(a);
        self.indices.push(b);
        self.indices.push(c);
    }

    #[inline]
    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    fn face_oriented(&mut self, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, desired_n: Vec3, rgb: [f32; 3], mat: f32) {
        let raw_n = (p1 - p0).cross(p2 - p0);
        let n = if raw_n.length_squared() > 1e-8 {
            if raw_n.dot(desired_n) >= 0.0 {
                raw_n.normalize()
            } else {
                (-raw_n).normalize()
            }
        } else {
            desired_n.normalize_or_zero()
        };
        let i0 = self.push_vert(p0, n, [0.0, 0.0], rgb, mat);
        let i1 = self.push_vert(p1, n, [1.0, 0.0], rgb, mat);
        let i2 = self.push_vert(p2, n, [1.0, 1.0], rgb, mat);
        let i3 = self.push_vert(p3, n, [0.0, 1.0], rgb, mat);
        if raw_n.dot(desired_n) >= 0.0 {
            self.quad(i0, i1, i2, i3);
        } else {
            self.quad(i0, i3, i2, i1);
        }
    }

    fn tri_oriented(&mut self, p0: Vec3, p1: Vec3, p2: Vec3, desired_n: Vec3, rgb: [f32; 3], mat: f32) {
        let raw_n = (p1 - p0).cross(p2 - p0);
        let n = if raw_n.length_squared() > 1e-8 {
            if raw_n.dot(desired_n) >= 0.0 {
                raw_n.normalize()
            } else {
                (-raw_n).normalize()
            }
        } else {
            desired_n.normalize_or_zero()
        };
        let i0 = self.push_vert(p0, n, [0.0, 0.0], rgb, mat);
        let i1 = self.push_vert(p1, n, [1.0, 0.0], rgb, mat);
        let i2 = self.push_vert(p2, n, [0.5, 1.0], rgb, mat);
        if raw_n.dot(desired_n) >= 0.0 {
            self.tri(i0, i1, i2);
        } else {
            self.tri(i0, i2, i1);
        }
    }
}

impl Default for MeshData {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RoadSample {
    pub s: f32,
    pub pos: glam::Vec3,
    pub tangent: glam::Vec3,
    pub right: glam::Vec3,
    pub up: glam::Vec3,
    pub curvature: f32,
    pub slope: f32,
    pub bank: f32,
    pub in_tunnel: bool,
    pub road_width: f32,
}

pub struct Pickup {
    pub s: f32,
    pub lateral: f32,
    pub kind: u8, // 0=weapon, 1=cash, 2=nitro, 3=repair
    pub weapon: WeaponId,
    pub taken: bool,
}

pub struct Obstacle {
    pub s: f32,
    pub lateral: f32,
    pub radius: f32,
    pub is_barricade: bool,
}

pub struct WorldData {
    pub track: TrackDef,
    pub road_mesh: MeshData,
    pub scenery_mesh: MeshData,
    pub samples: Vec<RoadSample>,
    pub pickups: Vec<Pickup>,
    #[allow(dead_code)]
    pub obstacles: Vec<Obstacle>,
    pub road_tex_rgba: Vec<u8>, // 512x512 RGBA asphalt+lanes+curbs texture!
    pub road_tex_size: u32,
}

impl WorldData {
    pub fn build(track: TrackDef) -> Self {
        let mut rng = Rng::new(track.seed ^ 0x5EED_CAFE_1234_ABCD);
        let tunnels = plan_tunnels(&track, &mut rng);
        let samples = build_spline(&track, &tunnels, &mut rng);
        let road_mesh = build_road_and_terrain(&track, &samples, &tunnels);
        let (obstacles, pickups) = build_pickups_and_obstacles(&track, &samples, &tunnels, &mut rng);
        let scenery_mesh = build_scenery(&track, &samples, &tunnels, &obstacles, &mut rng);
        let road_tex_size = 512u32;
        let road_tex_rgba = generate_road_texture(&track, road_tex_size);

        Self {
            track,
            road_mesh,
            scenery_mesh,
            samples,
            pickups,
            obstacles,
            road_tex_rgba,
            road_tex_size,
        }
    }

    pub fn sample_road(&self, s: f32) -> RoadSample {
        let n = self.samples.len();
        if n == 0 {
            return RoadSample {
                s: 0.0,
                pos: Vec3::ZERO,
                tangent: Vec3::NEG_Z,
                right: Vec3::X,
                up: Vec3::Y,
                curvature: 0.0,
                slope: 0.0,
                bank: 0.0,
                in_tunnel: false,
                road_width: self.track.road_width,
            };
        }
        if n == 1 {
            return self.samples[0];
        }
        let max_s = self.samples[n - 1].s;
        let sc = s.clamp(0.0, max_s);
        let f = sc / SAMPLE_STEP;
        let i0 = (f.floor() as usize).min(n - 2);
        let i1 = i0 + 1;
        let t = (f - i0 as f32).clamp(0.0, 1.0);
        let a = self.samples[i0];
        let b = self.samples[i1];

        let pos = a.pos.lerp(b.pos, t);
        let tangent = a.tangent.lerp(b.tangent, t).normalize_or_zero();
        let tangent = if tangent.length_squared() < 1e-6 { Vec3::NEG_Z } else { tangent };
        let right = a.right.lerp(b.right, t).normalize_or_zero();
        let right = if right.length_squared() < 1e-6 { Vec3::X } else { right };
        let up = right.cross(tangent).normalize_or_zero();
        let up = if up.length_squared() < 1e-6 { Vec3::Y } else { up };
        // Re-orthogonalize right to preserve crisp basis
        let right = tangent.cross(up).normalize_or_zero();

        RoadSample {
            s: sc,
            pos,
            tangent,
            right,
            up,
            curvature: lerp(a.curvature, b.curvature, t),
            slope: lerp(a.slope, b.slope, t),
            bank: lerp(a.bank, b.bank, t),
            in_tunnel: if t < 0.5 { a.in_tunnel } else { b.in_tunnel },
            road_width: lerp(a.road_width, b.road_width, t),
        }
    }
}

#[derive(Clone, Copy)]
struct TunnelRange {
    start_s: f32,
    end_s: f32,
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp01((x - edge0) / (edge1 - edge0).max(1e-5));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn flat_right_of(sample: &RoadSample) -> Vec3 {
    let r = sample.tangent.cross(Vec3::Y);
    if r.length_squared() > 1e-6 {
        r.normalize()
    } else {
        Vec3::X
    }
}

#[inline]
fn flat_forward_of(sample: &RoadSample) -> Vec3 {
    let f = Vec3::new(sample.tangent.x, 0.0, sample.tangent.z);
    if f.length_squared() > 1e-6 {
        f.normalize()
    } else {
        Vec3::NEG_Z
    }
}

#[inline]
fn mul_rgb(c: [f32; 3], k: f32) -> [f32; 3] {
    [(c[0] * k).clamp(0.0, 1.5), (c[1] * k).clamp(0.0, 1.5), (c[2] * k).clamp(0.0, 1.5)]
}

#[inline]
fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

fn in_any_tunnel(s: f32, tunnels: &[TunnelRange], margin: f32) -> bool {
    tunnels.iter().any(|t| s >= t.start_s - margin && s <= t.end_s + margin)
}

fn plan_tunnels(track: &TrackDef, rng: &mut Rng) -> Vec<TunnelRange> {
    let count = match track.biome {
        BiomeId::Sierra | BiomeId::Pacific => 2,
        BiomeId::Redwood | BiomeId::Neon | BiomeId::Alpine | BiomeId::Storm => 3,
    };
    let len = track.length_m;
    let usable_start = (len * 0.20).max(520.0);
    let usable_end = (len * 0.84).min(len - 560.0);
    let span = (usable_end - usable_start) / (count as f32);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let t_len = rng.range(128.0, 176.0);
        let center = usable_start + (i as f32 + 0.5) * span + rng.range(-span * 0.14, span * 0.14);
        let start_s = ((center - t_len * 0.5) / SAMPLE_STEP).round() * SAMPLE_STEP;
        let end_s = ((center + t_len * 0.5) / SAMPLE_STEP).round() * SAMPLE_STEP;
        out.push(TunnelRange { start_s, end_s });
    }
    out
}

fn build_spline(track: &TrackDef, tunnels: &[TunnelRange], rng: &mut Rng) -> Vec<RoadSample> {
    let len = track.length_m;
    let total_len = len + RUN_OUT_M;
    let count = (total_len / SAMPLE_STEP).ceil() as usize + 1;
    let diff = track.difficulty as f32;

    let flat_start = 180.0;
    let flat_finish = 200.0;

    // Harmonic phases
    let p1 = rng.range(0.0, TAU);
    let p2 = rng.range(0.0, TAU);
    let p3 = rng.range(0.0, TAU);
    let q1 = rng.range(0.0, TAU);
    let q2 = rng.range(0.0, TAU);
    let q3 = rng.range(0.0, TAU);

    let yaw_amp1 = rng.range(0.32, 0.44);
    let yaw_amp2 = rng.range(0.18, 0.28) * (0.85 + 0.05 * diff);
    let yaw_amp3 = rng.range(0.08, 0.16) * (0.80 + 0.06 * diff);

    let hill_amp1 = match track.biome {
        BiomeId::Pacific => 7.5,
        BiomeId::Neon => 6.0,
        BiomeId::Alpine => 18.0,
        BiomeId::Storm => 14.0,
        BiomeId::Redwood => 13.0,
        BiomeId::Sierra => 11.0,
    };
    let hill_amp2 = hill_amp1 * 0.48;
    let hill_amp3 = hill_amp1 * 0.22;

    let base_y = if track.palette.has_ocean_left { 20.0 } else { 0.0 };

    // Jump crests placed between tunnels
    let mut jumps: Vec<(f32, f32, f32)> = Vec::new(); // (center_s, height, width)
    let jump_candidates = [0.16, 0.36, 0.56, 0.74, 0.88];
    for &frac in &jump_candidates {
        let jc = frac * len + rng.range(-120.0, 120.0);
        if jc < flat_start + 140.0 || jc > len - flat_finish - 140.0 {
            continue;
        }
        if in_any_tunnel(jc, tunnels, 120.0) {
            continue;
        }
        let jh = match track.biome {
            BiomeId::Neon => rng.range(4.5, 6.2),
            BiomeId::Pacific => rng.range(4.8, 6.8),
            _ => rng.range(5.8, 8.6),
        };
        jumps.push((jc, jh, rng.range(32.0, 44.0)));
    }

    let env_at = |s: f32| -> f32 {
        let s_in = smoothstep(flat_start, flat_start + 190.0, s);
        let s_out = 1.0 - smoothstep(len - flat_finish - 190.0, len - flat_finish, s);
        s_in * s_out
    };

    let yaw_at = |s: f32| -> f32 {
        let e = env_at(s);
        let y = yaw_amp1 * (s / 280.0 + p1).sin()
            + yaw_amp2 * (s / 138.0 + p2).sin()
            + yaw_amp3 * (s / 74.0 + p3).sin();
        (e * y).clamp(-0.92, 0.92)
    };

    let elev_at = |s: f32| -> f32 {
        let e = env_at(s);
        let mut h = hill_amp1 * (s / 290.0 + q1).sin()
            + hill_amp2 * (s / 145.0 + q2).sin()
            + hill_amp3 * (s / 82.0 + q3).sin();
        for &(jc, jh, jw) in &jumps {
            let d = (s - jc) / jw;
            if d.abs() < 3.5 {
                // Slightly steeper launch feel
                h += jh * (-d * d).exp();
            }
        }
        let mut y = base_y + e * h;
        if track.palette.has_ocean_left {
            y = y.max(12.5);
        }
        y
    };

    let mut positions = Vec::with_capacity(count);
    let mut yaws = Vec::with_capacity(count);
    let mut cur_x = 0.0f32;
    let mut cur_z = 0.0f32;
    for i in 0..count {
        let s = i as f32 * SAMPLE_STEP;
        let yaw = yaw_at(s);
        let y = elev_at(s);
        if i > 0 {
            let prev_yaw: f32 = yaws[i - 1];
            let mid_yaw: f32 = 0.5 * (prev_yaw + yaw);
            cur_x += mid_yaw.sin() * SAMPLE_STEP;
            cur_z -= mid_yaw.cos() * SAMPLE_STEP;
        }
        yaws.push(yaw);
        positions.push(Vec3::new(cur_x, y, cur_z));
    }

    let mut samples = Vec::with_capacity(count);
    for i in 0..count {
        let s = i as f32 * SAMPLE_STEP;
        let prev_i = i.saturating_sub(1);
        let next_i = (i + 1).min(count - 1);
        let ds = ((next_i - prev_i) as f32 * SAMPLE_STEP).max(SAMPLE_STEP);
        let tangent = (positions[next_i] - positions[prev_i]).normalize_or_zero();
        let tangent = if tangent.length_squared() < 1e-6 { Vec3::NEG_Z } else { tangent };
        let curvature = (yaws[next_i] - yaws[prev_i]) / ds;
        let slope = tangent.y;

        let e = env_at(s);
        let bank = (curvature * 14.0).clamp(-0.14, 0.14) * e;
        let flat_r = tangent.cross(Vec3::Y).normalize_or_zero();
        let flat_r = if flat_r.length_squared() < 1e-6 { Vec3::X } else { flat_r };
        let right = (flat_r * bank.cos() - Vec3::Y * bank.sin()).normalize();
        let up = right.cross(tangent).normalize();

        samples.push(RoadSample {
            s,
            pos: positions[i],
            tangent,
            right,
            up,
            curvature,
            slope,
            bank,
            in_tunnel: in_any_tunnel(s, tunnels, 0.0),
            road_width: track.road_width,
        });
    }

    samples
}

fn terrain_height_offset(track: &TrackDef, s: f32, side: f32, dist: f32, in_tunnel: bool) -> f32 {
    let f1 = (s * 0.017 + side * 1.9 + dist * 0.031).sin();
    let f2 = (s * 0.043 - side * 2.7 + dist * 0.062).cos();
    let f3 = (s * 0.008 + side * 0.7).sin();

    // Tunnel burial mound rises cleanly over tunnel roof
    let tunnel_bump = if in_tunnel && dist > 1.5 {
        let ramp = smoothstep(1.5, 22.0, dist);
        ramp * (18.0 + 10.0 * f1.abs())
    } else {
        0.0
    };

    if track.palette.has_ocean_left && side < 0.0 {
        // Left side of Pacific drops down to sandy beach & ocean floor
        return -dist * 0.42 + f2 * 0.8 + tunnel_bump;
    }

    let base = match track.biome {
        BiomeId::Sierra => {
            let berm = smoothstep(0.0, 26.0, dist) * 5.0;
            let mesa = smoothstep(22.0, 72.0, dist) * (16.0 + 12.0 * (f1 * 0.6 + f3 * 0.4).abs());
            berm + mesa + f2 * 1.4
        }
        BiomeId::Pacific => {
            // Right coastal hills
            let slope = smoothstep(0.0, 68.0, dist) * (20.0 + 8.0 * f1 + 5.0 * f3);
            slope + f2 * 1.1
        }
        BiomeId::Redwood => {
            let roll = smoothstep(0.0, 56.0, dist) * (12.0 + 7.0 * f1 + 4.0 * f3);
            roll + f2 * 1.5
        }
        BiomeId::Neon => {
            // Flat urban apron for skyscrapers, gently stepped hill behind
            smoothstep(46.0, 88.0, dist) * (8.0 + 5.0 * f1.abs()) - 0.15
        }
        BiomeId::Alpine => {
            let steep = smoothstep(2.0, 75.0, dist) * (26.0 + 14.0 * (f1 * 0.7 + f3 * 0.3).abs());
            steep + f2 * 2.2
        }
        BiomeId::Storm => {
            let crag = smoothstep(0.0, 68.0, dist) * (18.0 + 11.0 * (f1 + 0.5 * f2).abs());
            crag + f3 * 3.0
        }
    };

    base + tunnel_bump
}

fn build_road_and_terrain(track: &TrackDef, samples: &[RoadSample], _tunnels: &[TunnelRange]) -> MeshData {
    let mut mesh = MeshData::new();
    let n = samples.len();
    let half_w = track.road_width * 0.5;
    let total_w = track.road_width / ASPHALT_FRAC;
    let half_total = total_w * 0.5;
    let pal = &track.palette;

    // 1. Road ribbon: 5 verts across matching UV texture zones [0.0, 0.14, 0.5, 0.86, 1.0]
    let u_stops: [f32; 5] = [0.0, 0.14, 0.5, 0.86, 1.0];
    let x_stops: [f32; 5] = [-half_total, -half_w, 0.0, half_w, half_total];
    let y_drop: [f32; 5] = [-0.04, 0.0, 0.03, 0.0, -0.04];

    let road_base_vert = mesh.vertices.len() as u32;
    for s in samples {
        let v = s.s / ROAD_UV_SCALE;
        let shade = if s.in_tunnel { [0.76, 0.76, 0.82] } else { [1.0, 1.0, 1.0] };
        for k in 0..5 {
            let p = s.pos + s.right * x_stops[k] + s.up * y_drop[k];
            let sh = if k == 0 || k == 4 { mul_rgb(shade, 0.92) } else { shade };
            mesh.push_vert(p, s.up, [u_stops[k], v], sh, MAT_ROAD);
        }
    }
    for i in 0..(n - 1) {
        let r0 = road_base_vert + (i * 5) as u32;
        let r1 = r0 + 5;
        for k in 0..4u32 {
            mesh.quad(r0 + k, r0 + k + 1, r1 + k + 1, r1 + k);
        }
    }

    // 2. Continuous flanking terrain skirts (zero cracks at shoulders!)
    let dists_land: [f32; 7] = [0.0, 4.5, 13.0, 26.0, 44.0, 68.0, 96.0];
    let dists_beach: [f32; 7] = [0.0, 5.0, 14.0, 26.0, 40.0, 58.0, 82.0];

    for side in [-1.0f32, 1.0f32] {
        let is_beach = pal.has_ocean_left && side < 0.0;
        let dists = if is_beach { &dists_beach } else { &dists_land };
        let cols = dists.len();
        let base_idx = mesh.vertices.len() as u32;

        // First compute grid positions so we can generate crisp smooth normals
        let mut grid: Vec<Vec3> = Vec::with_capacity(n * cols);
        for s in samples {
            let fr = flat_right_of(s);
            let edge_p = s.pos + s.right * (side * (half_total - 0.14)) - Vec3::Y * 0.06;
            for (c, &d) in dists.iter().enumerate() {
                if c == 0 {
                    grid.push(edge_p);
                } else {
                    let h = terrain_height_offset(track, s.s, side, d, s.in_tunnel);
                    let mut p = edge_p + fr * (side * d) + Vec3::Y * h;
                    if is_beach {
                        // Drop smoothly below ocean level y=0 at outer rings
                        let ocean_blend = smoothstep(24.0, 58.0, d);
                        p.y = lerp(p.y.max(-1.0), -2.5, ocean_blend);
                    }
                    grid.push(p);
                }
            }
        }

        for i in 0..n {
            let s = &samples[i];
            let i_prev = i.saturating_sub(1);
            let i_next = (i + 1).min(n - 1);
            for c in 0..cols {
                let p = grid[i * cols + c];
                let c_prev = c.saturating_sub(1);
                let c_next = (c + 1).min(cols - 1);
                let d_along = grid[i_next * cols + c] - grid[i_prev * cols + c];
                let d_across = grid[i * cols + c_next] - grid[i * cols + c_prev];
                let mut normal = if side > 0.0 {
                    d_across.cross(d_along)
                } else {
                    d_along.cross(d_across)
                };
                if normal.length_squared() > 1e-6 {
                    normal = normal.normalize();
                    if normal.y < 0.0 {
                        normal = -normal;
                    }
                } else {
                    normal = Vec3::Y;
                }

                let t_band = (c as f32) / ((cols - 1) as f32);
                let noise = 0.5 + 0.5 * (s.s * 0.035 + c as f32 * 1.4).sin();
                let mut rgb = lerp_rgb(pal.ground_a, pal.ground_b, clamp01(t_band * 0.75 + noise * 0.25));
                if is_beach {
                    let sand = [0.82, 0.75, 0.56];
                    rgb = lerp_rgb(pal.ground_a, sand, smoothstep(0.10, 0.65, t_band));
                } else if track.biome == BiomeId::Sierra && t_band > 0.48 {
                    rgb = lerp_rgb(rgb, [0.58, 0.28, 0.16], smoothstep(0.48, 0.90, t_band));
                } else if track.biome == BiomeId::Alpine && t_band > 0.62 {
                    rgb = lerp_rgb(rgb, [0.92, 0.95, 0.99], smoothstep(0.62, 0.95, t_band));
                }

                mesh.push_vert(p, normal, [dists[c] * 0.08, s.s * 0.08], rgb, MAT_TERRAIN);
            }
        }

        for i in 0..(n - 1) {
            let r0 = base_idx + (i * cols) as u32;
            let r1 = r0 + cols as u32;
            for c in 0..(cols - 1) as u32 {
                if side > 0.0 {
                    mesh.quad(r0 + c, r0 + c + 1, r1 + c + 1, r1 + c);
                } else {
                    mesh.quad(r0 + c + 1, r0 + c, r1 + c, r1 + c + 1);
                }
            }
        }
    }

    // 3. Turquoise animated ocean plane on left for Pacific
    if pal.has_ocean_left {
        let ocean_offsets: [f32; 5] = [half_total + 12.0, half_total + 65.0, half_total + 150.0, half_total + 275.0, half_total + 430.0];
        let cols = ocean_offsets.len();
        let step_i = 2usize;
        let rows = (n + step_i - 1) / step_i;
        let base_idx = mesh.vertices.len() as u32;

        for ri in 0..rows {
            let si = (ri * step_i).min(n - 1);
            let s = &samples[si];
            let fr = flat_right_of(s);
            for (c, &off) in ocean_offsets.iter().enumerate() {
                let p_xz = s.pos - fr * off;
                let p = Vec3::new(p_xz.x, 0.0, p_xz.z);
                let depth_t = (c as f32) / ((cols - 1) as f32);
                let rgb = lerp_rgb([0.09, 0.58, 0.68], [0.03, 0.25, 0.46], depth_t);
                mesh.push_vert(p, Vec3::Y, [off * 0.02, s.s * 0.02], rgb, MAT_OCEAN);
            }
        }
        for ri in 0..(rows - 1) {
            let r0 = base_idx + (ri * cols) as u32;
            let r1 = r0 + cols as u32;
            for c in 0..(cols - 1) as u32 {
                // -right is outer (left), so (r0+c+1) -> (r0+c) is +right
                mesh.quad(r0 + c + 1, r0 + c, r1 + c, r1 + c + 1);
            }
        }
    }

    mesh
}

fn build_pickups_and_obstacles(
    track: &TrackDef,
    samples: &[RoadSample],
    tunnels: &[TunnelRange],
    rng: &mut Rng,
) -> (Vec<Obstacle>, Vec<Pickup>) {
    let half_w = track.road_width * 0.5;
    let len = track.length_m;
    let mut obstacles = Vec::new();
    let mut pickups = Vec::new();

    // Storm barricades (+ subtle obstacles on Storm)
    if track.biome == BiomeId::Storm {
        let mut s = 320.0;
        while s < len - 300.0 {
            if !in_any_tunnel(s, tunnels, 40.0) {
                let lane_choice = (rng.next_u64() % 4) as i32;
                let lateral = match lane_choice {
                    0 => -half_w + 3.0,
                    1 => -half_w * 0.36,
                    2 => half_w * 0.36,
                    _ => half_w - 3.0,
                };
                obstacles.push(Obstacle {
                    s,
                    lateral,
                    radius: 1.85,
                    is_barricade: true,
                });
            }
            s += rng.range(185.0, 290.0);
        }
    } else if matches!(track.biome, BiomeId::Sierra | BiomeId::Redwood | BiomeId::Alpine) {
        // Occasional small roadside hazard well off center
        let mut s = 540.0;
        while s < len - 400.0 {
            if !in_any_tunnel(s, tunnels, 40.0) {
                let side = if (rng.next_u64() & 1) == 0 { -1.0 } else { 1.0 };
                let lateral = side * rng.range(half_w * 0.48, half_w - 2.3);
                obstacles.push(Obstacle {
                    s,
                    lateral,
                    radius: 1.15,
                    is_barricade: false,
                });
            }
            s += rng.range(480.0, 740.0);
        }
    }

    let weapons = [
        WeaponId::Chain,
        WeaponId::Bat,
        WeaponId::Pipe,
        WeaponId::Crowbar,
        WeaponId::Katana,
    ];

    let mut s = 210.0;
    let mut idx = 0usize;
    while s < len - 220.0 {
        let safe_max = half_w - 2.3;
        let mut lateral = rng.range(-safe_max, safe_max);
        // Keep pickups well separated from obstacles
        for obs in &obstacles {
            if (obs.s - s).abs() < 26.0 && (obs.lateral - lateral).abs() < 3.6 {
                lateral = if obs.lateral >= 0.0 { -safe_max * 0.55 } else { safe_max * 0.55 };
            }
        }
        let kind = match idx % 6 {
            0 | 3 => 0, // weapon
            1 | 4 => 1, // cash
            2 => 2,     // nitro
            _ => 3,     // repair
        };
        let weapon = weapons[(idx / 2 + (track.seed as usize)) % weapons.len()];
        pickups.push(Pickup {
            s,
            lateral,
            kind,
            weapon,
            taken: false,
        });
        idx += 1;
        s += rng.range(92.0, 148.0);
    }

    let _ = samples; // reserved for future height-aware filtering
    (obstacles, pickups)
}

// =========================================================================
// Procedural Scenery Primitives (Closed, Fluted, Crack-Free)
// =========================================================================

fn add_box(
    mesh: &mut MeshData,
    center: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    half: Vec3,
    rgb: [f32; 3],
    mat: f32,
) {
    let rx = right * half.x;
    let uy = up * half.y;
    let fz = forward * half.z;

    let v000 = center - rx - uy - fz;
    let v100 = center + rx - uy - fz;
    let v110 = center + rx + uy - fz;
    let v010 = center - rx + uy - fz;
    let v001 = center - rx - uy + fz;
    let v101 = center + rx - uy + fz;
    let v111 = center + rx + uy + fz;
    let v011 = center - rx + uy + fz;

    mesh.face_oriented(v001, v101, v111, v011, forward, rgb, mat); // +F
    mesh.face_oriented(v100, v000, v010, v110, -forward, mul_rgb(rgb, 0.90), mat); // -F
    mesh.face_oriented(v101, v100, v110, v111, right, mul_rgb(rgb, 0.93), mat); // +R
    mesh.face_oriented(v000, v001, v011, v010, -right, mul_rgb(rgb, 0.87), mat); // -R
    mesh.face_oriented(v011, v111, v110, v010, up, mul_rgb(rgb, 1.04), mat); // +U
    mesh.face_oriented(v000, v100, v101, v001, -up, mul_rgb(rgb, 0.78), mat); // -U
}

fn add_cylinder(
    mesh: &mut MeshData,
    base: Vec3,
    top: Vec3,
    r_base: f32,
    r_top: f32,
    sides: usize,
    cap_bot: bool,
    cap_top: bool,
    rgb: [f32; 3],
    mat: f32,
) {
    let axis = top - base;
    let len = axis.length();
    if len < 1e-4 {
        return;
    }
    let dir = axis / len;
    let ref_v = if dir.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
    let u = dir.cross(ref_v).normalize();
    let v = dir.cross(u).normalize();

    let mut bot_ring = Vec::with_capacity(sides);
    let mut top_ring = Vec::with_capacity(sides);
    let mut normals = Vec::with_capacity(sides);
    for i in 0..sides {
        let ang = (i as f32) * TAU / (sides as f32);
        let radial = u * ang.cos() + v * ang.sin();
        bot_ring.push(base + radial * r_base);
        top_ring.push(top + radial * r_top);
        normals.push(radial);
    }

    for i in 0..sides {
        let j = (i + 1) % sides;
        let out_n = (normals[i] + normals[j]).normalize_or_zero();
        mesh.face_oriented(bot_ring[i], bot_ring[j], top_ring[j], top_ring[i], out_n, rgb, mat);
        if cap_top && r_top > 1e-4 {
            mesh.tri_oriented(top, top_ring[i], top_ring[j], dir, mul_rgb(rgb, 1.05), mat);
        }
        if cap_bot && r_base > 1e-4 {
            mesh.tri_oriented(base, bot_ring[j], bot_ring[i], -dir, mul_rgb(rgb, 0.78), mat);
        }
    }
}

fn add_fluted_column(
    mesh: &mut MeshData,
    base: Vec3,
    top: Vec3,
    r_base: f32,
    r_top: f32,
    sides: usize,
    flute_amp: f32,
    rgb_base: [f32; 3],
    rgb_top: [f32; 3],
) {
    let axis = top - base;
    let len = axis.length();
    if len < 1e-4 {
        return;
    }
    let dir = axis / len;
    let ref_v = if dir.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
    let u = dir.cross(ref_v).normalize();
    let v = dir.cross(u).normalize();

    let mut bot_p = Vec::with_capacity(sides);
    let mut top_p = Vec::with_capacity(sides);
    let mut rad_n = Vec::with_capacity(sides);
    for i in 0..sides {
        let ang = (i as f32) * TAU / (sides as f32);
        let flute = 1.0 + flute_amp * if (i & 1) == 0 { 1.0 } else { -0.7 };
        let radial = u * ang.cos() + v * ang.sin();
        bot_p.push(base + radial * (r_base * flute));
        top_p.push(top + radial * (r_top * flute));
        rad_n.push(radial);
    }

    let side_rgb = lerp_rgb(rgb_base, rgb_top, 0.5);
    for i in 0..sides {
        let j = (i + 1) % sides;
        let out_n = (rad_n[i] + rad_n[j]).normalize_or_zero();
        let shade = if (i & 1) == 0 { 1.04 } else { 0.86 };
        mesh.face_oriented(
            bot_p[i],
            bot_p[j],
            top_p[j],
            top_p[i],
            out_n,
            mul_rgb(side_rgb, shade),
            MAT_SCENERY,
        );
        if r_top > 0.02 {
            mesh.tri_oriented(top, top_p[i], top_p[j], dir, rgb_top, MAT_SCENERY);
        }
    }
}

fn add_cone_tier(
    mesh: &mut MeshData,
    base: Vec3,
    height: f32,
    radius: f32,
    sides: usize,
    droop: f32,
    rgb_side: [f32; 3],
    rgb_cap: [f32; 3],
) {
    let tip = base + Vec3::Y * height;
    let mut ring = Vec::with_capacity(sides);
    for i in 0..sides {
        let ang = (i as f32) * TAU / (sides as f32);
        let jagged = if (i & 1) == 0 { 1.08 } else { 0.84 };
        let p = base
            + Vec3::new(
                ang.cos() * radius * jagged,
                -droop * if (i & 1) == 0 { 1.0 } else { 0.2 },
                ang.sin() * radius * jagged,
            );
        ring.push(p);
    }
    let bot_c = base - Vec3::Y * (droop * 0.35);
    for i in 0..sides {
        let j = (i + 1) % sides;
        let mid = (ring[i] + ring[j]) * 0.5 - base;
        let out_n = (Vec3::new(mid.x, 0.0, mid.z).normalize_or_zero() + Vec3::Y * 0.45).normalize();
        let shade = if (i & 1) == 0 { rgb_cap } else { rgb_side };
        mesh.tri_oriented(ring[i], ring[j], tip, out_n, shade, MAT_SCENERY);
        mesh.tri_oriented(bot_c, ring[j], ring[i], Vec3::NEG_Y, mul_rgb(rgb_side, 0.62), MAT_SCENERY);
    }
}

fn add_boulder(mesh: &mut MeshData, center: Vec3, rx: f32, ry: f32, rz: f32, yaw: f32, rgb: [f32; 3]) {
    let sides = 7usize;
    let cy = yaw.cos();
    let sy = yaw.sin();
    let rot = |x: f32, y: f32, z: f32| Vec3::new(x * cy - z * sy, y, x * sy + z * cy) + center;

    let bot = rot(0.0, -ry * 0.55, 0.0);
    let top = rot(0.0, ry * 0.92, 0.0);
    let mut low = Vec::with_capacity(sides);
    let mut high = Vec::with_capacity(sides);
    for i in 0..sides {
        let a = (i as f32) * TAU / (sides as f32);
        let jg = 0.80 + 0.28 * ((i as f32 * 2.3).sin().abs());
        low.push(rot(a.cos() * rx * jg, 0.0, a.sin() * rz * jg));
        let a2 = a + 0.28;
        high.push(rot(a2.cos() * rx * 0.62 * jg, ry * 0.62, a2.sin() * rz * 0.62 * jg));
    }
    for i in 0..sides {
        let j = (i + 1) % sides;
        let out_n = ((low[i] + low[j]) * 0.5 - center).normalize_or_zero();
        mesh.face_oriented(low[i], low[j], high[j], high[i], out_n, mul_rgb(rgb, 0.92), MAT_SCENERY);
        mesh.tri_oriented(high[i], high[j], top, Vec3::Y, mul_rgb(rgb, 1.08), MAT_SCENERY);
        mesh.tri_oriented(bot, low[j], low[i], Vec3::NEG_Y, mul_rgb(rgb, 0.72), MAT_SCENERY);
    }
}

fn add_sierra_butte(mesh: &mut MeshData, base: Vec3, radius: f32, height: f32, yaw: f32) {
    let strata: [[f32; 3]; 4] = [
        [0.64, 0.29, 0.16],
        [0.78, 0.41, 0.21],
        [0.54, 0.22, 0.13],
        [0.84, 0.49, 0.26],
    ];
    let layers = 4;
    let lh = height / layers as f32;
    let mut r_bot = radius * 1.15;
    for l in 0..layers {
        let r_top = r_bot * (0.72 + 0.08 * (l as f32 / 3.0));
        let y0 = base.y + l as f32 * lh - 1.5;
        let y1 = y0 + lh + 0.4;
        let off_x = yaw.cos() * (l as f32 * 0.6);
        let off_z = yaw.sin() * (l as f32 * 0.6);
        let p0 = Vec3::new(base.x + off_x, y0, base.z + off_z);
        let p1 = Vec3::new(base.x + off_x, y1, base.z + off_z);
        add_fluted_column(mesh, p0, p1, r_bot, r_top, 7, 0.14, strata[l], mul_rgb(strata[l], 1.12));
        r_bot = r_top * 0.96;
    }
}

fn add_saguaro(mesh: &mut MeshData, base: Vec3, right: Vec3, height: f32, scale: f32) {
    let green = [0.22, 0.46, 0.24];
    let green_hi = [0.28, 0.56, 0.29];
    let r = 0.42 * scale;
    let top = base + Vec3::Y * height;
    add_fluted_column(mesh, base - Vec3::Y * 0.6, top, r, r * 0.88, 5, 0.12, green, green_hi);

    // Two cactus arms
    for &(side, arm_h_frac, arm_len) in &[(-1.0f32, 0.44f32, 2.3f32), (1.0f32, 0.60f32, 1.9f32)] {
        let elbow_in = base + Vec3::Y * (height * arm_h_frac);
        let elbow_out = elbow_in + right * (side * 1.45 * scale);
        let arm_top = elbow_out + Vec3::Y * (arm_len * scale);
        add_cylinder(mesh, elbow_in, elbow_out, r * 0.68, r * 0.64, 5, false, true, green, MAT_SCENERY);
        add_cylinder(mesh, elbow_out, arm_top, r * 0.64, r * 0.56, 5, true, true, green_hi, MAT_SCENERY);
    }
}

fn add_palm_tree(mesh: &mut MeshData, base: Vec3, lean_dir: Vec3, height: f32, rng: &mut Rng) {
    let trunk_a = [0.46, 0.34, 0.22];
    let trunk_b = [0.36, 0.26, 0.16];
    let segs = 6usize;
    let mut prev = base - Vec3::Y * 0.8;
    let mut prev_r = 0.54;
    let lean_amp = rng.range(1.6, 3.4);
    for i in 1..=segs {
        let t = i as f32 / segs as f32;
        let curve = lean_amp * t * t;
        let curr = base + Vec3::Y * (height * t) + lean_dir * curve;
        let curr_r = lerp(0.54, 0.24, t);
        let col = if (i & 1) == 0 { trunk_a } else { trunk_b };
        add_cylinder(mesh, prev, curr, prev_r, curr_r, 5, false, i == segs, col, MAT_SCENERY);
        prev = curr;
        prev_r = curr_r;
    }

    // 7 drooping palm frond fans
    let crown = prev;
    let frond_count = 7usize;
    for i in 0..frond_count {
        let ang = (i as f32) * TAU / (frond_count as f32) + rng.range(-0.18, 0.18);
        let dir = Vec3::new(ang.cos(), 0.0, ang.sin());
        let side = Vec3::new(-dir.z, 0.0, dir.x);
        let flen = rng.range(3.8, 5.2);
        let p_mid = crown + dir * (flen * 0.52) + Vec3::Y * 0.85;
        let p_tip = crown + dir * flen - Vec3::Y * 1.45;
        let w = 0.82;
        let rgb = if (i & 1) == 0 { [0.16, 0.52, 0.20] } else { [0.22, 0.62, 0.24] };
        let l1 = p_mid - side * w;
        let r1 = p_mid + side * w;
        // Double-sided drooping frond leaf (top + slightly shaded underside)
        mesh.face_oriented(crown - side * 0.18, crown + side * 0.18, r1, l1, Vec3::Y, rgb, MAT_SCENERY);
        mesh.face_oriented(crown + side * 0.18, crown - side * 0.18, l1, r1, Vec3::NEG_Y, mul_rgb(rgb, 0.72), MAT_SCENERY);
        mesh.tri_oriented(l1, r1, p_tip, Vec3::Y + dir * 0.4, mul_rgb(rgb, 1.06), MAT_SCENERY);
        mesh.tri_oriented(r1, l1, p_tip, Vec3::NEG_Y - dir * 0.4, mul_rgb(rgb, 0.70), MAT_SCENERY);
    }
}

fn add_pine_tree(mesh: &mut MeshData, base: Vec3, height: f32, base_r: f32, snowy: bool, giant_redwood: bool) {
    let bark = if giant_redwood { [0.40, 0.18, 0.10] } else { [0.28, 0.20, 0.14] };
    let trunk_h = if giant_redwood { height * 0.56 } else { height * 0.34 };
    let trunk_r = if giant_redwood { base_r * 0.46 } else { base_r * 0.20 };
    add_fluted_column(
        mesh,
        base - Vec3::Y * 1.0,
        base + Vec3::Y * trunk_h,
        trunk_r,
        trunk_r * 0.58,
        if giant_redwood { 7 } else { 5 },
        if giant_redwood { 0.18 } else { 0.06 },
        bark,
        mul_rgb(bark, 1.15),
    );

    let tiers = if snowy { 4 } else { 3 };
    let crown_start = trunk_h * 0.72;
    let crown_span = height - crown_start;
    for t in 0..tiers {
        let tf = t as f32 / (tiers as f32);
        let y = base.y + crown_start + tf * crown_span * 0.78;
        let th = crown_span * lerp(0.50, 0.36, tf);
        let tr = base_r * lerp(1.05, 0.38, tf);
        let green = if snowy {
            [0.10, 0.28, 0.20]
        } else if giant_redwood {
            [0.10, 0.32, 0.14]
        } else {
            [0.13, 0.36, 0.16]
        };
        let cap = if snowy { [0.90, 0.94, 0.99] } else { mul_rgb(green, 1.24) };
        add_cone_tier(mesh, Vec3::new(base.x, y, base.z), th, tr, 7, tr * 0.14, green, cap);
    }
}

fn add_dead_pine(mesh: &mut MeshData, base: Vec3, height: f32, rng: &mut Rng) {
    let wood = [0.16, 0.15, 0.16];
    let top = base + Vec3::new(rng.range(-1.2, 1.2), height, rng.range(-1.2, 1.2));
    add_fluted_column(mesh, base - Vec3::Y * 0.8, top, 0.55, 0.14, 5, 0.12, wood, mul_rgb(wood, 1.25));
    for b in 0..4 {
        let t = 0.34 + 0.16 * b as f32;
        let start = base.lerp(top, t);
        let ang = rng.range(0.0, TAU);
        let blen = rng.range(1.8, 3.6) * (1.15 - t * 0.6);
        let end = start + Vec3::new(ang.cos() * blen, blen * 0.38, ang.sin() * blen);
        add_cylinder(mesh, start, end, 0.20, 0.06, 5, false, true, wood, MAT_SCENERY);
    }
}

fn add_skyscraper(
    mesh: &mut MeshData,
    base: Vec3,
    fr: Vec3,
    ff: Vec3,
    width: f32,
    depth: f32,
    height: f32,
    body_rgb: [f32; 3],
    neon_rgb: [f32; 3],
    with_spire: bool,
) {
    let center = base + Vec3::Y * (height * 0.5 - 1.0);
    add_box(mesh, center, fr, Vec3::Y, ff, Vec3::new(width * 0.5, height * 0.5 + 1.0, depth * 0.5), body_rgb, MAT_SCENERY);

    // Glowing horizontal neon window bands
    let bands = ((height / 14.0).floor() as usize).clamp(2, 6);
    for b in 1..=bands {
        let by = base.y + height * (b as f32 / (bands as f32 + 0.6));
        add_box(
            mesh,
            Vec3::new(base.x, by, base.z),
            fr,
            Vec3::Y,
            ff,
            Vec3::new(width * 0.515, 0.52, depth * 0.515),
            neon_rgb,
            MAT_EMISSIVE,
        );
    }

    // Glowing rooftop collar
    add_box(
        mesh,
        base + Vec3::Y * (height - 0.5),
        fr,
        Vec3::Y,
        ff,
        Vec3::new(width * 0.53, 0.55, depth * 0.53),
        neon_rgb,
        MAT_EMISSIVE,
    );

    if with_spire {
        let spire_h = height * 0.28;
        let roof = base + Vec3::Y * height;
        add_cylinder(mesh, roof, roof + Vec3::Y * spire_h, 0.45, 0.10, 5, false, true, [0.22, 0.24, 0.30], MAT_SCENERY);
        add_box(mesh, roof + Vec3::Y * spire_h, fr, Vec3::Y, ff, Vec3::splat(0.65), [1.0, 0.22, 0.42], MAT_EMISSIVE);
    }
}

fn add_utility_pylon(mesh: &mut MeshData, base: Vec3, fr: Vec3, ff: Vec3, height: f32) {
    let steel = [0.20, 0.22, 0.26];
    let top = base + Vec3::Y * height;
    // 4 tapered legs
    let spread = 2.6;
    for &(sx, sz) in &[(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let p0 = base + fr * (sx * spread) + ff * (sz * spread) - Vec3::Y * 1.0;
        let p1 = top + fr * (sx * 0.55) + ff * (sz * 0.55);
        add_cylinder(mesh, p0, p1, 0.24, 0.13, 5, false, true, steel, MAT_SCENERY);
    }
    // Two cross arms + amber insulator beacons
    for &(h_frac, arm_w) in &[(0.70f32, 6.2f32), (0.92f32, 4.4f32)] {
        let cy = base + Vec3::Y * (height * h_frac);
        add_box(mesh, cy, fr, Vec3::Y, ff, Vec3::new(arm_w, 0.28, 0.32), steel, MAT_SCENERY);
        for sx in [-1.0f32, 1.0f32] {
            add_box(mesh, cy + fr * (sx * arm_w), fr, Vec3::Y, ff, Vec3::splat(0.38), [1.0, 0.58, 0.12], MAT_EMISSIVE);
        }
    }
}

fn add_barricade(mesh: &mut MeshData, sample: &RoadSample, lateral: f32) {
    let fr = flat_right_of(sample);
    let ff = flat_forward_of(sample);
    let pos = sample.pos + sample.right * lateral;
    let steel = [0.22, 0.24, 0.28];
    let amber = [1.0, 0.58, 0.08];
    // Twin legs
    for sx in [-1.25f32, 1.25f32] {
        add_box(mesh, pos + fr * sx + Vec3::Y * 0.65, fr, Vec3::Y, ff, Vec3::new(0.14, 0.65, 0.28), steel, MAT_SCENERY);
    }
    // Striped board
    add_box(mesh, pos + Vec3::Y * 1.05, fr, Vec3::Y, ff, Vec3::new(1.55, 0.30, 0.16), [0.15, 0.14, 0.16], MAT_SCENERY);
    // Glowing amber chevron bars + top flashers
    for sx in [-0.9f32, 0.0f32, 0.9f32] {
        add_box(mesh, pos + fr * sx + Vec3::Y * 1.05, fr, Vec3::Y, ff, Vec3::new(0.26, 0.24, 0.19), amber, MAT_EMISSIVE);
    }
    for sx in [-1.25f32, 1.25f32] {
        add_box(mesh, pos + fr * sx + Vec3::Y * 1.52, fr, Vec3::Y, ff, Vec3::splat(0.22), [1.0, 0.42, 0.05], MAT_EMISSIVE);
    }
}

fn add_overhead_gantry(
    mesh: &mut MeshData,
    sample: &RoadSample,
    half_w: f32,
    banner_rgb: [f32; 3],
    light_rgb: [f32; 3],
    checkered: bool,
) {
    let fr = flat_right_of(sample);
    let ff = flat_forward_of(sample);
    let tower_x = half_w + 2.8;
    let height = 9.8;
    let steel = [0.24, 0.27, 0.32];

    for side in [-1.0f32, 1.0f32] {
        let base = sample.pos + fr * (side * tower_x);
        add_box(mesh, base + Vec3::Y * (height * 0.5 - 0.5), fr, Vec3::Y, ff, Vec3::new(0.58, height * 0.5 + 0.5, 0.58), steel, MAT_SCENERY);
        add_box(mesh, base + Vec3::Y * (height - 0.8), fr, Vec3::Y, ff, Vec3::new(0.72, 0.45, 0.72), light_rgb, MAT_EMISSIVE);
    }

    let beam_c = sample.pos + Vec3::Y * height;
    add_box(mesh, beam_c, fr, Vec3::Y, ff, Vec3::new(tower_x + 0.6, 0.78, 0.65), steel, MAT_SCENERY);

    if checkered {
        let tiles = 12usize;
        let span = tower_x * 1.84;
        let tw = span / tiles as f32;
        for t in 0..tiles {
            let x = -span * 0.5 + (t as f32 + 0.5) * tw;
            for r in 0..2 {
                let col = if ((t + r) & 1) == 0 { [0.96, 0.96, 0.96] } else { [0.08, 0.08, 0.10] };
                add_box(
                    mesh,
                    beam_c + fr * x + Vec3::Y * ((r as f32 - 0.5) * 0.64),
                    fr,
                    Vec3::Y,
                    ff,
                    Vec3::new(tw * 0.48, 0.31, 0.72),
                    col,
                    MAT_SCENERY,
                );
            }
        }
    } else {
        add_box(mesh, beam_c, fr, Vec3::Y, ff, Vec3::new(tower_x - 0.9, 0.56, 0.72), banner_rgb, MAT_SCENERY);
    }

    // Bright overhead emissive light bar underneath truss
    add_box(mesh, beam_c - Vec3::Y * 0.92, fr, Vec3::Y, ff, Vec3::new(tower_x - 1.2, 0.20, 0.26), light_rgb, MAT_EMISSIVE);
}

fn add_neon_arch(mesh: &mut MeshData, sample: &RoadSample, half_w: f32, neon_a: [f32; 3], neon_b: [f32; 3]) {
    let fr = flat_right_of(sample);
    let rx = half_w + 3.2;
    let ry = 10.6;
    let segs = 10usize;
    for i in 0..segs {
        let a0 = PI * (i as f32 / segs as f32);
        let a1 = PI * ((i + 1) as f32 / segs as f32);
        let p0 = sample.pos + fr * (a0.cos() * rx) + Vec3::Y * (a0.sin() * ry - 0.4);
        let p1 = sample.pos + fr * (a1.cos() * rx) + Vec3::Y * (a1.sin() * ry - 0.4);
        let col = if (i & 1) == 0 { neon_a } else { neon_b };
        add_cylinder(mesh, p0, p1, 0.52, 0.52, 5, false, false, [0.10, 0.10, 0.16], MAT_SCENERY);
        add_cylinder(mesh, p0 - Vec3::Y * 0.35, p1 - Vec3::Y * 0.35, 0.24, 0.24, 5, false, false, col, MAT_EMISSIVE);
    }
}

fn add_sierra_rock_arch(mesh: &mut MeshData, sample: &RoadSample, half_w: f32) {
    let fr = flat_right_of(sample);
    let rx = half_w + 13.0;
    let ry = 22.0;
    let segs = 11usize;
    let col_a = [0.72, 0.34, 0.18];
    let col_b = [0.60, 0.26, 0.14];
    for i in 0..segs {
        let a0 = PI * (i as f32 / segs as f32);
        let a1 = PI * ((i + 1) as f32 / segs as f32);
        let p0 = sample.pos + fr * (a0.cos() * rx) + Vec3::Y * (a0.sin() * ry - 2.0);
        let p1 = sample.pos + fr * (a1.cos() * rx) + Vec3::Y * (a1.sin() * ry - 2.0);
        let r0 = lerp(5.2, 2.8, a0.sin());
        let r1 = lerp(5.2, 2.8, a1.sin());
        add_fluted_column(mesh, p0, p1, r0, r1, 7, 0.14, col_b, col_a);
    }
}

fn add_chevron_sign(mesh: &mut MeshData, sample: &RoadSample, side: f32, half_w: f32) {
    let fr = flat_right_of(sample);
    let ff = flat_forward_of(sample);
    let base = sample.pos + fr * (side * (half_w + 2.55));
    add_cylinder(mesh, base - Vec3::Y * 0.5, base + Vec3::Y * 2.5, 0.10, 0.10, 5, false, true, [0.48, 0.50, 0.52], MAT_SCENERY);
    add_box(mesh, base + Vec3::Y * 2.15, fr, Vec3::Y, ff, Vec3::new(0.68, 0.85, 0.08), [1.0, 0.80, 0.08], MAT_SCENERY);
    add_box(mesh, base + Vec3::Y * 2.15 + ff * 0.06, fr, Vec3::Y, ff, Vec3::new(0.42, 0.22, 0.05), [0.08, 0.08, 0.08], MAT_SCENERY);
    add_box(mesh, base + Vec3::Y * 2.80 + ff * 0.05, fr, Vec3::Y, ff, Vec3::new(0.28, 0.12, 0.05), [1.0, 0.72, 0.12], MAT_EMISSIVE);
}

fn add_tunnel_shell(mesh: &mut MeshData, samples: &[RoadSample], start_s: f32, end_s: f32, is_neon: bool, half_w: f32) {
    let i_start = (start_s / SAMPLE_STEP).round() as usize;
    let i_end = ((end_s / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
    if i_end <= i_start + 2 {
        return;
    }

    let arch_r_x = half_w + 3.2;
    let arch_r_y = 9.4;
    let wall_segs = 8usize;
    let concrete = [0.26, 0.27, 0.30];
    let concrete_dark = [0.17, 0.18, 0.21];
    let light_rgb = if is_neon { [0.0, 0.92, 1.0] } else { [1.0, 0.76, 0.32] };

    // Continuous interior arch vault (step by 2 samples = 8m)
    let step = 2usize;
    let mut i = i_start;
    while i < i_end {
        let j = (i + step).min(i_end);
        let s0 = &samples[i];
        let s1 = &samples[j];
        let r0 = flat_right_of(s0);
        let r1 = flat_right_of(s1);
        for k in 0..wall_segs {
            let a0 = PI * (k as f32 / wall_segs as f32);
            let a1 = PI * ((k + 1) as f32 / wall_segs as f32);
            let p00 = s0.pos + r0 * (a0.cos() * arch_r_x) + Vec3::Y * (a0.sin() * arch_r_y - 0.5);
            let p01 = s0.pos + r0 * (a1.cos() * arch_r_x) + Vec3::Y * (a1.sin() * arch_r_y - 0.5);
            let p10 = s1.pos + r1 * (a0.cos() * arch_r_x) + Vec3::Y * (a0.sin() * arch_r_y - 0.5);
            let p11 = s1.pos + r1 * (a1.cos() * arch_r_x) + Vec3::Y * (a1.sin() * arch_r_y - 0.5);
            let mid_ang = 0.5 * (a0 + a1);
            let inward_n = -(r0 * mid_ang.cos() + Vec3::Y * mid_ang.sin()).normalize_or_zero();
            let col = if (i / step) % 2 == 0 { concrete } else { concrete_dark };
            mesh.face_oriented(p00, p01, p11, p10, inward_n, col, MAT_SCENERY);
        }
        // Overhead emissive strip light every 16m
        if (i - i_start) % 4 == 0 {
            let mid = s0.pos.lerp(s1.pos, 0.5) + Vec3::Y * (arch_r_y - 0.85);
            let ff = flat_forward_of(s0);
            add_box(mesh, mid, r0, Vec3::Y, ff, Vec3::new(0.95, 0.16, 2.2), light_rgb, MAT_EMISSIVE);
        }
        i = j;
    }

    // Thick concrete portals at entry and exit
    for &pi in &[i_start, i_end] {
        let s = &samples[pi];
        let fr = flat_right_of(s);
        let ff = flat_forward_of(s);
        for k in 0..wall_segs {
            let a0 = PI * (k as f32 / wall_segs as f32);
            let a1 = PI * ((k + 1) as f32 / wall_segs as f32);
            let p0 = s.pos + fr * (a0.cos() * (arch_r_x + 0.6)) + Vec3::Y * (a0.sin() * (arch_r_y + 0.5) - 0.4);
            let p1 = s.pos + fr * (a1.cos() * (arch_r_x + 0.6)) + Vec3::Y * (a1.sin() * (arch_r_y + 0.5) - 0.4);
            add_cylinder(mesh, p0, p1, 1.35, 1.35, 5, false, false, [0.34, 0.35, 0.38], MAT_SCENERY);
        }
        add_box(mesh, s.pos + Vec3::Y * (arch_r_y + 0.6), fr, Vec3::Y, ff, Vec3::new(arch_r_x + 1.4, 1.1, 1.2), [0.30, 0.31, 0.34], MAT_SCENERY);
        let trim_rgb = if is_neon { [1.0, 0.20, 0.72] } else { [1.0, 0.74, 0.26] };
        add_box(mesh, s.pos + Vec3::Y * (arch_r_y - 0.4), fr, Vec3::Y, ff, Vec3::new(arch_r_x * 0.7, 0.20, 1.3), trim_rgb, MAT_EMISSIVE);
    }
}

fn add_guardrail_run(mesh: &mut MeshData, samples: &[RoadSample], half_w: f32, is_neon: bool) {
    let rail_offset = half_w + 1.45;
    let steel = if is_neon { [0.22, 0.20, 0.30] } else { [0.68, 0.71, 0.74] };
    let post_col = [0.34, 0.36, 0.38];
    let step = 2usize; // 8m rail segments
    let n = samples.len();

    for side in [-1.0f32, 1.0f32] {
        let mut i = 0;
        while i + step < n {
            let s0 = &samples[i];
            let s1 = &samples[i + step];
            if s0.in_tunnel || s1.in_tunnel {
                i += step;
                continue;
            }
            let r0 = s0.right;
            let r1 = s1.right;
            let p0 = s0.pos + r0 * (side * rail_offset);
            let p1 = s1.pos + r1 * (side * rail_offset);
            let outward = r0 * side;

            // Horizontal W-beam face hugging road banking
            let h_bot = 0.48;
            let h_top = 0.90;
            mesh.face_oriented(
                p0 + s0.up * h_bot,
                p1 + s1.up * h_bot,
                p1 + s1.up * h_top,
                p0 + s0.up * h_top,
                -outward,
                steel,
                MAT_SCENERY,
            );
            mesh.face_oriented(
                p0 + s0.up * h_top,
                p1 + s1.up * h_top,
                p1 + s1.up * h_bot,
                p0 + s0.up * h_bot,
                outward,
                mul_rgb(steel, 0.85),
                MAT_SCENERY,
            );
            // Support post
            add_box(mesh, p0 + s0.up * 0.42, r0, s0.up, s0.tangent, Vec3::new(0.10, 0.55, 0.12), post_col, MAT_SCENERY);

            i += step;
        }
    }
}

fn add_neon_curb_lights(mesh: &mut MeshData, samples: &[RoadSample], half_w: f32) {
    let cyan = [0.00, 0.94, 1.00];
    let magenta = [1.00, 0.16, 0.68];
    let curb_off = half_w + 0.65;
    let step = 4usize; // every 16m
    let mut idx = 0usize;
    while idx + step < samples.len() {
        let s0 = &samples[idx];
        let s1 = &samples[idx + 2];
        for side in [-1.0f32, 1.0f32] {
            let p0 = s0.pos + s0.right * (side * curb_off) + s0.up * 0.20;
            let p1 = s1.pos + s1.right * (side * curb_off) + s1.up * 0.20;
            let col = if ((idx / step) & 1) == 0 {
                if side < 0.0 { cyan } else { magenta }
            } else if side < 0.0 {
                magenta
            } else {
                cyan
            };
            add_cylinder(mesh, p0, p1, 0.14, 0.14, 5, true, true, col, MAT_EMISSIVE);
        }
        idx += step;
    }
}

fn add_desert_fence(mesh: &mut MeshData, samples: &[RoadSample], half_w: f32, side: f32, start_i: usize, end_i: usize) {
    let wood = [0.46, 0.30, 0.18];
    let off = half_w + 4.4;
    let mut i = start_i;
    while i + 2 <= end_i && i + 2 < samples.len() {
        let s0 = &samples[i];
        let s1 = &samples[i + 2];
        if s0.in_tunnel || s1.in_tunnel {
            i += 2;
            continue;
        }
        let fr0 = flat_right_of(s0);
        let fr1 = flat_right_of(s1);
        let p0 = s0.pos + fr0 * (side * off);
        let p1 = s1.pos + fr1 * (side * off);
        add_box(mesh, p0 + Vec3::Y * 0.65, fr0, Vec3::Y, flat_forward_of(s0), Vec3::new(0.11, 0.72, 0.11), wood, MAT_SCENERY);
        add_cylinder(mesh, p0 + Vec3::Y * 1.05, p1 + Vec3::Y * 1.05, 0.08, 0.08, 5, false, false, wood, MAT_SCENERY);
        add_cylinder(mesh, p0 + Vec3::Y * 0.58, p1 + Vec3::Y * 0.58, 0.08, 0.08, 5, false, false, wood, MAT_SCENERY);
        i += 2;
    }
}

fn build_scenery(
    track: &TrackDef,
    samples: &[RoadSample],
    tunnels: &[TunnelRange],
    obstacles: &[Obstacle],
    rng: &mut Rng,
) -> MeshData {
    let mut mesh = MeshData::new();
    let half_w = track.road_width * 0.5;
    let half_total = (track.road_width / ASPHALT_FRAC) * 0.5;
    let len = track.length_m;
    let is_neon = track.biome == BiomeId::Neon;

    // 1. Concrete tunnel shells
    for t in tunnels {
        add_tunnel_shell(&mut mesh, samples, t.start_s, t.end_s, is_neon, half_w);
    }

    // 2. Guardrails on tracks that have them
    if track.has_guardrails {
        add_guardrail_run(&mut mesh, samples, half_w, is_neon);
    }

    // 3. Start / Checkpoint / Finish overhead 3D steel gantries
    let start_s = 6.0;
    add_overhead_gantry(&mut mesh, &samples[(start_s / SAMPLE_STEP).round() as usize], half_w, [0.16, 0.65, 0.30], [0.22, 1.0, 0.45], true);
    for &frac in &[0.25f32, 0.50, 0.75] {
        let cs = frac * len;
        let idx = ((cs / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
        if !in_any_tunnel(cs, tunnels, 18.0) {
            add_overhead_gantry(&mut mesh, &samples[idx], half_w, track.accent, track.accent, false);
        }
    }
    let fin_idx = ((len / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
    add_overhead_gantry(&mut mesh, &samples[fin_idx], half_w, [0.95, 0.80, 0.16], [1.0, 0.92, 0.42], true);

    // 4. Curve chevron warning signs along sharper curves
    let mut si = 40usize;
    while si < samples.len().saturating_sub(40) {
        let s = &samples[si];
        if !s.in_tunnel && s.curvature.abs() > 0.0050 {
            let outer_side = if s.curvature > 0.0 { -1.0 } else { 1.0 };
            add_chevron_sign(&mut mesh, s, outer_side, half_w);
            si += 8; // 32m spacing
        } else {
            si += 3;
        }
    }

    // 5. Storm glowing amber barricades matching Obstacle positions
    for obs in obstacles {
        if obs.is_barricade {
            let idx = ((obs.s / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
            add_barricade(&mut mesh, &samples[idx], obs.lateral);
        } else {
            let idx = ((obs.s / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
            let s = &samples[idx];
            let p = s.pos + s.right * obs.lateral + Vec3::Y * 0.25;
            add_boulder(&mut mesh, p, obs.radius * 0.95, obs.radius * 0.75, obs.radius * 0.90, obs.s, [0.46, 0.42, 0.38]);
        }
    }

    // 6. Biome-specific rich props
    match track.biome {
        BiomeId::Sierra => {
            // Natural canyon rock arches over the road
            for &frac in &[0.32f32, 0.68] {
                let cs = frac * len;
                if !in_any_tunnel(cs, tunnels, 65.0) {
                    let idx = ((cs / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
                    add_sierra_rock_arch(&mut mesh, &samples[idx], half_w);
                }
            }
            // Stratified sandstone red-rock buttes
            let mut i = 10usize;
            while i < samples.len() - 10 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 28.0) {
                    let fr = flat_right_of(s);
                    for side in [-1.0f32, 1.0f32] {
                        if rng.f32() < 0.70 {
                            let r = rng.range(10.0, 22.0);
                            let off = half_total + r + rng.range(12.0, 42.0);
                            let h = rng.range(24.0, 62.0);
                            let th = terrain_height_offset(track, s.s, side, off - half_total, false);
                            let base = s.pos + fr * (side * off) + Vec3::Y * (th - 3.0);
                            add_sierra_butte(&mut mesh, base, r, h, rng.range(0.0, TAU));
                        }
                    }
                }
                i += 16;
            }
            // Saguaro cacti & desert boulders
            let mut i = 6usize;
            while i < samples.len() - 6 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 16.0) {
                    let fr = flat_right_of(s);
                    for side in [-1.0f32, 1.0f32] {
                        let off = half_total + rng.range(3.5, 22.0);
                        let th = terrain_height_offset(track, s.s, side, off - half_total, false);
                        let base = s.pos + fr * (side * off) + Vec3::Y * th;
                        if rng.f32() < 0.65 {
                            add_saguaro(&mut mesh, base, fr, rng.range(4.2, 7.6), rng.range(0.85, 1.25));
                        } else {
                            let br = rng.range(1.2, 3.2);
                            add_boulder(&mut mesh, base - Vec3::Y * (br * 0.25), br, br * 0.72, br * 0.9, rng.range(0.0, TAU), [0.66, 0.36, 0.20]);
                        }
                    }
                }
                i += 7;
            }
            // Wooden desert fences
            let mut f = 20usize;
            while f + 40 < samples.len() {
                add_desert_fence(&mut mesh, samples, half_w, -1.0, f, f + 34);
                add_desert_fence(&mut mesh, samples, half_w, 1.0, f + 18, f + 52);
                f += 130;
            }
        }

        BiomeId::Pacific => {
            // Crisp white surf edge strip along ocean shoreline
            let mut i = 0usize;
            while i + 4 < samples.len() {
                let s0 = &samples[i];
                let s1 = &samples[i + 4];
                let fr0 = flat_right_of(s0);
                let fr1 = flat_right_of(s1);
                let surf_d0 = (s0.pos.y / 0.42).clamp(24.0, 56.0) + (s0.s * 0.08).sin() * 2.2;
                let surf_d1 = (s1.pos.y / 0.42).clamp(24.0, 56.0) + (s1.s * 0.08).sin() * 2.2;
                let surf_off0 = half_total + surf_d0;
                let surf_off1 = half_total + surf_d1;
                let p0 = s0.pos - fr0 * surf_off0;
                let p1 = s1.pos - fr1 * surf_off1;
                let a = Vec3::new(p0.x, 0.14, p0.z);
                let b = Vec3::new(p0.x - fr0.x * 4.5, 0.12, p0.z - fr0.z * 4.5);
                let c = Vec3::new(p1.x - fr1.x * 4.5, 0.12, p1.z - fr1.z * 4.5);
                let d = Vec3::new(p1.x, 0.14, p1.z);
                mesh.face_oriented(b, a, d, c, Vec3::Y, [0.94, 0.98, 1.00], MAT_SCENERY);
                i += 4;
            }
            // Curved palm trees on both sides (higher on right cliff) & sea stacks offshore left
            let mut i = 6usize;
            while i < samples.len() - 6 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 16.0) {
                    let fr = flat_right_of(s);
                    // Right coastal palms
                    let off_r = half_total + rng.range(3.2, 18.0);
                    let th_r = terrain_height_offset(track, s.s, 1.0, off_r - half_total, false);
                    let base_r = s.pos + fr * off_r + Vec3::Y * th_r;
                    let lean_r = (-fr * 0.8 + Vec3::new(rng.range(-0.3, 0.3), 0.0, rng.range(-0.3, 0.3))).normalize();
                    add_palm_tree(&mut mesh, base_r, lean_r, rng.range(7.8, 12.2), rng);
                    // Left beach palms
                    if rng.f32() < 0.72 {
                        let off_l = half_total + rng.range(4.0, 12.0);
                        let th_l = terrain_height_offset(track, s.s, -1.0, off_l - half_total, false);
                        let base_l = s.pos - fr * off_l + Vec3::Y * th_l.max(-1.0);
                        let lean_l = (fr * 0.65 + Vec3::new(rng.range(-0.3, 0.3), 0.0, rng.range(-0.3, 0.3))).normalize();
                        add_palm_tree(&mut mesh, base_l, lean_l, rng.range(6.8, 10.6), rng);
                    }
                }
                i += 6;
            }
            // Offshore sea stacks
            let mut i = 20usize;
            while i < samples.len() - 20 {
                let s = &samples[i];
                let fr = flat_right_of(s);
                let off = half_total + rng.range(72.0, 165.0);
                let p_xz = s.pos - fr * off;
                let base = Vec3::new(p_xz.x, -1.5, p_xz.z);
                let r = rng.range(9.0, 20.0);
                let h = rng.range(24.0, 56.0);
                add_fluted_column(&mut mesh, base, base + Vec3::Y * h, r, r * 0.24, 7, 0.18, [0.30, 0.32, 0.34], [0.46, 0.44, 0.40]);
                // Foam collar
                add_cylinder(&mut mesh, Vec3::new(p_xz.x, 0.06, p_xz.z), Vec3::new(p_xz.x, 0.22, p_xz.z), r * 1.24, r * 1.12, 7, false, true, [0.92, 0.97, 1.0], MAT_SCENERY);
                i += 26;
            }
        }

        BiomeId::Redwood => {
            let mut i = 6usize;
            while i < samples.len() - 6 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 18.0) {
                    let fr = flat_right_of(s);
                    for side in [-1.0f32, 1.0f32] {
                        let off = half_total + rng.range(4.5, 28.0);
                        let th = terrain_height_offset(track, s.s, side, off - half_total, false);
                        let base = s.pos + fr * (side * off) + Vec3::Y * th;
                        let is_giant = rng.f32() < 0.56;
                        if is_giant {
                            add_pine_tree(&mut mesh, base, rng.range(22.0, 38.0), rng.range(4.4, 6.8), false, true);
                        } else {
                            add_pine_tree(&mut mesh, base, rng.range(10.0, 17.5), rng.range(2.8, 4.4), false, false);
                        }
                        if rng.f32() < 0.35 {
                            let b_off = half_total + rng.range(2.2, 6.5);
                            let b_th = terrain_height_offset(track, s.s, side, b_off - half_total, false);
                            let br = rng.range(1.1, 2.5);
                            add_boulder(
                                &mut mesh,
                                s.pos + fr * (side * b_off) + Vec3::Y * (b_th + br * 0.15),
                                br,
                                br * 0.72,
                                br * 0.95,
                                rng.range(0.0, TAU),
                                [0.24, 0.34, 0.22],
                            );
                        }
                    }
                }
                i += 5;
            }
        }

        BiomeId::Neon => {
            // Glowing cyan/magenta curb light strips along road edges
            add_neon_curb_lights(&mut mesh, samples, half_w);

            // 15 overhead neon arch portals distributed across the track (skipping tunnels & gantries)
            let portal_count = 15usize;
            let mut placed = 0usize;
            let mut scan_s = 210.0f32;
            let max_s = len - 220.0;
            let ideal_step = (max_s - scan_s) / (portal_count as f32);
            while placed < portal_count && scan_s < max_s {
                let mut ps = scan_s;
                // Nudge forward if inside a tunnel or too close to a checkpoint gantry
                let mut guard = 0usize;
                while guard < 40
                    && (in_any_tunnel(ps, tunnels, 20.0)
                        || (ps - len * 0.25).abs() < 34.0
                        || (ps - len * 0.50).abs() < 34.0
                        || (ps - len * 0.75).abs() < 34.0)
                {
                    ps += 18.0;
                    guard += 1;
                }
                if ps < max_s {
                    let idx = ((ps / SAMPLE_STEP).round() as usize).min(samples.len() - 1);
                    let (na, nb) = if (placed & 1) == 0 {
                        ([0.0, 0.94, 1.0], [1.0, 0.18, 0.72])
                    } else {
                        ([1.0, 0.18, 0.72], [0.58, 0.22, 1.0])
                    };
                    add_neon_arch(&mut mesh, &samples[idx], half_w, na, nb);
                    placed += 1;
                    scan_s = (ps + 60.0).max(scan_s + ideal_step * 0.85);
                } else {
                    break;
                }
            }

            // Skyscrapers strictly cleared from road using flat_right: min offset = half_w + 4.5 + radius!
            let neons: [[f32; 3]; 4] = [
                [0.00, 0.92, 1.00],
                [1.00, 0.18, 0.74],
                [0.58, 0.26, 1.00],
                [1.00, 0.68, 0.16],
            ];
            let mut i = 6usize;
            while i < samples.len() - 6 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 22.0) {
                    let fr = flat_right_of(s);
                    let ff = flat_forward_of(s);
                    for side in [-1.0f32, 1.0f32] {
                        let w = rng.range(10.0, 20.0);
                        let d = rng.range(10.0, 20.0);
                        let radius = (w * w + d * d).sqrt() * 0.5;
                        let min_off = (half_w + 4.5 + radius).max(half_total + 1.5 + radius);
                        let off = min_off + rng.range(1.5, 18.0);
                        let h = rng.range(26.0, 92.0);
                        let base = s.pos + fr * (side * off);
                        let body = [
                            rng.range(0.05, 0.10),
                            rng.range(0.05, 0.10),
                            rng.range(0.11, 0.18),
                        ];
                        let neon = neons[(rng.next_u64() as usize) % neons.len()];
                        add_skyscraper(&mut mesh, base, fr, ff, w, d, h, body, neon, rng.f32() < 0.52);
                    }
                }
                i += 8;
            }
        }

        BiomeId::Alpine => {
            // 4-tier snow-laden evergreens
            let mut i = 6usize;
            while i < samples.len() - 6 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 18.0) {
                    let fr = flat_right_of(s);
                    for side in [-1.0f32, 1.0f32] {
                        let off = half_total + rng.range(4.0, 26.0);
                        let th = terrain_height_offset(track, s.s, side, off - half_total, false);
                        let base = s.pos + fr * (side * off) + Vec3::Y * th;
                        add_pine_tree(&mut mesh, base, rng.range(11.0, 21.0), rng.range(3.0, 4.8), true, false);
                    }
                }
                i += 6;
            }
            // Jagged snow-capped horizon peaks
            let mut i = 16usize;
            while i < samples.len() - 16 {
                let s = &samples[i];
                let fr = flat_right_of(s);
                for side in [-1.0f32, 1.0f32] {
                    if rng.f32() < 0.72 {
                        let r = rng.range(24.0, 44.0);
                        let off = half_total + r + rng.range(34.0, 68.0);
                        let h = rng.range(58.0, 128.0);
                        let base = s.pos + fr * (side * off) + Vec3::Y * 4.0;
                        // Dark rock base + bright snow summit cap
                        add_fluted_column(&mut mesh, base - Vec3::Y * 8.0, base + Vec3::Y * (h * 0.48), r, r * 0.52, 7, 0.22, [0.22, 0.26, 0.34], [0.38, 0.44, 0.52]);
                        add_cone_tier(&mut mesh, base + Vec3::Y * (h * 0.44), h * 0.56, r * 0.56, 7, 4.0, [0.78, 0.84, 0.92], [0.96, 0.98, 1.00]);
                    }
                }
                i += 22;
            }
        }

        BiomeId::Storm => {
            // Storm dead pines & tall steel utility pylons
            let mut i = 6usize;
            while i < samples.len() - 6 {
                let s = &samples[i];
                if !in_any_tunnel(s.s, tunnels, 18.0) {
                    let fr = flat_right_of(s);
                    let ff = flat_forward_of(s);
                    for side in [-1.0f32, 1.0f32] {
                        let off = half_total + rng.range(4.0, 22.0);
                        let th = terrain_height_offset(track, s.s, side, off - half_total, false);
                        let base = s.pos + fr * (side * off) + Vec3::Y * th;
                        if i % 24 == 0 && side > 0.0 {
                            add_utility_pylon(&mut mesh, base, fr, ff, rng.range(22.0, 28.0));
                        } else if rng.f32() < 0.78 {
                            add_dead_pine(&mut mesh, base, rng.range(8.5, 16.0), rng);
                        }
                    }
                }
                i += 7;
            }
        }
    }

    mesh
}

// =========================================================================
// Procedural 512x512 RGBA Asphalt + Lanes + Rumble Curbs + Shoulders Texture
// =========================================================================

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

#[inline]
fn noise01(x: u32, y: u32, seed: u32) -> f32 {
    let h = hash_u32(x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ seed);
    (h & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn generate_road_texture(track: &TrackDef, size: u32) -> Vec<u8> {
    let mut data = vec![0u8; (size * size * 4) as usize];
    let pal = &track.palette;
    let seed = (track.seed as u32).wrapping_mul(2_654_435_761);

    let lane_centers: [f32; 4] = [0.23, 0.41, 0.59, 0.77];

    for y in 0..size {
        let v = y as f32 / size as f32;
        let rumble_block = ((v * 4.0).floor() as u32) & 1;
        // 2 crisp dashes per tile along v
        let dash_v = (v * 2.0).fract();
        let in_dash = dash_v < 0.48;

        for x in 0..size {
            let u = x as f32 / size as f32;
            let fine = noise01(x, y, seed) - 0.5;
            let coarse = noise01(x / 3, y / 3, seed ^ 0xA5A5_1234) - 0.5;

            let mut rgb: [f32; 3];

            if !(0.09..=0.91).contains(&u) {
                // Gravelly outer shoulders
                let g = fine * 0.14 + coarse * 0.08;
                rgb = [pal.shoulder[0] + g, pal.shoulder[1] + g * 0.92, pal.shoulder[2] + g * 0.85];
            } else if !(0.14..=0.86).contains(&u) {
                // Rumble curbs (biome-colored alternating blocks)
                let base = if rumble_block == 0 { pal.rumble_a } else { pal.rumble_b };
                let g = fine * 0.06;
                let seam = if (v * 4.0).fract() < 0.05 || (v * 4.0).fract() > 0.95 { 0.78 } else { 1.0 };
                rgb = [
                    base[0] * seam + g,
                    base[1] * seam + g,
                    base[2] * seam + g,
                ];
            } else {
                // Asphalt roadbed with subtle aggregate grain & worn tire tracks
                let g = fine * 0.075 + coarse * 0.032;
                let mut wear = 0.0f32;
                for &lc in &lane_centers {
                    let dl = (u - (lc - 0.026)).abs();
                    let dr = (u - (lc + 0.026)).abs();
                    wear += (-((dl / 0.015).powi(2))).exp();
                    wear += (-((dr / 0.015).powi(2))).exp();
                }
                let tire_darken = 1.0 - (wear * 0.11).clamp(0.0, 0.16);
                rgb = [
                    pal.asphalt[0] * tire_darken + g,
                    pal.asphalt[1] * tire_darken + g,
                    pal.asphalt[2] * tire_darken + g,
                ];

                // Double yellow center stripe
                if (0.490..=0.497).contains(&u) || (0.503..=0.510).contains(&u) {
                    rgb = lerp_rgb(rgb, pal.lane_line, 0.92);
                }
                // Crisp white dashed 4-lane lines
                else if in_dash && ((0.315..=0.324).contains(&u) || (0.676..=0.685).contains(&u)) {
                    rgb = lerp_rgb(rgb, [0.94, 0.95, 0.97], 0.88);
                }
                // Solid crisp outer edge lines just inside curbs
                else if (0.146..=0.154).contains(&u) || (0.846..=0.854).contains(&u) {
                    rgb = lerp_rgb(rgb, [0.92, 0.93, 0.95], 0.80);
                }
            }

            let idx = ((y * size + x) * 4) as usize;
            data[idx] = to_u8(rgb[0]);
            data[idx + 1] = to_u8(rgb[1]);
            data[idx + 2] = to_u8(rgb[2]);
            data[idx + 3] = 255;
        }
    }

    data
}
