//! Hardware-accelerated DX12 / Vulkan `wgpu 31` renderer for ROAD THRASH: WGSL.
//!
//! Renders:
//! 1. Full-screen atmospheric WGSL sky dome (Rayleigh/Mie, clouds, stars, lightning)
//! 2. Frustum-culled textured road, terrain, ocean and scenery tiles
//! 3. Hardware-instanced 120+ AI bikers (1 draw call!), traffic, hero bike/rider,
//!    flashing police lightbars, weapons, tumbling physics ragdolls, pickups
//! 4. Translucent FX pass (nitro flames, combat sparks, weather streaks, pickup glows)
//! 5. Anti-aliased TrueType and vector HUD overlay
//!
//! Supports both windowed real-time rendering (`winit 0.30`) and headless offscreen
//! 1920x1080 PNG snapshot readback via a zero-dependency stored-block PNG encoder.

use crate::catalog::{weapon_def, GameScreen, WeatherKind, WeaponId, BIKES};
use crate::hud::{HudBuilder, HudVertex};
use crate::font_atlas::FontAtlas;
use std::collections::{BTreeMap, VecDeque};
use crate::meshes::MeshLibrary;
use crate::physics::{mix, GameState};
use crate::world::{MeshData, StaticVertex, WorldData};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],  // xyz = eye, w = time
    sun_dir: [f32; 4],     // xyz = normalized toward sun, w = lightning
    sun_color: [f32; 4],   // xyz = sun light, w = wetness
    sky_top: [f32; 4],     // xyz = top
    sky_mid: [f32; 4],     // xyz = mid
    sky_horizon: [f32; 4], // xyz = horizon, w = is_night
    fog_params: [f32; 4],  // xyz = fog_color, w = fog_start
    fog_extra: [f32; 4],   // x = fog_end, y = screen_w, z = screen_h, w = speed_pulse
    sun_glow: [f32; 4],    // xyz = glow color
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct InstanceRaw {
    m0: [f32; 4],
    m1: [f32; 4],
    m2: [f32; 4],
    m3: [f32; 4],
    tint: [f32; 4],  // rgb = primary tint, a = hit_flash (0..1)
    extra: [f32; 4], // x = is_emissive_override, y = alpha
}

impl InstanceRaw {
    #[inline]
    fn new(mat: Mat4, tint: [f32; 3], hit_flash: f32, emissive: bool, alpha: f32) -> Self {
        let cols = mat.to_cols_array_2d();
        Self {
            m0: cols[0],
            m1: cols[1],
            m2: cols[2],
            m3: cols[3],
            tint: [tint[0], tint[1], tint[2], hit_flash],
            extra: [if emissive { 1.0 } else { 0.0 }, alpha, 0.0, 0.0],
        }
    }
}

struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    index_count: u32,
}

impl GpuMesh {
    fn from_data(device: &wgpu::Device, label: &str, data: &MeshData) -> Self {
        let vbytes: &[u8] = if data.vertices.is_empty() {
            bytemuck::cast_slice(&[StaticVertex {
                pos: [0.0; 3],
                normal: [0.0, 1.0, 0.0],
                uv: [0.0; 2],
                color: [0.0; 4],
            }])
        } else {
            bytemuck::cast_slice(&data.vertices)
        };
        let ibytes: &[u8] = if data.indices.is_empty() {
            bytemuck::cast_slice(&[0u32, 0, 0])
        } else {
            bytemuck::cast_slice(&data.indices)
        };
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: vbytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: ibytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            vbuf,
            ibuf,
            index_count: if data.indices.is_empty() { 0 } else { data.indices.len() as u32 },
        }
    }
}

struct StaticTile {
    min: Vec3,
    max: Vec3,
    indices: std::ops::Range<u32>,
}

impl StaticTile {
    fn visible(&self, planes: &[Vec4; 6]) -> bool {
        planes.iter().all(|plane| {
            let support = Vec3::new(
                if plane.x >= 0.0 { self.max.x } else { self.min.x },
                if plane.y >= 0.0 { self.max.y } else { self.min.y },
                if plane.z >= 0.0 { self.max.z } else { self.min.z },
            );
            plane.dot(support.extend(1.0)) >= 0.0
        })
    }
}

struct StaticMesh {
    gpu: GpuMesh,
    tiles: Vec<StaticTile>,
    visible: Vec<usize>,
}

impl StaticMesh {
    fn upload(device: &wgpu::Device, label: &str, data: &MeshData) -> Self {
        const TILE_METERS: f32 = 128.0;
        let mut bins = BTreeMap::<(i32, i32), (Vec3, Vec3, Vec<u32>)>::new();
        for triangle in data.indices.chunks_exact(3) {
            let a = Vec3::from_array(data.vertices[triangle[0] as usize].pos);
            let b = Vec3::from_array(data.vertices[triangle[1] as usize].pos);
            let c = Vec3::from_array(data.vertices[triangle[2] as usize].pos);
            let center = (a + b + c) / (3.0 * TILE_METERS);
            let key = (center.x.floor() as i32, center.z.floor() as i32);
            let (min, max, indices) = bins.entry(key).or_insert((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY), Vec::new()));
            *min = min.min(a.min(b).min(c));
            *max = max.max(a.max(b).max(c));
            indices.extend_from_slice(triangle);
        }
        let mut indexed = MeshData {
            vertices: data.vertices.clone(),
            indices: Vec::with_capacity(data.indices.len()),
        };
        let mut tiles = Vec::with_capacity(bins.len());
        for (_, (min, max, indices)) in bins {
            let start = indexed.indices.len() as u32;
            indexed.indices.extend(indices);
            tiles.push(StaticTile { min, max, indices: start..indexed.indices.len() as u32 });
        }
        Self {
            gpu: GpuMesh::from_data(device, label, &indexed),
            visible: Vec::with_capacity(tiles.len()),
            tiles,
        }
    }

    fn cull(&mut self, planes: &[Vec4; 6], camera: Vec3) {
        self.visible.clear();
        self.visible.extend(self.tiles.iter().enumerate().filter_map(|(index, tile)| {
            tile.visible(planes).then_some(index)
        }));
        self.visible.sort_unstable_by(|&a, &b| {
            let distance_sq = |index: usize| {
                let tile = &self.tiles[index];
                camera.distance_squared(camera.clamp(tile.min, tile.max))
            };
            distance_sq(a).total_cmp(&distance_sq(b))
        });
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.visible.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, self.gpu.vbuf.slice(..));
        pass.set_index_buffer(self.gpu.ibuf.slice(..), wgpu::IndexFormat::Uint32);
        for &tile in &self.visible {
            pass.draw_indexed(self.tiles[tile].indices.clone(), 0, 0..1);
        }
    }
}

struct GpuMeshes {
    bike_lod: GpuMesh,
    bike_body: GpuMesh,
    rider_torso: GpuMesh,
    cop_lightbar: GpuMesh,
    weapon_chain: GpuMesh,
    weapon_bat: GpuMesh,
    weapon_katana: GpuMesh,
    traffic_sedan: GpuMesh,
    traffic_muscle: GpuMesh,
    traffic_van: GpuMesh,
    traffic_semi: GpuMesh,
    traffic_police: GpuMesh,
    ragdoll_part: GpuMesh,
    unit_box: GpuMesh,
}

impl GpuMeshes {
    fn upload(device: &wgpu::Device, lib: &MeshLibrary) -> Self {
        Self {
            bike_lod: GpuMesh::from_data(device, "bike_lod", &lib.bike_lod),
            bike_body: GpuMesh::from_data(device, "bike_body", &lib.bike_body),
            rider_torso: GpuMesh::from_data(device, "rider_torso", &lib.rider_torso),
            cop_lightbar: GpuMesh::from_data(device, "cop_lightbar", &lib.cop_lightbar),
            weapon_chain: GpuMesh::from_data(device, "weapon_chain", &lib.weapon_chain),
            weapon_bat: GpuMesh::from_data(device, "weapon_bat", &lib.weapon_bat),
            weapon_katana: GpuMesh::from_data(device, "weapon_katana", &lib.weapon_katana),
            traffic_sedan: GpuMesh::from_data(device, "traffic_sedan", &lib.traffic_sedan),
            traffic_muscle: GpuMesh::from_data(device, "traffic_muscle", &lib.traffic_muscle),
            traffic_van: GpuMesh::from_data(device, "traffic_van", &lib.traffic_van),
            traffic_semi: GpuMesh::from_data(device, "traffic_semi", &lib.traffic_semi),
            traffic_police: GpuMesh::from_data(device, "traffic_police", &lib.traffic_police),
            ragdoll_part: GpuMesh::from_data(device, "ragdoll_part", &lib.ragdoll_part),
            unit_box: GpuMesh::from_data(device, "unit_box", &lib.unit_box),
        }
    }
}

#[derive(Clone, Copy)]
struct InstBatch {
    opaque_start: u32,
    opaque_count: u32,
}

#[derive(Default)]
struct InstanceLists {
    bike_lod: Vec<InstanceRaw>,
    bike_body: Vec<InstanceRaw>,
    rider_torso: Vec<InstanceRaw>,
    cop_lightbar: Vec<InstanceRaw>,
    weapon_chain: Vec<InstanceRaw>,
    weapon_bat: Vec<InstanceRaw>,
    weapon_katana: Vec<InstanceRaw>,
    sedan: Vec<InstanceRaw>,
    muscle: Vec<InstanceRaw>,
    van: Vec<InstanceRaw>,
    semi: Vec<InstanceRaw>,
    police: Vec<InstanceRaw>,
    ragdoll: Vec<InstanceRaw>,
    pickups: Vec<InstanceRaw>,
    translucent: Vec<InstanceRaw>,
    all_opaque: Vec<InstanceRaw>,
}

impl InstanceLists {
    fn clear(&mut self) {
        self.bike_lod.clear();
        self.bike_body.clear();
        self.rider_torso.clear();
        self.cop_lightbar.clear();
        self.weapon_chain.clear();
        self.weapon_bat.clear();
        self.weapon_katana.clear();
        self.sedan.clear();
        self.muscle.clear();
        self.van.clear();
        self.semi.clear();
        self.police.clear();
        self.ragdoll.clear();
        self.pickups.clear();
        self.translucent.clear();
        self.all_opaque.clear();
    }
}

pub struct Renderer {
    pub backend_name: &'static str,
    pub adapter_name: String,
    pub width: u32,
    pub height: u32,

    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    offscreen_tex: Option<wgpu::Texture>,
    offscreen_view: Option<wgpu::TextureView>,
    format: wgpu::TextureFormat,
    low_latency_mode: wgpu::PresentMode,
    scale_pct: u8,
    scene_view: Option<wgpu::TextureView>,
    scene_blitter: wgpu::util::TextureBlitter,
    scene_size: (u32, u32),

    device: wgpu::Device,
    queue: wgpu::Queue,
    depth_view: wgpu::TextureView,

    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    road_bgl: wgpu::BindGroupLayout,
    road_sampler: wgpu::Sampler,
    road_bg: wgpu::BindGroup,
    road_mesh: StaticMesh,
    scenery_mesh: StaticMesh,

    sky_pipe: wgpu::RenderPipeline,
    world_pipe: wgpu::RenderPipeline,
    inst_opaque_pipe: wgpu::RenderPipeline,
    inst_trans_pipe: wgpu::RenderPipeline,
    hud_pipe: wgpu::RenderPipeline,
    hud_atlas: FontAtlas,
    hud_bg: wgpu::BindGroup,
    frame_history: VecDeque<f32>,
    frame_percentiles: [f32; 3],

    meshes: GpuMeshes,
    inst_buf: wgpu::Buffer,
    inst_cap: usize,
    trans_buf: wgpu::Buffer,
    trans_cap: usize,
    hud_buf: wgpu::Buffer,
    hud_cap: usize,
    lists: InstanceLists,

    pub last_view_proj: Mat4,
}

impl Renderer {
    pub fn new_windowed(window: Arc<Window>, world: &WorldData, backend: u8) -> Result<Self, String> {
        let size = window.inner_size();
        let w = size.width.max(1);
        let h = size.height.max(1);

        let instance = create_instance(backend);
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("create_surface failed: {e}"))?;

        let (adapter, device, queue, backend_name, adapter_name) =
            pollster::block_on(request_device(&instance, Some(&surface)))?;

        let caps = surface.get_capabilities(&adapter);
        // Shaders output ACES-tonemapped color directly, so prefer non-sRGB Unorm format.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .unwrap_or(caps.formats[0]);

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if caps.present_modes.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else if caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::Fifo
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: w,
            height: h,
            present_mode,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let mut renderer = Self::finish_init(
            device,
            queue,
            backend_name,
            adapter_name,
            w,
            h,
            format,
            Some(surface),
            Some(config),
            None,
            None,
            world,
        );
        renderer.low_latency_mode = present_mode;
        Ok(renderer)
    }

    pub fn new_headless(width: u32, height: u32, world: &WorldData, backend: u8) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let instance = create_instance(backend);
        let (_adapter, device, queue, backend_name, adapter_name) =
            pollster::block_on(request_device(&instance, None))?;

        let format = wgpu::TextureFormat::Rgba8Unorm;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_color"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self::finish_init(
            device,
            queue,
            backend_name,
            adapter_name,
            w,
            h,
            format,
            None,
            None,
            Some(tex),
            Some(view),
            world,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_init(
        device: wgpu::Device,
        queue: wgpu::Queue,
        backend_name: &'static str,
        adapter_name: String,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        surface: Option<wgpu::Surface<'static>>,
        surface_config: Option<wgpu::SurfaceConfiguration>,
        offscreen_tex: Option<wgpu::Texture>,
        offscreen_view: Option<wgpu::TextureView>,
        world: &WorldData,
    ) -> Self {
        let depth_view = create_depth_view(&device, width, height);

        let globals_init = Globals {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0; 4],
            sun_dir: [0.0, 0.5, -0.86, 0.0],
            sun_color: [1.0, 0.95, 0.85, 0.0],
            sky_top: [0.1, 0.2, 0.5, 0.0],
            sky_mid: [0.4, 0.5, 0.7, 0.0],
            sky_horizon: [0.8, 0.7, 0.6, 0.0],
            fog_params: [0.7, 0.7, 0.8, 80.0],
            fog_extra: [500.0, width as f32, height as f32, 0.0],
            sun_glow: [1.0, 0.6, 0.2, 0.0],
        };
        let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::bytes_of(&globals_init),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let globals_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals_bg"),
            layout: &globals_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });

        let road_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("road_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let road_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("road_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 1,
            ..Default::default()
        });

        let (road_mesh, scenery_mesh, road_bg) =
            upload_world_resources(&device, &queue, &road_bgl, &road_sampler, world);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("road_thrash_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });

        let world_vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<StaticVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 3 },
            ],
        };
        let inst_vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceRaw>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 4 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 5 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 6 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 7 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 8 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 80, shader_location: 9 },
            ],
        };
        let hud_vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HudVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 8, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 2 },
            ],
        };

        let layout_globals_only = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("layout_globals"),
            bind_group_layouts: &[Some(&globals_bgl)],
            immediate_size: 0,
        });
        let layout_world = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("layout_world"),
            bind_group_layouts: &[Some(&globals_bgl), Some(&road_bgl)],
            immediate_size: 0,
        });

        let sky_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky_pipe"),
            layout: Some(&layout_globals_only),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_sky"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let world_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("world_pipe"),
            layout: Some(&layout_world),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_world"),
                buffers: &[Some(world_vlayout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_world"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let inst_opaque_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("inst_opaque_pipe"),
            layout: Some(&layout_globals_only),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_inst"),
                buffers: &[Some(world_vlayout.clone()), Some(inst_vlayout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_inst"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let inst_trans_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("inst_trans_pipe"),
            layout: Some(&layout_globals_only),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_inst"),
                buffers: &[Some(world_vlayout), Some(inst_vlayout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_inst"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // The atlas and road texture both use a filterable 2D texture and sampler.
        let mut hud_atlas = FontAtlas::build();
        let atlas_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("hud_atlas"),
                size: wgpu::Extent3d { width: hud_atlas.size, height: hud_atlas.size, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &hud_atlas.rgba,
        );
        hud_atlas.rgba = Vec::new();
        let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let hud_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud_atlas_group"),
            layout: &road_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas_tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&atlas_sampler) },
            ],
        });
        let hud_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud_pipe"),
            layout: Some(&layout_world),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_hud"),
                buffers: &[Some(hud_vlayout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_hud"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let lib = MeshLibrary::build();
        let meshes = GpuMeshes::upload(&device, &lib);

        let inst_cap = 1024;
        let trans_cap = 2048;
        let hud_cap = 32_768;
        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("inst_buf"),
            size: (inst_cap * std::mem::size_of::<InstanceRaw>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let trans_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trans_buf"),
            size: (trans_cap * std::mem::size_of::<InstanceRaw>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hud_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud_buf"),
            size: (hud_cap * std::mem::size_of::<HudVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let scene_blitter = wgpu::util::TextureBlitterBuilder::new(&device, format)
            .sample_type(wgpu::FilterMode::Linear)
            .build();
        Self {
            backend_name,
            adapter_name,
            width,
            height,
            surface,
            surface_config,
            offscreen_tex,
            offscreen_view,
            format,
            low_latency_mode: wgpu::PresentMode::Fifo,
            scale_pct: 100,
            scene_view: None,
            scene_blitter,
            scene_size: (width, height),
            device,
            queue,
            depth_view,
            globals_buf,
            globals_bg,
            road_bgl,
            road_sampler,
            road_bg,
            road_mesh,
            scenery_mesh,
            sky_pipe,
            world_pipe,
            inst_opaque_pipe,
            inst_trans_pipe,
            hud_pipe,
            hud_atlas,
            hud_bg,
            frame_history: VecDeque::with_capacity(160),
            frame_percentiles: [0.0; 3],
            meshes,
            inst_buf,
            inst_cap,
            trans_buf,
            trans_cap,
            hud_buf,
            hud_cap,
            lists: InstanceLists::default(),
            last_view_proj: Mat4::IDENTITY,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        self.rebuild_scene_target();
        if let (Some(surf), Some(cfg)) = (&self.surface, &mut self.surface_config) {
            cfg.width = width;
            cfg.height = height;
            surf.configure(&self.device, cfg);
        }
    }

    pub fn apply_display_settings(&mut self, frame_pacing: u8, scale_pct: u8) {
        if let (Some(surface), Some(config)) = (&self.surface, &mut self.surface_config) {
            let mode = if frame_pacing == 1 {
                wgpu::PresentMode::Fifo
            } else {
                self.low_latency_mode
            };
            if config.present_mode != mode {
                config.present_mode = mode;
                surface.configure(&self.device, config);
            }
        }
        if self.scale_pct != scale_pct {
            self.scale_pct = scale_pct;
            self.rebuild_scene_target();
        }
    }

    fn rebuild_scene_target(&mut self) {
        let limit = self.device.limits().max_texture_dimension_2d;
        let scale = f32::from(self.scale_pct) / 100.0;
        let scale = scale.min(limit as f32 / self.width.max(self.height) as f32);
        let width = (self.width as f32 * scale).round().max(1.0) as u32;
        let height = (self.height as f32 * scale).round().max(1.0) as u32;
        self.scene_size = (width, height);
        self.depth_view = create_depth_view(&self.device, width, height);
        self.scene_view = if (width, height) == (self.width, self.height) {
            None
        } else {
            let scene = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("scaled_scene"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            Some(scene.create_view(&Default::default()))
        };
    }

    pub fn record_frame(&mut self, elapsed_ms: f32, refresh_percentiles: bool) {
        if self.frame_history.len() == 160 {
            self.frame_history.pop_front();
        }
        self.frame_history.push_back(elapsed_ms);
        if refresh_percentiles {
            let mut sorted = [0.0_f32; 160];
            let count = self.frame_history.len();
            for (target, source) in sorted.iter_mut().zip(&self.frame_history) {
                *target = *source;
            }
            sorted[..count].sort_unstable_by(f32::total_cmp);
            self.frame_percentiles = [0.50, 0.95, 0.99]
                .map(|percentile| sorted[(count as f32 * percentile).ceil() as usize - 1]);
        }
    }

    pub fn rebuild_world(&mut self, world: &WorldData) {
        let (road_mesh, scenery_mesh, road_bg) =
            upload_world_resources(&self.device, &self.queue, &self.road_bgl, &self.road_sampler, world);
        self.road_mesh = road_mesh;
        self.scenery_mesh = scenery_mesh;
        self.road_bg = road_bg;
    }

    pub fn render_windowed(&mut self, state: &mut GameState, hud: &mut HudBuilder, fps: f32, frame_ms: f32) -> bool {
        if state.world_dirty {
            self.rebuild_world(&state.world);
            state.world_dirty = false;
        }
        let surface = self.surface.as_ref().expect("windowed surface missing");
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if let (Some(surf), Some(cfg)) = (&self.surface, &self.surface_config) {
                    surf.configure(&self.device, cfg);
                }
                return true;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded => return true,
            wgpu::CurrentSurfaceTexture::Validation => return false,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.encode_and_submit(state, hud, fps, frame_ms, &view, None);
        self.queue.present(frame);
        true
    }

    pub fn render_headless_to_png(&mut self, state: &mut GameState, hud: &mut HudBuilder, fps: f32, frame_ms: f32, path: &Path) -> Result<(), String> {
        if state.world_dirty {
            self.rebuild_world(&state.world);
            state.world_dirty = false;
        }
        let view = self.offscreen_view.as_ref().ok_or("headless view missing")?.clone();
        let tex = self.offscreen_tex.as_ref().ok_or("headless tex missing")?.clone();
        let bytes_per_row_unpadded = self.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = ((bytes_per_row_unpadded + align - 1) / align) * align;
        let buf_size = (padded_row * self.height) as u64;

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback_staging"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        self.encode_and_submit(state, hud, fps, frame_ms, &view, Some((&tex, &staging, padded_row)));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| format!("map recv error: {e}"))?
            .map_err(|e| format!("map failed: {e}"))?;

        let data = slice.get_mapped_range().map_err(|e| format!("map range error: {e}"))?;
        let mut rgba = Vec::with_capacity((self.width * self.height * 4) as usize);
        for y in 0..self.height as usize {
            let start = y * padded_row as usize;
            let end = start + bytes_per_row_unpadded as usize;
            rgba.extend_from_slice(&data[start..end]);
        }
        drop(data);
        staging.unmap();

        write_png_rgba(path, self.width, self.height, &rgba).map_err(|e| format!("PNG write failed: {e}"))
    }

    pub fn render_headless_bench(&mut self, state: &mut GameState, hud: &mut HudBuilder, fps: f32, frame_ms: f32) -> Result<std::time::Duration, String> {
        if state.world_dirty {
            self.rebuild_world(&state.world);
            state.world_dirty = false;
        }
        let view = self.offscreen_view.as_ref().expect("headless view missing").clone();
        self.encode_and_submit(state, hud, fps, frame_ms, &view, None);
        let start = std::time::Instant::now();
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU synchronization failed: {e}"))?;
        Ok(start.elapsed())
    }

    fn encode_and_submit(
        &mut self,
        state: &GameState,
        hud: &mut HudBuilder,
        fps: f32,
        frame_ms: f32,
        color_view: &wgpu::TextureView,
        copy_out: Option<(&wgpu::Texture, &wgpu::Buffer, u32)>,
    ) {
        let aspect = (self.width as f32) / (self.height as f32).max(1.0);
        let proj = perspective_rh_zo(state.cam_fov.to_radians(), aspect, 0.2, 1200.0);
        let view = look_at_rh(state.cam_pos, state.cam_target, state.cam_up);
        let view_proj = proj * view;
        let inv_view_proj = view_proj.inverse();
        self.last_view_proj = view_proj;

        let pal = &state.world.track.palette;
        let in_garage = state.screen == GameScreen::Garage;
        if !in_garage {
            // WebGPU clip space uses -w..w for x/y and 0..w for depth.
            let x = view_proj.row(0);
            let y = view_proj.row(1);
            let z = view_proj.row(2);
            let w = view_proj.row(3);
            let planes = [w + x, w - x, w + y, w - y, z, w - z];
            self.road_mesh.cull(&planes, state.cam_pos);
            self.scenery_mesh.cull(&planes, state.cam_pos);
        }
        let sun_dir = if in_garage {
            Vec3::new(0.42, 0.65, 0.63).normalize()
        } else {
            Vec3::from_array(pal.sun_dir).normalize_or_zero()
        };
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_pos: [state.cam_pos.x, state.cam_pos.y, state.cam_pos.z, state.ui_time],
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, if in_garage || state.settings.reduce_motion { 0.0 } else { state.lightning }],
            sun_color: if in_garage {
                [1.05, 1.02, 1.15, 0.0]
            } else {
                [pal.sun_light[0], pal.sun_light[1], pal.sun_light[2], pal.wetness]
            },
            sky_top: if in_garage { [0.03, 0.04, 0.10, 0.0] } else { [pal.sky_top[0], pal.sky_top[1], pal.sky_top[2], 0.0] },
            sky_mid: if in_garage { [0.08, 0.09, 0.18, 0.0] } else { [pal.sky_mid[0], pal.sky_mid[1], pal.sky_mid[2], 0.0] },
            sky_horizon: if in_garage {
                [0.18, 0.16, 0.30, 1.0]
            } else {
                [pal.sky_horizon[0], pal.sky_horizon[1], pal.sky_horizon[2], if pal.is_night { 1.0 } else { 0.0 }]
            },
            fog_params: [pal.fog_color[0], pal.fog_color[1], pal.fog_color[2], pal.fog_start],
            fog_extra: [pal.fog_end, self.width as f32, self.height as f32, if state.nitro_active > 0.0 { 1.0 } else { 0.0 }],
            sun_glow: if in_garage { [0.55, 0.32, 0.95, 0.0] } else { [pal.sun_glow[0], pal.sun_glow[1], pal.sun_glow[2], 0.0] },
        };
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));

        // Build all GPU instance batches (1 draw call for all 120 AI bikers!)
        self.populate_instances(state);

        // Pack opaque batches tightly into single GPU buffer
        let b_lod = push_batch(&mut self.lists.all_opaque, &self.lists.bike_lod);
        let b_body = push_batch(&mut self.lists.all_opaque, &self.lists.bike_body);
        let b_rider = push_batch(&mut self.lists.all_opaque, &self.lists.rider_torso);
        let b_cop = push_batch(&mut self.lists.all_opaque, &self.lists.cop_lightbar);
        let b_chain = push_batch(&mut self.lists.all_opaque, &self.lists.weapon_chain);
        let b_bat = push_batch(&mut self.lists.all_opaque, &self.lists.weapon_bat);
        let b_katana = push_batch(&mut self.lists.all_opaque, &self.lists.weapon_katana);
        let b_sedan = push_batch(&mut self.lists.all_opaque, &self.lists.sedan);
        let b_muscle = push_batch(&mut self.lists.all_opaque, &self.lists.muscle);
        let b_van = push_batch(&mut self.lists.all_opaque, &self.lists.van);
        let b_semi = push_batch(&mut self.lists.all_opaque, &self.lists.semi);
        let b_police = push_batch(&mut self.lists.all_opaque, &self.lists.police);
        let b_ragdoll = push_batch(&mut self.lists.all_opaque, &self.lists.ragdoll);
        let b_pickups = push_batch(&mut self.lists.all_opaque, &self.lists.pickups);

        let mut snap = state.snapshot(self.backend_name, fps, frame_ms, view_proj);
        if matches!(state.screen, GameScreen::Settings) || snap.show_telemetry {
            snap.adapter_name.clone_from(&self.adapter_name);
        }
        (snap.render_w, snap.render_h) = self.scene_size;
        if snap.show_telemetry {
            snap.frame_history.extend(&self.frame_history);
            [snap.p50_ms, snap.p95_ms, snap.p99_ms] = self.frame_percentiles;
            snap.total_instances = (self.lists.all_opaque.len() + self.lists.translucent.len()) as u32;
            let opaque = [b_lod, b_body, b_rider, b_cop, b_chain, b_bat, b_katana, b_sedan,
                b_muscle, b_van, b_semi, b_police, b_ragdoll, b_pickups];
            snap.draw_calls = 2 + opaque.iter().filter(|b| b.opaque_count > 0).count() as u32
                + u32::from(!self.lists.translucent.is_empty())
                + u32::from(self.scene_view.is_some());
            if !in_garage {
                snap.draw_calls += (self.road_mesh.visible.len() + self.scenery_mesh.visible.len()) as u32;
            }
        }
        hud.build(&snap, &self.hud_atlas, self.width as f32, self.height as f32);

        if self.lists.all_opaque.len() > self.inst_cap {
            self.inst_cap = (self.lists.all_opaque.len() * 2).max(1024);
            self.inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("inst_buf"),
                size: (self.inst_cap * std::mem::size_of::<InstanceRaw>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !self.lists.all_opaque.is_empty() {
            self.queue.write_buffer(&self.inst_buf, 0, bytemuck::cast_slice(&self.lists.all_opaque));
        }

        if self.lists.translucent.len() > self.trans_cap {
            self.trans_cap = (self.lists.translucent.len() * 2).max(2048);
            self.trans_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("trans_buf"),
                size: (self.trans_cap * std::mem::size_of::<InstanceRaw>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !self.lists.translucent.is_empty() {
            self.queue.write_buffer(&self.trans_buf, 0, bytemuck::cast_slice(&self.lists.translucent));
        }

        if hud.vertices.len() > self.hud_cap {
            self.hud_cap = (hud.vertices.len() * 2).max(32_768);
            self.hud_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hud_buf"),
                size: (self.hud_cap * std::mem::size_of::<HudVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !hud.vertices.is_empty() {
            self.queue.write_buffer(&self.hud_buf, 0, bytemuck::cast_slice(&hud.vertices));
        }

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.scene_view.as_ref().unwrap_or(color_view),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.02, g: 0.03, b: 0.06, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if !in_garage {
                pass.set_pipeline(&self.world_pipe);
                pass.set_bind_group(0, &self.globals_bg, &[]);
                pass.set_bind_group(1, &self.road_bg, &[]);
                self.road_mesh.draw(&mut pass);
                self.scenery_mesh.draw(&mut pass);
            }

            // 3. Hardware-instanced opaque 3D pass (120+ AI bikers in ONE draw!)
            pass.set_pipeline(&self.inst_opaque_pipe);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_vertex_buffer(1, self.inst_buf.slice(..));
            draw_batch(&mut pass, &self.meshes.bike_lod, b_lod);
            draw_batch(&mut pass, &self.meshes.bike_body, b_body);
            draw_batch(&mut pass, &self.meshes.rider_torso, b_rider);
            draw_batch(&mut pass, &self.meshes.cop_lightbar, b_cop);
            draw_batch(&mut pass, &self.meshes.weapon_chain, b_chain);
            draw_batch(&mut pass, &self.meshes.weapon_bat, b_bat);
            draw_batch(&mut pass, &self.meshes.weapon_katana, b_katana);
            draw_batch(&mut pass, &self.meshes.traffic_sedan, b_sedan);
            draw_batch(&mut pass, &self.meshes.traffic_muscle, b_muscle);
            draw_batch(&mut pass, &self.meshes.traffic_van, b_van);
            draw_batch(&mut pass, &self.meshes.traffic_semi, b_semi);
            draw_batch(&mut pass, &self.meshes.traffic_police, b_police);
            draw_batch(&mut pass, &self.meshes.ragdoll_part, b_ragdoll);
            draw_batch(&mut pass, &self.meshes.unit_box, b_pickups);

            // Shade the sky only where opaque geometry left the depth buffer clear.
            pass.set_pipeline(&self.sky_pipe);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.draw(0..3, 0..1);

            // 4. Translucent FX pass (nitro flames, sparks, pickup glows, rain/snow)
            if !self.lists.translucent.is_empty() && self.meshes.unit_box.index_count > 0 {
                pass.set_pipeline(&self.inst_trans_pipe);
                pass.set_bind_group(0, &self.globals_bg, &[]);
                pass.set_vertex_buffer(0, self.meshes.unit_box.vbuf.slice(..));
                pass.set_vertex_buffer(1, self.trans_buf.slice(..));
                pass.set_index_buffer(self.meshes.unit_box.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.meshes.unit_box.index_count, 0, 0..self.lists.translucent.len() as u32);
            }
        }

        if let Some(scene_view) = &self.scene_view {
            self.scene_blitter.copy(&self.device, &mut encoder, scene_view, color_view);
        }

        // Draw the HUD at the output resolution, independently of 3D scaling.
        if !hud.vertices.is_empty() {
            let mut hpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            hpass.set_pipeline(&self.hud_pipe);
            hpass.set_bind_group(0, &self.globals_bg, &[]);
            hpass.set_bind_group(1, &self.hud_bg, &[]);
            hpass.set_vertex_buffer(0, self.hud_buf.slice(..));
            hpass.draw(0..hud.vertices.len() as u32, 0..1);
        }

        if let Some((src_tex, dst_buf, padded_row)) = copy_out {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: src_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: dst_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_row),
                        rows_per_image: Some(self.height),
                    },
                },
                wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
            );
        }

        self.queue.submit(Some(encoder.finish()));
    }

    fn populate_instances(&mut self, state: &GameState) {
        self.lists.clear();

        if state.screen == GameScreen::Garage {
            let bike = BIKES[state.garage_idx];
            let yaw = 2.40 + if state.settings.reduce_motion { 0.0 } else { (state.ui_time * 0.55).sin() * 0.42 };
            let mat = Mat4::from_translation(Vec3::new(-0.25, 0.0, 0.0)) * Mat4::from_rotation_y(yaw);
            self.lists.bike_body.push(InstanceRaw::new(mat, bike.primary, 0.0, false, 1.0));
            self.lists.rider_torso.push(InstanceRaw::new(mat, bike.suit, 0.0, false, 1.0));
            // Sleek dark metallic showroom turntable + razor-sharp neon rim glow underneath
            let ped = Mat4::from_translation(Vec3::new(-0.25, -0.09, 0.0)) * Mat4::from_scale(Vec3::new(3.6, 0.18, 3.6));
            self.lists.pickups.push(InstanceRaw::new(ped, [0.09, 0.11, 0.16], 0.0, false, 1.0));
            let rim = Mat4::from_translation(Vec3::new(-0.25, -0.11, 0.0)) * Mat4::from_scale(Vec3::new(3.86, 0.06, 3.86));
            self.lists.pickups.push(InstanceRaw::new(rim, bike.accent, 0.0, true, 1.0));
            let floor_disc = Mat4::from_translation(Vec3::new(0.0, -0.22, 0.0)) * Mat4::from_scale(Vec3::new(26.0, 0.12, 26.0));
            self.lists.pickups.push(InstanceRaw::new(floor_disc, [0.04, 0.05, 0.09], 0.0, false, 1.0));
            return;
        }

        let a = state.interp_alpha;
        let ps_s = mix(state.prev_player_s, state.player_s, a);
        let ps_lat = mix(state.prev_player_lat, state.player_lat, a);
        let ps_h = mix(state.prev_player_h, state.player_h, a);
        let ps_lean = mix(state.prev_player_lean, state.player_lean, a);
        let ps = state.world.sample_road(ps_s);
        let bike = BIKES[state.selected_bike];

        // Hero player bike + sculpted rider
        if state.ragdoll_timer <= 0.0 {
            let pmat = GameState::road_mat(&ps, ps_lat, ps_h, ps_lean);
            self.lists.bike_body.push(InstanceRaw::new(pmat, bike.primary, state.hit_flash, false, 1.0));
            self.lists.rider_torso.push(InstanceRaw::new(pmat, bike.suit, state.hit_flash, false, 1.0));

            // Player active weapon mesh on swing or equipped
            if state.weapon != WeaponId::Fists {
                let side = if state.strike_dir != 0 { state.strike_dir as f32 } else { 1.0 };
                let prog = if state.strike_timer > 0.0 {
                    1.0 - (state.strike_timer / state.strike_dur.max(0.05)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let swing_yaw = if state.strike_timer > 0.0 {
                    side * (-0.5 + prog * 2.4)
                } else {
                    side * -0.25
                };
                let wmat = pmat
                    * Mat4::from_translation(Vec3::new(side * 0.44, 1.18, -0.15))
                    * Mat4::from_rotation_y(swing_yaw)
                    * Mat4::from_rotation_x(if state.strike_timer > 0.0 { -0.2 } else { 0.45 });
                let wc = weapon_def(state.weapon).color;
                match state.weapon {
                    WeaponId::Chain => self.lists.weapon_chain.push(InstanceRaw::new(wmat, wc, 0.0, false, 1.0)),
                    WeaponId::Bat | WeaponId::Pipe | WeaponId::Crowbar => self.lists.weapon_bat.push(InstanceRaw::new(wmat, wc, 0.0, false, 1.0)),
                    WeaponId::Katana => self.lists.weapon_katana.push(InstanceRaw::new(wmat, wc, 0.0, false, 1.0)),
                    WeaponId::Fists => {}
                }
            }

            // Tapered 3-stage twin afterburner nitro jet flames!
            if state.nitro_active > 0.0 {
                let flicker = 0.85 + 0.35 * (state.ui_time * 58.0).sin().abs();
                for sx in [-0.155f32, 0.155f32] {
                    let outer = pmat
                        * Mat4::from_translation(Vec3::new(sx, 0.52, 1.38 + flicker * 0.34))
                        * Mat4::from_scale(Vec3::new(0.095, 0.095, 0.82 * flicker));
                    self.lists.translucent.push(InstanceRaw::new(outer, [0.10, 0.72, 1.0], 0.0, true, 0.52));
                    let mid = pmat
                        * Mat4::from_translation(Vec3::new(sx, 0.52, 1.24 + flicker * 0.20))
                        * Mat4::from_scale(Vec3::new(0.068, 0.068, 0.52 * flicker));
                    self.lists.translucent.push(InstanceRaw::new(mid, [0.28, 0.96, 1.0], 0.0, true, 0.82));
                    let core = pmat
                        * Mat4::from_translation(Vec3::new(sx, 0.52, 1.12 + flicker * 0.10))
                        * Mat4::from_scale(Vec3::new(0.044, 0.044, 0.28 * flicker));
                    self.lists.translucent.push(InstanceRaw::new(core, [1.0, 0.97, 0.85], 0.0, true, 0.96));
                }
            }
        }

        // ALL 120+ AI bikers — rendered via ONE hardware-instanced draw call!
        let fog_end = state.world.track.palette.fog_end + 80.0;
        let flash_phase = (state.ui_time * 4.0).sin() > 0.0;
        for b in &state.bikers {
            if b.knocked_out {
                continue;
            }
            let bs = mix(b.prev_s, b.s, a);
            let rel = bs - ps_s;
            if rel < -36.0 || rel > fog_end {
                continue;
            }
            let blat = mix(b.prev_lat, b.lat, a);
            let blean = mix(b.prev_lean, b.lean, a);
            let rs = state.world.sample_road(bs);
            let bpos = rs.pos + rs.right * blat + rs.up * 0.8;
            // Prevent trailing bikers directly in front of the camera lens from blocking the view
            if bpos.distance_squared(state.cam_pos) < 36.0 && rel < -0.5 {
                continue;
            }
            let mat = GameState::road_mat(&rs, blat, 0.0, blean);

            if rel.abs() < 48.0 || b.is_cop {
                self.lists.bike_body.push(InstanceRaw::new(mat, b.color, b.hit_flash, false, 1.0));
                self.lists.rider_torso.push(InstanceRaw::new(
                    mat,
                    if b.is_cop { [0.12, 0.18, 0.34] } else { [b.color[0] * 0.75, b.color[1] * 0.75, b.color[2] * 0.75] },
                    b.hit_flash,
                    false,
                    1.0,
                ));
                if b.is_cop {
                    let lb_mat = mat
                        * Mat4::from_translation(Vec3::new(0.0, 1.02, 0.78))
                        * Mat4::from_scale(Vec3::new(0.46, 0.72, 0.72));
                    self.lists.cop_lightbar.push(InstanceRaw::new(lb_mat, [1.0, 1.0, 1.0], 0.0, false, 1.0));
                    let glow_col = if state.settings.reduce_motion {
                        [0.25, 0.42, 0.95]
                    } else if flash_phase {
                        [1.0, 0.12, 0.14]
                    } else {
                        [0.14, 0.48, 1.0]
                    };
                    let gmat = mat * Mat4::from_translation(Vec3::new(0.0, 1.18, 0.78)) * Mat4::from_scale(Vec3::new(1.1, 0.45, 0.55));
                    self.lists.translucent.push(InstanceRaw::new(gmat, glow_col, 0.0, true, 0.42));
                }
            } else {
                self.lists.bike_lod.push(InstanceRaw::new(mat, b.color, b.hit_flash, false, 1.0));
            }
        }

        // Traffic vehicles (oncoming faces +tangent -> rotated 180 deg)
        for c in &state.traffic {
            let cs = mix(c.prev_s, c.s, a);
            let rel = cs - ps_s;
            if rel < -36.0 || rel > fog_end {
                continue;
            }
            let rs = state.world.sample_road(cs);
            let mut mat = GameState::road_mat(&rs, c.lat, 0.0, 0.0);
            if c.oncoming {
                mat *= Mat4::from_rotation_y(std::f32::consts::PI);
            }
            let inst = InstanceRaw::new(mat, c.color, 0.0, false, 1.0);
            match c.kind {
                0 => self.lists.sedan.push(inst),
                1 => self.lists.muscle.push(inst),
                2 => self.lists.van.push(inst),
                3 => self.lists.semi.push(inst),
                _ => self.lists.police.push(inst),
            }
        }

        // Real tumbling multi-body physics ragdolls!
        for r in &state.ragdolls {
            let mat = Mat4::from_scale_rotation_translation(r.scale, r.rot, r.pos);
            let alpha = (r.life / 1.2).clamp(0.0, 1.0);
            self.lists.ragdoll.push(InstanceRaw::new(mat, r.color, 0.0, false, alpha));
        }

        // Floating road pickups (weapon, cash, nitro, repair)
        for p in &state.world.pickups {
            if p.taken {
                continue;
            }
            let rel = p.s - ps_s;
            if rel < -18.0 || rel > 260.0 {
                continue;
            }
            let rs = state.world.sample_road(p.s);
            let bob = 0.85 + (state.ui_time * 3.8 + p.s * 0.1).sin() * 0.22;
            let rot = state.ui_time * 2.4 + p.s * 0.05;
            let col = match p.kind {
                0 => weapon_def(p.weapon).color,
                1 => [0.22, 1.0, 0.48],
                2 => [0.16, 0.88, 1.0],
                _ => [1.0, 0.36, 0.36],
            };
            let pos = rs.pos + rs.right * p.lateral + rs.up * bob;
            let mat = Mat4::from_scale_rotation_translation(
                Vec3::splat(0.75),
                Quat::from_euler(glam::EulerRot::YXZ, rot, 0.45, 0.0),
                pos,
            );
            self.lists.pickups.push(InstanceRaw::new(mat, col, 0.0, true, 1.0));
            let halo = Mat4::from_scale_rotation_translation(
                Vec3::new(1.5, 0.06, 1.5),
                Quat::IDENTITY,
                rs.pos + rs.right * p.lateral + rs.up * 0.08,
            );
            self.lists.translucent.push(InstanceRaw::new(halo, col, 0.0, true, 0.42));
        }

        // Sparks
        for sp in &state.sparks {
            let f = (sp.life / sp.max_life).clamp(0.0, 1.0);
            let mat = Mat4::from_scale_rotation_translation(
                Vec3::new(sp.size, sp.size, sp.size * 3.5),
                Quat::IDENTITY,
                sp.pos,
            );
            self.lists.translucent.push(InstanceRaw::new(mat, sp.color, 0.0, true, f));
        }

        // Camera-centered weather particles (Rain, Snow, Storm)
        let weather = state.world.track.weather;
        if matches!(weather, WeatherKind::Rain | WeatherKind::Snow | WeatherKind::Storm) {
            let is_snow = weather == WeatherKind::Snow;
            let count = if weather == WeatherKind::Storm { 220 } else { 150 };
            let fwd = (state.cam_target - state.cam_pos).normalize_or_zero();
            let right = fwd.cross(Vec3::Y).normalize_or_zero();
            let center = state.cam_pos + fwd * 22.0;
            let t = state.ui_time;
            for i in 0..count {
                let fi = i as f32;
                let hx = fract(fi * 0.7548776 + 0.13) - 0.5;
                let hz = fract(fi * 0.5698403 + 0.37) - 0.5;
                let fall_speed = if is_snow { 0.32 } else { 1.95 };
                let hy = 1.0 - fract(fi * 0.3819660 + t * fall_speed);
                let pos = center + right * (hx * 46.0) + fwd * (hz * 38.0) + Vec3::Y * (hy * 18.0 - 4.0);
                let scale = if is_snow {
                    Vec3::splat(0.11)
                } else {
                    Vec3::new(0.03, 0.95, 0.03)
                };
                let col = if is_snow { [0.92, 0.96, 1.0] } else { [0.68, 0.80, 1.0] };
                let alpha = if is_snow { 0.72 } else { 0.36 };
                let mat = Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, pos);
                self.lists.translucent.push(InstanceRaw::new(mat, col, 0.0, true, alpha));
            }
        }
    }
}

#[inline]
fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn push_batch(dst: &mut Vec<InstanceRaw>, src: &[InstanceRaw]) -> InstBatch {
    let start = dst.len() as u32;
    dst.extend_from_slice(src);
    InstBatch { opaque_start: start, opaque_count: src.len() as u32 }
}

fn draw_batch<'a>(pass: &mut wgpu::RenderPass<'a>, mesh: &'a GpuMesh, batch: InstBatch) {
    if batch.opaque_count == 0 || mesh.index_count == 0 {
        return;
    }
    pass.set_vertex_buffer(0, mesh.vbuf.slice(..));
    pass.set_index_buffer(mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed(0..mesh.index_count, 0, batch.opaque_start..batch.opaque_start + batch.opaque_count);
}

fn perspective_rh_zo(fov_y_rad: f32, aspect: f32, z_near: f32, z_far: f32) -> Mat4 {
    let f = 1.0 / (0.5 * fov_y_rad).tan();
    let r = 1.0 / (z_near - z_far);
    Mat4::from_cols(
        glam::Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, f, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, z_far * r, -1.0),
        glam::Vec4::new(0.0, 0.0, z_far * z_near * r, 0.0),
    )
}

fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize_or_zero();
    let s = f.cross(up).normalize_or_zero();
    let u = s.cross(f);
    Mat4::from_cols(
        glam::Vec4::new(s.x, u.x, -f.x, 0.0),
        glam::Vec4::new(s.y, u.y, -f.y, 0.0),
        glam::Vec4::new(s.z, u.z, -f.z, 0.0),
        glam::Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

fn create_instance(backend: u8) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = match backend {
        1 => wgpu::Backends::VULKAN,
        2 => wgpu::Backends::DX12,
        _ => wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
    };
    wgpu::Instance::new(desc)
}

async fn request_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue, &'static str, String), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| format!("request_adapter failed: {e}"))?;

    let info = adapter.get_info();
    let backend_name = match info.backend {
        wgpu::Backend::Dx12 => "DX12",
        wgpu::Backend::Vulkan => "VULKAN",
        wgpu::Backend::Metal => "METAL",
        wgpu::Backend::Gl => "GL",
        _ => "GPU",
    };
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("road_thrash_device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            default_queue: wgpu::QueueDescriptor { label: Some("road_thrash_queue") },
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })
        .await
        .map_err(|e| format!("request_device failed: {e}"))?;

    Ok((adapter, device, queue, backend_name, info.name))
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth_tex"),
        size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn upload_world_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    road_bgl: &wgpu::BindGroupLayout,
    road_sampler: &wgpu::Sampler,
    world: &WorldData,
) -> (StaticMesh, StaticMesh, wgpu::BindGroup) {
    let road_mesh = StaticMesh::upload(device, "road_mesh", &world.road_mesh);
    let scenery_mesh = StaticMesh::upload(device, "scenery_mesh", &world.scenery_mesh);

    let sz = world.road_tex_size.max(1);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("road_tex"),
        size: wgpu::Extent3d { width: sz, height: sz, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &world.road_tex_rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(sz * 4),
            rows_per_image: Some(sz),
        },
        wgpu::Extent3d { width: sz, height: sz, depth_or_array_layers: 1 },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("road_bg"),
        layout: road_bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(road_sampler) },
        ],
    });
    (road_mesh, scenery_mesh, bg)
}

// ---------- Zero-dependency PNG encoder (stored DEFLATE blocks) ----------
fn crc32(data: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn write_chunk(out: &mut impl Write, tag: &[u8; 4], data: &[u8]) -> io::Result<()> {
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(tag)?;
    out.write_all(data)?;
    let mut crc_buf = Vec::with_capacity(4 + data.len());
    crc_buf.extend_from_slice(tag);
    crc_buf.extend_from_slice(data);
    out.write_all(&crc32(&crc_buf).to_be_bytes())?;
    Ok(())
}

fn write_png_rgba(path: &Path, w: u32, h: u32, rgba: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = BufWriter::new(File::create(path)?);
    out.write_all(b"\x89PNG\r\n\x1a\n")?;

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    write_chunk(&mut out, b"IHDR", &ihdr)?;

    let row_bytes = (w * 4) as usize;
    let mut raw = Vec::with_capacity((row_bytes + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0); // filter type None
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Wrap raw scanlines in valid zlib stream with stored (uncompressed) DEFLATE blocks
    let mut z = Vec::with_capacity(raw.len() + 64);
    z.push(0x78);
    z.push(0x01);
    let mut pos = 0usize;
    let max_blk = 65_535usize;
    while pos < raw.len() {
        let len = (raw.len() - pos).min(max_blk);
        let is_last = pos + len == raw.len();
        z.push(if is_last { 0x01 } else { 0x00 });
        let l16 = len as u16;
        z.extend_from_slice(&l16.to_le_bytes());
        z.extend_from_slice(&(!l16).to_le_bytes());
        z.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    write_chunk(&mut out, b"IDAT", &z)?;
    write_chunk(&mut out, b"IEND", &[])?;
    out.flush()
}
