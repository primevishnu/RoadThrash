// =========================================================================
// ROAD THRASH: WGSL — Custom DX12 / Vulkan Shaders
// =========================================================================

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,      // xyz = eye, w = time
    sun_dir: vec4<f32>,         // xyz = normalized toward sun, w = lightning
    sun_color: vec4<f32>,       // xyz = sun light, w = wetness (0..1)
    sky_top: vec4<f32>,         // xyz = top
    sky_mid: vec4<f32>,         // xyz = mid
    sky_horizon: vec4<f32>,     // xyz = horizon, w = is_night
    fog_params: vec4<f32>,      // xyz = fog_color, w = fog_start
    fog_extra: vec4<f32>,       // x = fog_end, y = screen_w, z = screen_h, w = speed_pulse
    sun_glow: vec4<f32>,        // xyz = glow color
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var road_tex: texture_2d<f32>;
@group(1) @binding(1) var road_samp: sampler;

// ---------- 1. ATMOSPHERIC SKY DOME (Full-screen triangle) ----------
struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: SkyOut;
    out.ndc = pts[vid];
    out.pos = vec4<f32>(pts[vid], 1.0, 1.0);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let wp = g.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let dir = normalize(wp.xyz / max(wp.w, 0.0001) - g.camera_pos.xyz);
    let h = clamp(dir.y, -0.05, 1.0);

    // Smooth 3-band Rayleigh/Mie atmospheric gradient
    var col = mix(g.sky_horizon.xyz, g.sky_mid.xyz, smoothstep(0.0, 0.28, h));
    col = mix(col, g.sky_top.xyz, smoothstep(0.18, 0.78, h));

    // Smooth Mie sun/moon scattering aureole + crisp disc
    let sdir = normalize(g.sun_dir.xyz);
    let sdot = max(dot(dir, sdir), 0.0);
    let halo = pow(sdot, 7.0) * 0.42 + pow(sdot, 42.0) * 0.65;
    col += g.sun_glow.xyz * halo;
    let disc = smoothstep(0.9968, 0.9984, dot(dir, sdir));
    col = mix(col, g.sun_color.xyz * 1.45, disc);

    // Twinkling night stars
    if (g.sky_horizon.w > 0.5 && h > 0.04) {
        let s_uv = floor(dir.xz / max(dir.y + 0.15, 0.15) * 145.0);
        let rn = hash21(s_uv);
        if (rn > 0.992) {
            let tw = 0.6 + 0.4 * sin(g.camera_pos.w * 4.5 + rn * 999.0);
            col += vec3<f32>(0.9, 0.94, 1.0) * tw * smoothstep(0.04, 0.25, h) * 0.95;
        }
    }

    // Soft drifting procedural cloud bands
    if (h > 0.03) {
        let t = g.camera_pos.w;
        let cuv = dir.xz / (h + 0.14) * 0.75 + vec2<f32>(t * 0.015, t * 0.006);
        let n = vnoise(cuv) * 0.6 + vnoise(cuv * 2.1 + 3.7) * 0.4;
        let cloud_mask = smoothstep(0.48, 0.80, n) * smoothstep(0.03, 0.18, h) * (1.0 - smoothstep(0.6, 0.98, h));
        let c_tint = mix(g.sky_horizon.xyz, g.sun_color.xyz, 0.25 + halo * 0.5);
        let c_alpha = select(0.45, 0.18, g.sky_horizon.w > 0.5);
        col = mix(col, c_tint, cloud_mask * c_alpha);
    }

    // Storm lightning flash
    col += vec3<f32>(0.75, 0.85, 1.0) * g.sun_dir.w * 0.85;

    // Anti-banding dither (±0.5/255)
    let dith = (hash21(in.pos.xy) - 0.5) / 255.0;
    return vec4<f32>(aces(col) + dith, 1.0);
}

// ---------- 2. STATIC PBR WET/DRY WORLD SHADER ----------
struct WorldIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>, // w = mat_kind
};

struct WorldOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_world(in: WorldIn) -> WorldOut {
    var out: WorldOut;
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.uv = in.uv;
    out.color = in.color;
    out.clip = g.view_proj * vec4<f32>(in.pos, 1.0);
    return out;
}

@fragment
fn fs_world(in: WorldOut) -> @location(0) vec4<f32> {
    let mat_kind = in.color.a;
    let N = normalize(in.normal);
    let V = normalize(g.camera_pos.xyz - in.world_pos);
    let L = normalize(g.sun_dir.xyz);
    let H = normalize(L + V);
    let dist = length(g.camera_pos.xyz - in.world_pos);
    let time = g.camera_pos.w;

    var base = in.color.rgb;
    var spec_pow = 18.0;
    var spec_str = 0.08;
    var emissive = vec3<f32>(0.0);

    if (mat_kind < 0.5) {
        // Textured highway asphalt with dynamic GGX-style wet reflection!
        let tex = textureSample(road_tex, road_samp, in.uv).rgb;
        base = tex * in.color.rgb;
        let wet = g.sun_color.w;
        // Procedural wet puddle patches along road
        let puddle = smoothstep(0.35, 0.75, vnoise(in.world_pos.xz * 0.06)) * wet;
        let ndl = max(dot(N, L), 0.0);
        let ndv = max(dot(N, V), 0.001);
        let fres = pow(1.0 - ndv, 4.0);
        let refl_sky = mix(g.sky_horizon.xyz, g.sky_mid.xyz, clamp(1.0 - V.y * 2.0, 0.0, 1.0));
        // Darken wet asphalt slightly + add Fresnel sky sheen
        base = mix(base, base * 0.62, puddle * 0.55);
        emissive += refl_sky * fres * (0.12 + puddle * 0.62);
        spec_pow = mix(24.0, 96.0, puddle);
        spec_str = 0.14 + puddle * 1.15;
        // Neon magenta/cyan curb reflection shimmer on wet night tracks
        if (g.sky_horizon.w > 0.5 && wet > 0.4) {
            let rim = smoothstep(0.28, 0.48, abs(in.uv.x - 0.5));
            let neon_c = select(vec3<f32>(0.0, 0.85, 1.0), vec3<f32>(1.0, 0.15, 0.70), in.uv.x < 0.5);
            emissive += neon_c * rim * puddle * (0.35 + 0.15 * sin(in.world_pos.z * 0.08 + time));
        }
        _ = ndl;
    } else if (mat_kind > 3.5) {
        // Animated shimmering turquoise ocean!
        let w1 = vnoise(in.world_pos.xz * 0.05 + vec2<f32>(time * 0.4, time * 0.15));
        let w2 = vnoise(in.world_pos.xz * 0.14 - vec2<f32>(time * 0.25, -time * 0.35));
        base = mix(vec3<f32>(0.04, 0.36, 0.58), vec3<f32>(0.10, 0.66, 0.84), w1 * 0.6 + w2 * 0.4);
        spec_pow = 64.0;
        spec_str = 0.85;
    } else if (mat_kind > 2.5) {
        // Emissive neon signage / lights / beacons
        emissive = base * 1.65;
    }

    let ndl = max(dot(N, L), 0.0);
    let hemi = mix(0.28, 0.58, N.y * 0.5 + 0.5);
    let ambient = mix(g.sky_mid.xyz * 0.45, g.fog_params.xyz * 0.55, 0.5) * hemi;
    let sun_spec = pow(max(dot(N, H), 0.0), spec_pow) * spec_str;
    let lit = base * (ambient + g.sun_color.xyz * (ndl * 0.92 + g.sun_dir.w * 0.55))
            + g.sun_color.xyz * sun_spec
            + emissive;

    // Atmospheric distance fog
    let fog_f = smoothstep(g.fog_params.w, g.fog_extra.x, dist);
    let out_col = mix(lit, g.fog_params.xyz + vec3<f32>(0.35) * g.sun_dir.w, fog_f * fog_f);
    return vec4<f32>(aces(out_col), 1.0);
}

// ---------- 3. HARDWARE-INSTANCED 120+ AI BIKERS / TRAFFIC / RAGDOLLS / FX ----------
struct InstIn {
    @location(4) m0: vec4<f32>,
    @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>,
    @location(7) m3: vec4<f32>,
    @location(8) tint: vec4<f32>,  // rgb = primary tint, a = hit_flash (0..1)
    @location(9) extra: vec4<f32>, // x = is_emissive_override, y = alpha
};

struct InstOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) vcolor: vec4<f32>,
    @location(3) tint: vec4<f32>,
    @location(4) extra: vec4<f32>,
};

@vertex
fn vs_inst(in: WorldIn, inst: InstIn) -> InstOut {
    let model = mat4x4<f32>(inst.m0, inst.m1, inst.m2, inst.m3);
    let wp = model * vec4<f32>(in.pos, 1.0);
    let wn = normalize((model * vec4<f32>(in.normal, 0.0)).xyz);
    var out: InstOut;
    out.world_pos = wp.xyz;
    out.normal = wn;
    out.vcolor = in.color;
    out.tint = inst.tint;
    out.extra = inst.extra;
    out.clip = g.view_proj * wp;
    return out;
}

@fragment
fn fs_inst(in: InstOut) -> @location(0) vec4<f32> {
    let N = normalize(in.normal);
    let V = normalize(g.camera_pos.xyz - in.world_pos);
    let L = normalize(g.sun_dir.xyz);
    let H = normalize(L + V);
    let dist = length(g.camera_pos.xyz - in.world_pos);

    // Parts with bright vertex color (>0.82) receive instance tint (fairing/body/jacket)
    let is_tintable = step(0.80, max(in.vcolor.r, max(in.vcolor.g, in.vcolor.b))) * (1.0 - step(2.5, in.vcolor.a));
    var base = mix(in.vcolor.rgb, in.vcolor.rgb * in.tint.rgb, is_tintable);

    // Emissive lights, nitro flames, sparks, police beacons
    if (in.vcolor.a > 2.5 || in.extra.x > 0.5) {
        let em = mix(base, in.tint.rgb, step(0.5, in.extra.x)) * 1.85;
        let fog_f = smoothstep(g.fog_params.w, g.fog_extra.x, dist);
        return vec4<f32>(aces(mix(em, g.fog_params.xyz, fog_f * 0.4)), in.extra.y);
    }

    let ndl = max(dot(N, L), 0.0);
    let hemi = mix(0.32, 0.65, N.y * 0.5 + 0.5);
    let ambient = mix(g.sky_mid.xyz * 0.48, g.fog_params.xyz * 0.55, 0.5) * hemi;
    let spec = pow(max(dot(N, H), 0.0), 42.0) * 0.52;
    let rim = pow(1.0 - max(dot(N, V), 0.0), 3.0) * 0.22;
    var lit = base * (ambient + g.sun_color.xyz * (ndl * 0.95 + 0.14 + g.sun_dir.w * 0.5))
            + g.sun_color.xyz * spec
            + g.sky_horizon.xyz * rim;

    // Bright white/amber combat hit flash
    lit = mix(lit, vec3<f32>(1.8, 1.3, 0.6), in.tint.a);

    let fog_f = smoothstep(g.fog_params.w, g.fog_extra.x, dist);
    let out_col = mix(lit, g.fog_params.xyz + vec3<f32>(0.3) * g.sun_dir.w, fog_f * fog_f);
    return vec4<f32>(aces(out_col), in.extra.y);
}

// ---------- 4. CRISP 2D GPU OVERLAY HUD SHADER (Anti-Aliased TrueType + Shapes in 1 Draw!) ----------
@group(1) @binding(0) var hud_tex: texture_2d<f32>;
@group(1) @binding(1) var hud_samp: sampler;

struct HudIn {
    @location(0) pos: vec2<f32>, // screen pixels
    @location(1) uv: vec2<f32>,  // atlas uv (solid shapes sample white_uv)
    @location(2) color: vec4<f32>,
};

struct HudOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_hud(in: HudIn) -> HudOut {
    let ndc = vec2<f32>(
        (in.pos.x / max(g.fog_extra.y, 1.0)) * 2.0 - 1.0,
        1.0 - (in.pos.y / max(g.fog_extra.z, 1.0)) * 2.0,
    );
    var out: HudOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_hud(in: HudOut) -> @location(0) vec4<f32> {
    let cov = textureSample(hud_tex, hud_samp, in.uv);
    return vec4<f32>(in.color.rgb * cov.rgb, in.color.a * cov.a);
}
