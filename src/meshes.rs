//! Procedural 3D mesh library for ROAD THRASH: WGSL.
//!
//! Coordinate convention:
//! - Forward: `-Z` (headlights, nose cowl, front wheel at negative `Z`)
//! - Up: `+Y` (ground contact at `y = 0.0` for all bikes and traffic vehicles)
//! - Right: `+X`
//! - Winding: Right-handed CCW outward-facing triangles for backface culling.
//!
//! Material / tint convention (matches `src/shaders.wgsl` `fs_inst`):
//! - `color[3] = 2.0`: solid geometry (`mat_kind = 2`).
//!   - Vertices with `max(r, g, b) >= 0.80` are multiplied by `inst.tint.rgb`.
//!   - Vertices with `max(r, g, b) <= 0.78` keep their fixed material color.
//! - `color[3] = 3.0`: emissive lights, beacons, brake bars (never tinted unless `extra.x > 0.5`).

use crate::world::{MeshData, StaticVertex};
use glam::{Mat4, Vec3};
use std::f32::consts::TAU;

// ---------------------------------------------------------------------------
// Palette constants aligned with shaders.wgsl tint threshold (0.80)
// ---------------------------------------------------------------------------

// Tintable primary body colors (max RGB >= 0.80, mat_kind = 2.0)
const TINT_BRIGHT: [f32; 4] = [1.00, 1.00, 1.00, 2.0];
const TINT_MID: [f32; 4] = [0.91, 0.91, 0.93, 2.0];
const TINT_SHADE: [f32; 4] = [0.83, 0.83, 0.86, 2.0];

// Fixed non-tintable colors (max RGB <= 0.78, mat_kind = 2.0)
const TIRE_RUBBER: [f32; 4] = [0.10, 0.10, 0.12, 2.0];
const TIRE_SIDEWALL: [f32; 4] = [0.14, 0.14, 0.17, 2.0];
const TIRE_TREAD: [f32; 4] = [0.07, 0.07, 0.09, 2.0];
const DARK_METAL: [f32; 4] = [0.17, 0.18, 0.21, 2.0];
const CHASSIS_FRAME: [f32; 4] = [0.24, 0.26, 0.30, 2.0];
const CARBON: [f32; 4] = [0.12, 0.12, 0.15, 2.0];
const SEAT_LEATHER: [f32; 4] = [0.13, 0.12, 0.13, 2.0];
const UNDERBODY: [f32; 4] = [0.08, 0.08, 0.10, 2.0];
const GRILLE_DARK: [f32; 4] = [0.08, 0.08, 0.11, 2.0];
const CHROME: [f32; 4] = [0.75, 0.77, 0.79, 2.0];
const ALLOY: [f32; 4] = [0.58, 0.61, 0.65, 2.0];
const BRAKE_DISC: [f32; 4] = [0.46, 0.48, 0.52, 2.0];
const FORK_GOLD: [f32; 4] = [0.74, 0.56, 0.20, 2.0];
const WINDSCREEN: [f32; 4] = [0.12, 0.18, 0.26, 2.0];
const GLASS_DARK: [f32; 4] = [0.09, 0.13, 0.20, 2.0];
const VISOR_DARK: [f32; 4] = [0.06, 0.08, 0.13, 2.0];
const RIDER_LEATHER: [f32; 4] = [0.14, 0.14, 0.17, 2.0];
const RIDER_ARMOR: [f32; 4] = [0.30, 0.32, 0.36, 2.0];
const RIDER_BOOT: [f32; 4] = [0.10, 0.10, 0.12, 2.0];
const LICENSE_PLATE: [f32; 4] = [0.73, 0.70, 0.58, 2.0];

// Vehicle-specific fixed colors (non-tintable)
const POLICE_BLACK: [f32; 4] = [0.10, 0.10, 0.13, 2.0];
const POLICE_WHITE: [f32; 4] = [0.77, 0.78, 0.79, 2.0];
const POLICE_BADGE: [f32; 4] = [0.76, 0.61, 0.22, 2.0];
const TRAILER_WHITE: [f32; 4] = [0.75, 0.76, 0.78, 2.0];
const TRAILER_RIB: [f32; 4] = [0.60, 0.62, 0.66, 2.0];
const TRAILER_SKIRT: [f32; 4] = [0.44, 0.46, 0.50, 2.0];
const CARGO_BOX: [f32; 4] = [0.56, 0.40, 0.24, 2.0];

// Weapon fixed colors (non-tintable)
const WOOD_BAT: [f32; 4] = [0.72, 0.50, 0.26, 2.0];
const WOOD_BAT_DARK: [f32; 4] = [0.55, 0.36, 0.18, 2.0];
const WOOD_GRIP: [f32; 4] = [0.17, 0.14, 0.12, 2.0];
const STEEL_BLADE: [f32; 4] = [0.76, 0.78, 0.79, 2.0];
const STEEL_SPINE: [f32; 4] = [0.46, 0.49, 0.54, 2.0];
const KATANA_TSUBA: [f32; 4] = [0.72, 0.56, 0.22, 2.0];
const KATANA_WRAP: [f32; 4] = [0.16, 0.12, 0.19, 2.0];
const CHAIN_LINK: [f32; 4] = [0.54, 0.60, 0.66, 2.0];

// Emissive lights (mat_kind = 3.0)
const EM_HEADLIGHT: [f32; 4] = [1.00, 0.96, 0.84, 3.0];
const EM_HEADLIGHT_COOL: [f32; 4] = [0.88, 0.95, 1.00, 3.0];
const EM_TAILLIGHT: [f32; 4] = [1.00, 0.08, 0.06, 3.0];
const EM_BRAKE: [f32; 4] = [1.00, 0.20, 0.06, 3.0];
const EM_AMBER: [f32; 4] = [1.00, 0.56, 0.08, 3.0];
const EM_COP_RED: [f32; 4] = [1.00, 0.06, 0.06, 3.0];
const EM_COP_BLUE: [f32; 4] = [0.08, 0.45, 1.00, 3.0];
const EM_COP_WHITE: [f32; 4] = [1.00, 0.98, 0.92, 3.0];
const EM_EXHAUST_GLOW: [f32; 4] = [1.00, 0.42, 0.12, 3.0];

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub struct MeshLibrary {
    pub bike_lod: MeshData,     // sleek angular sportbike + crouched rider (tinted by instance color!)
    pub bike_body: MeshData,    // hero player/close rival bike chassis + wheels + USD forks + exhausts
    pub rider_torso: MeshData,  // sculpted leather jacket + armor + helmet (aligned to bike_body seat)
    pub cop_lightbar: MeshData, // flashing red/blue lightbar unit (base at y = 0, centered on X/Z)
    pub weapon_chain: MeshData, // grip at origin, extending toward -Z
    pub weapon_bat: MeshData,   // grip at origin, extending toward -Z
    pub weapon_katana: MeshData,// grip at origin, extending toward -Z
    pub traffic_sedan: MeshData,
    pub traffic_muscle: MeshData,
    pub traffic_van: MeshData,
    pub traffic_semi: MeshData,
    pub traffic_police: MeshData,
    pub ragdoll_part: MeshData, // beveled capsule/block centered at origin
    pub unit_box: MeshData,     // [-0.5, 0.5]^3 unit cube for sparks, debris, pickups, rain, nitro
}

impl MeshLibrary {
    pub fn build() -> Self {
        Self {
            bike_lod: build_bike_lod(),
            bike_body: build_bike_body(),
            rider_torso: build_rider_torso(),
            cop_lightbar: build_cop_lightbar(),
            weapon_chain: build_weapon_chain(),
            weapon_bat: build_weapon_bat(),
            weapon_katana: build_weapon_katana(),
            traffic_sedan: build_traffic_sedan(),
            traffic_muscle: build_traffic_muscle(),
            traffic_van: build_traffic_van(),
            traffic_semi: build_traffic_semi(),
            traffic_police: build_traffic_police(),
            ragdoll_part: build_ragdoll_part(),
            unit_box: build_unit_box(),
        }
    }
}

// ---------------------------------------------------------------------------
// Mesh Builder with guaranteed outward CCW winding
// ---------------------------------------------------------------------------

struct MeshBuilder {
    vertices: Vec<StaticVertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    fn finish(self) -> MeshData {
        MeshData {
            vertices: self.vertices,
            indices: self.indices,
        }
    }

    #[inline]
    fn push_vert(&mut self, pos: Vec3, normal: Vec3, uv: [f32; 2], color: [f32; 4]) -> u32 {
        let idx = self.vertices.len() as u32;
        self.vertices.push(StaticVertex {
            pos: [pos.x, pos.y, pos.z],
            normal: [normal.x, normal.y, normal.z],
            uv,
            color,
        });
        idx
    }

    /// Adds a flat-shaded triangle whose CCW winding is guaranteed to align with `out_hint`.
    fn tri_out(&mut self, a: Vec3, b: Vec3, c: Vec3, out_hint: Vec3, color: [f32; 4]) {
        let mut n = (b - a).cross(c - a);
        let len = n.length();
        if len < 1e-6 {
            return;
        }
        n /= len;
        let (p1, p2, normal) = if n.dot(out_hint) >= 0.0 {
            (b, c, n)
        } else {
            (c, b, -n)
        };
        let i0 = self.push_vert(a, normal, [0.0, 0.0], color);
        let i1 = self.push_vert(p1, normal, [1.0, 0.0], color);
        let i2 = self.push_vert(p2, normal, [0.5, 1.0], color);
        self.indices.extend_from_slice(&[i0, i1, i2]);
    }

    /// Adds a flat-shaded quad `(a, b, c, d)` oriented so its normal aligns with `out_hint`.
    fn quad_out(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, out_hint: Vec3, color: [f32; 4]) {
        let mut n = (b - a).cross(c - a);
        if n.length_squared() < 1e-10 {
            n = (c - a).cross(d - a);
        }
        let len = n.length();
        if len < 1e-6 {
            return;
        }
        n /= len;
        let (v0, v1, v2, v3, normal) = if n.dot(out_hint) >= 0.0 {
            (a, b, c, d, n)
        } else {
            (a, d, c, b, -n)
        };
        let i0 = self.push_vert(v0, normal, [0.0, 0.0], color);
        let i1 = self.push_vert(v1, normal, [1.0, 0.0], color);
        let i2 = self.push_vert(v2, normal, [1.0, 1.0], color);
        let i3 = self.push_vert(v3, normal, [0.0, 1.0], color);
        self.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
    }

    /// Adds a smooth-shaded quad with explicit per-vertex normals, enforcing CCW relative to average normal.
    fn quad_smooth(
        &mut self,
        a: (Vec3, Vec3),
        b: (Vec3, Vec3),
        c: (Vec3, Vec3),
        d: (Vec3, Vec3),
        color: [f32; 4],
    ) {
        let avg_n = (a.1 + b.1 + c.1 + d.1).normalize_or_zero();
        let face_n = (b.0 - a.0).cross(c.0 - a.0);
        let (v0, v1, v2, v3) = if face_n.dot(avg_n) >= 0.0 {
            (a, b, c, d)
        } else {
            (a, d, c, b)
        };
        let i0 = self.push_vert(v0.0, v0.1.normalize_or_zero(), [0.0, 0.0], color);
        let i1 = self.push_vert(v1.0, v1.1.normalize_or_zero(), [1.0, 0.0], color);
        let i2 = self.push_vert(v2.0, v2.1.normalize_or_zero(), [1.0, 1.0], color);
        let i3 = self.push_vert(v3.0, v3.1.normalize_or_zero(), [0.0, 1.0], color);
        self.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
    }

    /// Axis-aligned box defined by `min` and `max` corners.
    fn box_mm(&mut self, min: Vec3, max: Vec3, color: [f32; 4]) {
        self.box_mm_faces(min, max, color, color, color, color, color, color);
    }

    /// Axis-aligned box centered at `center` with full `size`.
    fn box_cs(&mut self, center: Vec3, size: Vec3, color: [f32; 4]) {
        let h = size * 0.5;
        self.box_mm(center - h, center + h, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn box_mm_faces(
        &mut self,
        min: Vec3,
        max: Vec3,
        c_pos_x: [f32; 4],
        c_neg_x: [f32; 4],
        c_pos_y: [f32; 4],
        c_neg_y: [f32; 4],
        c_pos_z: [f32; 4],
        c_neg_z: [f32; 4],
    ) {
        let p000 = Vec3::new(min.x, min.y, min.z);
        let p100 = Vec3::new(max.x, min.y, min.z);
        let p110 = Vec3::new(max.x, max.y, min.z);
        let p010 = Vec3::new(min.x, max.y, min.z);
        let p001 = Vec3::new(min.x, min.y, max.z);
        let p101 = Vec3::new(max.x, min.y, max.z);
        let p111 = Vec3::new(max.x, max.y, max.z);
        let p011 = Vec3::new(min.x, max.y, max.z);

        self.quad_out(p101, p100, p110, p111, Vec3::X, c_pos_x);
        self.quad_out(p000, p001, p011, p010, Vec3::NEG_X, c_neg_x);
        self.quad_out(p011, p111, p110, p010, Vec3::Y, c_pos_y);
        self.quad_out(p000, p100, p101, p001, Vec3::NEG_Y, c_neg_y);
        self.quad_out(p001, p101, p111, p011, Vec3::Z, c_pos_z);
        self.quad_out(p100, p000, p010, p110, Vec3::NEG_Z, c_neg_z);
    }

    /// Arbitrary transformed box using `Mat4`.
    fn box_xform(&mut self, mat: Mat4, size: Vec3, color: [f32; 4]) {
        let h = size * 0.5;
        let corners = [
            Vec3::new(-h.x, -h.y, -h.z),
            Vec3::new(h.x, -h.y, -h.z),
            Vec3::new(h.x, h.y, -h.z),
            Vec3::new(-h.x, h.y, -h.z),
            Vec3::new(-h.x, -h.y, h.z),
            Vec3::new(h.x, -h.y, h.z),
            Vec3::new(h.x, h.y, h.z),
            Vec3::new(-h.x, h.y, h.z),
        ]
        .map(|p| mat.transform_point3(p));
        let xf_dir = |v: Vec3| mat.transform_vector3(v).normalize_or_zero();

        self.quad_out(corners[5], corners[1], corners[2], corners[6], xf_dir(Vec3::X), color);
        self.quad_out(corners[0], corners[4], corners[7], corners[3], xf_dir(Vec3::NEG_X), color);
        self.quad_out(corners[7], corners[6], corners[2], corners[3], xf_dir(Vec3::Y), color);
        self.quad_out(corners[0], corners[1], corners[5], corners[4], xf_dir(Vec3::NEG_Y), color);
        self.quad_out(corners[4], corners[5], corners[6], corners[7], xf_dir(Vec3::Z), color);
        self.quad_out(corners[1], corners[0], corners[3], corners[2], xf_dir(Vec3::NEG_Z), color);
    }

    /// Symmetric extruded profile along `X` from `x_min` to `x_max` using a CCW polygon in the `(z, y)` plane.
    /// Automatically computes centroid for outward winding on every side face and end cap.
    fn extrude_zy(&mut self, profile_zy: &[(f32, f32)], x_min: f32, x_max: f32, color: [f32; 4]) {
        self.extrude_zy_colored(profile_zy, x_min, x_max, color, color, color);
    }

    fn extrude_zy_colored(
        &mut self,
        profile_zy: &[(f32, f32)],
        x_min: f32,
        x_max: f32,
        side_color: [f32; 4],
        left_color: [f32; 4],
        right_color: [f32; 4],
    ) {
        let n = profile_zy.len();
        if n < 3 {
            return;
        }
        let mut cz = 0.0;
        let mut cy = 0.0;
        for &(z, y) in profile_zy {
            cz += z;
            cy += y;
        }
        cz /= n as f32;
        cy /= n as f32;
        let x_mid = 0.5 * (x_min + x_max);
        let center = Vec3::new(x_mid, cy, cz);

        // Perimeter faces
        for i in 0..n {
            let (z0, y0) = profile_zy[i];
            let (z1, y1) = profile_zy[(i + 1) % n];
            let l0 = Vec3::new(x_min, y0, z0);
            let l1 = Vec3::new(x_min, y1, z1);
            let r1 = Vec3::new(x_max, y1, z1);
            let r0 = Vec3::new(x_max, y0, z0);
            let mid = (l0 + l1 + r1 + r0) * 0.25;
            let out = Vec3::new(0.0, mid.y - center.y, mid.z - center.z);
            self.quad_out(l0, r0, r1, l1, out, side_color);
        }

        // End caps (fan from centroid)
        let lc = Vec3::new(x_min, cy, cz);
        let rc = Vec3::new(x_max, cy, cz);
        for i in 0..n {
            let (z0, y0) = profile_zy[i];
            let (z1, y1) = profile_zy[(i + 1) % n];
            self.tri_out(lc, Vec3::new(x_min, y0, z0), Vec3::new(x_min, y1, z1), Vec3::NEG_X, left_color);
            self.tri_out(rc, Vec3::new(x_max, y0, z0), Vec3::new(x_max, y1, z1), Vec3::X, right_color);
        }
    }

    /// Mirrored pair helper: calls closure with `sign = -1.0` and `sign = +1.0`.
    fn mirror_x(&mut self, mut f: impl FnMut(&mut Self, f32)) {
        f(self, -1.0);
        f(self, 1.0);
    }

    /// Connects two closed cross-section rings of equal length (`r0`, `r1`) with outward-facing quads.
    /// `cap0` / `cap1` optionally close the ends.
    fn loft_rings(
        &mut self,
        r0: &[Vec3],
        r1: &[Vec3],
        color: [f32; 4],
        cap0: bool,
        cap1: bool,
        smooth: bool,
    ) {
        let n = r0.len();
        assert_eq!(n, r1.len());
        let c0: Vec3 = r0.iter().copied().sum::<Vec3>() / n as f32;
        let c1: Vec3 = r1.iter().copied().sum::<Vec3>() / n as f32;
        let axis_dir = (c1 - c0).normalize_or_zero();

        for i in 0..n {
            let j = (i + 1) % n;
            let a0 = r0[i];
            let b0 = r0[j];
            let b1 = r1[j];
            let a1 = r1[i];
            let mid = (a0 + b0 + b1 + a1) * 0.25;
            let mid_c = 0.5 * (c0 + c1);
            let out = mid - mid_c;
            if smooth {
                let na0 = (a0 - c0).normalize_or_zero();
                let nb0 = (b0 - c0).normalize_or_zero();
                let nb1 = (b1 - c1).normalize_or_zero();
                let na1 = (a1 - c1).normalize_or_zero();
                self.quad_smooth((a0, na0), (b0, nb0), (b1, nb1), (a1, na1), color);
            } else {
                self.quad_out(a0, b0, b1, a1, out, color);
            }
        }
        if cap0 {
            let out = if axis_dir.length_squared() > 0.01 { -axis_dir } else { Vec3::NEG_Z };
            for i in 0..n {
                let j = (i + 1) % n;
                self.tri_out(c0, r0[i], r0[j], out, color);
            }
        }
        if cap1 {
            let out = if axis_dir.length_squared() > 0.01 { axis_dir } else { Vec3::Z };
            for i in 0..n {
                let j = (i + 1) % n;
                self.tri_out(c1, r1[i], r1[j], out, color);
            }
        }
    }

    /// Generates an arbitrary cylinder/frustum between `p0` and `p1` with radii `rad0` and `rad1`.
    fn cylinder_between(
        &mut self,
        p0: Vec3,
        p1: Vec3,
        rad0: f32,
        rad1: f32,
        segs: usize,
        color: [f32; 4],
        cap0: bool,
        cap1: bool,
    ) {
        let dir = p1 - p0;
        if dir.length_squared() < 1e-8 {
            return;
        }
        let fwd = dir.normalize();
        let ref_up = if fwd.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let right = fwd.cross(ref_up).normalize();
        let up = right.cross(fwd).normalize();

        let mut r0 = Vec::with_capacity(segs);
        let mut r1 = Vec::with_capacity(segs);
        for i in 0..segs {
            let ang = (i as f32 / segs as f32) * TAU;
            let radial = right * ang.cos() + up * ang.sin();
            r0.push(p0 + radial * rad0);
            r1.push(p1 + radial * rad1);
        }
        self.loft_rings(&r0, &r1, color, cap0, cap1, true);
    }

    /// Generates a box-like beam running from `p0` to `p1` with rectangular cross-section `(width, height)`.
    fn beam_between(&mut self, p0: Vec3, p1: Vec3, width: f32, height: f32, color: [f32; 4]) {
        let dir = p1 - p0;
        let len = dir.length();
        if len < 1e-5 {
            return;
        }
        let fwd = dir / len;
        let ref_up = if fwd.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let right = fwd.cross(ref_up).normalize();
        let up = right.cross(fwd).normalize();
        let mid = (p0 + p1) * 0.5;
        let mat = Mat4::from_cols(
            right.extend(0.0),
            up.extend(0.0),
            fwd.extend(0.0),
            mid.extend(1.0),
        );
        self.box_xform(mat, Vec3::new(width, height, len), color);
    }

    /// Smooth ellipsoid centered at `center` with per-axis `radii`.
    fn ellipsoid(
        &mut self,
        center: Vec3,
        radii: Vec3,
        stacks: usize,
        slices: usize,
        color: [f32; 4],
    ) {
        let inv_r2 = Vec3::new(1.0 / (radii.x * radii.x), 1.0 / (radii.y * radii.y), 1.0 / (radii.z * radii.z));
        let pt = |phi: f32, theta: f32| -> (Vec3, Vec3) {
            let sp = phi.sin();
            let cp = phi.cos();
            let st = theta.sin();
            let ct = theta.cos();
            let unit = Vec3::new(sp * ct, cp, sp * st);
            let local = unit * radii;
            let n = (local * inv_r2).normalize_or_zero();
            (center + local, n)
        };

        for st in 0..stacks {
            let phi0 = (st as f32 / stacks as f32) * std::f32::consts::PI;
            let phi1 = ((st + 1) as f32 / stacks as f32) * std::f32::consts::PI;
            for sl in 0..slices {
                let t0 = (sl as f32 / slices as f32) * TAU;
                let t1 = ((sl + 1) as f32 / slices as f32) * TAU;
                let a = pt(phi0, t0);
                let b = pt(phi1, t0);
                let c = pt(phi1, t1);
                let d = pt(phi0, t1);
                if st == 0 {
                    let avg = (a.1 + b.1 + c.1).normalize_or_zero();
                    self.tri_out(a.0, b.0, c.0, avg, color);
                } else if st == stacks - 1 {
                    let avg = (a.1 + b.1 + d.1).normalize_or_zero();
                    self.tri_out(a.0, b.0, d.0, avg, color);
                } else {
                    self.quad_smooth(a, b, c, d, color);
                }
            }
        }
    }

    /// Detailed vehicle wheel oriented with axle along `X` (tire tread faces outward radially in `Y-Z`).
    #[allow(clippy::too_many_arguments)]
    fn wheel_x(
        &mut self,
        center: Vec3,
        outer_r: f32,
        rim_r: f32,
        width: f32,
        segs: usize,
        tire_col: [f32; 4],
        side_col: [f32; 4],
        rim_col: [f32; 4],
        spokes: usize,
    ) {
        let hw = width * 0.5;
        let tread_hw = width * 0.40;
        let x_l = center.x - hw;
        let x_r = center.x + hw;
        let x_tl = center.x - tread_hw;
        let x_tr = center.x + tread_hw;
        let r_shoulder = outer_r * 0.94;
        let r_hub = rim_r * 0.34;

        let ring = |x: f32, r: f32| -> Vec<Vec3> {
            (0..segs)
                .map(|i| {
                    let a = (i as f32 / segs as f32) * TAU;
                    Vec3::new(x, center.y + a.sin() * r, center.z + a.cos() * r)
                })
                .collect()
        };

        let tread_l = ring(x_tl, outer_r);
        let tread_r = ring(x_tr, outer_r);
        let sh_l = ring(x_l, r_shoulder);
        let sh_r = ring(x_r, r_shoulder);
        let rim_ring_l = ring(x_l * 0.998 + center.x * 0.002, rim_r);
        let rim_ring_r = ring(x_r * 0.998 + center.x * 0.002, rim_r);
        let in_l = ring(x_l + width * 0.08, rim_r * 0.86);
        let in_r = ring(x_r - width * 0.08, rim_r * 0.86);

        // Tread and beveled tire shoulders
        self.loft_rings(&tread_l, &tread_r, tire_col, false, false, true);
        self.loft_rings(&sh_l, &tread_l, TIRE_TREAD, false, false, true);
        self.loft_rings(&tread_r, &sh_r, TIRE_TREAD, false, false, true);

        // Sidewalls + rim lip rings
        for i in 0..segs {
            let j = (i + 1) % segs;
            self.quad_out(sh_l[i], rim_ring_l[i], rim_ring_l[j], sh_l[j], Vec3::NEG_X, side_col);
            self.quad_out(sh_r[i], sh_r[j], rim_ring_r[j], rim_ring_r[i], Vec3::X, side_col);
            self.quad_out(rim_ring_l[i], in_l[i], in_l[j], rim_ring_l[j], Vec3::NEG_X, rim_col);
            self.quad_out(rim_ring_r[i], rim_ring_r[j], in_r[j], in_r[i], Vec3::X, rim_col);
        }

        // Recessed inner rim barrel backdrop
        let cap_l = Vec3::new(x_l + width * 0.10, center.y, center.z);
        let cap_r = Vec3::new(x_r - width * 0.10, center.y, center.z);
        for i in 0..segs {
            let j = (i + 1) % segs;
            self.tri_out(cap_l, in_l[i], in_l[j], Vec3::NEG_X, DARK_METAL);
            self.tri_out(cap_r, in_r[i], in_r[j], Vec3::X, DARK_METAL);
        }

        // Center hub & spokes on both faces
        let hub_w = width * 0.90;
        self.cylinder_between(
            Vec3::new(center.x - hub_w * 0.5, center.y, center.z),
            Vec3::new(center.x + hub_w * 0.5, center.y, center.z),
            r_hub,
            r_hub,
            8,
            rim_col,
            true,
            true,
        );

        if spokes > 0 {
            let spoke_w = (rim_r * 0.18).max(0.028);
            let spoke_t = (width * 0.11).max(0.018);
            for s in 0..spokes {
                let a = (s as f32 / spokes as f32) * TAU;
                let dir = Vec3::new(0.0, a.sin(), a.cos());
                for &sx in &[-1.0f32, 1.0f32] {
                    let x = center.x + sx * (hw - spoke_t * 0.8);
                    let p0 = Vec3::new(x, center.y, center.z) + dir * (r_hub * 0.72);
                    let p1 = Vec3::new(x, center.y, center.z) + dir * (rim_r * 0.90);
                    self.beam_between(p0, p1, spoke_t, spoke_w, rim_col);
                }
            }
        }
    }

    /// Flat disc rotor (brake disc or sprocket) oriented in the `Y-Z` plane.
    fn disc_x(&mut self, center: Vec3, radius: f32, thickness: f32, segs: usize, color: [f32; 4]) {
        self.cylinder_between(
            Vec3::new(center.x - thickness * 0.5, center.y, center.z),
            Vec3::new(center.x + thickness * 0.5, center.y, center.z),
            radius,
            radius,
            segs,
            color,
            true,
            true,
        );
    }

    /// Multi-segment lofted vehicle body hull along `Z` using symmetric `(half_width, y)` slices.
    /// `sections`: slice of `(z, bottom_y, mid_y, top_y, bottom_hw, mid_hw, top_hw)`.
    fn loft_hull_z(
        &mut self,
        sections: &[(f32, f32, f32, f32, f32, f32, f32)],
        color: [f32; 4],
        smooth: bool,
    ) {
        let rings: Vec<Vec<Vec3>> = sections
            .iter()
            .map(|&(z, by, my, ty, bhw, mhw, thw)| {
                // 6-point symmetric hexagonal ring around Z axis
                vec![
                    Vec3::new(thw, ty, z),
                    Vec3::new(mhw, my, z),
                    Vec3::new(bhw, by, z),
                    Vec3::new(-bhw, by, z),
                    Vec3::new(-mhw, my, z),
                    Vec3::new(-thw, ty, z),
                ]
            })
            .collect();
        for w in 0..(rings.len() - 1) {
            self.loft_rings(
                &rings[w],
                &rings[w + 1],
                color,
                w == 0,
                w == rings.len() - 2,
                smooth,
            );
        }
    }

    /// Tapered symmetric fairing wing / panel mirrored in `X`.
    fn aero_wing_pair(
        &mut self,
        inner_z_front: f32,
        inner_z_back: f32,
        inner_x: f32,
        inner_y: f32,
        outer_x: f32,
        outer_y: f32,
        sweep_z: f32,
        thick: f32,
        color: [f32; 4],
    ) {
        self.mirror_x(|b, s| {
            let p0 = Vec3::new(s * inner_x, inner_y, inner_z_front);
            let p1 = Vec3::new(s * inner_x, inner_y, inner_z_back);
            let p2 = Vec3::new(s * outer_x, outer_y, inner_z_back + sweep_z);
            let p3 = Vec3::new(s * outer_x, outer_y, inner_z_front + sweep_z + 0.04);
            let up = Vec3::new(0.0, thick * 0.5, 0.0);
            let dn = -up;
            b.quad_out(p0 + up, p1 + up, p2 + up, p3 + up, Vec3::Y, color);
            b.quad_out(p0 + dn, p3 + dn, p2 + dn, p1 + dn, Vec3::NEG_Y, color);
            b.quad_out(p0 + up, p3 + up, p3 + dn, p0 + dn, Vec3::NEG_Z, color);
            b.quad_out(p1 + up, p1 + dn, p2 + dn, p2 + up, Vec3::Z, color);
            b.quad_out(p3 + up, p2 + up, p2 + dn, p3 + dn, Vec3::new(s, 0.0, 0.0), color);
            b.quad_out(p0 + up, p0 + dn, p1 + dn, p1 + up, Vec3::new(-s, 0.0, 0.0), color);
        });
    }

    /// Curved arc helper used by fenders.
    fn fender_arc_x(
        &mut self,
        center: Vec3,
        radius: f32,
        width: f32,
        ang_start: f32,
        ang_end: f32,
        segs: usize,
        thickness: f32,
        color: [f32; 4],
    ) {
        let hw = width * 0.5;
        let r_out = radius;
        let r_in = (radius - thickness).max(0.05);
        for i in 0..segs {
            let t0 = i as f32 / segs as f32;
            let t1 = (i + 1) as f32 / segs as f32;
            let a0 = ang_start + (ang_end - ang_start) * t0;
            let a1 = ang_start + (ang_end - ang_start) * t1;
            let d0 = Vec3::new(0.0, a0.sin(), a0.cos());
            let d1 = Vec3::new(0.0, a1.sin(), a1.cos());

            let ol0 = center + d0 * r_out + Vec3::new(-hw, 0.0, 0.0);
            let or0 = center + d0 * r_out + Vec3::new(hw, 0.0, 0.0);
            let ol1 = center + d1 * r_out + Vec3::new(-hw, 0.0, 0.0);
            let or1 = center + d1 * r_out + Vec3::new(hw, 0.0, 0.0);

            let il0 = center + d0 * r_in + Vec3::new(-hw, 0.0, 0.0);
            let ir0 = center + d0 * r_in + Vec3::new(hw, 0.0, 0.0);
            let il1 = center + d1 * r_in + Vec3::new(-hw, 0.0, 0.0);
            let ir1 = center + d1 * r_in + Vec3::new(hw, 0.0, 0.0);

            let mid_d = (d0 + d1).normalize_or_zero();
            self.quad_out(ol0, or0, or1, ol1, mid_d, color);
            self.quad_out(il0, il1, ir1, ir0, -mid_d, DARK_METAL);
            self.quad_out(ol0, ol1, il1, il0, Vec3::NEG_X, color);
            self.quad_out(or0, ir0, ir1, or1, Vec3::X, color);
            if i == 0 {
                let end_out = Vec3::new(0.0, -d0.z, d0.y);
                let out = if end_out.dot(d0 - d1) >= 0.0 { end_out } else { -end_out };
                self.quad_out(ol0, il0, ir0, or0, out, color);
            }
            if i == segs - 1 {
                let end_out = Vec3::new(0.0, -d1.z, d1.y);
                let out = if end_out.dot(d1 - d0) >= 0.0 { end_out } else { -end_out };
                self.quad_out(ol1, or1, ir1, il1, out, color);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Superbike shared chassis builder (LOD & Hero share identical wheelbase!)
// ---------------------------------------------------------------------------

fn build_superbike_chassis(b: &mut MeshBuilder, detailed: bool) {
    let front_c = Vec3::new(0.0, 0.32, -0.74);
    let rear_c = Vec3::new(0.0, 0.33, 0.72);
    let w_segs = if detailed { 20 } else { 14 };
    let spokes = if detailed { 5 } else { 4 };

    // Front & rear tires (touching y = 0.00!)
    b.wheel_x(front_c, 0.32, 0.21, 0.13, w_segs, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, spokes);
    b.wheel_x(rear_c, 0.33, 0.22, 0.19, w_segs, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, spokes);

    // Brake rotors & rear sprocket
    let d_segs = if detailed { 14 } else { 10 };
    b.mirror_x(|b, s| {
        b.disc_x(Vec3::new(s * 0.075, front_c.y, front_c.z), 0.165, 0.012, d_segs, BRAKE_DISC);
        if detailed {
            // Radial brake caliper
            b.box_cs(Vec3::new(s * 0.082, front_c.y + 0.08, front_c.z + 0.13), Vec3::new(0.032, 0.075, 0.055), FORK_GOLD);
        }
    });
    b.disc_x(Vec3::new(0.105, rear_c.y, rear_c.z), 0.135, 0.012, d_segs, BRAKE_DISC);
    b.disc_x(Vec3::new(-0.108, rear_c.y, rear_c.z), 0.155, 0.014, d_segs, DARK_METAL); // sprocket

    // Inverted USD gold forks + lower fork feet + triple clamps
    b.mirror_x(|b, s| {
        let fx = s * 0.108;
        let axle = Vec3::new(fx, front_c.y, front_c.z);
        let mid = Vec3::new(fx, 0.56, -0.60);
        let top = Vec3::new(fx, 0.81, -0.45);
        b.cylinder_between(axle, mid, 0.022, 0.024, 8, CHROME, true, false);
        b.cylinder_between(mid, top, 0.032, 0.032, 8, FORK_GOLD, true, true);
        if detailed {
            b.box_cs(axle + Vec3::new(0.0, 0.01, 0.01), Vec3::new(0.042, 0.058, 0.058), DARK_METAL);
        }
    });
    // Upper & lower triple clamps
    b.beam_between(Vec3::new(-0.125, 0.79, -0.46), Vec3::new(0.125, 0.79, -0.46), 0.055, 0.032, DARK_METAL);
    b.beam_between(Vec3::new(-0.125, 0.65, -0.54), Vec3::new(0.125, 0.65, -0.54), 0.052, 0.030, DARK_METAL);

    // Front fender (hugger over front wheel)
    b.fender_arc_x(front_c, 0.345, 0.155, 1.05, 2.38, if detailed { 8 } else { 5 }, 0.024, TINT_BRIGHT);

    // Swingarm + monoshock + chain guard
    b.mirror_x(|b, s| {
        b.beam_between(
            Vec3::new(s * 0.118, 0.39, 0.16),
            Vec3::new(s * 0.116, rear_c.y, rear_c.z),
            0.038,
            0.072,
            ALLOY,
        );
    });
    b.cylinder_between(Vec3::new(0.0, 0.42, 0.33), Vec3::new(0.0, 0.64, 0.24), 0.036, 0.036, 6, FORK_GOLD, true, true);
    if detailed {
        // Rear hugger fender + drive chain run
        b.fender_arc_x(rear_c, 0.355, 0.20, 1.35, 2.55, 6, 0.022, CARBON);
        b.beam_between(Vec3::new(-0.106, 0.42, 0.16), Vec3::new(-0.106, rear_c.y + 0.13, rear_c.z), 0.020, 0.026, DARK_METAL);
        b.beam_between(Vec3::new(-0.106, 0.28, 0.16), Vec3::new(-0.106, rear_c.y - 0.13, rear_c.z), 0.020, 0.022, DARK_METAL);
    }

    // Engine core, radiator, twin-spar aluminum frame
    b.box_cs(Vec3::new(0.0, 0.42, -0.06), Vec3::new(0.30, 0.34, 0.46), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 0.43, -0.34), Vec3::new(0.28, 0.28, 0.06), GRILLE_DARK); // radiator
    b.mirror_x(|b, s| {
        b.beam_between(
            Vec3::new(s * 0.145, 0.72, -0.36),
            Vec3::new(s * 0.145, 0.40, 0.18),
            0.034,
            0.068,
            CHASSIS_FRAME,
        );
        if detailed {
            // Engine clutch / stator side covers
            b.disc_x(Vec3::new(s * 0.162, 0.36, 0.02), 0.095, 0.032, 10, CHROME);
            // Rider footpegs / rearsets
            b.beam_between(
                Vec3::new(s * 0.14, 0.38, 0.26),
                Vec3::new(s * 0.25, 0.37, 0.26),
                0.020,
                0.020,
                ALLOY,
            );
        }
    });

    // Lower carbon belly pan
    b.extrude_zy(
        &[
            (-0.48, 0.20),
            (0.22, 0.18),
            (0.34, 0.28),
            (-0.36, 0.34),
        ],
        -0.155,
        0.155,
        CARBON,
    );

    // Sculpted side fairings (primary tint color!) + dark ram-air side vents
    let fairing_prof = [
        (-0.88, 0.56),
        (-0.62, 0.36),
        (-0.28, 0.22),
        (0.18, 0.24),
        (0.16, 0.54),
        (-0.08, 0.72),
        (-0.44, 0.80),
        (-0.76, 0.70),
    ];
    b.mirror_x(|b, s| {
        let x0 = if s < 0.0 { -0.225 } else { 0.145 };
        let x1 = if s < 0.0 { -0.145 } else { 0.225 };
        b.extrude_zy(&fairing_prof, x0, x1, TINT_BRIGHT);
        // Side aero gill vent inset
        b.box_cs(Vec3::new(s * 0.222, 0.52, -0.24), Vec3::new(0.024, 0.12, 0.26), CARBON);
    });

    // MotoGP aero winglets on upper nose sides
    b.aero_wing_pair(-0.72, -0.50, 0.19, 0.63, 0.33, 0.60, 0.09, 0.022, CARBON);
    b.aero_wing_pair(-0.68, -0.53, 0.21, 0.65, 0.30, 0.62, 0.07, 0.016, TINT_MID);

    // Aggressive sharp angular nose cowl (forward to -0.96)
    b.loft_hull_z(
        &[
            (-0.96, 0.56, 0.62, 0.66, 0.06, 0.11, 0.05),
            (-0.78, 0.48, 0.64, 0.79, 0.15, 0.22, 0.13),
            (-0.48, 0.46, 0.69, 0.85, 0.19, 0.25, 0.17),
            (-0.32, 0.54, 0.72, 0.84, 0.18, 0.21, 0.15),
        ],
        TINT_BRIGHT,
        false,
    );
    // Recessed ram-air intake mouth
    b.box_cs(Vec3::new(0.0, 0.60, -0.945), Vec3::new(0.11, 0.065, 0.045), GRILLE_DARK);

    // Twin glowing angular LED headlights + DRL brows
    let hl_col = if detailed { EM_HEADLIGHT_COOL } else { EM_HEADLIGHT };
    b.mirror_x(|b, s| {
        b.box_xform(
            Mat4::from_translation(Vec3::new(s * 0.115, 0.665, -0.84))
                * Mat4::from_rotation_y(s * -0.45)
                * Mat4::from_rotation_z(s * 0.18),
            Vec3::new(0.125, 0.042, 0.040),
            hl_col,
        );
        if detailed {
            b.box_xform(
                Mat4::from_translation(Vec3::new(s * 0.135, 0.695, -0.82))
                    * Mat4::from_rotation_y(s * -0.45)
                    * Mat4::from_rotation_z(s * 0.26),
                Vec3::new(0.115, 0.016, 0.032),
                EM_AMBER,
            );
        }
    });

    // Tinted double-bubble racing windscreen
    b.loft_hull_z(
        &[
            (-0.74, 0.76, 0.79, 0.82, 0.11, 0.12, 0.08),
            (-0.56, 0.82, 0.90, 0.97, 0.15, 0.15, 0.10),
            (-0.37, 0.86, 0.98, 1.07, 0.14, 0.13, 0.08),
        ],
        WINDSCREEN,
        true,
    );

    // Sculpted high-shoulder fuel tank
    b.loft_hull_z(
        &[
            (-0.34, 0.66, 0.78, 0.86, 0.15, 0.19, 0.13),
            (-0.14, 0.64, 0.81, 0.94, 0.17, 0.225, 0.14),
            (0.06, 0.65, 0.78, 0.88, 0.15, 0.19, 0.12),
            (0.18, 0.66, 0.73, 0.78, 0.13, 0.15, 0.10),
        ],
        TINT_MID,
        true,
    );
    // Tank top fuel cap + knee grip pads
    b.disc_x(Vec3::new(0.0, 0.94, -0.14), 0.045, 0.018, 8, ALLOY);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.185, 0.75, 0.02), Vec3::new(0.032, 0.095, 0.22), SEAT_LEATHER);
    });

    // Stepped racing saddle
    b.loft_hull_z(
        &[
            (0.12, 0.68, 0.72, 0.76, 0.13, 0.145, 0.12),
            (0.38, 0.68, 0.72, 0.77, 0.14, 0.155, 0.13),
            (0.50, 0.74, 0.78, 0.83, 0.13, 0.14, 0.11),
        ],
        SEAT_LEATHER,
        false,
    );

    // Upswept razor-sharp supersport tail section + split rear winglets
    b.loft_hull_z(
        &[
            (0.42, 0.68, 0.77, 0.85, 0.14, 0.18, 0.14),
            (0.66, 0.75, 0.85, 0.94, 0.12, 0.16, 0.12),
            (0.92, 0.85, 0.93, 0.99, 0.09, 0.12, 0.08),
            (1.06, 0.92, 0.96, 1.00, 0.05, 0.07, 0.04),
        ],
        TINT_BRIGHT,
        false,
    );
    b.aero_wing_pair(0.74, 0.94, 0.08, 0.94, 0.17, 0.97, 0.06, 0.018, TINT_SHADE);

    // Integrated glowing taillight / brake bar
    b.mirror_x(|b, s| {
        b.box_xform(
            Mat4::from_translation(Vec3::new(s * 0.062, 0.935, 0.995))
                * Mat4::from_rotation_z(s * -0.25),
            Vec3::new(0.085, 0.032, 0.055),
            EM_TAILLIGHT,
        );
    });
    b.box_cs(Vec3::new(0.0, 0.955, 1.045), Vec3::new(0.095, 0.022, 0.035), EM_BRAKE);

    // Tail tidy bracket + plate + amber rear indicators
    b.beam_between(Vec3::new(0.0, 0.85, 0.84), Vec3::new(0.0, 0.72, 0.98), 0.04, 0.03, DARK_METAL);
    b.box_xform(
        Mat4::from_translation(Vec3::new(0.0, 0.70, 1.01)) * Mat4::from_rotation_x(-0.35),
        Vec3::new(0.16, 0.11, 0.018),
        LICENSE_PLATE,
    );
    if detailed {
        b.mirror_x(|b, s| {
            b.box_cs(Vec3::new(s * 0.11, 0.75, 0.96), Vec3::new(0.042, 0.022, 0.028), EM_AMBER);
        });
    }

    // Twin angled exhaust header pipes + megaphone cans
    b.mirror_x(|b, s| {
        let header_0 = Vec3::new(s * 0.10, 0.25, -0.22);
        let header_1 = Vec3::new(s * 0.18, 0.28, 0.34);
        let can_1 = Vec3::new(s * 0.215, 0.56, 0.88);
        let tip = Vec3::new(s * 0.22, 0.59, 0.94);

        b.cylinder_between(header_0, header_1, 0.026, 0.030, 6, ALLOY, false, true);
        b.cylinder_between(header_1, can_1, 0.046, 0.062, if detailed { 10 } else { 8 }, CHROME, true, false);
        b.cylinder_between(can_1, tip, 0.062, 0.048, if detailed { 10 } else { 8 }, CARBON, false, true);
        if detailed {
            // Warm glowing exhaust core + heat shield
            b.cylinder_between(
                Vec3::new(s * 0.218, 0.578, 0.915),
                Vec3::new(s * 0.221, 0.592, 0.944),
                0.028,
                0.028,
                8,
                EM_EXHAUST_GLOW,
                false,
                true,
            );
            b.box_xform(
                Mat4::from_translation(Vec3::new(s * 0.245, 0.38, 0.52)) * Mat4::from_rotation_x(-0.48),
                Vec3::new(0.018, 0.055, 0.24),
                DARK_METAL,
            );
        }
    });

    // Clip-on handlebars, grips, levers & optional mirrors
    b.mirror_x(|b, s| {
        let root = Vec3::new(s * 0.11, 0.82, -0.44);
        let grip = Vec3::new(s * 0.34, 0.80, -0.36);
        b.cylinder_between(root, grip, 0.018, 0.018, 6, DARK_METAL, true, true);
        b.cylinder_between(
            root.lerp(grip, 0.45),
            grip,
            0.023,
            0.023,
            6,
            TIRE_RUBBER,
            true,
            true,
        );
        if detailed {
            // Brake / clutch lever
            b.beam_between(
                Vec3::new(s * 0.23, 0.80, -0.43),
                Vec3::new(s * 0.34, 0.79, -0.41),
                0.010,
                0.012,
                CHROME,
            );
            // Mirrors on angled aero stalks
            let stalk_base = Vec3::new(s * 0.18, 0.82, -0.58);
            let mirror_pos = Vec3::new(s * 0.36, 0.96, -0.54);
            b.beam_between(stalk_base, mirror_pos, 0.018, 0.022, CARBON);
            b.box_xform(
                Mat4::from_translation(mirror_pos) * Mat4::from_rotation_y(s * 0.25),
                Vec3::new(0.115, 0.062, 0.036),
                CARBON,
            );
        }
    });
    if detailed {
        // Digital TFT cockpit dash
        b.box_xform(
            Mat4::from_translation(Vec3::new(0.0, 0.86, -0.49)) * Mat4::from_rotation_x(-0.75),
            Vec3::new(0.15, 0.08, 0.025),
            GLASS_DARK,
        );
        b.box_xform(
            Mat4::from_translation(Vec3::new(0.0, 0.87, -0.478)) * Mat4::from_rotation_x(-0.75),
            Vec3::new(0.11, 0.016, 0.012),
            EM_COP_BLUE,
        );
    }
}

/// Integrated crouched rider (used by both `bike_lod` and `rider_torso`).
fn build_rider_geometry(b: &mut MeshBuilder, detailed: bool) {
    // Pelvis / hips seated on saddle
    b.box_cs(Vec3::new(0.0, 0.79, 0.27), Vec3::new(0.28, 0.15, 0.24), RIDER_LEATHER);

    // Legs: thighs gripping tank, knees tucked, boots on rearsets
    b.mirror_x(|b, s| {
        let hip = Vec3::new(s * 0.135, 0.79, 0.25);
        let knee = Vec3::new(s * 0.225, 0.65, -0.02);
        let ankle = Vec3::new(s * 0.21, 0.39, 0.28);
        let toe = Vec3::new(s * 0.215, 0.36, 0.14);

        b.cylinder_between(hip, knee, 0.072, 0.058, if detailed { 8 } else { 6 }, RIDER_LEATHER, true, true);
        // Knee puck slider
        b.box_cs(knee + Vec3::new(s * 0.045, -0.01, -0.01), Vec3::new(0.036, 0.075, 0.075), RIDER_ARMOR);
        // Shin + racing boot
        b.cylinder_between(knee, ankle, 0.054, 0.044, if detailed { 8 } else { 6 }, RIDER_LEATHER, true, true);
        b.beam_between(ankle, toe, 0.088, 0.082, RIDER_BOOT);
    });

    // Crouched leather jacket torso (primary tint panel on upper back/chest!)
    let torso_mat = Mat4::from_translation(Vec3::new(0.0, 0.96, 0.11)) * Mat4::from_rotation_x(-0.88);
    b.box_xform(torso_mat, Vec3::new(0.32, 0.44, 0.21), TINT_MID);

    // Protective dark chest/side leather panels + aero speed hump on back
    let hump_mat = Mat4::from_translation(Vec3::new(0.0, 1.07, 0.16)) * Mat4::from_rotation_x(-0.95);
    b.box_xform(hump_mat, Vec3::new(0.16, 0.30, 0.12), RIDER_LEATHER);
    b.box_xform(
        Mat4::from_translation(Vec3::new(0.0, 1.09, 0.19)) * Mat4::from_rotation_x(-0.95),
        Vec3::new(0.10, 0.22, 0.06),
        RIDER_ARMOR,
    );

    // Shoulder pads, upper arms, forearms gripping clip-ons, gloved hands
    b.mirror_x(|b, s| {
        let shoulder = Vec3::new(s * 0.195, 1.06, -0.03);
        let elbow = Vec3::new(s * 0.285, 0.87, -0.11);
        let hand = Vec3::new(s * 0.31, 0.81, -0.37);

        b.ellipsoid(shoulder, Vec3::new(0.072, 0.068, 0.078), 5, 6, RIDER_ARMOR);
        b.cylinder_between(shoulder, elbow, 0.056, 0.048, if detailed { 8 } else { 6 }, RIDER_LEATHER, true, true);
        if detailed {
            b.ellipsoid(elbow, Vec3::new(0.048, 0.046, 0.052), 4, 6, RIDER_ARMOR);
        }
        b.cylinder_between(elbow, hand, 0.046, 0.038, if detailed { 8 } else { 6 }, RIDER_LEATHER, true, true);
        b.box_cs(hand, Vec3::new(0.068, 0.062, 0.088), RIDER_BOOT);
    });

    // Neck collar
    b.cylinder_between(
        Vec3::new(0.0, 1.07, -0.07),
        Vec3::new(0.0, 1.13, -0.11),
        0.072,
        0.068,
        8,
        CARBON,
        true,
        true,
    );

    // Full-face glossy aerodynamic racing helmet (tinted with bike primary color!)
    let helm_c = Vec3::new(0.0, 1.16, -0.14);
    b.ellipsoid(
        helm_c,
        Vec3::new(0.128, 0.132, 0.158),
        if detailed { 8 } else { 6 },
        if detailed { 12 } else { 8 },
        TINT_BRIGHT,
    );
    // Helmet rear aero spoiler fin
    b.box_xform(
        Mat4::from_translation(helm_c + Vec3::new(0.0, 0.055, 0.135)) * Mat4::from_rotation_x(0.35),
        Vec3::new(0.135, 0.028, 0.105),
        CARBON,
    );
    // Wraparound dark glossy visor facing -Z
    b.ellipsoid(
        helm_c + Vec3::new(0.0, 0.006, -0.058),
        Vec3::new(0.122, 0.058, 0.118),
        5,
        8,
        VISOR_DARK,
    );
    // Chin vent bar
    b.box_cs(helm_c + Vec3::new(0.0, -0.078, -0.125), Vec3::new(0.072, 0.032, 0.042), GRILLE_DARK);
}

fn build_bike_lod() -> MeshData {
    let mut b = MeshBuilder::new();
    build_superbike_chassis(&mut b, false);
    build_rider_geometry(&mut b, false);
    b.finish()
}

fn build_bike_body() -> MeshData {
    let mut b = MeshBuilder::new();
    build_superbike_chassis(&mut b, true);
    b.finish()
}

fn build_rider_torso() -> MeshData {
    let mut b = MeshBuilder::new();
    build_rider_geometry(&mut b, true);
    b.finish()
}

// ---------------------------------------------------------------------------
// Police Lightbar (centered on X/Z, mounting feet at y = 0.0)
// ---------------------------------------------------------------------------

fn build_cop_lightbar() -> MeshData {
    let mut b = MeshBuilder::new();
    // Roof mounting feet
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.44, 0.025, 0.0), Vec3::new(0.10, 0.05, 0.22), DARK_METAL);
    });
    // Base extruded housing rail
    b.box_cs(Vec3::new(0.0, 0.068, 0.0), Vec3::new(1.18, 0.038, 0.28), DARK_METAL);
    // Flashing left red pod & right blue pod
    b.box_cs(Vec3::new(-0.34, 0.118, 0.0), Vec3::new(0.46, 0.072, 0.24), EM_COP_RED);
    b.box_cs(Vec3::new(0.34, 0.118, 0.0), Vec3::new(0.46, 0.072, 0.24), EM_COP_BLUE);
    // Center white takedown strobe module
    b.box_cs(Vec3::new(0.0, 0.118, 0.0), Vec3::new(0.20, 0.068, 0.23), EM_COP_WHITE);
    // Outer end caps + chrome divider trims
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.585, 0.115, 0.0), Vec3::new(0.045, 0.078, 0.26), DARK_METAL);
        b.box_cs(Vec3::new(s * 0.108, 0.120, 0.0), Vec3::new(0.026, 0.082, 0.25), CHROME);
        b.box_cs(Vec3::new(s * 0.585, 0.115, 0.0), Vec3::new(0.050, 0.026, 0.10), EM_AMBER);
    });
    // Top aerodynamic cap strip
    b.box_cs(Vec3::new(0.0, 0.158, 0.0), Vec3::new(1.14, 0.018, 0.18), DARK_METAL);
    b.finish()
}

// ---------------------------------------------------------------------------
// Melee Weapons (handle/grip at origin, extending toward -Z)
// ---------------------------------------------------------------------------

fn build_weapon_chain() -> MeshData {
    let mut b = MeshBuilder::new();
    // Taped handle grip at origin
    b.cylinder_between(Vec3::new(0.0, 0.0, 0.08), Vec3::new(0.0, 0.0, -0.14), 0.026, 0.026, 8, WOOD_GRIP, true, true);
    b.cylinder_between(Vec3::new(0.0, 0.0, -0.14), Vec3::new(0.0, 0.0, -0.18), 0.036, 0.032, 8, DARK_METAL, true, true);

    // 9 heavy interlocking alternating steel links curving gently downward along -Z
    let link_count = 9;
    let step = 0.125;
    for i in 0..link_count {
        let zc = -0.22 - i as f32 * step;
        let yc = -(i as f32 * i as f32) * 0.0028;
        let vertical = i % 2 == 0;
        let col = if i % 2 == 0 { CHROME } else { CHAIN_LINK };
        let half_len = 0.068;
        let half_w = 0.034;
        let thick = 0.018;

        if vertical {
            b.box_cs(Vec3::new(0.0, yc + half_w, zc), Vec3::new(thick, thick, half_len * 2.0), col);
            b.box_cs(Vec3::new(0.0, yc - half_w, zc), Vec3::new(thick, thick, half_len * 2.0), col);
            b.box_cs(Vec3::new(0.0, yc, zc - half_len), Vec3::new(thick, half_w * 2.0 + thick, thick), col);
            b.box_cs(Vec3::new(0.0, yc, zc + half_len), Vec3::new(thick, half_w * 2.0 + thick, thick), col);
        } else {
            b.box_cs(Vec3::new(half_w, yc, zc), Vec3::new(thick, thick, half_len * 2.0), col);
            b.box_cs(Vec3::new(-half_w, yc, zc), Vec3::new(thick, thick, half_len * 2.0), col);
            b.box_cs(Vec3::new(0.0, yc, zc - half_len), Vec3::new(half_w * 2.0 + thick, thick, thick), col);
            b.box_cs(Vec3::new(0.0, yc, zc + half_len), Vec3::new(half_w * 2.0 + thick, thick, thick), col);
        }
    }

    // Weighted spiked collar at the whipping end
    let tip_z = -0.22 - (link_count as f32 - 0.5) * step;
    let tip_y = -((link_count as f32 - 0.5).powi(2)) * 0.0028;
    b.cylinder_between(
        Vec3::new(0.0, tip_y, tip_z + 0.03),
        Vec3::new(0.0, tip_y, tip_z - 0.09),
        0.056,
        0.044,
        6,
        DARK_METAL,
        true,
        true,
    );
    b.finish()
}

fn build_weapon_bat() -> MeshData {
    let mut b = MeshBuilder::new();
    // Knob
    b.cylinder_between(Vec3::new(0.0, 0.0, 0.11), Vec3::new(0.0, 0.0, 0.06), 0.040, 0.030, 10, WOOD_BAT_DARK, true, true);
    // Taped handle grip
    b.cylinder_between(Vec3::new(0.0, 0.0, 0.06), Vec3::new(0.0, 0.0, -0.26), 0.025, 0.027, 10, WOOD_GRIP, false, true);
    // Tapered hardwood shaft into heavy slugger barrel
    b.cylinder_between(Vec3::new(0.0, 0.0, -0.26), Vec3::new(0.0, 0.0, -0.58), 0.028, 0.052, 12, WOOD_BAT, false, false);
    b.cylinder_between(Vec3::new(0.0, 0.0, -0.58), Vec3::new(0.0, 0.0, -0.96), 0.052, 0.056, 12, WOOD_BAT, false, false);
    // Accent ring + rounded barrel tip
    b.cylinder_between(Vec3::new(0.0, 0.0, -0.96), Vec3::new(0.0, 0.0, -0.99), 0.057, 0.057, 12, WOOD_BAT_DARK, false, false);
    b.cylinder_between(Vec3::new(0.0, 0.0, -0.99), Vec3::new(0.0, 0.0, -1.04), 0.056, 0.034, 12, WOOD_BAT, false, true);
    b.finish()
}

fn build_weapon_katana() -> MeshData {
    let mut b = MeshBuilder::new();
    // Pommel cap (kashira) & wrapped oval hilt (tsuka)
    b.box_cs(Vec3::new(0.0, 0.0, 0.145), Vec3::new(0.034, 0.048, 0.032), KATANA_TSUBA);
    b.box_cs(Vec3::new(0.0, 0.0, 0.005), Vec3::new(0.028, 0.042, 0.255), KATANA_WRAP);
    // Diamond wrap accent bands
    for i in 0..5 {
        let z = 0.095 - i as f32 * 0.048;
        b.box_cs(Vec3::new(0.0, 0.0, z), Vec3::new(0.031, 0.044, 0.016), CHROME);
    }
    // Ornate circular guard (tsuba) + habaki blade collar
    b.cylinder_between(
        Vec3::new(0.0, 0.0, -0.120),
        Vec3::new(0.0, 0.0, -0.138),
        0.068,
        0.068,
        12,
        KATANA_TSUBA,
        true,
        true,
    );
    b.box_cs(Vec3::new(0.0, 0.0, -0.165), Vec3::new(0.020, 0.044, 0.044), KATANA_TSUBA);

    // Curved forged steel blade with dark spine (mune) and gleaming sharp cutting edge (ha)
    let segs = 10;
    let total_len = 1.06;
    let mut prev_ring: Option<[Vec3; 4]> = None;
    for i in 0..=segs {
        let t = i as f32 / segs as f32;
        let z = -0.185 - t * total_len;
        let curve_y = t * t * 0.072; // graceful upward katana curve
        let width_x = 0.009 * (1.0 - t * 0.45);
        let height = 0.024 * (1.0 - t * 0.28);
        let r = [
            Vec3::new(0.0, curve_y + height, z),        // spine top
            Vec3::new(width_x, curve_y + 0.004, z),     // right ridge
            Vec3::new(0.0, curve_y - height, z),        // razor edge bottom
            Vec3::new(-width_x, curve_y + 0.004, z),    // left ridge
        ];
        if let Some(p) = prev_ring {
            // Upper spine bevels (darker steel)
            b.quad_out(p[0], r[0], r[1], p[1], Vec3::new(0.8, 0.5, 0.0), STEEL_SPINE);
            b.quad_out(p[0], p[3], r[3], r[0], Vec3::new(-0.8, 0.5, 0.0), STEEL_SPINE);
            // Lower cutting edge bevels (bright steel)
            b.quad_out(p[1], r[1], r[2], p[2], Vec3::new(0.8, -0.5, 0.0), STEEL_BLADE);
            b.quad_out(p[3], p[2], r[2], r[3], Vec3::new(-0.8, -0.5, 0.0), STEEL_BLADE);
        }
        prev_ring = Some(r);
    }

    // Crisp tapered kissaki tip
    if let Some(p) = prev_ring {
        let tip = Vec3::new(0.0, 0.095, -1.335);
        b.tri_out(p[0], tip, p[1], Vec3::new(0.7, 0.4, -0.3), STEEL_BLADE);
        b.tri_out(p[0], p[3], tip, Vec3::new(-0.7, 0.4, -0.3), STEEL_BLADE);
        b.tri_out(p[1], tip, p[2], Vec3::new(0.7, -0.4, -0.3), CHROME);
        b.tri_out(p[3], p[2], tip, Vec3::new(-0.7, -0.4, -0.3), CHROME);
    }
    b.finish()
}

// ---------------------------------------------------------------------------
// Traffic Vehicles (facing -Z, ground contact y = 0.0)
// ---------------------------------------------------------------------------

fn build_traffic_sedan() -> MeshData {
    let mut b = MeshBuilder::new();
    let wheel_r = 0.34;
    let wheel_w = 0.24;

    // 4 wheels grounded at y = 0
    b.mirror_x(|b, s| {
        b.wheel_x(Vec3::new(s * 0.86, wheel_r, -1.38), wheel_r, 0.22, wheel_w, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 5);
        b.wheel_x(Vec3::new(s * 0.86, wheel_r, 1.38), wheel_r, 0.22, wheel_w, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 5);
    });

    // Dark underbody floorpan
    b.box_mm(Vec3::new(-0.84, 0.19, -2.14), Vec3::new(0.84, 0.32, 2.14), UNDERBODY);

    // Sculpted lower sedan body hull (tintable!)
    b.loft_hull_z(
        &[
            (-2.28, 0.24, 0.48, 0.68, 0.78, 0.88, 0.78),
            (-2.06, 0.22, 0.56, 0.77, 0.88, 0.94, 0.86),
            (-1.05, 0.22, 0.60, 0.87, 0.90, 0.96, 0.89),
            (1.15, 0.22, 0.62, 0.90, 0.90, 0.96, 0.89),
            (2.05, 0.25, 0.62, 0.88, 0.86, 0.92, 0.83),
            (2.26, 0.30, 0.54, 0.78, 0.76, 0.85, 0.75),
        ],
        TINT_BRIGHT,
        false,
    );

    // Greenhouse cabin core (dark tinted glass)
    b.loft_hull_z(
        &[
            (-1.04, 0.84, 0.86, 0.88, 0.84, 0.83, 0.80),
            (-0.52, 0.86, 1.15, 1.39, 0.86, 0.79, 0.70),
            (0.68, 0.88, 1.16, 1.40, 0.86, 0.79, 0.70),
            (1.36, 0.88, 0.90, 0.92, 0.83, 0.81, 0.76),
        ],
        GLASS_DARK,
        false,
    );

    // Roof cap & A/B/C pillars in tintable body color
    b.box_mm(Vec3::new(-0.72, 1.36, -0.56), Vec3::new(0.72, 1.45, 0.72), TINT_BRIGHT);
    b.mirror_x(|b, s| {
        b.beam_between(Vec3::new(s * 0.83, 0.86, -1.00), Vec3::new(s * 0.70, 1.40, -0.52), 0.065, 0.065, TINT_MID);
        b.beam_between(Vec3::new(s * 0.82, 0.87, 0.14), Vec3::new(s * 0.73, 1.40, 0.14), 0.055, 0.065, TINT_MID);
        b.beam_between(Vec3::new(s * 0.82, 0.88, 1.30), Vec3::new(s * 0.70, 1.40, 0.68), 0.095, 0.075, TINT_MID);
        // Side wing mirrors & door handles
        b.box_cs(Vec3::new(s * 0.98, 0.94, -0.78), Vec3::new(0.16, 0.10, 0.10), TINT_MID);
        b.box_cs(Vec3::new(s * 0.96, 0.77, -0.02), Vec3::new(0.03, 0.04, 0.13), DARK_METAL);
        b.box_cs(Vec3::new(s * 0.96, 0.78, 0.76), Vec3::new(0.03, 0.04, 0.13), DARK_METAL);
    });

    // Front fascia: dark grille, headlights, amber corners, bumper trim
    b.box_cs(Vec3::new(0.0, 0.56, -2.26), Vec3::new(0.86, 0.20, 0.08), GRILLE_DARK);
    b.box_cs(Vec3::new(0.0, 0.34, -2.27), Vec3::new(1.52, 0.11, 0.09), DARK_METAL);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.63, 0.60, -2.24), Vec3::new(0.32, 0.12, 0.08), EM_HEADLIGHT);
        b.box_cs(Vec3::new(s * 0.83, 0.59, -2.20), Vec3::new(0.12, 0.10, 0.10), EM_AMBER);
    });

    // Rear fascia: wide taillights, bumper, plate, dual exhaust tips
    b.box_cs(Vec3::new(0.0, 0.34, 2.25), Vec3::new(1.56, 0.12, 0.09), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 0.64, 2.24), Vec3::new(0.34, 0.15, 0.04), LICENSE_PLATE);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.62, 0.68, 2.22), Vec3::new(0.42, 0.13, 0.08), EM_TAILLIGHT);
        b.cylinder_between(
            Vec3::new(s * 0.52, 0.26, 2.12),
            Vec3::new(s * 0.52, 0.26, 2.30),
            0.042,
            0.042,
            8,
            CHROME,
            false,
            true,
        );
    });
    b.finish()
}

fn build_traffic_muscle() -> MeshData {
    let mut b = MeshBuilder::new();
    let f_r = 0.34;
    let r_r = 0.37;

    // Staggered fat rear wheels for muscle car stance!
    b.mirror_x(|b, s| {
        b.wheel_x(Vec3::new(s * 0.90, f_r, -1.44), f_r, 0.22, 0.24, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 5);
        b.wheel_x(Vec3::new(s * 0.92, r_r, 1.40), r_r, 0.24, 0.32, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 5);
    });

    b.box_mm(Vec3::new(-0.88, 0.17, -2.26), Vec3::new(0.88, 0.29, 2.26), UNDERBODY);

    // Wide low fastback body (tintable!)
    b.loft_hull_z(
        &[
            (-2.36, 0.20, 0.44, 0.64, 0.86, 0.96, 0.88),
            (-2.12, 0.18, 0.52, 0.74, 0.94, 1.00, 0.94),
            (-0.88, 0.18, 0.58, 0.83, 0.95, 1.02, 0.94),
            (0.95, 0.18, 0.62, 0.88, 0.97, 1.04, 0.95),
            (2.08, 0.23, 0.60, 0.87, 0.92, 0.99, 0.90),
            (2.34, 0.27, 0.52, 0.80, 0.84, 0.93, 0.82),
        ],
        TINT_BRIGHT,
        false,
    );

    // Aggressive front chin splitter
    b.box_mm(Vec3::new(-0.96, 0.14, -2.42), Vec3::new(0.96, 0.20, -2.14), CARBON);

    // Raised muscle hood power bulge + twin hood scoop intake
    b.loft_hull_z(
        &[
            (-1.92, 0.73, 0.77, 0.81, 0.30, 0.28, 0.24),
            (-1.26, 0.79, 0.88, 0.95, 0.36, 0.32, 0.26),
            (-0.86, 0.81, 0.88, 0.92, 0.36, 0.31, 0.24),
        ],
        TINT_MID,
        false,
    );
    b.box_cs(Vec3::new(0.0, 0.86, -1.52), Vec3::new(0.46, 0.08, 0.12), GRILLE_DARK);
    b.box_cs(Vec3::new(0.0, 0.88, -1.36), Vec3::new(0.52, 0.06, 0.36), CARBON);

    // Low fastback tinted cabin greenhouse
    b.loft_hull_z(
        &[
            (-0.86, 0.81, 0.83, 0.85, 0.84, 0.83, 0.78),
            (-0.34, 0.82, 1.09, 1.29, 0.86, 0.78, 0.68),
            (0.62, 0.84, 1.10, 1.30, 0.86, 0.78, 0.68),
            (1.76, 0.86, 0.88, 0.90, 0.82, 0.80, 0.75),
        ],
        GLASS_DARK,
        false,
    );

    // Roof cap & fastback pillars
    b.box_mm(Vec3::new(-0.70, 1.26, -0.38), Vec3::new(0.70, 1.35, 0.66), TINT_BRIGHT);
    b.mirror_x(|b, s| {
        b.beam_between(Vec3::new(s * 0.83, 0.83, -0.82), Vec3::new(s * 0.68, 1.31, -0.34), 0.065, 0.065, TINT_MID);
        b.beam_between(Vec3::new(s * 0.83, 0.85, 1.66), Vec3::new(s * 0.68, 1.31, 0.62), 0.115, 0.075, TINT_MID);
        b.box_cs(Vec3::new(s * 1.02, 0.89, -0.64), Vec3::new(0.16, 0.09, 0.09), TINT_MID);
    });

    // High-mounted racing rear wing spoiler!
    b.mirror_x(|b, s| {
        b.beam_between(
            Vec3::new(s * 0.56, 0.86, 2.02),
            Vec3::new(s * 0.58, 1.17, 2.16),
            0.045,
            0.14,
            CARBON,
        );
        // Endplate fins
        b.box_cs(Vec3::new(s * 0.92, 1.18, 2.18), Vec3::new(0.032, 0.18, 0.30), CARBON);
    });
    b.box_xform(
        Mat4::from_translation(Vec3::new(0.0, 1.18, 2.16)) * Mat4::from_rotation_x(0.18),
        Vec3::new(1.86, 0.045, 0.28),
        TINT_BRIGHT,
    );

    // Aggressive blacked-out front fascia + quad headlights + amber markers
    b.box_cs(Vec3::new(0.0, 0.54, -2.35), Vec3::new(1.76, 0.24, 0.08), GRILLE_DARK);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.58, 0.55, -2.36), Vec3::new(0.16, 0.12, 0.08), EM_HEADLIGHT);
        b.box_cs(Vec3::new(s * 0.78, 0.55, -2.35), Vec3::new(0.15, 0.12, 0.08), EM_HEADLIGHT);
        b.box_cs(Vec3::new(s * 0.91, 0.44, -2.30), Vec3::new(0.08, 0.06, 0.12), EM_AMBER);
    });

    // Dark rear tail panel, quad taillights, diffuser & dual fat exhaust pipes
    b.box_cs(Vec3::new(0.0, 0.62, 2.33), Vec3::new(1.68, 0.24, 0.06), GRILLE_DARK);
    b.box_cs(Vec3::new(0.0, 0.28, 2.32), Vec3::new(1.60, 0.16, 0.09), CARBON);
    b.box_cs(Vec3::new(0.0, 0.60, 2.35), Vec3::new(0.32, 0.15, 0.04), LICENSE_PLATE);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.52, 0.63, 2.34), Vec3::new(0.20, 0.12, 0.06), EM_TAILLIGHT);
        b.box_cs(Vec3::new(s * 0.75, 0.63, 2.34), Vec3::new(0.18, 0.12, 0.06), EM_TAILLIGHT);
        b.cylinder_between(
            Vec3::new(s * 0.50, 0.25, 2.18),
            Vec3::new(s * 0.50, 0.25, 2.40),
            0.056,
            0.056,
            10,
            CHROME,
            false,
            true,
        );
    });
    b.finish()
}

fn build_traffic_van() -> MeshData {
    let mut b = MeshBuilder::new();
    let wheel_r = 0.39;

    // 4 stout cargo wheels grounded at y = 0
    b.mirror_x(|b, s| {
        b.wheel_x(Vec3::new(s * 0.94, wheel_r, -1.62), wheel_r, 0.24, 0.28, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 5);
        b.wheel_x(Vec3::new(s * 0.94, wheel_r, 1.56), wheel_r, 0.24, 0.28, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 5);
    });

    // Dark chassis floorpan & side rub strips
    b.box_mm(Vec3::new(-0.92, 0.24, -2.50), Vec3::new(0.92, 0.40, 2.52), UNDERBODY);

    // Tall boxy cargo van body + short sloped front nose (tintable!)
    b.box_mm(Vec3::new(-1.02, 0.36, -1.35), Vec3::new(1.02, 2.26, 2.60), TINT_BRIGHT);
    b.loft_hull_z(
        &[
            (-2.62, 0.34, 0.68, 1.02, 0.92, 1.00, 0.92),
            (-2.06, 0.34, 0.78, 1.18, 0.98, 1.03, 0.98),
            (-1.35, 0.36, 0.90, 1.24, 1.01, 1.03, 1.01),
        ],
        TINT_BRIGHT,
        false,
    );
    // Raked front cabin greenhouse block
    b.loft_hull_z(
        &[
            (-2.04, 1.16, 1.18, 1.20, 0.96, 0.96, 0.94),
            (-1.36, 1.22, 1.72, 2.20, 0.98, 0.96, 0.92),
            (-0.62, 1.22, 1.72, 2.22, 1.02, 1.00, 0.96),
        ],
        TINT_MID,
        false,
    );
    // Large tinted windshield + front door windows
    b.box_xform(
        Mat4::from_translation(Vec3::new(0.0, 1.66, -1.72)) * Mat4::from_rotation_x(-0.60),
        Vec3::new(1.74, 0.88, 0.08),
        GLASS_DARK,
    );
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 1.01, 1.62, -1.08), Vec3::new(0.04, 0.62, 0.86), GLASS_DARK);
        // Heavy commercial side mirrors
        b.beam_between(Vec3::new(s * 1.00, 1.56, -1.50), Vec3::new(s * 1.18, 1.58, -1.46), 0.032, 0.032, DARK_METAL);
        b.box_cs(Vec3::new(s * 1.18, 1.58, -1.45), Vec3::new(0.08, 0.30, 0.16), DARK_METAL);
        // Side black rub strips + recessed cargo ribs
        b.box_cs(Vec3::new(s * 1.035, 0.72, 0.55), Vec3::new(0.04, 0.12, 3.88), DARK_METAL);
        for z in [-0.20f32, 0.55, 1.30, 2.05] {
            b.box_cs(Vec3::new(s * 1.03, 1.52, z), Vec3::new(0.03, 1.12, 0.08), TINT_SHADE);
        }
    });

    // Tubular roof rack + crossbars + strapped cargo crate!
    b.mirror_x(|b, s| {
        b.beam_between(Vec3::new(s * 0.84, 2.38, -1.10), Vec3::new(s * 0.84, 2.38, 2.40), 0.045, 0.045, DARK_METAL);
        for z in [-1.00f32, -0.10, 0.80, 1.70, 2.32] {
            b.box_cs(Vec3::new(s * 0.84, 2.31, z), Vec3::new(0.05, 0.12, 0.06), DARK_METAL);
        }
    });
    for z in [-1.00f32, -0.10, 0.80, 1.70, 2.32] {
        b.beam_between(Vec3::new(-0.86, 2.34, z), Vec3::new(0.86, 2.34, z), 0.048, 0.042, DARK_METAL);
    }
    b.box_mm(Vec3::new(-0.62, 2.34, -0.15), Vec3::new(0.18, 2.68, 1.35), CARGO_BOX);
    b.box_mm(Vec3::new(0.24, 2.34, 0.55), Vec3::new(0.68, 2.58, 1.75), DARK_METAL);

    // Front grille, heavy bumper, headlights & amber markers
    b.box_mm(Vec3::new(-1.02, 0.28, -2.68), Vec3::new(1.02, 0.50, -2.52), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 0.78, -2.62), Vec3::new(1.08, 0.34, 0.08), GRILLE_DARK);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.76, 0.82, -2.61), Vec3::new(0.32, 0.20, 0.08), EM_HEADLIGHT);
        b.box_cs(Vec3::new(s * 0.94, 0.82, -2.56), Vec3::new(0.10, 0.18, 0.10), EM_AMBER);
    });

    // Rear split doors seam, bumper, stacked vertical taillights, third brake light
    b.box_mm(Vec3::new(-1.02, 0.28, 2.54), Vec3::new(1.02, 0.48, 2.70), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 1.34, 2.61), Vec3::new(0.04, 1.66, 0.03), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 2.18, 2.62), Vec3::new(0.42, 0.08, 0.05), EM_BRAKE);
    b.box_cs(Vec3::new(-0.36, 0.92, 2.62), Vec3::new(0.28, 0.15, 0.04), LICENSE_PLATE);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.92, 0.98, 2.61), Vec3::new(0.14, 0.46, 0.08), EM_TAILLIGHT);
        b.box_cs(Vec3::new(s * 0.92, 1.24, 2.61), Vec3::new(0.14, 0.12, 0.08), EM_AMBER);
    });
    b.finish()
}

fn build_traffic_semi() -> MeshData {
    let mut b = MeshBuilder::new();
    let wheel_r = 0.52;

    // 18-wheeler axles: 1 steer axle + 2 drive axles + 2 trailer axles (all grounded at y = 0!)
    b.mirror_x(|b, s| {
        b.wheel_x(Vec3::new(s * 1.12, wheel_r, -4.85), wheel_r, 0.30, 0.34, 14, TIRE_RUBBER, TIRE_SIDEWALL, CHROME, 6);
        b.wheel_x(Vec3::new(s * 1.06, wheel_r, -2.55), wheel_r, 0.30, 0.46, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 6);
        b.wheel_x(Vec3::new(s * 1.06, wheel_r, -1.35), wheel_r, 0.30, 0.46, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 6);
        b.wheel_x(Vec3::new(s * 1.06, wheel_r, 3.65), wheel_r, 0.30, 0.46, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 6);
        b.wheel_x(Vec3::new(s * 1.06, wheel_r, 4.85), wheel_r, 0.30, 0.46, 14, TIRE_RUBBER, TIRE_SIDEWALL, ALLOY, 6);
    });

    // Long heavy steel chassis frame rails
    b.box_mm(Vec3::new(-0.56, 0.58, -5.65), Vec3::new(0.56, 0.90, 5.45), DARK_METAL);

    // Tractor cab: long-nose hood (tintable!)
    b.box_mm(Vec3::new(-0.98, 0.88, -5.65), Vec3::new(0.98, 2.02, -3.95), TINT_BRIGHT);
    // Front fenders flaring out over steer wheels
    b.mirror_x(|b, s| {
        b.box_mm(
            Vec3::new(if s < 0.0 { -1.26 } else { 0.88 }, 0.72, -5.58),
            Vec3::new(if s < 0.0 { -0.88 } else { 1.26 }, 1.26, -4.15),
            TINT_MID,
        );
        // Side step chrome fuel tanks
        b.cylinder_between(
            Vec3::new(s * 1.02, 0.68, -3.90),
            Vec3::new(s * 1.02, 0.68, -2.98),
            0.29,
            0.29,
            10,
            CHROME,
            true,
            true,
        );
    });

    // Tall vertical chrome bumper & slatted Peterbilt-style grille
    b.box_mm(Vec3::new(-1.26, 0.34, -5.80), Vec3::new(1.26, 0.88, -5.55), CHROME);
    b.box_cs(Vec3::new(0.0, 1.44, -5.68), Vec3::new(1.24, 0.98, 0.12), GRILLE_DARK);
    for i in -3..=3 {
        let x = i as f32 * 0.16;
        b.box_cs(Vec3::new(x, 1.44, -5.73), Vec3::new(0.045, 0.94, 0.05), CHROME);
    }
    b.box_cs(Vec3::new(0.0, 1.93, -5.70), Vec3::new(1.30, 0.08, 0.12), CHROME);

    // Quad headlights + amber turn markers
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.96, 1.12, -5.64), Vec3::new(0.32, 0.18, 0.12), EM_HEADLIGHT);
        b.box_cs(Vec3::new(s * 1.18, 1.12, -5.60), Vec3::new(0.10, 0.16, 0.12), EM_AMBER);
    });

    // Tall tractor cab + sleeper box (tintable!)
    b.box_mm(Vec3::new(-1.22, 0.92, -3.95), Vec3::new(1.22, 3.05, -2.18), TINT_BRIGHT);
    // Roof aero fairing deflector smoothly bridging cab to trailer
    b.loft_hull_z(
        &[
            (-3.82, 3.02, 3.06, 3.12, 1.18, 1.18, 1.14),
            (-2.60, 3.02, 3.45, 3.82, 1.20, 1.18, 1.12),
            (-2.18, 3.02, 3.48, 3.88, 1.20, 1.18, 1.14),
        ],
        TINT_MID,
        false,
    );
    // Split tinted cab windshield & side windows
    b.box_cs(Vec3::new(0.0, 2.50, -3.98), Vec3::new(2.12, 0.68, 0.08), GLASS_DARK);
    b.box_cs(Vec3::new(0.0, 2.50, -4.01), Vec3::new(0.08, 0.72, 0.08), CHROME);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 1.23, 2.48, -3.45), Vec3::new(0.05, 0.62, 0.80), GLASS_DARK);
        // Amber roof cab clearance lights
        b.box_cs(Vec3::new(s * 0.82, 3.10, -3.96), Vec3::new(0.10, 0.09, 0.08), EM_AMBER);
        b.box_cs(Vec3::new(s * 0.34, 3.10, -3.96), Vec3::new(0.10, 0.09, 0.08), EM_AMBER);
        // Big West-Coast chrome side mirrors
        b.box_cs(Vec3::new(s * 1.44, 2.48, -3.82), Vec3::new(0.08, 0.56, 0.14), CHROME);
        b.beam_between(Vec3::new(s * 1.22, 2.72, -3.82), Vec3::new(s * 1.44, 2.72, -3.82), 0.03, 0.03, CHROME);
        b.beam_between(Vec3::new(s * 1.22, 2.24, -3.82), Vec3::new(s * 1.44, 2.24, -3.82), 0.03, 0.03, CHROME);
    });
    b.box_cs(Vec3::new(0.0, 3.10, -3.96), Vec3::new(0.10, 0.09, 0.08), EM_AMBER);

    // Signature twin tall vertical chrome exhaust stacks behind cab!
    b.mirror_x(|b, s| {
        let sx = s * 1.28;
        b.cylinder_between(Vec3::new(sx, 0.90, -2.42), Vec3::new(sx, 3.72, -2.42), 0.095, 0.095, 10, CHROME, true, false);
        b.cylinder_between(Vec3::new(sx, 3.72, -2.42), Vec3::new(sx, 3.94, -2.28), 0.095, 0.088, 10, CHROME, false, true);
        // Dark heat shield wrap
        b.cylinder_between(Vec3::new(sx, 1.30, -2.42), Vec3::new(sx, 2.38, -2.42), 0.112, 0.112, 10, ALLOY, true, true);
    });

    // Long refrigerated box trailer (non-tintable bright neutral white so it contrasts cleanly!)
    b.box_mm(Vec3::new(-1.26, 1.06, -2.10), Vec3::new(1.26, 3.92, 5.76), TRAILER_WHITE);
    // Top & bottom aluminum trailer frame rails + vertical side stiffening ribs
    b.mirror_x(|b, s| {
        b.box_mm(
            Vec3::new(if s < 0.0 { -1.28 } else { 1.23 }, 1.00, -2.12),
            Vec3::new(if s < 0.0 { -1.23 } else { 1.28 }, 1.20, 5.78),
            TRAILER_SKIRT,
        );
        b.box_mm(
            Vec3::new(if s < 0.0 { -1.28 } else { 1.23 }, 3.80, -2.12),
            Vec3::new(if s < 0.0 { -1.23 } else { 1.28 }, 3.95, 5.78),
            ALLOY,
        );
        for k in 0..8 {
            let z = -1.60 + k as f32 * 1.02;
            b.box_cs(Vec3::new(s * 1.27, 2.48, z), Vec3::new(0.03, 2.58, 0.09), TRAILER_RIB);
        }
        // Amber side marker lights along lower rail
        for z in [-1.4f32, 0.6, 2.6, 4.8] {
            b.box_cs(Vec3::new(s * 1.29, 1.12, z), Vec3::new(0.04, 0.08, 0.14), EM_AMBER);
        }
        // Rear mudflaps behind trailer wheels
        b.box_cs(Vec3::new(s * 1.06, 0.34, 5.48), Vec3::new(0.48, 0.54, 0.05), TIRE_RUBBER);
    });

    // Rear trailer roll-up door bars, underride bumper guard, glowing marker & brake lights
    b.box_mm(Vec3::new(-1.18, 0.44, 5.66), Vec3::new(1.18, 0.62, 5.80), CHROME);
    b.box_cs(Vec3::new(0.0, 2.48, 5.77), Vec3::new(0.04, 2.62, 0.04), DARK_METAL);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.36, 2.48, 5.78), Vec3::new(0.045, 2.55, 0.05), CHROME);
        b.box_cs(Vec3::new(s * 0.96, 1.08, 5.77), Vec3::new(0.38, 0.14, 0.08), EM_TAILLIGHT);
        b.box_cs(Vec3::new(s * 1.04, 3.86, 5.77), Vec3::new(0.22, 0.10, 0.08), EM_TAILLIGHT);
    });
    b.box_cs(Vec3::new(0.0, 3.86, 5.77), Vec3::new(0.48, 0.10, 0.08), EM_BRAKE);
    b.finish()
}

fn build_traffic_police() -> MeshData {
    let mut b = MeshBuilder::new();
    let wheel_r = 0.35;

    // Interceptor black steel wheels with chrome center dog-dish caps
    b.mirror_x(|b, s| {
        b.wheel_x(Vec3::new(s * 0.89, wheel_r, -1.44), wheel_r, 0.23, 0.26, 14, TIRE_RUBBER, TIRE_SIDEWALL, DARK_METAL, 0);
        b.wheel_x(Vec3::new(s * 0.89, wheel_r, 1.44), wheel_r, 0.23, 0.26, 14, TIRE_RUBBER, TIRE_SIDEWALL, DARK_METAL, 0);
        b.disc_x(Vec3::new(s * 1.025, wheel_r, -1.44), 0.11, 0.03, 10, CHROME);
        b.disc_x(Vec3::new(s * 1.025, wheel_r, 1.44), 0.11, 0.03, 10, CHROME);
    });

    b.box_mm(Vec3::new(-0.87, 0.19, -2.28), Vec3::new(0.87, 0.32, 2.28), UNDERBODY);

    // Classic BLACK & WHITE interceptor body (fixed non-tintable colors so it always looks like police!)
    // Black front clip
    b.loft_hull_z(
        &[
            (-2.40, 0.24, 0.50, 0.72, 0.82, 0.92, 0.82),
            (-2.12, 0.22, 0.58, 0.81, 0.91, 0.97, 0.89),
            (-0.92, 0.22, 0.62, 0.89, 0.93, 0.99, 0.92),
        ],
        POLICE_BLACK,
        false,
    );
    // Crisp WHITE center doors & quarter section
    b.loft_hull_z(
        &[
            (-0.92, 0.22, 0.62, 0.89, 0.93, 0.99, 0.92),
            (1.06, 0.22, 0.64, 0.91, 0.93, 0.99, 0.92),
        ],
        POLICE_WHITE,
        false,
    );
    // Black rear trunk & tail clip
    b.loft_hull_z(
        &[
            (1.06, 0.22, 0.64, 0.91, 0.93, 0.99, 0.92),
            (2.14, 0.26, 0.64, 0.90, 0.89, 0.95, 0.86),
            (2.40, 0.30, 0.56, 0.80, 0.80, 0.89, 0.78),
        ],
        POLICE_BLACK,
        false,
    );

    // Side gold badge star plates on white doors
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.995, 0.66, -0.05), Vec3::new(0.025, 0.16, 0.16), POLICE_BADGE);
    });

    // Tinted glass greenhouse
    b.loft_hull_z(
        &[
            (-1.02, 0.86, 0.88, 0.90, 0.86, 0.85, 0.82),
            (-0.48, 0.88, 1.17, 1.42, 0.88, 0.81, 0.72),
            (0.74, 0.90, 1.18, 1.43, 0.88, 0.81, 0.72),
            (1.42, 0.90, 0.92, 0.94, 0.85, 0.83, 0.78),
        ],
        GLASS_DARK,
        false,
    );

    // Crisp WHITE roof panel & pillars
    b.box_mm(Vec3::new(-0.74, 1.39, -0.52), Vec3::new(0.74, 1.48, 0.78), POLICE_WHITE);
    b.mirror_x(|b, s| {
        b.beam_between(Vec3::new(s * 0.85, 0.88, -0.98), Vec3::new(s * 0.72, 1.43, -0.48), 0.068, 0.068, POLICE_WHITE);
        b.beam_between(Vec3::new(s * 0.84, 0.89, 0.14), Vec3::new(s * 0.75, 1.43, 0.14), 0.058, 0.068, POLICE_BLACK);
        b.beam_between(Vec3::new(s * 0.84, 0.90, 1.36), Vec3::new(s * 0.72, 1.43, 0.74), 0.098, 0.078, POLICE_WHITE);
        b.box_cs(Vec3::new(s * 1.00, 0.96, -0.76), Vec3::new(0.16, 0.10, 0.10), POLICE_BLACK);
        // A-pillar police spotlight searchlamps!
        b.cylinder_between(
            Vec3::new(s * 0.92, 1.08, -0.88),
            Vec3::new(s * 0.92, 1.08, -1.00),
            0.068,
            0.068,
            8,
            CHROME,
            true,
            true,
        );
        b.box_cs(Vec3::new(s * 0.92, 1.08, -1.01), Vec3::new(0.088, 0.088, 0.03), EM_COP_WHITE);
    });

    // Heavy interceptor steel front pushbar / bullbar!
    b.mirror_x(|b, s| {
        b.box_mm(
            Vec3::new(if s < 0.0 { -0.46 } else { 0.36 }, 0.28, -2.54),
            Vec3::new(if s < 0.0 { -0.36 } else { 0.46 }, 0.86, -2.38),
            DARK_METAL,
        );
        // Rubberized push bumper faces
        b.box_cs(Vec3::new(s * 0.41, 0.56, -2.56), Vec3::new(0.11, 0.54, 0.05), TIRE_RUBBER);
    });
    b.box_cs(Vec3::new(0.0, 0.78, -2.47), Vec3::new(0.92, 0.075, 0.08), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 0.56, -2.47), Vec3::new(0.92, 0.075, 0.08), DARK_METAL);
    b.box_cs(Vec3::new(0.0, 0.36, -2.47), Vec3::new(0.92, 0.065, 0.08), DARK_METAL);

    // Front grille with wig-wag red/blue interceptor LEDs + headlights
    b.box_cs(Vec3::new(0.0, 0.58, -2.39), Vec3::new(0.86, 0.24, 0.08), GRILLE_DARK);
    b.box_cs(Vec3::new(-0.22, 0.60, -2.42), Vec3::new(0.14, 0.06, 0.05), EM_COP_RED);
    b.box_cs(Vec3::new(0.22, 0.60, -2.42), Vec3::new(0.14, 0.06, 0.05), EM_COP_BLUE);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.68, 0.62, -2.37), Vec3::new(0.32, 0.13, 0.08), EM_HEADLIGHT_COOL);
        b.box_cs(Vec3::new(s * 0.87, 0.61, -2.32), Vec3::new(0.10, 0.11, 0.10), EM_AMBER);
    });

    // Rear taillights, deck red/blue strobes, plate, dual exhausts
    b.box_cs(Vec3::new(0.0, 0.65, 2.38), Vec3::new(0.34, 0.15, 0.04), LICENSE_PLATE);
    b.box_cs(Vec3::new(-0.28, 1.00, 1.38), Vec3::new(0.28, 0.07, 0.06), EM_COP_RED);
    b.box_cs(Vec3::new(0.28, 1.00, 1.38), Vec3::new(0.28, 0.07, 0.06), EM_COP_BLUE);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.66, 0.69, 2.36), Vec3::new(0.42, 0.14, 0.08), EM_TAILLIGHT);
        b.cylinder_between(
            Vec3::new(s * 0.56, 0.26, 2.24),
            Vec3::new(s * 0.56, 0.26, 2.45),
            0.044,
            0.044,
            8,
            CHROME,
            false,
            true,
        );
    });

    // Full roof-mounted red/blue lightbar (sitting flush at y = 1.47!)
    let ry = 1.47;
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.44, ry + 0.025, 0.06), Vec3::new(0.10, 0.05, 0.22), DARK_METAL);
    });
    b.box_cs(Vec3::new(0.0, ry + 0.068, 0.06), Vec3::new(1.18, 0.038, 0.28), DARK_METAL);
    b.box_cs(Vec3::new(-0.34, ry + 0.118, 0.06), Vec3::new(0.46, 0.076, 0.24), EM_COP_RED);
    b.box_cs(Vec3::new(0.34, ry + 0.118, 0.06), Vec3::new(0.46, 0.076, 0.24), EM_COP_BLUE);
    b.box_cs(Vec3::new(0.0, ry + 0.118, 0.06), Vec3::new(0.20, 0.072, 0.23), EM_COP_WHITE);
    b.mirror_x(|b, s| {
        b.box_cs(Vec3::new(s * 0.585, ry + 0.115, 0.06), Vec3::new(0.045, 0.080, 0.26), DARK_METAL);
    });

    b.finish()
}

// ---------------------------------------------------------------------------
// Physics Ragdoll Part & FX Unit Box
// ---------------------------------------------------------------------------

fn build_ragdoll_part() -> MeshData {
    let mut b = MeshBuilder::new();
    // Tapered beveled capsule block centered at (0, 0, 0), height ~0.56
    let mk = |y: f32, hw: f32, hd: f32| -> Vec<Vec3> {
        let bvl = 0.70;
        vec![
            Vec3::new(-hw * bvl, y, -hd),
            Vec3::new(hw * bvl, y, -hd),
            Vec3::new(hw, y, -hd * bvl),
            Vec3::new(hw, y, hd * bvl),
            Vec3::new(hw * bvl, y, hd),
            Vec3::new(-hw * bvl, y, hd),
            Vec3::new(-hw, y, hd * bvl),
            Vec3::new(-hw, y, -hd * bvl),
        ]
    };
    let r0 = mk(-0.28, 0.065, 0.060);
    let r1 = mk(-0.18, 0.115, 0.105);
    let r2 = mk(0.00, 0.125, 0.112);
    let r3 = mk(0.18, 0.115, 0.105);
    let r4 = mk(0.28, 0.065, 0.060);
    b.loft_rings(&r0, &r1, RIDER_LEATHER, true, false, true);
    b.loft_rings(&r1, &r2, TINT_BRIGHT, false, false, true);
    b.loft_rings(&r2, &r3, TINT_MID, false, false, true);
    b.loft_rings(&r3, &r4, RIDER_ARMOR, false, true, true);
    b.finish()
}

fn build_unit_box() -> MeshData {
    let mut b = MeshBuilder::new();
    b.box_cs(Vec3::ZERO, Vec3::ONE, TINT_BRIGHT);
    b.finish()
}
