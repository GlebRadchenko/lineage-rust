use crate::camera::{Camera, Frustum};
use std::collections::hash_map::Entry;
use crate::environment::{Environment, EnvironmentUniform, SkyState};
use crate::fog::{FogFrame, FogInput, FogState};
use crate::headless::CLEAR_RGBA;
use crate::pipeline::{COLOR_FORMAT, CameraUniform, CullMode, DrawContext, MATERIAL_STRIDE, MAX_STAGES, MaterialGpu, PipelineKey, Pipelines, TurnInstance, ZoneUniform};
use crate::present::Present;
use crate::skinned::{CharacterId, CharacterInstance, ObjectUniform, SkinnedVertex};
use crate::sky::{QUAD_INDICES, body_quad, flare_quad, flare_visible, lens_flare, pixel_projection, place_body, project, sky_camera};
use crate::textures::{GpuTextures, SharedView, TextureSource};
pub use crate::viewport::ViewportTarget;
use crate::ui::UiRenderer;
use crate::uploads::Uploads;
use glam::Mat4;
use killer_assets::characters::CharacterMesh;
use killer_assets::scene::sky::{Flare, SkyBodyDraw, SkyTint, flare_material};
use killer_assets::scene::actor_view::{ActorView, FrameInput, Levels, LodInput};
use killer_assets::scene::props::{lod_for, time_reactor_shows};
use killer_assets::scene::lights::{MAX_HARDWARE_LIGHTS, PointLight};
use killer_assets::scene::{texture_material, ActorCull, DrawKind, GlobalFog, MeshDraw, Pass, Scene, SectorBounds, ZoneLighting};
use ue2_level::{L2FogInfo, Placement};
use killer_assets::textures::TextureData;
use killer_assets::tiles::tile_name;
use std::sync::Arc;
use std::collections::HashMap;
use killer_ui::draw::DrawList;
use l2_catalog::{AlphaOp, BlendFactor, ColorOp, CoordSource, FogMode, Material, StageSource};
use std::num::NonZeroU64;
use wgpu::util::DeviceExt;

mod particles;
pub use particles::{EffectId, EffectPlacement, RibbonInput};
mod movers;
pub use movers::DoorSound;
mod material_upload;
mod spawned;
use material_upload::MaterialUpload;
mod radar_pass;

const OBJECT_SLOTS: u64 = 16;

struct GpuCorona {
    light: killer_assets::scene::lights::CoronaLight,
    state: crate::coronas::CoronaState,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    material: GpuMaterial,
    tile: usize,
}
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const PALETTE_MATRICES: u64 = 256;
/// The slots of the first material buffer. Every other one has as many as all before it.
const MATERIAL_SLOTS: u32 = 1024;

#[derive(Clone)]
struct PassViews {
    textures: Vec<SharedView>,
    clamps: Vec<[bool; 2]>,
    cube: SharedView,
    mask: SharedView,
    lightmap: SharedView,
}

struct GpuPass {
    key: PipelineKey,
    bind_group: wgpu::BindGroup,
    views: PassViews,
    slot: u32,
    animated: bool,
    pass: usize,
    /// `L2ColorModifier`'s stage changes this pass when the actor carries an alpha (`pipeline::modifier_class`).
    fades: bool,
}

struct GpuMaterial {
    material: Material,
    context: DrawContext,
    passes: Vec<GpuPass>,
}

/// A BSP section gathers one material from all over the map: the shadows pick its triangles by groups of eight.
const CHUNK_INDICES: usize = 24;

struct GpuDraw {
    instances: Option<wgpu::Buffer>,
    instance_count: u32,
    projector: Option<usize>,
    source: usize,
    moving: Option<movers::MovingDraw>,
    spawned: Option<u64>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    base_vertex: i32,
    first_index: u32,
    index_count: u32,
    material: GpuMaterial,
    pass: Pass,
    sort_level: u8,
    center: glam::Vec3,
    radius: f32,
    /// The world box, minimum and maximum.
    bounds: (glam::Vec3, glam::Vec3),
    /// The world boxes of each `CHUNK_INDICES` of a ground draw, empty when it has instances or moves.
    chunks: Vec<(glam::Vec3, glam::Vec3)>,
    /// Belongs to an emitter: its place and size are those of this frame's particles.
    emitted: bool,
    zone: u32,
    sector: Option<SectorBounds>,
    actor: Option<ActorCull>,
    view: Option<usize>,
    tile: usize,
}

/// Draws of one tile that follow each other in [`Renderer::draws`].
struct DrawRun {
    draws: std::ops::Range<usize>,
    /// The box around them, `None` for draws that move or belong to a sky, which has its own camera.
    bounds: Option<(glam::Vec3, glam::Vec3)>,
}

impl DrawRun {
    fn all(draws: &[GpuDraw], sky: impl Fn(&GpuDraw) -> bool) -> Vec<Self> {
        let stays = |draw: &GpuDraw| draw.moving.is_none() && !sky(draw);
        let mut start = 0;
        let run = |draws: &[GpuDraw]| {
            let own = start..start + draws.len();
            start = own.end;
            let bounds = draws.iter().map(GpuDraw::reach).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
            Self { draws: own, bounds: bounds.filter(|_| draws.first().is_some_and(stays)) }
        };
        draws.chunk_by(|a, b| a.tile == b.tile && stays(a) == stays(b)).map(run).collect()
    }
}

impl GpuDraw {
    /// A box around what [`Self::inside`] looks at.
    fn reach(&self) -> (glam::Vec3, glam::Vec3) {
        match self.sector {
            Some(sector) => (glam::Vec3::from(sector.min), glam::Vec3::from(sector.max)),
            None => (self.center - self.radius, self.center + self.radius),
        }
    }

    fn inside(&self, frustum: &Frustum) -> bool {
        match self.sector {
            Some(sector) => frustum.contains_box(glam::Vec3::from(sector.min), glam::Vec3::from(sector.max)),
            None => frustum.contains_sphere(self.center, self.radius),
        }
    }
}

/// `AActor`'s sight and LOD state, with what it decided on the last frame the actor was in a visible leaf.
struct ActorState {
    view: ActorView,
    levels: Levels,
    stamp: u64,
    slots: [u32; 3],
    sway: killer_assets::scene::sway::SwayState,
    /// This frame's [`TurnInstance`] of a swaying actor, or [`NO_FADE`].
    sway_slot: u32,
}

type StaticPasses = rustc_hash::FxHashMap<StaticPass, (u32, wgpu::BindGroup)>;

/// The parts of a tile that are not on the GPU yet; `Renderer::continue_tile` counts through them.
#[derive(Default)]
struct TileUpload {
    draw: usize,
    emitter: usize,
    mover: usize,
    projectors: Vec<Option<usize>>,
    geometry: Option<SharedGeometry>,
    passes: StaticPasses,
}

/// Buffers for the meshes of the next `draws` draws. They stay mapped until the last mesh is in.
struct SharedGeometry {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    draws: usize,
    next_vertex: usize,
    next_index: usize,
}

impl SharedGeometry {
    fn push(&mut self, draw: &MeshDraw) -> Option<Geometry> {
        let (base_vertex, first_index) = (self.next_vertex as i32, self.next_index as u32);
        copy_mapped(&self.vertices, self.next_vertex * size_of::<killer_assets::scene::Vertex>(), &draw.vertices)?;
        copy_mapped(&self.indices, self.next_index * size_of::<u32>(), &draw.indices)?;
        self.next_vertex += draw.vertices.len();
        self.next_index += mapped_indices(draw);
        Some(Geometry { vertices: self.vertices.clone(), indices: self.indices.clone(), base_vertex, first_index })
    }
}

/// A mapped range starts at a multiple of 8 bytes, so every mesh takes an even number of indices.
fn mapped_indices(draw: &MeshDraw) -> usize {
    draw.indices.len().next_multiple_of(2)
}

fn copy_mapped<T: bytemuck::Pod>(buffer: &wgpu::Buffer, at: usize, data: &[T]) -> Option<()> {
    let data: &[u8] = bytemuck::cast_slice(data);
    if !data.is_empty() {
        let at = at as u64;
        buffer.slice(at..at + data.len() as u64).get_mapped_range_mut().ok()?.copy_from_slice(data);
    }
    Some(())
}

const SHARED_VERTEX_BYTES: u64 = 48 << 20;
const SHARED_INDEX_BYTES: u64 = 24 << 20;

#[derive(Default)]
struct UniformSlots {
    groups: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    /// Whether a group binds the copied scene depth (`soft_particles`' translucent half) instead of the blank.
    depths: Vec<bool>,
    /// Whether a group binds the sun's shadow map instead of the blank (`Enhancements::sun_shadows`).
    suns: Vec<bool>,
    next: usize,
}

struct Geometry {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    base_vertex: i32,
    first_index: u32,
}

const NO_FADE: u32 = u32::MAX;
const FADE_CAPACITY: usize = 256;

impl Default for ActorState {
    fn default() -> Self {
        Self { view: ActorView::default(), levels: [Some(None); 3], stamp: 0, slots: [NO_FADE; 3], sway: Default::default(), sway_slot: NO_FADE }
    }
}

/// A sun or moon: its quad is rewritten every frame from the hour and the sky camera.
struct GpuBody {
    body: SkyBodyDraw,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    material: GpuMaterial,
    zone: u32,
    tile: usize,
}

struct GpuFlare {
    flare: Flare,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    material: GpuMaterial,
    tile: usize,
}

/// One loaded level: its zones and lightmaps live in a contiguous range of the renderer's tables.
struct GpuTile {
    projectors: Vec<killer_assets::scene::projectors::ProjectorState>,
    visible_projectors: Vec<bool>,
    moving: Vec<movers::MovingState>,
    name: String,
    zone_base: u32,
    zone_count: usize,
    /// The arrays of the light map groups with their slices.
    lightmaps: Vec<(SharedView, u32)>,
    visible: bool,
    fog_infos: Vec<L2FogInfo>,
    views: Vec<ActorState>,
    view_ids: rustc_hash::FxHashMap<u32, usize>,
    /// Set while the tile is not whole; it is not drawn until then.
    upload: Option<TileUpload>,
}

/// Where the viewer stands this frame: the local zone of the tile that contains `position`, the position, the frame time
/// and the colour veil of the water volume holding the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewer {
    pub zone: u8,
    pub position: glam::Vec3,
    pub dt: f32,
    pub veil: Option<crate::veil::Veil>,
}

/// The veil comes and goes over one second, inferred from the engine's `ZoneInfo.DistanceFogBlendTime` default of 1 and
/// `PlayerController`'s `VolumeFogBlendRatio`/`TimeSinceLastFogChange`; the rule itself is not visible in the engine.
#[derive(Default)]
struct VeilFade {
    target: Option<crate::veil::Veil>,
    strength: f32,
}

impl VeilFade {
    fn advance(&mut self, veil: Option<crate::veil::Veil>, dt: f32) -> Option<crate::veil::Veil> {
        if let Some(target) = veil {
            self.target = Some(target);
            self.strength = (self.strength + dt).min(1.0);
        } else if self.strength > 0.0 {
            self.strength = 0.0_f32.max(self.strength - dt);
        }
        let target = self.target?;
        Some([target[0], target[1], target[2], self.strength * target[3]])
    }
}

struct GpuSection {
    first_index: u32,
    index_count: u32,
    material: GpuMaterial,
    translucent: bool,
}

struct GpuCharacter {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    sections: Vec<GpuSection>,
    radius: f32,
    /// The box of the vertices each bone moves: the skinned mesh stays inside the moved boxes.
    bone_boxes: Vec<(glam::Vec3, glam::Vec3)>,
}

#[derive(Clone, Copy)]
struct DrawInstance {
    character: usize,
    /// The instance's element in the objects array; the instances of one mesh have consecutive elements.
    object: u32,
    center: glam::Vec3,
    actor_id: i32,
    position: glam::Vec3,
    collision_height: f32,
    shadow_caster: bool,
    radius: f32,
    world: Mat4,
    /// The instance's part of `palette_matrices`: the first matrix and how many.
    palette: (usize, usize),
}

struct ShadowTarget {
    owner: Option<i32>,
}

/// All pawn shadows share one atlas: `SHADOW_TARGETS` tiles of `SHADOW_SIZE`, drawn in one pass and blurred in one
/// pass. One silhouette pass and one blur pass per shadow (40 small passes a frame with 20 shadows) hung the
/// Adreno X1 GPU every minute or two (TDR, "VIDEO_ENGINE_TIMEOUT_DETECTED") on Vulkan and on D3D12 in Chrome.
struct ShadowTargets {
    entries: Vec<ShadowTarget>,
    _color: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    _blurred: wgpu::Texture,
    blurred_view: wgpu::TextureView,
    blurred_array_view: wgpu::TextureView,
    blur_group: wgpu::BindGroup,
}

const SHADOW_ATLAS_COLUMNS: u32 = 5;

impl ShadowTargets {
    fn rows() -> u32 {
        (crate::shadow::SHADOW_TARGETS as u32).div_ceil(SHADOW_ATLAS_COLUMNS)
    }

    /// The tile of a target, in pixels of the atlas.
    fn tile(index: usize) -> (u32, u32) {
        let index = index as u32;
        ((index % SHADOW_ATLAS_COLUMNS) * crate::shadow::SHADOW_SIZE, (index / SHADOW_ATLAS_COLUMNS) * crate::shadow::SHADOW_SIZE)
    }

    /// Takes a target's 0..1 coordinates to its tile of the atlas: the rows of `uv_u`/`uv_v` in `stage_uv`.
    fn tile_uv(index: usize) -> ([f32; 4], [f32; 4]) {
        let (columns, rows) = (SHADOW_ATLAS_COLUMNS as f32, Self::rows() as f32);
        let (x, y) = Self::tile(index);
        let size = crate::shadow::SHADOW_SIZE as f32;
        ([1.0 / columns, 0.0, x as f32 / size / columns, 0.0], [0.0, 1.0 / rows, y as f32 / size / rows, 0.0])
    }

    fn new(device: &wgpu::Device, blur: &crate::shadow_blur::ShadowBlur) -> Self {
        let size = wgpu::Extent3d { width: SHADOW_ATLAS_COLUMNS * crate::shadow::SHADOW_SIZE, height: Self::rows() * crate::shadow::SHADOW_SIZE, depth_or_array_layers: 1 };
        let texture = |label, format, usage| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] });
        let sampled = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let color = texture("pawn shadows", crate::pipeline::COLOR_FORMAT, sampled);
        let depth = texture("depth of the pawn shadows", crate::pipeline::DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let blurred = texture("blurred pawn shadows", crate::pipeline::COLOR_FORMAT, sampled);
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let blur_group = blur.group(device, &color_view);
        Self {
            entries: (0..crate::shadow::SHADOW_TARGETS).map(|_| ShadowTarget { owner: None }).collect(),
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            blurred_view: blurred.create_view(&wgpu::TextureViewDescriptor::default()),
            blurred_array_view: blurred.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), array_layer_count: Some(1), ..Default::default() }),
            _color: color,
            color_view,
            _depth: depth,
            _blurred: blurred,
            blur_group,
        }
    }

    fn begin_frame(&mut self) {
        for target in &mut self.entries {
            target.owner = None;
        }
    }

    fn acquire(&mut self, actor_id: i32) -> Option<usize> {
        let index = self.entries.iter().position(|target| target.owner == Some(actor_id)).or_else(|| self.entries.iter().position(|target| target.owner.is_none()))?;
        self.entries[index].owner = Some(actor_id);
        Some(index)
    }
}

struct ShadowProjector {
    material: GpuMaterial,
    volume: crate::shadow::ShadowVolume,
}

/// What the projector of one shadow target keeps from frame to frame: only the projection changes per frame, so the
/// material slot and the bind group (the target's blurred view) are built once. Building them per actor per frame
/// cost ~1-2 ms a frame on DX12 with 300 characters (`create_bind_group` allocates descriptors there).
struct ShadowBinding {
    slot: u32,
    key: PipelineKey,
    bind_group: wgpu::BindGroup,
    views: PassViews,
    /// The bind group points at it; a new target view means building it again.
    target: wgpu::TextureView,
}

struct ObjectBuffers {
    stride: u64,
    objects: wgpu::Buffer,
    palette: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// The uniform blocks of the material passes. A slot keeps its place in its buffer: more slots mean one more buffer.
struct MaterialSlots {
    buffers: Vec<wgpu::Buffer>,
    /// How many passes use each slot that was ever taken.
    users: Vec<u32>,
    free: Vec<u32>,
}

impl MaterialSlots {
    fn new(device: &wgpu::Device) -> Self {
        let mut slots = Self { buffers: Vec::new(), users: Vec::new(), free: Vec::new() };
        slots.reserve(device, 1);
        slots
    }

    fn capacity(&self) -> u32 {
        self.buffers.len().checked_sub(1).map_or(0, |doublings| MATERIAL_SLOTS << doublings)
    }

    fn available(&self) -> u32 {
        self.capacity() - self.users.len() as u32 + self.free.len() as u32
    }

    fn reserve(&mut self, device: &wgpu::Device, wanted: u32) {
        while self.available() < wanted {
            let size = MATERIAL_STRIDE * u64::from(self.capacity().max(MATERIAL_SLOTS));
            let usage = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
            let label = Some("materials");
            let descriptor = wgpu::BufferDescriptor { label, size, usage, mapped_at_creation: false };
            self.buffers.push(device.create_buffer(&descriptor));
        }
    }

    /// The buffer of a slot and the offset in it.
    fn place(&self, slot: u32) -> (&wgpu::Buffer, u64) {
        let (buffer, slot) = material_place(slot);
        (&self.buffers[buffer], u64::from(slot) * MATERIAL_STRIDE)
    }

    fn take(&mut self) -> Option<u32> {
        if let Some(slot) = self.free.pop() {
            self.users[slot as usize] = 1;
            return Some(slot);
        }
        let slot = self.users.len() as u32;
        (slot < self.capacity()).then(|| {
            self.users.push(1);
            slot
        })
    }

    fn share(&mut self, slot: u32) {
        self.users[slot as usize] += 1;
    }

    /// Takes one user from a slot; `true` when it was the last one and the slot is free.
    fn release(&mut self, slot: u32) -> bool {
        let users = &mut self.users[slot as usize];
        *users -= 1;
        let last = *users == 0;
        if last {
            self.free.push(slot);
        }
        last
    }

    fn write(&self, queue: &wgpu::Queue, slot: u32, material: &MaterialGpu) {
        let (buffer, offset) = self.place(slot);
        queue.write_buffer(buffer, offset, bytemuck::bytes_of(material));
    }

    /// Writes the blocks of consecutive slots of one buffer, while a frame is drawn.
    fn upload(&self, uploads: &Uploads, first: u32, blocks: &[u8]) {
        let (buffer, offset) = self.place(first);
        uploads.write(buffer, offset, blocks);
    }
}

/// The number of the buffer of a material slot and its place in it.
fn material_place(slot: u32) -> (usize, u32) {
    match (slot / MATERIAL_SLOTS).checked_ilog2() {
        None => (0, slot),
        Some(doublings) => (doublings as usize + 1, slot - (MATERIAL_SLOTS << doublings)),
    }
}

fn release_slot(materials: &mut MaterialSlots, textures: &mut GpuTextures, slot: u32) {
    if materials.release(slot) {
        textures.release_material(slot);
    }
}

/// What the bind group of a pass without animation holds: its uniform block, its views and their clamping.
#[derive(PartialEq, Eq, Hash)]
struct StaticPass {
    uniform: Vec<u8>,
    views: Vec<usize>,
    clamps: Vec<[bool; 2]>,
}

impl StaticPass {
    fn new(uniform: &MaterialGpu, views: &PassViews) -> Self {
        let all = views.textures.iter().chain([&views.cube, &views.mask, &views.lightmap]);
        Self {
            uniform: bytemuck::bytes_of(uniform).to_vec(),
            views: all.map(|view| Arc::as_ptr(view) as usize).collect(),
            clamps: views.clamps.clone(),
        }
    }
}

/// Parts of the frame a diagnosis can leave out, to find which one hangs a GPU driver.
static SKIPPED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const SKIP_PARTS: [&str; 10] = ["shadows", "sky", "world", "projectors", "characters", "translucent", "coronas", "flare", "post", "ui"];

/// Takes a comma-separated list of `SKIP_PARTS` names; unknown names are ignored.
pub fn set_skipped_parts(list: &str) {
    let mask = list.split(',').filter_map(|name| SKIP_PARTS.iter().position(|part| *part == name.trim())).fold(0, |mask, bit| mask | 1 << bit);
    SKIPPED.store(mask, std::sync::atomic::Ordering::Relaxed);
}

fn skipped(part: &str) -> bool {
    SKIP_PARTS.iter().position(|name| *name == part).is_some_and(|bit| SKIPPED.load(std::sync::atomic::Ordering::Relaxed) & 1 << bit != 0)
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Pipelines,
    textures: GpuTextures,
    samplers: [wgpu::Sampler; 4],
    texture_filtering: crate::video::TextureFiltering,
    color_format: wgpu::TextureFormat,
    /// The sample count the scene is rendered with: `option_samples` or the enhancements' override, as far as the
    /// scene's format supports it.
    sample_count: u32,
    /// The sky pass's own depth: on the Adreno X1 Vulkan driver, sky draws into the world's depth buffer left its
    /// low-resolution Z wrong for the next pass, and whole screen tiles of the world went missing for a frame.
    sky_depth: Option<((u32, u32), u32, wgpu::TextureView)>,
    option_samples: u32,
    /// `video::sample_count_mask` of `COLOR_FORMAT` and of the HDR scene format.
    sample_masks: [u32; 2],
    enhancements: crate::video::Enhancements,
    scene_frame: Option<crate::video::SceneFrame>,
    resampler: Option<crate::resample::Resampler>,
    ambient_occlusion: Option<crate::ambient_occlusion::AmbientOcclusion>,
    fxaa: Option<crate::fxaa::Fxaa>,
    sharpen: Option<crate::sharpen::Sharpen>,
    draws: Vec<GpuDraw>,
    draw_runs: Vec<DrawRun>,
    bodies: Vec<GpuBody>,
    flares: Vec<GpuFlare>,
    coronas: Vec<GpuCorona>,
    particle_actors: Vec<particles::GpuEmitter>,
    particle_geometry: particles::ParticleGeometry,
    l2_event_actors: Vec<(usize, usize)>,
    ui_size: Option<(u32, u32)>,
    screen_size: Option<(u32, u32)>,
    next_effect: u64,
    particle_time: f32,
    moving_time: f32,
    movers_auto_tick: bool,
    projectors: bool,
    projector_view_actor: Option<String>,
    projector_behind_view: bool,
    projector_wireframe: bool,
    door_bindings: std::collections::HashMap<i32, movers::DoorBinding>,
    door_sounds: Vec<DoorSound>,
    particle_delta: Option<f32>,
    particle_seeded_random: u32,
    corona_random: u32,
    sun_visibility: crate::light_visibility::SunVisibility,
    sky: SkyState,
    sky_hour: f32,
    flare_clear: bool,
    fog: FogState,
    global_fog: GlobalFog,
    fog_level: usize,
    viewer: Option<Viewer>,
    last_fog: Option<FogFrame>,
    tiles: Vec<GpuTile>,
    fade_values: Vec<f32>,
    fade_buffer: wgpu::Buffer,
    fade_capacity: usize,
    turn_values: Vec<TurnInstance>,
    turn_buffer: wgpu::Buffer,
    turn_capacity: usize,
    /// The turns of the meshes in the sun's shadow map, one for each in the order they are drawn.
    sun_turn_buffer: wgpu::Buffer,
    sun_turn_capacity: usize,
    wind: Option<killer_assets::scene::sway::Wind>,
    frame_stamp: u64,
    lightmap_revision: u32,
    zones: Vec<ZoneLighting>,
    zone_buffer: wgpu::Buffer,
    env_buffer: wgpu::Buffer,
    /// Every buffer that is written while a frame is drawn is written through these.
    uploads: Uploads,
    uniform_slots: std::cell::RefCell<UniformSlots>,
    /// The 1x1 depth that stands in for the scene depth in every group-0 bind group without one.
    blank_depth: wgpu::TextureView,
    /// The sun's shadow map (`Enhancements::sun_shadows`) and its comparison sampler; the map is created on first
    /// use and a pooled group-0 bind group holds whichever of it and the blank the frame's passes asked for.
    sun_map: Option<(wgpu::Texture, wgpu::TextureView)>,
    sun_sampler: wgpu::Sampler,
    /// Whether the pooled group-0 bind groups currently bind the shadow map at binding 4 or the blank; the pool
    /// is dropped when that changes, which happens when `sun_shadows` turns on, off, or a night falls.
    sun_bound: bool,
    /// The single-sample copy of the scene depth the translucent half fades against, of the scene's size, when
    /// `Enhancements::soft_particles` is on, and the size it was copied for.
    soft_depth: Option<(wgpu::TextureView, (u32, u32))>,
    characters: Vec<Option<GpuCharacter>>,
    instances: Vec<DrawInstance>,
    object_bytes: Vec<u8>,
    palette_matrices: Vec<[[f32; 4]; 4]>,
    object_buffers: ObjectBuffers,
    shadow_targets: ShadowTargets,
    shadow_blur: crate::shadow_blur::ShadowBlur,
    shadow_projectors: Vec<ShadowProjector>,
    shadow_bindings: Vec<Option<ShadowBinding>>,
    pawn_shadow: bool,
    keep_min_frame_rate: bool,
    materials: MaterialSlots,
    material_upload: MaterialUpload,
    /// The passes that the draws of one tile share; `None` when the draw being uploaded has none to share.
    static_passes: Option<StaticPasses>,
    time: f32,
    terrain_range: f32,
    view_target: Option<glam::Vec3>,
    character_visibility: rustc_hash::FxHashMap<i32, f32>,
    present: Option<Present>,
    postprocess: Option<crate::postprocess::PostProcess>,
    pub(crate) ui: UiRenderer,
    world_text: UiRenderer,
    lines: crate::lines::LineRenderer,
    lines_target: (wgpu::TextureFormat, u32),
    radar: radar_pass::RadarGpu,
    veil: crate::veil::VeilRenderer,
    veil_fade: VeilFade,
    veil_target: Option<crate::veil::Veil>,
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, color_format: wgpu::TextureFormat) -> Self {
        let pipelines = Pipelines::new(&device, COLOR_FORMAT);
        let present = (color_format != COLOR_FORMAT).then(|| Present::new(&device, color_format));
        let textures = GpuTextures::new(&device, &queue);
        let texture_filtering = crate::video::TextureFiltering { trilinear: true, mipmaps: true, anisotropy: 1 };
        let samplers = stage_samplers(&device, texture_filtering);
        let zone_buffer = zone_buffer(&device, &[], 0);
        let env_buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("environment"), size: size_of::<EnvironmentUniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let stride = size_of::<ObjectUniform>() as u64;
        let object_buffers = object_buffers(&device, &pipelines.object_layout, stride, OBJECT_SLOTS, PALETTE_MATRICES);
        let materials = MaterialSlots::new(&device);
        let particle_geometry = particles::ParticleGeometry::new(&device);
        let shadow_blur = crate::shadow_blur::ShadowBlur::new(&device, &queue, COLOR_FORMAT, crate::shadow::SHADOW_SIZE);
        let shadow_targets = ShadowTargets::new(&device, &shadow_blur);
        let ui = UiRenderer::new(&device, COLOR_FORMAT);
        let world_text = UiRenderer::new_premultiplied(&device, COLOR_FORMAT);
        let lines = crate::lines::LineRenderer::new(&device, COLOR_FORMAT, 1);
        let fade_buffer = fade_buffer(&device, FADE_CAPACITY);
        let sun_turn_buffer = turn_buffer(&device, FADE_CAPACITY);
        let turn_buffer = turn_buffer(&device, FADE_CAPACITY);
        let radar = radar_pass::RadarGpu::new(&device);
        let veil = crate::veil::VeilRenderer::new(&device);
        let sample_masks = [COLOR_FORMAT, HDR_FORMAT].map(|format| crate::video::sample_count_mask(None, &device, format));
        let blank_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("blank depth"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::pipeline::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
        let sun_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sun shadow sampler"),
            // The map stores the depth of what stood in front of the light: a receiver is lit where the stored
            // texel is no closer than its own depth less the slope bias, hence this ordering for
            // `textureSampleCompareLevel`.
            compare: Some(wgpu::CompareFunction::LessEqual),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let uploads = Uploads::new(&device, &queue);
        Self {
            device,
            queue,
            pipelines,
            textures,
            samplers,
            texture_filtering,
            color_format,
            sample_count: 1,
            sky_depth: None,
            option_samples: 1,
            sample_masks,
            enhancements: Default::default(),
            scene_frame: None,
            resampler: None,
            ambient_occlusion: None,
            fxaa: None,
            sharpen: None,
            draws: Vec::new(),
            draw_runs: Vec::new(),
            bodies: Vec::new(),
            flares: Vec::new(),
            coronas: Vec::new(),
            particle_actors: Vec::new(),
            particle_geometry,
            l2_event_actors: Vec::new(),
            ui_size: None,
            screen_size: None,
            next_effect: 0,
            particle_time: 0.0,
            moving_time: 0.0,
            movers_auto_tick: true,
            projectors: true,
            projector_view_actor: None,
            projector_behind_view: false,
            projector_wireframe: false,
            door_bindings: std::collections::HashMap::new(),
            door_sounds: Vec::new(),
            particle_delta: None,
            particle_seeded_random: 1,
            corona_random: 1,
            sun_visibility: crate::light_visibility::SunVisibility::default(),
            sky: SkyState::default(),
            sky_hour: 0.0,
            flare_clear: true,
            fog: FogState::default(),
            global_fog: GlobalFog::default(),
            fog_level: 0,
            viewer: None,
            last_fog: None,
            tiles: Vec::new(),
            fade_values: Vec::new(),
            fade_buffer,
            fade_capacity: FADE_CAPACITY,
            turn_values: Vec::new(),
            turn_buffer,
            turn_capacity: FADE_CAPACITY,
            sun_turn_buffer,
            sun_turn_capacity: FADE_CAPACITY,
            wind: None,
            frame_stamp: 0,
            lightmap_revision: 0,
            zones: Vec::new(),
            zone_buffer,
            env_buffer,
            uploads,
            uniform_slots: Default::default(),
            blank_depth,
            sun_map: None,
            sun_sampler,
            sun_bound: false,
            soft_depth: None,
            characters: Vec::new(),
            instances: Vec::new(),
            object_bytes: Vec::new(),
            palette_matrices: Vec::new(),
            object_buffers,
            shadow_targets,
            shadow_blur,
            shadow_projectors: Vec::new(),
            shadow_bindings: Vec::new(),
            pawn_shadow: true,
            keep_min_frame_rate: false,
            materials,
            material_upload: MaterialUpload::default(),
            static_passes: None,
            time: 0.0,
            terrain_range: f32::INFINITY,
            view_target: None,
            character_visibility: Default::default(),
            present,
            postprocess: None,
            ui, world_text, lines,
            lines_target: (COLOR_FORMAT, 1),
            radar,
            veil,
            veil_fade: Default::default(),
            veil_target: None,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The detail of the textures loaded from now on. `reload_texture_detail` also changes the loaded ones.
    pub fn set_texture_detail(&mut self, detail: i32) {
        self.textures.set_texture_detail(detail);
    }

    pub fn reload_texture_detail(&mut self, detail: i32, source: &mut dyn TextureSource) {
        self.textures.set_texture_detail(detail);
        let textures = &mut self.textures;
        let device = &self.device;
        let queue = &self.queue;
        let mut reload = |material: &mut GpuMaterial| {
            for pass in &mut material.passes {
                let stages = material.material.pass_stages(&material.material.passes[pass.pass]);
                for (index, stage) in stages.iter().take(MAX_STAGES).enumerate() {
                    match &stage.source {
                        StageSource::Texture(texture) => {
                            let mut paths = vec![texture.path.clone()];
                            if texture.animated() { paths.extend(texture.frames.iter().cloned()); }
                            pass.views.textures[index] = textures.material_array_view(device, queue, source, &paths, pass.slot);
                        }
                        StageSource::Cubemap(cube) => pass.views.cube = textures.cube_view(device, queue, source, &cube.faces),
                        _ => {}
                    }
                }
            }
        };
        for draw in &mut self.draws { reload(&mut draw.material); }
        for body in &mut self.bodies { reload(&mut body.material); }
        for flare in &mut self.flares { reload(&mut flare.material); }
        for corona in &mut self.coronas { reload(&mut corona.material); }
        for draw in self.particle_actors.iter_mut().flat_map(|actor| actor.draws.iter_mut().flatten()) { reload(&mut draw.material); }
        for character in self.characters.iter_mut().flatten().chain(self.radar.meshes.iter_mut().flatten()) {
            for section in &mut character.sections { reload(&mut section.material); }
        }
        self.ui.reload_textures(device, queue, textures, source);
        self.refresh_materials();
    }

    pub fn set_postprocess(&mut self, settings: crate::postprocess::PostProcessSettings) -> Result<(), &'static str> {
        settings.validate()?;
        if settings.active() && !crate::postprocess::supported(&self.device) { return Err("postprocess target formats unavailable"); }
        if !settings.active() {
            self.set_scene_format(COLOR_FORMAT);
            if let Some(postprocess) = &mut self.postprocess { postprocess.settings = settings; }
            self.sync_scene_targets();
            return Ok(());
        }
        self.present.get_or_insert_with(|| Present::new(&self.device, self.color_format));
        let format = if settings.hdr { HDR_FORMAT } else { COLOR_FORMAT };
        if self.postprocess.is_none() {
            self.postprocess = Some(crate::postprocess::PostProcess::new(&self.device, settings, self.time));
        } else if let Some(postprocess) = &mut self.postprocess { postprocess.set_settings(&self.device, settings); }
        self.set_scene_format(format);
        Ok(())
    }

    fn set_scene_format(&mut self, format: wgpu::TextureFormat) {
        self.pipelines.set_color_format(&self.device, format);
        self.sync_scene_targets();
    }

    /// The client's own antialiasing option: 0 off, 1 two samples, 2 four.
    pub fn set_antialiasing(&mut self, adapter: &wgpu::Adapter, index: i32) -> Result<(), &'static str> {
        if index < 0 || index > crate::video::multisample_capability(adapter, &self.device) {
            return Err("unsupported multisample selection");
        }
        self.option_samples = match index { 1 => 2, 2 => 4, _ => 1 };
        self.query_sample_counts(adapter);
        self.sync_scene_targets();
        Ok(())
    }

    pub fn enhancements(&self) -> crate::video::Enhancements {
        self.enhancements
    }

    /// Applies the options the original client does not have, and returns them as they took effect: out-of-range
    /// values are clamped and a sample count the adapter cannot render falls back to the highest one it can.
    pub fn set_enhancements(&mut self, adapter: &wgpu::Adapter, enhancements: crate::video::Enhancements) -> crate::video::Enhancements {
        self.query_sample_counts(adapter);
        let mut enhancements = enhancements.sanitized();
        let supported = crate::video::highest_sample_count(self.sample_masks[0], enhancements.multisample);
        enhancements.multisample = if supported > 1 { supported } else { 0 };
        self.enhancements = enhancements;
        self.set_texture_filtering(crate::video::TextureFiltering { anisotropy: enhancements.anisotropy, ..self.texture_filtering });
        self.sync_scene_targets();
        enhancements
    }

    fn query_sample_counts(&mut self, adapter: &wgpu::Adapter) {
        self.sample_masks = [COLOR_FORMAT, HDR_FORMAT].map(|format| crate::video::sample_count_mask(Some(adapter), &self.device, format));
    }

    fn postprocess_active(&self) -> bool {
        self.postprocess.as_ref().is_some_and(|postprocess| postprocess.settings.active())
    }

    /// Whether the interface is drawn into the multisampled scene and resolved with it, as it always was while
    /// multisampling excluded everything else. Once the scene is post-processed, smoothed, sharpened, resampled,
    /// shaded by the ambient occlusion or split for the soft particles, the interface goes over the finished frame
    /// instead, against a copy of the scene's depth.
    fn overlay_in_scene(&self) -> bool {
        self.sample_count > 1 && !self.postprocess_active() && !self.enhancements.fxaa
            && self.enhancements.sharpen == 0.0 && self.enhancements.render_scale == 1.0
            && !self.enhancements.ambient_occlusion && !self.enhancements.soft_particles
    }

    /// Brings every pipeline in line with the targets the scene and the interface are about to be drawn into.
    fn sync_scene_targets(&mut self) {
        let format = self.pipelines.color_format();
        let wanted = if self.enhancements.multisample != 0 { self.enhancements.multisample } else { self.option_samples };
        let samples = crate::video::highest_sample_count(self.sample_masks[usize::from(format != COLOR_FORMAT)], wanted);
        self.sample_count = samples;
        self.pipelines.set_multisample(&self.device, samples, self.enhancements.alpha_to_coverage && samples > 1);
        if self.lines_target != (format, samples) {
            self.lines.set_target(&self.device, format, samples);
            self.lines_target = (format, samples);
        }
        let overlay = if self.overlay_in_scene() { samples } else { 1 };
        if overlay != self.pipelines.overlay_samples() {
            self.pipelines.set_overlay_samples(&self.device, overlay);
            self.ui.set_sample_count(&self.device, COLOR_FORMAT, overlay);
            self.world_text.set_sample_count(&self.device, COLOR_FORMAT, overlay);
        }
    }

    pub fn texture_filtering(&self) -> crate::video::TextureFiltering {
        self.texture_filtering
    }

    pub fn set_texture_filtering(&mut self, filtering: crate::video::TextureFiltering) {
        if self.texture_filtering == filtering { return; }
        self.texture_filtering = filtering;
        self.ui.set_texture_filtering(&self.device, crate::video::TextureFiltering { anisotropy: 1, ..filtering });
        self.samplers = stage_samplers(&self.device, filtering);
        self.refresh_materials();
    }

    pub fn set_gamma(&mut self, settings: crate::video::GammaSettings) {
        let present = self.present.get_or_insert_with(|| Present::new(&self.device, self.color_format));
        present.set_gamma(&self.queue, settings);
    }

    pub fn set_video_clipping(&mut self, clipping: &killer_assets::options::ClippingRange, fog: GlobalFog) {
        self.terrain_range = clipping.terrain * 2048.0;
        self.global_fog = fog;
        self.fog_level = fog.level;
        for draw in &mut self.draws {
            if let Some(actor) = &mut draw.actor {
                actor.range = if actor.lod.is_some() { clipping.static_mesh_lod } else { clipping.static_mesh } * 2048.0;
            }
        }
    }

    pub fn set_time(&mut self, time: f32) {
        self.time = time;
    }

    pub fn set_no_fractal_anim(&mut self, disabled: bool) {
        self.textures.no_fractal_anim=disabled;
    }

    pub fn set_projectors(&mut self, enabled: bool) {
        self.projectors = enabled;
    }

    pub fn set_pawn_shadow(&mut self, enabled: bool, keep_min_frame_rate: bool) {
        self.pawn_shadow = enabled;
        self.keep_min_frame_rate = keep_min_frame_rate;
    }

    pub fn set_projector_view(&mut self, actor: Option<&str>, behind_view: bool, wireframe: bool) {
        self.projector_view_actor = actor.map(str::to_owned);
        self.projector_behind_view = behind_view;
        self.projector_wireframe = wireframe;
        self.update_projector_visibility();
    }

    fn update_projector_visibility(&mut self) {
        for tile in &mut self.tiles {
            tile.visible_projectors = killer_assets::scene::projectors::visible_projectors(
                &tile.projectors, self.projector_view_actor.as_deref(), self.projector_behind_view, self.projector_wireframe,
            );
        }
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    /// The share of the pixels each listed character draws (1.0 is opaque); characters not listed are opaque.
    pub fn set_character_visibility(&mut self, visibility: impl Iterator<Item = (i32, f32)>) {
        self.character_visibility.clear();
        self.character_visibility.extend(visibility);
    }

    pub fn set_view_target(&mut self, target: Option<glam::Vec3>) {
        self.view_target = target;
    }

    /// `lod_scale` multiplies the distances at which meshes switch level of detail, so the detailed ones stay farther
    /// away. The draw-distance cut (`actor.range`) is not touched.
    fn lod_ranges(&self, ranges: [f32; 2]) -> [f32; 2] {
        [ranges[0] * self.enhancements.lod_scale, ranges[1] * self.enhancements.lod_scale]
    }

    /// `RenderLevel`'s distance cut and `RenderStaticMesh`'s time reactor and LOD choice, all 2D from the pawn.
    fn actor_visible(&self, draw: &GpuDraw, eye: glam::Vec3) -> bool {
        let Some(actor) = draw.actor else { return true };
        if let Some([show, hide]) = actor.time_reactor
            && !time_reactor_shows(show, hide, self.sky_hour)
        {
            return false;
        }
        if let Some(state) = draw.view.and_then(|view| self.tiles.get(draw.tile)?.views.get(view)).filter(|state| state.stamp != 0) {
            return state.levels[actor.lod.map_or(0, |lod| usize::from(lod.level))].is_some();
        }
        let pawn = self.view_target.unwrap_or(eye);
        let distance = ((actor.xy[0] - pawn.x).powi(2) + (actor.xy[1] - pawn.y).powi(2)).sqrt();
        if !actor.ignored_range && distance >= actor.range {
            return false;
        }
        actor.lod.is_none_or(|lod| {
            let ranges = self.lod_ranges(lod.ranges);
            lod_for(distance, ranges[0], ranges[1]) == lod.level
        })
    }

    /// `RenderLevel` and `RenderStaticMesh` for every actor with a draw inside the frustum: the range band and LOD blend decide, per
    /// LOD level, whether the actor draws and with which alpha. The alphas go to the instance buffer the `faded` pipelines read.
    fn update_actor_views(&mut self, in_view: &[usize], frustum: &Frustum, eye: glam::Vec3) {
        self.frame_stamp += 1;
        self.fade_values.clear();
        self.turn_values.clear();
        let wind = self.wind;
        let mut random = self.corona_random;
        let pawn = self.view_target.unwrap_or(eye);
        for draw in in_view.iter().map(|&index| &self.draws[index]) {
            let (Some(index), Some(actor)) = (draw.view, draw.actor) else { continue };
            let lod = actor.lod.map(|lod| LodInput { ranges: self.lod_ranges(lod.ranges), blend: lod.blend });
            let Some(tile) = self.tiles.get_mut(draw.tile) else { continue };
            if !frustum.contains_sphere(draw.center, draw.radius) {
                continue;
            }
            let distance = ((actor.xy[0] - pawn.x).powi(2) + (actor.xy[1] - pawn.y).powi(2)).sqrt();
            let state = &mut tile.views[index];
            if state.stamp == self.frame_stamp {
                continue;
            }
            state.stamp = self.frame_stamp;
            state.levels = state.view.frame(FrameInput { distance, range: actor.range, ignored_range: actor.ignored_range, lod });
            state.slots = [NO_FADE; 3];
            for (level, entry) in state.levels.iter().enumerate() {
                if let Some(Some(alpha)) = entry {
                    state.slots[level] = self.fade_values.len() as u32;
                    self.fade_values.push(f32::from(*alpha) / 255.0);
                }
            }
            // `FUN_10554cc0` runs once per render call of the actor: only a drawn tree moves on.
            state.sway_slot = NO_FADE;
            if let (Some(sway), Some(wind)) = (actor.sway, wind.as_ref()) {
                let from = Placement { location: sway.location, rotation: sway.rotation };
                let mut frand = || {
                    random = random.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
                    ((random >> 16) & 0x7fff) as f32 / 32768.0
                };
                let turned = killer_assets::scene::sway::sway(wind, sway.rotation, &mut state.sway, sway.frequency, sway.max_angle, &mut frand);
                state.sway_slot = self.turn_values.len() as u32;
                self.turn_values.push(turn_instance(from, Placement { rotation: turned, ..from }));
            }
        }
        self.corona_random = random;
        for &index in in_view {
            let draw = &mut self.draws[index];
            let sway = Self::sway_slot(&self.tiles, draw);
            if let Some(moving) = &mut draw.moving {
                moving.turn_slot = sway;
                if let Some(turn) = moving.turn {
                    moving.turn_slot = Some(self.turn_values.len() as u32);
                    self.turn_values.push(sway.map_or(turn, |slot| turn.then(self.turn_values[slot as usize])));
                }
            }
            let faded = Self::fade_slot(&self.tiles, draw).is_some();
            let turned = Self::turn_slot(&self.tiles, draw).is_some();
            if !faded && !turned {
                continue;
            }
            for pass in &draw.material.passes {
                let faded = faded && pass.fades;
                let key = if faded { pass.key.faded() } else { pass.key };
                self.pipelines.prepare(&self.device, PipelineKey { turned, ..key }, false);
            }
        }
        if !self.fade_values.is_empty() {
            if self.fade_values.len() > self.fade_capacity {
                self.fade_capacity = self.fade_values.len().next_power_of_two();
                self.fade_buffer = fade_buffer(&self.device, self.fade_capacity);
            }
            self.uploads.write(&self.fade_buffer, 0, bytemuck::cast_slice(&self.fade_values));
        }
        if !self.turn_values.is_empty() {
            if self.turn_values.len() > self.turn_capacity {
                self.turn_capacity = self.turn_values.len().next_power_of_two();
                self.turn_buffer = turn_buffer(&self.device, self.turn_capacity);
            }
            self.uploads.write(&self.turn_buffer, 0, bytemuck::cast_slice(&self.turn_values));
        }
    }

    /// `AActor::Tick` of the actors on the `AddL2AvtActors` list, after the frame drew with the alphas it left.
    fn tick_actor_views(&mut self, dt: f32) {
        for state in self.tiles.iter_mut().flat_map(|tile| tile.views.iter_mut()) {
            if state.view.animating() {
                state.view.tick(dt);
            }
        }
    }

    /// The turn of a moved or swaying draw this frame, in the buffer that [`Self::set_turn`] binds.
    fn turn_slot(tiles: &[GpuTile], draw: &GpuDraw) -> Option<u32> {
        draw.moving.as_ref().map_or_else(|| Self::sway_slot(tiles, draw), |moving| moving.turn_slot)
    }

    fn sway_slot(tiles: &[GpuTile], draw: &GpuDraw) -> Option<u32> {
        draw.actor?.sway?;
        let state = tiles.get(draw.tile)?.views.get(draw.view?)?;
        (state.stamp != 0).then_some(state.sway_slot).filter(|&slot| slot != NO_FADE)
    }

    fn set_turn(&self, pass: &mut wgpu::RenderPass<'_>, buffer: u32, slot: u32) {
        let size = size_of::<TurnInstance>() as u64;
        let offset = u64::from(slot) * size;
        pass.set_vertex_buffer(buffer, self.turn_buffer.slice(offset..offset + size));
    }

    fn fade_slot(tiles: &[GpuTile], draw: &GpuDraw) -> Option<u32> {
        let level = draw.actor?.lod.map_or(0, |lod| usize::from(lod.level));
        let state = tiles.get(draw.tile)?.views.get(draw.view?)?;
        (state.stamp != 0).then_some(state.slots[level]).filter(|&slot| slot != NO_FADE)
    }

    /// Whether the draw goes through the `faded` pipelines this frame, which blend it with what is behind it.
    fn fading(&self, draw: &GpuDraw) -> bool {
        draw.material.passes.iter().any(|pass| pass.fades) && Self::fade_slot(&self.tiles, draw).is_some()
    }

    /// The draws of the tiles inside the frustum, and all draws of the skies, which have their own cameras. The other
    /// draws have no part in the frame: a tile has up to 18,000 of them.
    fn draws_in_view(&mut self, frustum: &Frustum) -> Vec<usize> {
        let sky = |draw: &GpuDraw| self.zones.get(draw.zone as usize).is_some_and(|zone| zone.is_sky);
        // New draws come after the others; what takes draws away clears the runs.
        if self.draw_runs.last().map_or(0, |run| run.draws.end) != self.draws.len() {
            self.draw_runs = DrawRun::all(&self.draws, sky);
        }
        let in_view = |draw: &GpuDraw| {
            draw.index_count != 0 && (draw.inside(frustum) || sky(draw)) && self.tile_visible(draw)
        };
        let near = |run: &&DrawRun| run.bounds.is_none_or(|(min, max)| frustum.contains_box(min, max));
        let near = self.draw_runs.iter().filter(near).flat_map(|run| run.draws.clone());
        near.filter(|&index| in_view(&self.draws[index])).collect()
    }

    fn sector_visible(&self, draw: &GpuDraw, frustum: &Frustum, eye: glam::Vec3) -> bool {
        if !draw.inside(frustum) || !self.actor_visible(draw, eye) {
            return false;
        }
        if let Some([_, max]) = draw.material.context.fade
            && (draw.center - eye).length_squared() > (draw.radius + max).powi(2)
        {
            return false;
        }
        draw.sector.is_none_or(|sector| {
            let reference = self.view_target.unwrap_or(eye);
            let location = glam::Vec3::from(sector.location);
            (location.truncate() - reference.truncate()).length() <= self.terrain_range
        })
    }

    pub fn clear(&mut self) {
        self.door_bindings.clear();
        self.door_sounds.clear();
        self.l2_event_actors.clear();
        self.clear_shadow_projectors();
        self.moving_time = self.time;
        let (effects, map): (Vec<_>, Vec<_>) = self.particle_actors.drain(..).partition(|actor| actor.effect.is_some());
        self.particle_actors = effects;
        for actor in map {
            for draw in actor.draws.into_iter().flatten() {
                for pass in draw.material.passes { release_slot(&mut self.materials, &mut self.textures, pass.slot); }
            }
        }
        self.particle_time = self.time;
        self.sun_visibility = crate::light_visibility::SunVisibility::default();
        for corona in self.coronas.drain(..) {
            for pass in corona.material.passes { release_slot(&mut self.materials, &mut self.textures, pass.slot); }
        }
        self.draw_runs.clear();
        for draw in self.draws.drain(..) {
            for pass in draw.material.passes {
                release_slot(&mut self.materials, &mut self.textures, pass.slot);
            }
        }
        for body in self.bodies.drain(..) {
            for pass in body.material.passes {
                release_slot(&mut self.materials, &mut self.textures, pass.slot);
            }
        }
        for flare in self.flares.drain(..) {
            for pass in flare.material.passes {
                release_slot(&mut self.materials, &mut self.textures, pass.slot);
            }
        }
        self.tiles.clear();
        self.zones.clear();
        self.textures.collect_unused();
    }

    pub fn tiles(&self) -> impl Iterator<Item = &str> {
        self.tiles.iter().map(|tile| tile.name.as_str())
    }

    pub fn has_tile(&self, name: &str) -> bool {
        self.tiles.iter().any(|tile| tile.name == name)
    }

    pub fn set_tile_visible(&mut self, name: &str, visible: bool) {
        for tile in self.tiles.iter_mut().filter(|tile| tile.name == name && tile.upload.is_none()) {
            tile.visible = visible;
        }
    }

    /// The line of sight to the sun is clear: `RenderLensFlare`'s `SingleLineCheck` found nothing.
    pub fn set_lens_flare_clear(&mut self, clear: bool) {
        self.flare_clear = clear;
    }

    pub fn update_sun_visibility(&mut self, viewer: glam::Vec3, direction: glam::Vec3, instances: &[CharacterInstance], clear: impl FnMut(glam::Vec3, glam::Vec3) -> bool) {
        let mut positions: Vec<_> = instances.iter().map(|instance| (instance.actor_id, instance.actor_position)).collect();
        positions.dedup();
        self.sun_visibility.update(self.time, viewer, direction, positions, clear);
    }

    pub fn update_coronas(&mut self, camera: &Camera, aspect: f32, dt: f32, mut clear: impl FnMut(glam::Vec3, glam::Vec3) -> bool) {
        let frustum = camera.frustum(aspect);
        let mut candidates = [None; crate::coronas::MAX_CORONAS];
        let mut cursor = 0;
        for (index, corona) in self.coronas.iter_mut().enumerate() {
            corona.state.update(&corona.light, self.time, dt, false, false);
            if self.tiles.get(corona.tile).is_some_and(|tile| tile.visible)
                && camera.eye.distance_squared(corona.light.position) <= corona.light.radius.powi(2)
                && frustum.contains_sphere(corona.light.position, 0.0)
            {
                candidates[cursor % crate::coronas::MAX_CORONAS] = Some(index);
                cursor += 1;
            }
        }
        let mut active = self.coronas.iter().filter(|corona| corona.state.fade > 0.0).count();
        for index in candidates.into_iter().flatten() {
            let corona = &mut self.coronas[index];
            if corona.state.needs_trace(self.time, crate::coronas::app_frand(&mut self.corona_random)) {
                corona.state.visible = clear(camera.eye, corona.light.position);
                corona.state.checked = Some(self.time);
            }
            if corona.state.visible && (corona.state.fade > 0.0 || active < crate::coronas::MAX_CORONAS) {
                if corona.state.fade == 0.0 { active += 1; }
                corona.state.fade = (corona.state.fade + 2.0 * corona.light.scale_glow * (dt * 3.0).min(1.0)).min(1.0);
            }
        }
    }

    /// The pawn's zone and position, which pick the fog of the frame (`FLevelSceneNode::Render`).
    pub fn set_flash(&mut self, scale: f32, fog: [f32; 3]) {
        let present = self.present.get_or_insert_with(|| Present::new(&self.device, self.color_format));
        present.set_flash(&self.queue, scale, fog);
    }

    pub fn set_viewer(&mut self, viewer: Viewer) {
        self.viewer = Some(viewer);
        self.veil_target = viewer.veil;
    }

    pub fn set_veil(&mut self, veil: Option<crate::veil::Veil>) {
        self.veil_target = veil;
    }

    /// The fog `SetDistanceFog` received on the last frame.
    pub fn fog(&self) -> Option<&FogFrame> {
        self.last_fog.as_ref()
    }

    fn fog_frame(&mut self, environment: &Environment, eye: glam::Vec3) -> FogFrame {
        let viewer = self.viewer.unwrap_or(Viewer { zone: 0, position: eye, dt: 0.0, veil: None });
        let zone = self.zone(self.zone_base_at(viewer.position) + u32::from(viewer.zone));
        let fog_infos: Vec<L2FogInfo> = self.tiles.iter().filter(|tile| tile.visible).flat_map(|tile| tile.fog_infos.iter().cloned()).collect();
        let sky = environment.sky;
        let input = FogInput {
            zone,
            hour: environment.hour,
            hazering: sky.hazering,
            sky: sky.sky_box,
            clouds: sky.clouds.to_vec(),
            haze: vec![sky.hazering],
            view: viewer.position,
            dt: viewer.dt,
            global: self.global_fog,
            fog_level: self.fog_level,
            fog_infos: &fog_infos,
        };
        self.fog.update(&input)
    }

    pub fn remove_tile(&mut self, name: &str) {
        let Some(index) = self.tiles.iter().position(|tile| tile.name == name) else { return };
        self.remove_particle_tile(index);
        let mut coronas = Vec::new();
        for corona in self.coronas.drain(..) {
            if corona.tile == index {
                for pass in corona.material.passes { release_slot(&mut self.materials, &mut self.textures, pass.slot); }
            } else {
                coronas.push(corona);
            }
        }
        self.coronas = coronas;
        let mut kept = Vec::with_capacity(self.draws.len());
        for draw in self.draws.drain(..) {
            if draw.tile == index {
                for pass in draw.material.passes {
                    release_slot(&mut self.materials, &mut self.textures, pass.slot);
                }
            } else {
                kept.push(draw);
            }
        }
        self.draws = kept;
        self.draw_runs.clear();
        let mut bodies = Vec::new();
        for body in self.bodies.drain(..) {
            if body.tile == index {
                for pass in body.material.passes {
                    release_slot(&mut self.materials, &mut self.textures, pass.slot);
                }
            } else {
                bodies.push(body);
            }
        }
        self.bodies = bodies;
        let mut flares = Vec::new();
        for flare in self.flares.drain(..) {
            if flare.tile == index {
                for pass in flare.material.passes {
                    release_slot(&mut self.materials, &mut self.textures, pass.slot);
                }
            } else {
                flares.push(flare);
            }
        }
        self.flares = flares;
        self.tiles.remove(index);
        let draws = self.draws.iter_mut().map(|draw| &mut draw.tile);
        let bodies = self.bodies.iter_mut().map(|body| &mut body.tile);
        let flares = self.flares.iter_mut().map(|flare| &mut flare.tile);
        let coronas = self.coronas.iter_mut().map(|corona| &mut corona.tile);
        for tile in draws.chain(bodies).chain(flares).chain(coronas).filter(|tile| **tile > index) {
            *tile -= 1;
        }
    }

    /// Replaces the lightmap array of one group of a loaded tile (the slices `FLightMap::GetTextureData` regenerated) and rebinds the draws that sample it.
    pub fn replace_lightmap_group(&mut self, name: &str, group: usize, data: &killer_assets::scene::LightmapGroup) {
        let Some(tile) = self.tiles.iter().position(|tile| tile.name == name) else { return };
        if group >= self.tiles[tile].lightmaps.len() {
            return;
        }
        let layers: Vec<Arc<TextureData>> = data.slices.iter().map(|mips| Arc::new(TextureData { width: data.width, height: data.height, format: data.format, mips: mips.clone() })).collect();
        self.lightmap_revision += 1;
        let key = format!("{name}#lightmap{group}#revision{}", self.lightmap_revision);
        let view = self.textures.data_array_view(&self.device, &self.queue, &key, &layers);
        let previous = std::mem::replace(&mut self.tiles[tile].lightmaps[group], (view.clone(), layers.len() as u32)).0;
        for draw in self.draws.iter_mut().filter(|draw| draw.tile == tile) {
            for pass in &mut draw.material.passes {
                if Arc::ptr_eq(&pass.views.lightmap, &previous) {
                    pass.views.lightmap = view.clone();
                    pass.bind_group = bind_material(&self.device, &self.pipelines.material_layout, &self.samplers, &self.materials, pass.slot, &pass.views);
                }
            }
        }
    }

    /// Swaps the terrain sectors of `draws` in a loaded tile (a neighbour stitched to them); a sector is known by its corner.
    pub fn replace_terrain(&mut self, name: &str, draws: &[MeshDraw], textures: &mut dyn TextureSource) {
        let corner = |sector: Option<SectorBounds>| sector.map(|sector| [sector.min[0], sector.min[1]]);
        let corners: Vec<_> = draws.iter().map(|draw| corner(draw.sector)).collect();
        let stitched = |kind, fade: bool, sector| {
            kind == DrawKind::Terrain && !fade && corners.contains(&corner(sector))
        };
        self.replace_draws_matching(name, stitched, draws, textures);
    }

    pub fn replace_decorations(&mut self, name: &str, draws: &[MeshDraw], textures: &mut dyn TextureSource) {
        self.replace_draws_matching(name, |kind, fade, _| kind == DrawKind::Terrain && fade, draws, textures);
    }

    fn replace_draws_matching(
        &mut self,
        name: &str,
        matches: impl Fn(DrawKind, bool, Option<SectorBounds>) -> bool,
        draws: &[MeshDraw],
        textures: &mut dyn TextureSource,
    ) {
        let Some(index) = self.tiles.iter().position(|tile| tile.name == name) else { return };
        let mut kept = Vec::with_capacity(self.draws.len());
        for draw in self.draws.drain(..) {
            let DrawContext { kind, fade, .. } = draw.material.context;
            if draw.tile == index && matches(kind, fade.is_some(), draw.sector) {
                for pass in draw.material.passes {
                    release_slot(&mut self.materials, &mut self.textures, pass.slot);
                }
            } else {
                kept.push(draw);
            }
        }
        self.draws = kept;
        self.draw_runs.clear();
        self.reserve_materials(draws.iter().map(|draw| draw.material.passes.len() as u32).sum());
        for draw in draws.iter().filter(|draw| matches(draw.kind, draw.fade.is_some(), draw.sector)) {
            if let Some(gpu) = self.gpu_draw(draw, textures, index) {
                self.draws.push(gpu);
            }
        }
    }

    fn refresh_materials(&mut self) {
        let uploads = self.tiles.iter_mut().filter_map(|tile| tile.upload.as_mut()).map(|upload| &mut upload.passes);
        uploads.chain(&mut self.static_passes).for_each(StaticPasses::clear);
        let time = self.time;
        let mut done = rustc_hash::FxHashMap::<u32, wgpu::BindGroup>::default();
        let mut refresh = |device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, materials: &MaterialSlots, samplers: &[wgpu::Sampler; 4], material: &mut GpuMaterial| {
            for pass in &mut material.passes {
                if let Some(bind_group) = done.get(&pass.slot) {
                    pass.bind_group = bind_group.clone();
                    continue;
                }
                let gpu = MaterialGpu::new(&material.material, &material.material.passes[pass.pass], &material.context, time);
                materials.write(queue, pass.slot, &gpu);
                pass.bind_group = bind_material(device, layout, samplers, materials, pass.slot, &pass.views);
                done.insert(pass.slot, pass.bind_group.clone());
            }
        };
        for draw in &mut self.draws {
            refresh(&self.device, &self.queue, &self.pipelines.material_layout, &self.materials, &self.samplers, &mut draw.material);
        }
        for body in &mut self.bodies {
            refresh(&self.device, &self.queue, &self.pipelines.material_layout, &self.materials, &self.samplers, &mut body.material);
        }
        for flare in &mut self.flares {
            refresh(&self.device, &self.queue, &self.pipelines.material_layout, &self.materials, &self.samplers, &mut flare.material);
        }
        for corona in &mut self.coronas {
            refresh(&self.device, &self.queue, &self.pipelines.material_layout, &self.materials, &self.samplers, &mut corona.material);
        }
        for draw in self.particle_actors.iter_mut().flat_map(|a| a.draws.iter_mut().flatten()) {
            refresh(&self.device, &self.queue, &self.pipelines.material_layout, &self.materials, &self.samplers, &mut draw.material);
        }
        for character in self.characters.iter_mut().chain(&mut self.radar.meshes).flatten() {
            for section in &mut character.sections {
                refresh(&self.device, &self.queue, &self.pipelines.material_layout, &self.materials, &self.samplers, &mut section.material);
            }
        }
    }

    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    fn reserve_materials(&mut self, wanted: u32) {
        self.materials.reserve(&self.device, wanted);
    }

    pub fn upload(&mut self, scene: &Scene, textures: &mut dyn TextureSource) {
        self.clear();
        self.add_tile("", scene, textures);
    }

    pub fn upload_with_texture_detail(&mut self, scene: &Scene, textures: &mut dyn TextureSource, detail: i32) {
        self.clear();
        self.reload_texture_detail(detail, textures);
        self.add_tile("", scene, textures);
    }

    pub fn add_tile(&mut self, name: &str, scene: &Scene, textures: &mut dyn TextureSource) {
        self.begin_tile(name, scene);
        while !self.continue_tile(name, scene, textures, || true) {}
    }

    /// Makes room for a tile. `continue_tile` uploads its parts, and `remove_tile` also drops an unfinished one.
    pub fn begin_tile(&mut self, name: &str, scene: &Scene) {
        self.remove_tile(name);
        self.reserve_materials(scene.draws.iter().map(|draw| draw.material.passes.len() as u32).sum());
        let highest_zone = scene.draws.iter().map(|draw| usize::from(draw.zone)).max().unwrap_or(0);
        let zone_count = scene.zones.len().max(highest_zone + 1);
        let zone_base = self.free_zones(zone_count);
        let places = zone_base as usize..zone_base as usize + zone_count;
        self.zones.resize(self.zones.len().max(places.end), ZoneLighting::default());
        for (id, zone) in self.zones[places].iter_mut().enumerate() {
            *zone = scene.zones.get(id).copied().unwrap_or_default();
        }
        self.zone_buffer = zone_buffer(&self.device, &self.zones, 0);
        self.clear_group0_pool();
        let mut lightmaps = Vec::with_capacity(scene.lightmaps.len());
        for (index, group) in scene.lightmaps.iter().enumerate() {
            let layers: Vec<Arc<TextureData>> = group
                .slices
                .iter()
                .map(|mips| Arc::new(TextureData { width: group.width, height: group.height, format: group.format, mips: mips.clone() }))
                .collect();
            let view = self.textures.data_array_view(&self.device, &self.queue, &format!("{name}#lightmap{index}"), &layers);
            lightmaps.push((view, layers.len() as u32));
        }
        let mut projectors = vec![None; scene.draws.len()];
        for (projector, state) in scene.projectors.iter().enumerate() {
            for &draw in &state.draws {
                if let Some(index) = projectors.get_mut(draw) { *index = Some(projector); }
            }
        }
        self.tiles.push(GpuTile {
            projectors: scene.projectors.clone(),
            visible_projectors: Vec::new(),
            moving: Vec::new(),
            name: name.to_owned(),
            zone_base,
            zone_count,
            lightmaps,
            visible: false,
            fog_infos: scene.fog_infos.clone(),
            views: Vec::new(),
            view_ids: rustc_hash::FxHashMap::default(),
            upload: Some(TileUpload { projectors, ..Default::default() }),
        });
        self.update_projector_visibility();
    }

    /// Uploads parts of a tile while `more` allows it, at least one. `true` when the tile is whole and drawn from then on.
    pub fn continue_tile(
        &mut self,
        name: &str,
        scene: &Scene,
        textures: &mut dyn TextureSource,
        mut more: impl FnMut() -> bool,
    ) -> bool {
        let Some(tile) = self.tiles.iter().position(|tile| tile.name == name) else { return true };
        loop {
            let Some(mut upload) = self.tiles[tile].upload.take() else { return true };
            if self.upload_part(tile, &mut upload, scene, textures) {
                self.tiles[tile].upload = Some(upload);
            } else {
                self.finish_tile(tile, scene, textures);
                return true;
            }
            if !more() { return false; }
        }
    }

    /// `false` when nothing was left to upload.
    fn upload_part(
        &mut self,
        tile: usize,
        upload: &mut TileUpload,
        scene: &Scene,
        textures: &mut dyn TextureSource,
    ) -> bool {
        if let Some(draw) = scene.draws.get(upload.draw) {
            let shared = upload.geometry.get_or_insert_with(|| self.shared_geometry(&scene.draws[upload.draw..]));
            let geometry = shared.push(draw).unwrap_or_else(|| self.own_geometry(draw));
            shared.draws -= 1;
            if shared.draws == 0 {
                shared.vertices.unmap();
                shared.indices.unmap();
                upload.geometry = None;
            }
            self.static_passes = Some(std::mem::take(&mut upload.passes));
            if let Some(mut gpu) = self.gpu_draw_geometry(draw, textures, tile, geometry) {
                gpu.projector = upload.projectors[upload.draw];
                self.draws.push(gpu);
            }
            upload.passes = self.static_passes.take().unwrap_or_default();
            upload.draw += 1;
        } else if let Some(emitter) = scene.emitters.get(upload.emitter) {
            self.upload_particles(std::slice::from_ref(emitter), textures, tile);
            upload.emitter += 1;
        } else if let Some(mover) = scene.moving.get(upload.mover) {
            self.upload_movers(std::slice::from_ref(mover), textures, tile);
            upload.mover += 1;
        } else {
            return false;
        }
        true
    }

    fn finish_tile(&mut self, tile: usize, scene: &Scene, textures: &mut dyn TextureSource) {
        self.terrain_range = scene.terrain_range;
        self.global_fog = scene.global_fog;
        self.fog_level = scene.global_fog.level;
        self.wind = scene.wind;
        let zone_base = self.tiles[tile].zone_base;
        let sky_zone = scene.sky_bodies.first().map_or(zone_base, |body| zone_base + u32::from(body.zone));
        for light in &scene.coronas {
            let context = DrawContext { ambient: Default::default(), kind: DrawKind::Sprite, sun_affect: false, zone: zone_base, has_mask: false, lightmap_slices: 0, modulate_2x: false, fade: None, tint: None };
            let Some(material) = self.gpu_material(&light.material, context, None, None, textures, false) else { continue };
            let (vertices, indices) = self.quad_buffers();
            self.coronas.push(GpuCorona { light: light.clone(), state: crate::coronas::CoronaState::default(), vertices, indices, material, tile });
        }
        for body in &scene.sky_bodies {
            let zone = zone_base + u32::from(body.zone);
            let context = DrawContext { ambient: Default::default(), kind: DrawKind::Sprite, sun_affect: false, zone, has_mask: false, lightmap_slices: 0, modulate_2x: false, fade: None, tint: None };
            let Some(material) = self.gpu_material(&body.material, context, None, None, textures, false) else { continue };
            let (vertices, indices) = self.quad_buffers();
            self.bodies.push(GpuBody { body: body.clone(), vertices, indices, material, zone, tile });
        }
        for flare in &scene.flares {
            let context = DrawContext { ambient: Default::default(), kind: DrawKind::Sprite, sun_affect: false, zone: sky_zone, has_mask: false, lightmap_slices: 0, modulate_2x: false, fade: None, tint: None };
            let Some(material) = self.gpu_material(&flare_material(&flare.texture), context, None, None, textures, false) else { continue };
            let (vertices, indices) = self.quad_buffers();
            self.flares.push(GpuFlare { flare: flare.clone(), vertices, indices, material, tile });
        }
        self.bind_doors();
        self.tiles[tile].visible = true;
    }

    fn quad_buffers(&self) -> (wgpu::Buffer, wgpu::Buffer) {
        let vertices = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("sprite"), size: (size_of::<killer_assets::scene::Vertex>() * 4) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let indices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("sprite"), contents: bytemuck::cast_slice(&QUAD_INDICES), usage: wgpu::BufferUsages::INDEX });
        (vertices, indices)
    }

    fn tint_color(&self, tint: Option<SkyTint>) -> Option<[f32; 3]> {
        match tint? {
            SkyTint::SkyBox => Some(self.sky.sky_box),
            SkyTint::Hazering => Some(self.sky.hazering),
            SkyTint::Cloud(index) => self.sky.clouds.get(index).copied(),
        }
    }

    /// The space in which the interface is drawn. The original has no scale factor: it draws the interface in fixed
    /// pixels at the chosen resolution. On a screen with factor 2 the frame has twice the pixels, so the interface is
    /// laid out in the client's space and the GPU enlarges it to the frame: the size on the screen is the original's,
    /// and the 3D world has the full resolution. `None` is the size of the frame.
    pub fn set_lines(&mut self, lines: &[crate::lines::Line]) {
        self.lines.upload(&self.device, &self.queue, lines);
    }

    /// Pixels of the screen that the text above the characters is laid out for, when the world is drawn smaller than that.
    pub fn set_screen_size(&mut self, size: Option<(u32, u32)>) {
        self.screen_size = size;
    }

    pub fn set_ui_size(&mut self, size: Option<(u32, u32)>) {
        self.ui_size = size;
    }

    pub fn set_ui_external_texture(&mut self, name: &str, view: SharedView, size: [f32; 2]) {
        self.ui.set_external_texture(name, view, size);
    }

    pub fn clear_ui_external_texture(&mut self, name: &str) {
        self.ui.clear_external_texture(name);
    }

    pub fn set_ui(&mut self, list: &DrawList, textures: &mut dyn TextureSource) {
        self.ui.upload(&self.device, &self.queue, list, &mut self.textures, textures);
    }

    pub fn update_world_text(&mut self, mesh: &crate::ui::UiMesh, texture: &wgpu::TextureView) {
        self.world_text.upload_mesh(&self.device,&self.queue,mesh,texture);
    }

    pub fn clear_world_text(&mut self) {
        self.world_text.clear();
    }

    pub fn clear_ui(&mut self) {
        self.ui.clear();
        self.world_text.clear();
    }

    fn gpu_material(&mut self, material: &Material, context: DrawContext, mask: Option<&str>, lightmap: Option<SharedView>, textures: &mut dyn TextureSource, skinned: bool) -> Option<GpuMaterial> {
        let cutout;
        let material = if self.enhancements.foliage_cutout && context.kind == DrawKind::StaticMesh && material.passes.iter().any(crate::pipeline::blended_cutout) {
            cutout = crate::pipeline::foliage_cutout(material);
            &cutout
        } else {
            material
        };
        self.reserve_materials(material.passes.len() as u32);
        let mut passes = Vec::with_capacity(material.passes.len());
        for (index, pass) in material.passes.iter().enumerate() {
            let slot = self.materials.take()?;
            self.textures.release_material(slot);
            let gpu = MaterialGpu::at(material, pass, &context, self.time, self.tint_color(context.tint));
            let mut key = PipelineKey::of(pass, context.kind);
            key.bsp_projector = material.root_class == "projectormaterial";
            key.discards |= skinned;
            self.pipelines.prepare(&self.device, key, skinned);
            let views = self.pass_views(material, index, slot, mask, lightmap.clone(), textures);
            let animated = pass.animated() || context.tint.is_some() || context.ambient.glow == 255 || material.pass_stages(pass).iter().any(|stage| stage.animated());
            let fades = crate::pipeline::modifier_class(pass) & 3 != 0;
            let shared = self.static_passes.as_mut().filter(|_| !animated);
            let shared = shared.map(|passes| passes.entry(StaticPass::new(&gpu, &views)));
            if let Some(Entry::Occupied(known)) = &shared {
                let (known, bind_group) = known.get().clone();
                release_slot(&mut self.materials, &mut self.textures, slot);
                self.materials.share(known);
                passes.push(GpuPass { key, bind_group, views, slot: known, animated, pass: index, fades });
                continue;
            }
            self.materials.write(&self.queue, slot, &gpu);
            let bind_group = bind_material(&self.device, &self.pipelines.material_layout, &self.samplers, &self.materials, slot, &views);
            if let Some(Entry::Vacant(vacant)) = shared {
                vacant.insert((slot, bind_group.clone()));
            }
            passes.push(GpuPass { key, bind_group, views, slot, animated, pass: index, fades });
        }
        Some(GpuMaterial { material: material.clone(), context, passes })
    }

    fn gpu_draw_geometry(&mut self, draw: &MeshDraw, textures: &mut dyn TextureSource, tile: usize, geometry: Geometry) -> Option<GpuDraw> {
        let lightmap = draw.lightmap.and_then(|group| self.tiles[tile].lightmaps.get(group)).cloned();
        let zone = self.tiles[tile].zone_base + u32::from(draw.zone);
        self.gpu_draw_with(draw, textures, tile, zone, lightmap, geometry)
    }

    fn gpu_draw(&mut self, draw: &MeshDraw, textures: &mut dyn TextureSource, tile: usize) -> Option<GpuDraw> {
        let geometry = self.own_geometry(draw);
        self.gpu_draw_geometry(draw, textures, tile, geometry)
    }

    fn own_geometry(&self, draw: &MeshDraw) -> Geometry {
        let vertices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&draw.vertices), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST });
        let indices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&draw.indices), usage: wgpu::BufferUsages::INDEX });
        Geometry { vertices, indices, base_vertex: 0, first_index: 0 }
    }

    /// Mapped buffers for as many of the first draws as fit under the size limits.
    fn shared_geometry(&self, draws: &[MeshDraw]) -> SharedGeometry {
        let (mut count, mut vertex_bytes, mut index_bytes) = (0, 0u64, 0u64);
        for draw in draws {
            let vertices = size_of_val(draw.vertices.as_slice()) as u64;
            let indices = (mapped_indices(draw) * size_of::<u32>()) as u64;
            let full = vertex_bytes + vertices > SHARED_VERTEX_BYTES || index_bytes + indices > SHARED_INDEX_BYTES;
            if count > 0 && full {
                break;
            }
            count += 1;
            vertex_bytes += vertices;
            index_bytes += indices;
        }
        let buffer = |label, size, usage| {
            let mapped_at_creation = true;
            self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation })
        };
        let vertices = buffer("map meshes", vertex_bytes, wgpu::BufferUsages::VERTEX);
        let indices = buffer("map indices", index_bytes, wgpu::BufferUsages::INDEX);
        SharedGeometry { vertices, indices, draws: count, next_vertex: 0, next_index: 0 }
    }

    fn gpu_draw_with(&mut self, draw: &MeshDraw, textures: &mut dyn TextureSource, tile: usize, zone: u32, lightmap: Option<(SharedView, u32)>, geometry: Geometry) -> Option<GpuDraw> {
        let Geometry { vertices, indices, base_vertex, first_index } = geometry;
        let lightmap_slices = lightmap.as_ref().map_or(0, |(_, slices)| *slices);
        let context = DrawContext { ambient: draw.actor.map(|a| a.ambient).unwrap_or_default(), kind: draw.kind, sun_affect: draw.sun_affect, zone, has_mask: draw.mask.is_some(), lightmap_slices, modulate_2x: draw.modulate_2x, fade: draw.fade, tint: draw.tint };
        let mut material = self.gpu_material(&draw.material, context, draw.mask.as_deref(), lightmap.map(|(view, _)| view), textures, false)?;
        let instances = (!draw.instances.is_empty()).then(|| {
            for pass in &mut material.passes {
                pass.key.instanced = true;
                self.pipelines.prepare(&self.device, pass.key, false);
            }
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("decorations"), contents: bytemuck::cast_slice(&draw.instances), usage: wgpu::BufferUsages::VERTEX })
        });
        let sum = draw.world_vertices().fold(glam::Vec3::ZERO, |acc, v| acc + glam::Vec3::from(v.position));
        let center = sum / draw.world_vertex_count().max(1) as f32;
        let radius = draw.world_vertices().map(|v| glam::Vec3::from(v.position).distance(center)).fold(0.0, f32::max);
        let bounds = draw.world_vertices().map(|v| glam::Vec3::from(v.position)).fold((glam::Vec3::MAX, glam::Vec3::MIN), |(min, max), v| (min.min(v), max.max(v)));
        let chunked = draw.instances.is_empty() && draw.pass == Pass::Opaque && matches!(draw.kind, DrawKind::Bsp | DrawKind::Terrain | DrawKind::StaticMesh);
        let chunks = draw.indices.chunks(CHUNK_INDICES).filter(|_| chunked).map(|chunk| {
            chunk.iter().filter_map(|&index| draw.vertices.get(index as usize)).map(|v| glam::Vec3::from(v.position)).fold((glam::Vec3::MAX, glam::Vec3::MIN), |(min, max), v| (min.min(v), max.max(v)))
        }).collect();
        let view = draw.actor.filter(|_| draw.kind == DrawKind::StaticMesh).map(|cull| {
            let GpuTile { views, view_ids, .. } = &mut self.tiles[tile];
            *view_ids.entry(cull.id).or_insert_with(|| {
                views.push(ActorState::default());
                views.len() - 1
            })
        });
        Some(GpuDraw { instances, instance_count: draw.instances.len().max(1) as u32, projector: None, source: 0, moving: None, spawned: None, vertices, indices, base_vertex, first_index, index_count: draw.indices.len() as u32, material, pass: draw.pass, sort_level: draw.material.sorting_level, center, radius, bounds, chunks, emitted: false, zone, sector: draw.sector, actor: draw.actor, view, tile })
    }

    pub fn upload_character(&mut self, mesh: &CharacterMesh, textures: &mut dyn TextureSource) -> CharacterId {
        let character = self.gpu_character(mesh, textures);
        match self.characters.iter().position(Option::is_none) {
            Some(slot) => {
                self.characters[slot] = Some(character);
                CharacterId(slot)
            }
            None => {
                self.characters.push(Some(character));
                CharacterId(self.characters.len() - 1)
            }
        }
    }

    fn gpu_character(&mut self, mesh: &CharacterMesh, textures: &mut dyn TextureSource) -> GpuCharacter {
        // The optional model smoothing divides only the most detailed level; 0 keeps the meshes exactly as they
        // came. The smoothed mesh keeps the original vertices first, and each section maps to its smoothed range
        // by position, so the validity of the original section decides whether it is drawn.
        let levels = (self.enhancements.model_smoothing > 0 && mesh.lod.as_ref().is_none_or(|lod| lod.index == 0))
            .then_some(self.enhancements.model_smoothing);
        let smoothed = levels.map(|levels| {
            let ranges: Vec<(u32, u32)> =
                mesh.sections.iter().map(|section| (section.first_index, section.index_count)).collect();
            killer_assets::mesh_smoothing::smooth(&mesh.vertices, &mesh.indices, &ranges, levels)
        });
        let vertices: Vec<SkinnedVertex> = match &smoothed {
            Some(smoothed) => smoothed.vertices.iter().map(SkinnedVertex::from).collect(),
            None => mesh.vertices.iter().map(SkinnedVertex::from).collect(),
        };
        let indices: &[u32] = match &smoothed {
            Some(smoothed) => &smoothed.indices,
            None => &mesh.indices,
        };
        let vertices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("character"), contents: bytemuck::cast_slice(&vertices), usage: wgpu::BufferUsages::VERTEX });
        let indices = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("character"), contents: bytemuck::cast_slice(indices), usage: wgpu::BufferUsages::INDEX });
        let total = mesh.indices.len() as u64;
        let mut sections = Vec::with_capacity(mesh.sections.len());
        for (position, section) in mesh.sections.iter().enumerate() {
            // The same range test `valid_sections` applies, checked against the original index buffer.
            if section.index_count == 0 || u64::from(section.first_index) + u64::from(section.index_count) > total {
                continue;
            }
            let context = DrawContext { ambient: Default::default(), kind: DrawKind::Actor, sun_affect: true, zone: 0, has_mask: false, lightmap_slices: 0, modulate_2x: true, fade: None, tint: None };
            let Some(material) = self.gpu_material(&section.material, context, None, None, textures, true) else { continue };
            let (first_index, index_count) = match &smoothed {
                Some(smoothed) => smoothed.sections[position],
                None => (section.first_index, section.index_count),
            };
            sections.push(GpuSection { first_index, index_count, material, translucent: section.pass == Pass::Translucent });
        }
        let mut bone_boxes = Vec::new();
        for vertex in &mesh.vertices {
            for (&bone, _) in vertex.bones.iter().zip(&vertex.weights).filter(|(_, weight)| **weight != 0.0) {
                let bone = usize::from(bone);
                if bone_boxes.len() <= bone { bone_boxes.resize(bone + 1, (glam::Vec3::MAX, glam::Vec3::MIN)); }
                let (min, max) = &mut bone_boxes[bone];
                (*min, *max) = (min.min(vertex.position.into()), max.max(vertex.position.into()));
            }
        }
        GpuCharacter { vertices, indices, sections, radius: mesh.bounding_sphere[3], bone_boxes }
    }

    pub fn remove_character(&mut self, id: CharacterId) {
        if let Some(slot) = self.characters.get_mut(id.0)
            && let Some(character) = slot.take()
        {
            for section in character.sections {
                for pass in section.material.passes {
                    release_slot(&mut self.materials, &mut self.textures, pass.slot);
                }
            }
        }
        self.instances.retain(|instance| instance.character != id.0);
    }

    pub fn set_instances(&mut self, instances: &[CharacterInstance]) {
        let stride = self.object_buffers.stride;
        let mut objects = std::mem::take(&mut self.object_bytes);
        let mut uniforms: Vec<ObjectUniform> = Vec::with_capacity(instances.len());
        let mut palette = std::mem::take(&mut self.palette_matrices);
        objects.clear();
        palette.clear();
        let mut uploaded = rustc_hash::FxHashMap::default();
        self.instances.clear();
        for instance in instances {
            let known = self.characters.get(instance.mesh.0).is_some_and(Option::is_some);
            if !known || instance.palette.is_empty() {
                continue;
            }
            let center = instance.world.w_axis.truncate();
            let zone = self.zone_base_at(center) + u32::from(instance.zone);
            let sun_affect = instance.sun_affect;
            let sun_visible = sun_affect && self.sun_visibility.visible(instance.actor_id);
            let limit = 4usize.saturating_sub(usize::from(sun_visible));
            let level = &instance.lights[..instance.lights.len().min(limit)];
            let first = level.len() + usize::from(sun_visible);
            let lights: Vec<PointLight> = level.iter().chain(instance.pawn_lights.iter().take(MAX_HARDWARE_LIGHTS.saturating_sub(first))).copied().collect();
            let bones = instance.palette.len();
            let first_bone = *uploaded.entry(instance.palette.as_ptr()).or_insert_with(|| {
                palette.extend(instance.palette.iter().map(Mat4::to_cols_array_2d));
                palette.len() - bones
            });
            let mut uniform =
                ObjectUniform::new(instance.world, first_bone as u32, bones as u32, zone, sun_affect, &lights);
            uniform.sun_visible = u32::from(sun_visible);
            uniform.ambient = [f32::from(instance.ambient[0]) / 255.0, f32::from(instance.ambient[1]) / 255.0, f32::from(instance.ambient[2]) / 255.0, 0.0];
            uniform.overlay = instance.overlay;
            uniform.set_visibility(self.character_visibility.get(&instance.actor_id).copied().unwrap_or(1.0));
            uniform.set_light_sphere(instance.light_sphere, &lights);
            uniforms.push(uniform);
            let radius = self.characters[instance.mesh.0].as_ref().map_or(0.0, |character| {
                character.radius * instance.world.x_axis.truncate().length().max(instance.world.y_axis.truncate().length()).max(instance.world.z_axis.truncate().length())
            });
            self.instances.push(DrawInstance {
                character: instance.mesh.0,
                object: 0,
                center: instance.world.w_axis.truncate(),
                actor_id: instance.actor_id,
                position: instance.actor_position,
                collision_height: instance.collision_height,
                shadow_caster: instance.shadow_caster,
                radius,
                world: instance.world,
                palette: (first_bone, bones),
            });
        }
        // The objects go to the GPU grouped by mesh, so `draw_characters` draws each mesh's instances in one call.
        let mut order: Vec<usize> = (0..self.instances.len()).collect();
        order.sort_by_key(|&index| self.instances[index].character);
        for (element, &index) in order.iter().enumerate() {
            self.instances[index].object = element as u32;
            objects.extend_from_slice(bytemuck::bytes_of(&uniforms[index]));
        }
        if !self.instances.is_empty()
            && (objects.len() as u64 > self.object_buffers.objects.size() || palette.len() as u64 * 64 > self.object_buffers.palette.size())
        {
            let slots = (objects.len() as u64 / stride).next_power_of_two().max(self.object_buffers.objects.size() / stride);
            let matrices = (palette.len() as u64).next_power_of_two().max(self.object_buffers.palette.size() / 64);
            self.object_buffers = object_buffers(&self.device, &self.pipelines.object_layout, stride, slots, matrices);
        }
        self.object_bytes = objects;
        self.palette_matrices = palette;
    }

    pub fn instance_count(&self) -> usize {
        self.instances.len()
    }

    pub fn shadow_count(&self) -> usize {
        self.shadow_targets.entries.iter().filter(|target| target.owner.is_some()).count()
    }

    pub fn visible_draw_count(&self, camera: &Camera, aspect: f32) -> usize {
        self.visible_stats(camera, aspect).0
    }

    /// Draws and triangles of the world that this frame would issue.
    pub fn visible_stats(&self, camera: &Camera, aspect: f32) -> (usize, usize) {
        let frustum = camera.frustum(aspect);
        self.draws
            .iter()
            .filter(|draw| draw.index_count != 0 && self.tile_visible(draw) && !self.zone(draw.zone).is_sky && self.sector_visible(draw, &frustum, camera.eye))
            .fold((0, 0), |acc, draw| (acc.0 + 1, acc.1 + draw.index_count as usize / 3))
    }

    fn upload_instances(&self) {
        if self.instances.is_empty() {
            return;
        }
        self.uploads.write(&self.object_buffers.objects, 0, &self.object_bytes);
        self.uploads.write(&self.object_buffers.palette, 0, bytemuck::cast_slice(&self.palette_matrices));
    }

    /// The state of this frame for the materials of `draws` and of the characters.
    fn animate_materials(&mut self, draws: &[usize]) {
        let mut upload = std::mem::take(&mut self.material_upload);
        let mut emit = |first, blocks: &[u8]| self.materials.upload(&self.uploads, first, blocks);
        let time = self.time;
        let mut refresh = |material: &GpuMaterial| {
            for pass in material.passes.iter().filter(|pass| pass.animated) {
                let gpu = MaterialGpu::at(&material.material, &material.material.passes[pass.pass], &material.context, time, self.tint_color(material.context.tint));
                upload.push(pass.slot, &gpu, &mut emit);
            }
        };
        for &index in draws {
            refresh(&self.draws[index].material);
        }
        let mut refreshed=vec![false;self.characters.len()];
        for instance in &self.instances {
            let Some(seen)=refreshed.get_mut(instance.character) else {continue};
            if *seen {continue;}
            *seen=true;
            let Some(character)=self.characters[instance.character].as_ref() else {continue};
            for section in &character.sections {
                refresh(&section.material);
            }
        }
        upload.flush(&mut emit);
        self.material_upload = upload;
    }

    fn pass_views(&mut self, material: &Material, pass: usize, slot: u32, mask: Option<&str>, lightmap: Option<SharedView>, textures: &mut dyn TextureSource) -> PassViews {
        let stages = material.pass_stages(&material.passes[pass]);
        let mut views = Vec::with_capacity(MAX_STAGES);
        let mut clamps = Vec::with_capacity(MAX_STAGES);
        let mut cube = None;
        let mask = mask.map(|path| self.textures.alpha_map_view(&self.device, &self.queue, textures, path));
        for stage in stages.iter().take(MAX_STAGES) {
            match &stage.source {
                StageSource::Texture(texture) => {
                    let mut paths = Vec::with_capacity(texture.frames.len() + 1);
                    paths.push(texture.path.clone());
                    if texture.animated() {
                        paths.extend(texture.frames.iter().cloned());
                    }
                    views.push(self.textures.material_array_view(&self.device, &self.queue, textures, &paths, slot));
                    clamps.push(texture.clamp);
                }
                StageSource::Cubemap(cubemap) => {
                    cube = Some(self.textures.cube_view(&self.device, &self.queue, textures, &cubemap.faces));
                    views.push(self.textures.white_array());
                    clamps.push([false; 2]);
                }
                StageSource::Factor | StageSource::Diffuse => {
                    views.push(self.textures.white_array());
                    clamps.push([false; 2]);
                }
                StageSource::ProjectorFacing => {
                    cube = Some(self.textures.projector_facing(&self.device, &self.queue));
                    views.push(self.textures.white_array());
                    clamps.push([true; 2]);
                }
            }
        }
        while views.len() < MAX_STAGES {
            views.push(self.textures.white_array());
            clamps.push([false; 2]);
        }
        let lightmap = lightmap.unwrap_or_else(|| self.textures.white_array());
        PassViews { textures: views, clamps, cube: cube.unwrap_or_else(|| self.textures.white_cube()), mask: mask.unwrap_or_else(|| self.textures.white()), lightmap }
    }

    fn zone(&self, id: u32) -> ZoneLighting {
        self.zones.get(id as usize).copied().unwrap_or_default()
    }

    /// The first gap of `count` places between the zones of the tiles, which stay where they are while a tile lives.
    fn free_zones(&self, count: usize) -> u32 {
        let mut taken: Vec<_> = self.tiles.iter().map(|tile| (tile.zone_base, tile.zone_count as u32)).collect();
        taken.sort_unstable();
        let mut free = 0;
        for (base, zones) in taken {
            if (base - free) as usize >= count {
                break;
            }
            free = base + zones;
        }
        free
    }

    /// `GetCurrentSWLevel`: the tile that contains the point when it is loaded, else the main one.
    fn zone_base_at(&self, position: glam::Vec3) -> u32 {
        let name = tile_name(position.x, position.y);
        self.tiles.iter().find(|tile| tile.name == name).or(self.tiles.first()).map_or(0, |tile| tile.zone_base)
    }

    fn tile_visible(&self, draw: &GpuDraw) -> bool {
        (self.projectors || draw.pass != Pass::Projector) && self.tiles.get(draw.tile).is_none_or(|tile| {
            tile.visible && draw.projector.is_none_or(|index| tile.visible_projectors.get(index).copied().unwrap_or(false))
        })
    }

    /// The single-sample depth of the scene's size, filled from the scene's depth before the translucent half of
    /// the world pass draws. Ready for `RENDER_ATTACHMENT` (the copy writes into it) and `TEXTURE_BINDING`.
    fn soft_depth_view(&mut self, size: (u32, u32)) -> wgpu::TextureView {
        if self.soft_depth.as_ref().is_none_or(|(_, known)| *known != size) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("scene depth"),
                size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::pipeline::DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            self.soft_depth = Some((view, size));
            // The pooled group-0 bind groups hold the old copy; they are so few that rebuilding them is free.
            self.clear_group0_pool();
        }
        match &self.soft_depth {
            Some((view, _)) => view.clone(),
            None => self.blank_depth.clone(),
        }
    }

    /// The pooled group-0 bind groups are so few that dropping them outright, when what they bind changes (a tile's
    /// zones, the soft depth, the sun's shadow map), is free.
    fn clear_group0_pool(&mut self) {
        let slots = self.uniform_slots.get_mut();
        slots.groups.clear();
        slots.depths.clear();
        slots.suns.clear();
        slots.next = 0;
    }

    /// The sun's shadow map of `Enhancements::sun_shadows`: the depth of what stands between the sun and the world
    /// around the focus, from an ortho box along the sun direction covering `2 * sun_shadow::SUN_SHADOW_EXTENT`
    /// across the viewer's pawn (else the view target, else the camera target). Drawn once per frame, before the
    /// scene passes, out of the depth-only `sun_static`/`sun_skinned` pipelines. The returned light brings the
    /// matrix the shading shaders look the receiver depth up by, through `EnvironmentUniform::sun_map`.
    fn render_sun_shadows(&mut self, encoder: &mut wgpu::CommandEncoder, environment: &Environment, camera: &Camera) -> Option<crate::sun_shadow::SunLight> {
        if !self.enhancements.sun_shadows || environment.sun_brightness <= 0.0 || environment.sun_dir.z >= 0.0 {
            return None;
        }
        let focus = self.viewer.map(|viewer| viewer.position).or(self.view_target).unwrap_or(camera.target);
        let mut light = crate::sun_shadow::SunLight::new(focus, environment.sun_dir);
        // The draws are kept as indices: the pool clearing below takes `self` mutable across both loops.
        let shadow_meshes: Vec<usize> = self
            .draws
            .iter()
            .enumerate()
            .filter(|(_, draw)| {
                // Opaque, not instanced, of the kinds the shading shaders shade by the sun, and only as much of
                // their material as is not translucent or cut out: a foliage card would cast a solid rectangle.
                draw.index_count != 0
                    && draw.pass == Pass::Opaque
                    && draw.instances.is_none()
                    && matches!(draw.material.context.kind, DrawKind::StaticMesh | DrawKind::Bsp | DrawKind::Terrain)
                    && draw.material.passes.iter().any(|pass| !pass.key.alpha_blend && !pass.key.alpha_test)
                    && self.tile_visible(draw)
                    && light.covers(draw.center, draw.radius)
            })
            .map(|(index, _)| index)
            .collect();
        let shadow_actors: Vec<usize> = self
            .instances
            .iter()
            .enumerate()
            .filter(|(_, instance)| self.characters.get(instance.character).is_some_and(Option::is_some))
            .map(|(index, _)| index)
            .collect();
        if shadow_meshes.is_empty() && shadow_actors.is_empty() {
            return None;
        }
        let side = crate::sun_shadow::SUN_SHADOW_MAP.min(self.device.limits().max_texture_dimension_2d);
        if self.sun_map.is_none() {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("sun shadow"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::pipeline::DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            self.sun_map = Some((texture, view));
            // The pooled group-0 bind groups still hold the blank at binding 4.
            self.clear_group0_pool();
        }
        light.texel = 2.0 * crate::sun_shadow::SUN_SHADOW_EXTENT / side as f32;
        // One turn for each mesh: what does not move stays where its vertices are.
        let still = TurnInstance::new(glam::Vec3::ZERO, glam::Mat3::IDENTITY, glam::Vec3::ZERO);
        let turns: Vec<TurnInstance> = shadow_meshes.iter().map(|&index| self.draws[index].moving.as_ref().and_then(|moving| moving.turn).unwrap_or(still)).collect();
        if turns.len() > self.sun_turn_capacity {
            self.sun_turn_capacity = turns.len().next_power_of_two();
            self.sun_turn_buffer = turn_buffer(&self.device, self.sun_turn_capacity);
        }
        self.uploads.write(&self.sun_turn_buffer, 0, bytemuck::cast_slice(&turns));
        let (_, sun_view) = self.sun_map.as_ref()?;
        let group0 = self.slot_group(&CameraUniform { view_proj: light.view_proj.to_cols_array_2d(), view: light.view.to_cols_array_2d(), eye: light.eye.extend(1.0).to_array(), soft: [0.0; 4], relative_view_proj: CameraUniform::relative(light.view_proj, light.eye) }, None, false);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sun shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: sun_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &group0, &[]);
        pass.set_pipeline(&self.pipelines.sun_static);
        pass.set_vertex_buffer(1, self.sun_turn_buffer.slice(..));
        let mut bound: Option<(&wgpu::Buffer, &wgpu::Buffer)> = None;
        for (turn, index) in (0..).zip(&shadow_meshes) {
            let draw = &self.draws[*index];
            if bound != Some((&draw.vertices, &draw.indices)) {
                pass.set_vertex_buffer(0, draw.vertices.slice(..));
                pass.set_index_buffer(draw.indices.slice(..), wgpu::IndexFormat::Uint32);
                bound = Some((&draw.vertices, &draw.indices));
            }
            pass.draw_indexed(draw.first_index..draw.first_index + draw.index_count, draw.base_vertex, turn..turn + 1);
        }
        pass.set_pipeline(&self.pipelines.sun_skinned);
        pass.set_bind_group(1, &self.object_buffers.bind_group, &[]);
        bound = None;
        for index in &shadow_actors {
            let Some(character) = self.characters.get(self.instances[*index].character).and_then(Option::as_ref) else { continue };
            if bound != Some((&character.vertices, &character.indices)) {
                pass.set_vertex_buffer(0, character.vertices.slice(..));
                pass.set_index_buffer(character.indices.slice(..), wgpu::IndexFormat::Uint32);
                bound = Some((&character.vertices, &character.indices));
            }
            let object = self.instances[*index].object;
            for section in character.sections.iter().filter(|section| !section.translucent) {
                pass.draw_indexed(section.first_index..section.first_index + section.index_count, 0, object..object + 1);
            }
        }
        drop(pass);
        Some(light)
    }

    fn slot_group(&self, uniform: &CameraUniform, scene_depth: Option<&wgpu::TextureView>, sun: bool) -> wgpu::BindGroup {
        let mut slots = self.uniform_slots.borrow_mut();
        let wanted = scene_depth.is_some();
        let mut index = slots.next;
        while index < slots.groups.len() && (slots.depths[index] != wanted || slots.suns[index] != sun) {
            index += 1;
        }
        if index == slots.groups.len() {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("camera"), size: size_of::<CameraUniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let depth = scene_depth.unwrap_or(&self.blank_depth);
            let map = self.sun_map.as_ref().map(|(_, view)| view).filter(|_| sun).unwrap_or(&self.blank_depth);
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("camera group"),
                layout: &self.pipelines.group0_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: self.env_buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: self.zone_buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(map) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.sun_sampler) },
                ],
            });
            slots.groups.push((buffer, group));
            slots.depths.push(wanted);
            slots.suns.push(sun);
        }
        let (buffer, group) = &slots.groups[index];
        self.uploads.write(buffer, 0, bytemuck::bytes_of(uniform));
        let group = group.clone();
        slots.next = index + 1;
        group
    }

    fn group0(&self, camera: &Camera, aspect: f32) -> wgpu::BindGroup {
        self.camera_group0(camera, aspect, [0.0; 4], None, self.sun_bound)
    }

    /// Group 0 with the copied scene depth and the flag that turns the sprite fade on, for the translucent half of
    /// the world pass.
    fn translucent_group0(&self, camera: &Camera, aspect: f32, depth: &wgpu::TextureView) -> wgpu::BindGroup {
        let soft = [1.0, camera.near, camera.far, crate::pipeline::SOFT_FADE_DISTANCE];
        self.camera_group0(camera, aspect, soft, Some(depth), self.sun_bound)
    }

    fn camera_group0(&self, camera: &Camera, aspect: f32, soft: [f32; 4], depth: Option<&wgpu::TextureView>, sun: bool) -> wgpu::BindGroup {
        self.slot_group(&CameraUniform { view_proj: camera.view_proj(aspect).to_cols_array_2d(), view: camera.view().to_cols_array_2d(), eye: camera.eye.extend(1.0).to_array(), soft, relative_view_proj: camera.relative_view_proj(aspect).to_cols_array_2d() }, depth, sun)
    }

    fn shadow_group0(&self, projection: &crate::shadow::Projection) -> wgpu::BindGroup {
        self.slot_group(&CameraUniform { view_proj: projection.view_proj.to_cols_array_2d(), view: Mat4::IDENTITY.to_cols_array_2d(), eye: projection.camera.extend(1.0).to_array(), soft: [0.0; 4], relative_view_proj: CameraUniform::relative(projection.view_proj, projection.camera) }, None, false)
    }

    fn shadow_material(&mut self, target: usize, projection: &crate::shadow::Projection) -> Option<GpuMaterial> {
        let mut material = texture_material("");
        material.root_class = "projectormaterial".to_owned();
        material.transparent = true;
        material.stages[0].coord_source = CoordSource::Projection { matrix: projection.texture_matrix.to_cols_array_2d(), divide_z: true };
        material.stages[0].color_op = ColorOp::SelectTexture;
        material.stages[0].alpha_op = AlphaOp::Texture;
        // The silhouette is opaque (`ShadowDarkness` is 255), and `bProjectOnBackfaces` is off.
        material.stages.push(l2_catalog::Stage { source: StageSource::ProjectorFacing, uv: Vec::new(), coord_source: CoordSource::ProjectorNormal { matrix: projection.normal_matrix.to_cols_array_2d() }, color_op: ColorOp::SelectCurrent, alpha_op: AlphaOp::Modulate, swapped: false });
        {
            let pass = material.passes.first_mut()?;
            pass.stages = 0..2;
            pass.src = BlendFactor::SrcAlpha;
            pass.dst = BlendFactor::InvSrcAlpha;
            pass.alpha_blend = true;
            pass.z_write = false;
            pass.z_test = true;
            pass.fog = FogMode::Zone;
            pass.lit = false;
            pass.light_after = 1;
        }
        let pass = material.passes.first()?;
        let context = DrawContext { ambient: Default::default(), kind: DrawKind::Projector, sun_affect: false, zone: 0, has_mask: false, lightmap_slices: 0, modulate_2x: false, fade: None, tint: None };
        let mut gpu = MaterialGpu::new(&material, pass, &context, self.time);
        (gpu.uv_u[0], gpu.uv_v[0]) = ShadowTargets::tile_uv(target);
        let key = PipelineKey { pawn_shadow: true, ..PipelineKey::of(pass, DrawKind::Projector) };
        if self.shadow_bindings.len() <= target {
            self.shadow_bindings.resize_with(target + 1, || None);
        }
        let current = self.shadow_bindings[target].as_ref().is_some_and(|binding| {
            binding.key == key && binding.target == self.shadow_targets.blurred_array_view
        });
        if !current {
            let slot = match self.shadow_bindings[target].as_ref() {
                Some(binding) => binding.slot,
                None => {
                    self.reserve_materials(1);
                    self.materials.take()?
                }
            };
            // The ground is drawn again with its own culling: the faces of the BSP wind the other way, and a shadow
            // culled like a mesh dropped every one of them that is seen.
            for cull in [CullMode::None, CullMode::Back, CullMode::Front] {
                for (instanced, turned) in [(false, false), (true, false), (false, true)] {
                    self.pipelines.prepare(&self.device, PipelineKey { instanced, turned, cull, ..key }, false);
                }
            }
            let target_view = self.shadow_targets.blurred_array_view.clone();
            let views = PassViews {
                textures: std::iter::once(Arc::new(target_view.clone())).chain((1..MAX_STAGES).map(|_| self.textures.white_array())).collect(),
                clamps: vec![[true; 2]; MAX_STAGES],
                cube: self.textures.projector_facing(&self.device, &self.queue),
                mask: self.textures.white(),
                lightmap: self.textures.white_array(),
            };
            let bind_group = bind_material(&self.device, &self.pipelines.material_layout, &self.samplers, &self.materials, slot, &views);
            self.shadow_bindings[target] = Some(ShadowBinding { slot, key, bind_group, views, target: target_view });
        }
        let binding = self.shadow_bindings[target].as_ref()?;
        self.materials.upload(&self.uploads, binding.slot, bytemuck::bytes_of(&gpu));
        Some(GpuMaterial { material, context, passes: vec![GpuPass { key, bind_group: binding.bind_group.clone(), views: binding.views.clone(), slot: binding.slot, animated: false, pass: 0, fades: false }] })
    }

    /// The world corners of the boxes a drawn instance's bones move, skinned like `shadow.wgsl`.
    fn skinned_corners(&self, part: &DrawInstance) -> impl Iterator<Item = glam::Vec3> + '_ {
        let boxes = self.characters.get(part.character).and_then(Option::as_ref).map_or(&[][..], |character| &character.bone_boxes);
        let (world, (first, count)) = (part.world, part.palette);
        let palette = self.palette_matrices.get(first..first + count).unwrap_or_default();
        boxes.iter().enumerate().filter(|(_, (min, max))| min.cmple(*max).all()).filter_map(move |(bone, &(min, max))| {
            let matrix = world * Mat4::from_cols_array_2d(palette.get(bone.min(count - 1))?);
            Some((0..8).map(move |corner| {
                let pick = glam::BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
                matrix.transform_point3(glam::Vec3::select(pick, max, min))
            }))
        }).flatten()
    }

    /// The slots stay with `shadow_bindings`, which reuses them next frame.
    fn clear_shadow_projectors(&mut self) {
        self.shadow_projectors.clear();
    }

    fn render_shadows(&mut self, encoder: &mut wgpu::CommandEncoder, environment: &Environment, view: &Frustum) {
        if !self.pawn_shadow || self.keep_min_frame_rate {
            return;
        }
        let Some(viewer) = self.viewer else { return };
        self.clear_shadow_projectors();
        self.shadow_targets.begin_frame();
        let mut actors: Vec<(DrawInstance, Vec<DrawInstance>)> = Vec::new();
        let mut indices = HashMap::new();
        for instance in self.instances.iter().filter(|instance| instance.shadow_caster) {
            let index = *indices.entry(instance.actor_id).or_insert(actors.len());
            if index == actors.len() {
                actors.push((*instance, Vec::new()));
            }
            let (actor, parts) = &mut actors[index];
            actor.radius = actor.radius.max(instance.radius);
            parts.push(*instance);
        }
        // A crowd has more actors than there are targets: the nearest ones in view get them.
        actors.sort_by(|(a, _), (b, _)| {
            let distance = |actor: &DrawInstance| actor.position.distance_squared(viewer.position);
            distance(a).total_cmp(&distance(b))
        });
        // Each actor's light, tile and camera first: the silhouettes then go to the atlas in a single pass.
        use crate::shadow::{Projection, ShadowVolume};
        let mut shadows: Vec<(usize, Projection, ShadowVolume, wgpu::BindGroup, Vec<DrawInstance>)> = Vec::new();
        for (instance, parts) in actors {
            if crate::shadow::hidden(false, true, instance.position.to_array(), None, Some(crate::shadow::Viewer { controller: viewer.position.to_array(), pawn: None }), 0.2) {
                continue;
            }
            let mut light = crate::shadow::LightInfo { blob: false, direction: [0.0, 0.0, 10.0], distance: 1500.0, max_trace_distance: 1500 };
            light.update(crate::shadow::LightContext {
                default_shadow: 0,
                has_viewport: true,
                pawn: Some(viewer.position.to_array()),
                projector: instance.position.to_array(),
                owner: None,
                clipping_range: 0.2,
                // The sun in the sky, not the light of the level (`ANSun::Tick`, Interlude engine 105d79bb).
                sun: Some(crate::shadow::Sun { hour: f64::from(environment.hour), direction: environment.sky.sun_body.to_array() }),
                has_actor: true,
                collision_height: instance.collision_height,
            });
            let projection = crate::shadow::projection(instance.position, instance.radius, glam::Vec3::from(light.direction), light.distance);
            let silhouette = projection.silhouette(parts.iter().flat_map(|part| self.skinned_corners(part)));
            let volume = projection.volume(silhouette);
            let (min, max) = volume.bounds();
            if !view.contains_box(min, max) {
                continue;
            }
            let Some(target_index) = self.shadow_targets.acquire(instance.actor_id) else { break };
            let group0 = self.shadow_group0(&projection);
            shadows.push((target_index, projection, volume, group0, parts));
        }
        if shadows.is_empty() {
            return;
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow silhouettes"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.shadow_targets.color_view, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store }, depth_slice: None })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.shadow_targets.depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipelines.shadow);
            pass.set_bind_group(1, &self.object_buffers.bind_group, &[]);
            let size = crate::shadow::SHADOW_SIZE;
            for (target_index, _, _, group0, parts) in &shadows {
                let (x, y) = ShadowTargets::tile(*target_index);
                pass.set_viewport(x as f32, y as f32, size as f32, size as f32, 0.0, 1.0);
                pass.set_scissor_rect(x, y, size, size);
                pass.set_bind_group(0, group0, &[]);
                for part in parts {
                    let Some(character) = self.characters.get(part.character).and_then(Option::as_ref) else { continue };
                    pass.set_vertex_buffer(0, character.vertices.slice(..));
                    pass.set_index_buffer(character.indices.slice(..), wgpu::IndexFormat::Uint32);
                    for section in &character.sections {
                        pass.draw_indexed(section.first_index..section.first_index + section.index_count, 0, part.object..part.object + 1);
                    }
                }
            }
        }
        self.shadow_blur.draw(encoder, &self.shadow_targets.blur_group, &self.shadow_targets.blurred_view);
        for (target_index, projection, volume, _, _) in shadows {
            if let Some(material) = self.shadow_material(target_index, &projection) {
                self.shadow_projectors.push(ShadowProjector { material, volume });
            }
        }
    }

    fn draw_shadow_projectors(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        in_view: &[usize],
        camera: Mat4,
        size: (u32, u32),
    ) {
        if self.shadow_projectors.is_empty() {
            return;
        }
        // The layers of a terrain are the same ground again. The cards of leaves would show the shadow on their clear
        // parts; the sections of leaves have `bNoDynamicShadowCast` in the original.
        let ground = |draw: &&GpuDraw| draw.pass == Pass::Opaque
            && draw.material.material.passes.iter().all(|pass| pass.alpha_test.is_none())
            && matches!(draw.material.context.kind, DrawKind::Bsp | DrawKind::Terrain | DrawKind::StaticMesh);
        let nothing = (glam::Vec3::MAX, glam::Vec3::MIN);
        let bounds = self.shadow_projectors.iter().map(|projector| projector.volume.bounds());
        let (low, high) = bounds.fold(nothing, |(min, max), (a, b)| (min.min(a), max.max(b)));
        // Once per frame instead of once per projector: the ground in view near any shadow.
        let candidates: Vec<&GpuDraw> = in_view.iter()
            .map(|&index| &self.draws[index])
            .filter(|draw| draw.bounds.0.cmple(high).all() && draw.bounds.1.cmpge(low).all())
            .filter(ground)
            .collect();
        let mut runs: Vec<std::ops::Range<u32>> = Vec::new();
        for ShadowProjector { material, volume } in &self.shadow_projectors {
            let Some(gpu_pass) = material.passes.first() else { continue };
            pass.set_bind_group(1, &gpu_pass.bind_group, &[0]);
            let mut bound: Option<(&wgpu::Buffer, &wgpu::Buffer)> = None;
            for &draw in &candidates {
                // A shadow repeats only the triangles it can fall on, and only on the pixels of that part: whole
                // sections made some 2400 draws and 20 more passes over the ground out of 20 shadows.
                if !volume.near(draw.bounds) { continue; }
                runs.clear();
                let (mut min, mut max) = (glam::Vec3::MAX, glam::Vec3::MIN);
                let whole = std::slice::from_ref(&draw.bounds);
                let (parts, step) = if draw.chunks.is_empty() { (whole, draw.index_count) } else { (draw.chunks.as_slice(), CHUNK_INDICES as u32) };
                for (index, part) in parts.iter().enumerate().filter(|(_, part)| volume.near(**part)) {
                    let Some((low, high)) = volume.overlap(*part) else { continue };
                    (min, max) = (min.min(low), max.max(high));
                    let start = index as u32 * step;
                    let end = (start + step).min(draw.index_count);
                    match runs.last_mut() {
                        // A short gap costs less than another draw.
                        Some(run) if start <= run.end + 2 * step => run.end = end,
                        _ => runs.push(start..end),
                    }
                }
                if runs.is_empty() { continue; }
                let Some((x, y, width, height)) = box_scissor(min, max, camera, size) else { continue };
                let Some(cull) = draw.material.passes.first().map(|pass| pass.key.cull) else { continue };
                let turn = Self::turn_slot(&self.tiles, draw);
                let (instanced, turned) = (draw.instances.is_some(), turn.is_some());
                let key = PipelineKey { instanced, turned, cull, ..gpu_pass.key };
                let Some(pipeline) = self.pipelines.statics(&key) else { continue };
                pass.set_scissor_rect(x, y, width, height);
                pass.set_pipeline(pipeline);
                if let Some(instances) = &draw.instances { pass.set_vertex_buffer(1, instances.slice(..)); }
                if let Some(slot) = turn { self.set_turn(pass, 1, slot); }
                if bound != Some((&draw.vertices, &draw.indices)) {
                    pass.set_vertex_buffer(0, draw.vertices.slice(..));
                    pass.set_index_buffer(draw.indices.slice(..), wgpu::IndexFormat::Uint32);
                    bound = Some((&draw.vertices, &draw.indices));
                }
                for run in &runs {
                    pass.draw_indexed(draw.first_index + run.start..draw.first_index + run.end, draw.base_vertex, 0..draw.instance_count);
                }
            }
        }
        pass.set_scissor_rect(0, 0, size.0.max(1), size.1.max(1));
    }

    pub fn render(&mut self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView, depth: &wgpu::TextureView, size: (u32, u32), camera: &Camera, environment: &Environment) {
        self.render_scene(encoder, (output, depth), size, camera, environment, true);
    }

    pub fn viewport_target(&self, size: (u32, u32)) -> ViewportTarget {
        ViewportTarget::new(&self.device, size)
    }

    pub fn render_viewport(&mut self, target: &mut ViewportTarget, camera: &Camera, environment: &Environment) -> bool {
        if self.postprocess.as_ref().is_some_and(|postprocess| postprocess.settings.active()) {
            return false;
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let present = self.present.take();
        std::mem::swap(&mut self.scene_frame, &mut target.multisample);
        let particle_delta = self.particle_delta.replace(0.0);
        let (color, depth, size) = (target.color_view.clone(), target.depth_view.clone(), target.size);
        self.render_scene(&mut encoder, (&color, &depth), size, camera, environment, false);
        self.particle_delta = particle_delta;
        std::mem::swap(&mut self.scene_frame, &mut target.multisample);
        self.present = present;
        self.queue.submit([encoder.finish()]);
        true
    }

    /// The scene is rasterised straight into the frame when nothing else is asked for. Otherwise it goes through
    /// these steps, each one only when its option is on, and each writing where the next one reads:
    /// multisampled and/or scaled scene targets -> resolve -> copy of the scene depth for the occlusion, or, before
    /// the world pass's translucent half, for the soft particles -> resample to the output size -> ambient occlusion
    /// composite -> HDR/glow -> FXAA -> contrast-adaptive sharpening. The interface is drawn last at the output size
    /// (except in the `overlay_in_scene` case). A viewport render (`overlay` off) only ever multisamples. With
    /// `soft_particles` on the world pass is split where the draws turn translucent: the solid half clears, then
    /// the scene depth is copied to the soft particles' texture, and the translucent half loads colour and depth
    /// and fades the sprites against the copy. With `sun_shadows` on (main view only) a first pass renders the
    /// sun's shadow map — the opaque static geometry and the characters around the viewer's pawn, from an ortho
    /// box along the sun direction — and only the sun term of static meshes and characters consults it; the
    /// lightmapped terrain and BSP keep their own baked shadows.
    fn render_scene(&mut self, encoder: &mut wgpu::CommandEncoder, (output, output_depth): (&wgpu::TextureView, &wgpu::TextureView), size: (u32, u32), camera: &Camera, environment: &Environment, overlay: bool) {
        self.update_projector_visibility();
        let dt = self.viewer.map_or((self.time - self.moving_time).max(0.0), |v| v.dt);
        if overlay {
            self.moving_time = self.time;
            if self.movers_auto_tick { self.tick_movers(dt); }
        }
        if overlay { self.face_billboards(camera.eye); }
        self.place_movers();
        self.prepare_particles(camera, size.0 as f32 / size.1 as f32);
        let frame = self.present.as_mut().map(|present| present.frame_view(&self.device, size));
        let resolved_color = frame.as_ref().unwrap_or(output);
        let enhancements = if overlay { self.enhancements } else { Default::default() };
        let fxaa_input = enhancements.fxaa.then(|| self.fxaa.get_or_insert_with(|| crate::fxaa::Fxaa::new(&self.device)).input(&self.device, size));
        let sharpen_input = (enhancements.sharpen > 0.0)
            .then(|| self.sharpen.get_or_insert_with(|| crate::sharpen::Sharpen::new(&self.device)).input(&self.device, size));
        // Whatever used to write `resolved_color` last writes into the sharpening input instead, and the sharpening
        // pass writes `resolved_color` afterwards.
        let sharpened = sharpen_input.as_ref().unwrap_or(resolved_color);
        let display_color = fxaa_input.as_ref().unwrap_or(sharpened);
        let post_input = self.postprocess.as_mut().filter(|postprocess| postprocess.settings.active()).map(|postprocess| postprocess.input(&self.device, size));
        let scene_color = post_input.as_ref().unwrap_or(display_color);
        let scene_format = self.pipelines.color_format();
        // With the ambient occlusion the scene depth is read back as a texture even when nothing else would ask for
        // it: the effect is estimated from a copy of it and multiplied into the scene colour. The soft particles
        // need the same kind of copy, taken in the middle of the world pass, at the scene's own resolution.
        let ao_depth = enhancements.ambient_occlusion.then(|| {
            let ao = self.ambient_occlusion.get_or_insert_with(|| crate::ambient_occlusion::AmbientOcclusion::new(&self.device));
            ao.depth_target(&self.device, size, scene_format)
        });
        let soft = enhancements.soft_particles;
        let scaled = enhancements.render_scale != 1.0;
        let scene_size = if scaled { crate::video::scaled_size(size, enhancements.render_scale, self.device.limits().max_texture_dimension_2d) } else { size };
        let overlay_in_scene = overlay && self.overlay_in_scene();
        let offscreen = self.sample_count > 1 || scaled || ao_depth.is_some() || soft;
        if offscreen {
            let key = crate::video::SceneFrameKey {
                size: scene_size,
                samples: self.sample_count,
                format: scene_format,
                sampled: scaled || ao_depth.is_some() || soft,
                depth_sampled: (overlay && !overlay_in_scene) || ao_depth.is_some() || soft,
            };
            if self.scene_frame.as_ref().is_none_or(|frame| frame.key != key) {
                self.scene_frame = Some(crate::video::SceneFrame::new(&self.device, key));
            }
        }
        let scene_frame = self.scene_frame.as_ref().filter(|_| offscreen).map(|frame| (frame.color.clone(), frame.depth.clone(), frame.resolved.clone()));
        let color = scene_frame.as_ref().map_or(scene_color, |frame| &frame.0);
        let depth = scene_frame.as_ref().map_or(output_depth, |frame| &frame.1);
        self.sky = environment.sky;
        self.sky_hour = environment.hour;
        let fog = self.fog_frame(environment, camera.eye);
        if let Some(over) = &fog.sky {
            self.sky.sky_box = over.sky;
            if let Some(haze) = over.haze.first() {
                self.sky.hazering = *haze;
            }
            for (slot, cloud) in self.sky.clouds.iter_mut().zip(&over.clouds) {
                *slot = *cloud;
            }
        }
        self.upload_instances();
        let aspect = size.0 as f32 / size.1 as f32;
        let frustum = camera.frustum(aspect);
        let in_view = self.draws_in_view(&frustum);
        self.animate_materials(&in_view);
        let mut env_uniform: EnvironmentUniform = environment.into();
        env_uniform.fog_color = [fog.values.color[0], fog.values.color[1], fog.values.color[2], if fog.enabled { 1.0 } else { 0.0 }];
        // The third lane is the pixel-lights flag: point lights on characters are summed per pixel instead of per
        // vertex. The radar zeroes `fog_range` for its own copy, so it keeps the per-vertex look.
        env_uniform.fog_range = [fog.values.start, fog.values.end, f32::from(self.enhancements.pixel_lights), 0.0];
        self.last_fog = Some(fog);
        // The sun's shadow map, before the scene passes read it: only the main view carries the enhancements (a
        // viewport render takes the default ones), and the map must not run for a sun already down or dead.
        // The frame's camera uniforms are handed out from the start of the pool, and the sun's pass is the first to take
        // one: were the pool rewound after it, a later request of the same frame (a pawn shadow, the lens flare) would
        // get the sun's buffer and its write would replace the sun's camera for the whole submission.
        self.uniform_slots.get_mut().next = 0;
        let sun = (overlay && self.enhancements.sun_shadows).then(|| self.render_sun_shadows(encoder, environment, camera)).flatten();
        let sun_bound = sun.is_some();
        if sun_bound != self.sun_bound {
            // The pooled group-0 bind groups hold whichever of the shadow map and the blank the last frame bound.
            self.clear_group0_pool();
            self.sun_bound = sun_bound;
        }
        match &sun {
            Some(light) => {
                env_uniform.sun_map = light.view_proj.to_cols_array_2d();
                env_uniform.sun_shadow = crate::sun_shadow::sun_shadow_params();
            }
            None => {
                env_uniform.sun_map = glam::Mat4::IDENTITY.to_cols_array_2d();
                env_uniform.sun_shadow = [0.0; 4];
            }
        }
        // The texture-relief flag: only the main view carries the enhancements (a viewport render takes the default
        // ones), and the radar zeroes the lane again for its own copy.
        env_uniform.bump = [f32::from(overlay && self.enhancements.normal_maps), 0.0, 0.0, 0.0];
        self.uploads.write(&self.env_buffer, 0, bytemuck::bytes_of(&env_uniform));
        if !skipped("shadows") {
            self.render_shadows(encoder, environment, &frustum);
        }
        let viewer_zone = self.viewer.map_or_else(ZoneLighting::default, |viewer| self.zone(self.zone_base_at(viewer.position) + u32::from(viewer.zone)));
        let clear = match (viewer_zone.clear_to_fog, viewer_zone.fog) {
            (true, Some(zone_fog)) => wgpu::Color { r: f64::from(zone_fog.color[0]), g: f64::from(zone_fog.color[1]), b: f64::from(zone_fog.color[2]), a: 1.0 },
            _ => wgpu::Color { r: f64::from(CLEAR_RGBA[0]) / 255.0, g: f64::from(CLEAR_RGBA[1]) / 255.0, b: f64::from(CLEAR_RGBA[2]) / 255.0, a: 1.0 },
        };
        self.update_actor_views(&in_view, &frustum, camera.eye);
        // The soft particles' depth copy, before the draws of the frame borrow the renderer's tables.
        let soft_copy = soft.then(|| self.soft_depth_view(scene_size));
        let particles = self.particle_actors.iter().flat_map(|actor| actor.draws.iter().flatten());
        let particles = particles.filter(|draw| draw.index_count != 0 && self.tile_visible(draw));
        let draws = in_view.iter().map(|&index| &self.draws[index]).chain(particles);
        let (sky, world): (Vec<&GpuDraw>, Vec<&GpuDraw>) = draws.partition(|draw| self.zone(draw.zone).is_sky);
        let mut color_load = wgpu::LoadOp::Clear(clear);
        let mut sky_zones: Vec<u32> = sky.iter().map(|draw| draw.zone).chain(self.bodies.iter().filter(|body| self.tiles.get(body.tile).is_none_or(|tile| tile.visible)).map(|body| body.zone)).collect();
        sky_zones.sort_unstable();
        sky_zones.dedup();
        // The sky's depth matches the colour target it draws into: the scene frame when offscreen, else the output.
        let (sky_size, samples) = if offscreen { (scene_size, self.sample_count) } else { (size, 1) };
        if !sky_zones.is_empty() && self.sky_depth.as_ref().is_none_or(|(at, count, _)| *at != sky_size || *count != samples) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("sky depth"),
                size: wgpu::Extent3d { width: sky_size.0.max(1), height: sky_size.1.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: crate::pipeline::DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.sky_depth = Some((sky_size, samples, texture.create_view(&wgpu::TextureViewDescriptor::default())));
        }
        if !sky_zones.is_empty() && !skipped("sky") && let Some((_, _, sky_depth)) = &self.sky_depth {
            let mut pass = begin_pass(encoder, "sky", color, sky_depth, color_load, wgpu::LoadOp::Clear(1.0));
            for zone in sky_zones {
                let sky_view = sky_camera(camera, glam::Vec3::from(self.zone(zone).sky_location));
                let group0 = self.group0(&sky_view, aspect);
                pass.set_bind_group(0, &group0, &[]);
                let draws = sky.iter().copied().filter(|draw| draw.zone == zone);
                let (solid, translucent) = ordered(draws, sky_view.eye, |draw| self.fading(draw));
                self.draw_all(&mut pass, &solid);
                self.draw_all(&mut pass, &translucent);
                self.draw_bodies(&mut pass, zone, &sky_view, aspect);
            }
            color_load = wgpu::LoadOp::Load;
        }
        let visible = world.into_iter().filter(|draw| self.sector_visible(draw, &frustum, camera.eye));
        let (solid, translucent) = ordered(visible, camera.eye, |draw| self.fading(draw));
        let group0 = self.group0(camera, aspect);
        // Without a step between the world and the interface everything on top of the world goes to its pass as well: four
        // more passes over the whole screen for a few quads cost time on tiled GPUs, and the Adreno X1 has hung between
        // the world and the first of them
        let pass = match soft_copy.as_ref() {
            Some(copy) => {
                // The solid half clears; then the scene depth is copied at the scene's own resolution, and the
                // translucent half loads colour and depth and fades the sprites against the copy.
                let mut pass = begin_pass(encoder, "solid world", color, depth, color_load, wgpu::LoadOp::Clear(1.0));
                pass.set_bind_group(0, &group0, &[]);
                self.draw_solid_half(&mut pass, &solid, &in_view, scene_size, camera, aspect);
                drop(pass);
                let resampler = self.resampler.get_or_insert_with(|| crate::resample::Resampler::new(&self.device));
                resampler.depth(&self.device, encoder, crate::resample::DepthCopyArgs { source: depth, target: copy, multisampled: self.sample_count > 1, near: camera.near, far: camera.far });
                let group0 = self.translucent_group0(camera, aspect, copy);
                let mut pass = begin_pass(encoder, "translucent world", color, depth, wgpu::LoadOp::Load, wgpu::LoadOp::Load).forget_lifetime();
                pass.set_bind_group(0, &group0, &[]);
                self.draw_translucent_tail(&mut pass, &translucent, scene_size, camera, aspect);
                pass
            }
            None => {
                let mut pass = begin_pass(encoder, "world", color, depth, color_load, wgpu::LoadOp::Clear(1.0)).forget_lifetime();
                pass.set_bind_group(0, &group0, &[]);
                self.draw_solid_half(&mut pass, &solid, &in_view, scene_size, camera, aspect);
                self.draw_translucent_tail(&mut pass, &translucent, scene_size, camera, aspect);
                pass
            }
        };
        let overlay_drawn = overlay && !skipped("ui");
        let veil = if overlay_drawn { self.veil_fade.advance(self.veil_target, dt) } else { None };
        let direct = overlay_in_scene || !(offscreen || post_input.is_some() || fxaa_input.is_some() || sharpen_input.is_some());
        let separate = !direct || veil.is_some_and(|veil| veil[3] > 0.0);
        let mut world_pass = (!separate).then_some(pass);
        if overlay_drawn && direct {
            self.draw_overlay(encoder, world_pass.take(), (color, depth), size, veil, &env_uniform);
        }
        drop(world_pass);
        if let Some(target) = &ao_depth {
            let resampler = self.resampler.get_or_insert_with(|| crate::resample::Resampler::new(&self.device));
            resampler.depth(&self.device, encoder, crate::resample::DepthCopyArgs { source: depth, target, multisampled: self.sample_count > 1, near: camera.near, far: camera.far });
        }
        if let Some((_, _, resolved)) = &scene_frame {
            if self.sample_count > 1 {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("video resolve"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: color, resolve_target: Some(resolved.as_ref().unwrap_or(scene_color)), depth_slice: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    ..Default::default()
                });
            }
            // With the occlusion on, or the soft particles having kept the scene in its own targets, the scene
            // colour reaches `scene_color` through the copy even when nothing is scaled, and the composite that
            // follows multiplies it in place.
            if scaled || ao_depth.is_some() || soft {
                let resampler = self.resampler.get_or_insert_with(|| crate::resample::Resampler::new(&self.device));
                resampler.color(&self.device, encoder, (resolved.as_ref().unwrap_or(color), scene_size), (scene_color, size), scene_format);
            }
        }
        if let Some(ao) = self.ambient_occlusion.as_mut()
            && ao_depth.is_some()
        {
            let fog = self.last_fog.as_ref().filter(|fog| fog.enabled).map(|fog| (fog.values.start, fog.values.end));
            ao.render(&self.device, encoder, camera, aspect, (scene_format, scene_color), fog);
        }
        if post_input.is_some() && !skipped("post") && let Some(postprocess) = &mut self.postprocess {
            postprocess.render(&self.device, encoder, display_color, self.time, self.texture_filtering.trilinear);
        }
        if fxaa_input.is_some() && let Some(fxaa) = &self.fxaa {
            fxaa.render(encoder, sharpened);
        }
        if sharpen_input.is_some() && let Some(sharpen) = &self.sharpen {
            sharpen.render(&self.device, encoder, enhancements.sharpen, resolved_color);
        }
        if overlay_drawn && !direct {
            if scene_frame.is_some() {
                let resampler = self.resampler.get_or_insert_with(|| crate::resample::Resampler::new(&self.device));
                resampler.depth(&self.device, encoder, crate::resample::DepthCopyArgs { source: depth, target: output_depth, multisampled: self.sample_count > 1, near: camera.near, far: camera.far });
            }
            self.draw_overlay(encoder, None, (resolved_color, output_depth), size, veil, &env_uniform);
        }
        if let Some(present) = &self.present {
            present.blit(encoder, output);
        }
        self.uploads.finish();
        if overlay {
            self.tick_actor_views(dt);
        }
    }

    /// World labels, the interface and the radar, over a frame of `COLOR_FORMAT` and its depth: in the open `pass` of the
    /// world, or in one of their own behind the veil.
    fn draw_overlay(&mut self, encoder: &mut wgpu::CommandEncoder, pass: Option<wgpu::RenderPass<'static>>, (color, depth): (&wgpu::TextureView, &wgpu::TextureView), size: (u32, u32), veil: Option<crate::veil::Veil>, environment: &EnvironmentUniform) {
        let mut pass = match pass {
            Some(pass) => pass,
            None => {
                self.veil.draw(&self.device, &self.queue, encoder, color, (COLOR_FORMAT, self.pipelines.overlay_samples()), veil);
                begin_pass(encoder, "interface", color, depth, wgpu::LoadOp::Load, wgpu::LoadOp::Load).forget_lifetime()
            }
        };
        let pass = &mut pass;
        let screen_size = self.screen_size.unwrap_or(size);
        self.world_text.draw_part(pass, &self.queue, (screen_size, size), true, 0..usize::MAX, 1.0);
        let ui_size = self.ui_size.unwrap_or(screen_size);
        let snap = size.0 as f32 / ui_size.0.max(1) as f32;
        self.ui.set_scale(snap);
        self.ui.set_mag_nearest(&self.device, snap > 1.0 && (snap - snap.round()).abs() < 0.001);
        let radar_batch = self.ui.radar_batch();
        self.ui.draw_part(pass, &self.queue, (size, size), true, 0..radar_batch, snap);
        self.render_radar(pass, size, environment);
        self.ui.draw_part(pass, &self.queue, (size, size), true, radar_batch..usize::MAX, snap);
    }

    /// The first half of the world pass: the solid draws, the shadows on them and the solid characters.
    fn draw_solid_half(&self, pass: &mut wgpu::RenderPass<'_>, solid: &[&GpuDraw], in_view: &[usize], size: (u32, u32), camera: &Camera, aspect: f32) {
        if !skipped("world") {
            self.draw_all(pass, solid);
        }
        if !skipped("projectors") {
            self.draw_shadow_projectors(pass, in_view, camera.view_proj(aspect), size);
        }
        if !skipped("characters") {
            self.draw_characters(pass, false, camera.eye);
        }
    }

    /// The second half of the world pass: the translucent draws, the translucent characters, the coronas, the lines and
    /// the lens flare, after the solid half (in the same pass, or in the split one `soft_particles` draws them in).
    fn draw_translucent_tail(&self, pass: &mut wgpu::RenderPass<'_>, translucent: &[&GpuDraw], size: (u32, u32), camera: &Camera, aspect: f32) {
        if !skipped("translucent") {
            self.draw_all(pass, translucent);
        }
        if !skipped("characters") {
            self.draw_characters(pass, true, camera.eye);
        }
        for corona in self.coronas.iter().filter(|c| !skipped("coronas") && c.state.fade > 0.0 && self.tiles.get(c.tile).is_some_and(|t| t.visible)) {
            self.uploads.write(&corona.vertices, 0, bytemuck::cast_slice(&crate::coronas::quad(&corona.light, camera, aspect, corona.state.fade)));
            pass.set_vertex_buffer(0, corona.vertices.slice(..));
            pass.set_index_buffer(corona.indices.slice(..), wgpu::IndexFormat::Uint32);
            for gpu_pass in &corona.material.passes {
                let Some(pipeline) = self.pipelines.statics(&gpu_pass.key) else { continue };
                self.textures.evaluate_material(&self.queue, gpu_pass.slot, f64::from(self.time));
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, &gpu_pass.bind_group, &[0]);
                pass.draw_indexed(0..6, 0, 0..1);
            }
        }
        self.lines.draw(pass, &self.queue, camera.relative_view_proj(aspect), camera.eye);
        if !skipped("flare") {
            self.draw_lens_flare(pass, size, camera, aspect);
        }
    }

    fn draw_bodies(&self, pass: &mut wgpu::RenderPass<'_>, zone: u32, sky_view: &Camera, aspect: f32) {
        let view = sky_view.relative_view_proj(aspect);
        for body in self.bodies.iter().filter(|body| body.zone == zone && self.tiles.get(body.tile).is_none_or(|tile| tile.visible)) {
            let Some(placement) = place_body(&body.body, &self.sky) else { continue };
            let quad = body_quad(placement.center, placement.half, view, placement.color);
            self.uploads.write(&body.vertices, 0, bytemuck::cast_slice(&quad));
            pass.set_vertex_buffer(0, body.vertices.slice(..));
            pass.set_index_buffer(body.indices.slice(..), wgpu::IndexFormat::Uint32);
            for gpu_pass in &body.material.passes {
                self.textures.evaluate_material(&self.queue, gpu_pass.slot, f64::from(self.time));
                let Some(pipeline) = self.pipelines.statics(&gpu_pass.key) else { continue };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, &gpu_pass.bind_group, &[0]);
                pass.draw_indexed(0..QUAD_INDICES.len() as u32, 0, 0..1);
            }
        }
    }

    /// The sun's pixel position this frame, when a visible sun is in front of the camera and in the frustum.
    fn sun_pixel(&self, camera: &Camera, aspect: f32, size: (u32, u32)) -> Option<glam::Vec2> {
        let sun = self.bodies.iter().find(|body| body.body.kind == killer_assets::scene::sky::BodyKind::Sun && self.tiles.get(body.tile).is_none_or(|tile| tile.visible))?;
        let placement = place_body(&sun.body, &self.sky)?;
        let sky_view = sky_camera(camera, glam::Vec3::from(self.zone(sun.zone).sky_location));
        if !sky_view.frustum(aspect).contains_sphere(placement.center, placement.half * std::f32::consts::SQRT_2) {
            return None;
        }
        project(sky_view.view_proj(aspect), placement.center, size.0 as f32, size.1 as f32)
    }

    fn draw_lens_flare(&self, pass: &mut wgpu::RenderPass<'_>, size: (u32, u32), camera: &Camera, aspect: f32) {
        if self.flares.is_empty() || !self.flare_clear || self.sky.phase == killer_assets::timeenv::PHASE_NIGHT {
            return;
        }
        let Some(sun) = self.sun_pixel(camera, aspect, size) else { return };
        let (width, height) = (size.0 as f32, size.1 as f32);
        let quads = lens_flare(sun, width, height, &self.flares.iter().map(|flare| flare.flare.clone()).collect::<Vec<_>>());
        let group0 = self.slot_group(&CameraUniform { view_proj: pixel_projection(width, height).to_cols_array_2d(), view: Mat4::IDENTITY.to_cols_array_2d(), eye: [0.0, 0.0, 0.0, 1.0], soft: [0.0; 4], relative_view_proj: pixel_projection(width, height).to_cols_array_2d() }, None, false);
        let drawn = || self.flares.iter().zip(&quads).filter(|(_, quad)| flare_visible(quad));
        for (flare, quad) in drawn() {
            self.uploads.write(&flare.vertices, 0, bytemuck::cast_slice(&flare_quad(*quad)));
        }
        // In front of the whole world, whose depth the names still need
        pass.set_viewport(0.0, 0.0, width, height, 0.0, 0.0);
        pass.set_bind_group(0, &group0, &[]);
        for (flare, _) in drawn().filter(|(flare, _)| self.tiles.get(flare.tile).is_none_or(|tile| tile.visible)) {
            pass.set_vertex_buffer(0, flare.vertices.slice(..));
            pass.set_index_buffer(flare.indices.slice(..), wgpu::IndexFormat::Uint32);
            for gpu_pass in &flare.material.passes {
                self.textures.evaluate_material(&self.queue, gpu_pass.slot, f64::from(self.time));
                let Some(pipeline) = self.pipelines.statics(&gpu_pass.key) else { continue };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, &gpu_pass.bind_group, &[0]);
                pass.draw_indexed(0..QUAD_INDICES.len() as u32, 0, 0..1);
            }
        }
        pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
    }

    fn draw_characters(&self, pass: &mut wgpu::RenderPass<'_>, translucent: bool, eye: glam::Vec3) {
        let mut instances: Vec<&DrawInstance> = self.instances.iter().collect();
        if translucent {
            instances.sort_by(|a, b| (b.center - eye).length_squared().total_cmp(&(a.center - eye).length_squared()));
        } else {
            instances.sort_by_key(|instance| instance.object);
        }
        pass.set_bind_group(2, &self.object_buffers.bind_group, &[]);
        let mut previous_pipeline=None;
        let mut previous_material=None;
        let mut previous_character=None;
        let mut next = 0;
        while next < instances.len() {
            let instance = instances[next];
            // Opaque instances of one mesh have consecutive objects: one instanced draw per section covers them all.
            // Translucent ones keep their back-to-front order, one at a time.
            let mut end = next + 1;
            while !translucent && end < instances.len() && instances[end].character == instance.character && instances[end].object == instances[end - 1].object + 1 {
                end += 1;
            }
            let objects = instance.object..instance.object + (end - next) as u32;
            next = end;
            let Some(character) = self.characters.get(instance.character).and_then(Option::as_ref) else { continue };
            let in_layer = |section: &GpuSection| section.translucent == translucent;
            if !character.sections.iter().any(in_layer) {
                continue;
            }
            if previous_character!=Some(instance.character) {
                pass.set_vertex_buffer(0, character.vertices.slice(..));
                pass.set_index_buffer(character.indices.slice(..), wgpu::IndexFormat::Uint32);
                previous_character=Some(instance.character);
            }
            for section in character.sections.iter().filter(|section| in_layer(section)) {
                for gpu_pass in &section.material.passes {
                    let Some(pipeline) = self.pipelines.skinned(&gpu_pass.key) else { continue };
                    self.textures.evaluate_material(&self.queue, gpu_pass.slot, f64::from(self.time));
                    if previous_pipeline!=Some(gpu_pass.key) {
                        pass.set_pipeline(pipeline);
                        previous_pipeline=Some(gpu_pass.key);
                    }
                    if previous_material!=Some(gpu_pass.slot) {
                        pass.set_bind_group(1, &gpu_pass.bind_group, &[0]);
                        previous_material=Some(gpu_pass.slot);
                    }
                    pass.draw_indexed(section.first_index..section.first_index + section.index_count, 0, objects.clone());
                }
            }
        }
    }

    fn draw_all(&self, pass: &mut wgpu::RenderPass<'_>, draws: &[&GpuDraw]) {
        let mut previous_pipeline=None;
        let mut previous_material=None;
        let mut bound: Option<(&wgpu::Buffer, &wgpu::Buffer)> = None;
        for &draw in draws {
            if let Some(instances) = &draw.instances { pass.set_vertex_buffer(1, instances.slice(..)); }
            if bound != Some((&draw.vertices, &draw.indices)) {
                pass.set_vertex_buffer(0, draw.vertices.slice(..));
                pass.set_index_buffer(draw.indices.slice(..), wgpu::IndexFormat::Uint32);
                bound = Some((&draw.vertices, &draw.indices));
            }
            let fade = Self::fade_slot(&self.tiles, draw);
            let turn = Self::turn_slot(&self.tiles, draw);
            for gpu_pass in &draw.material.passes {
                let faded = fade.filter(|_| gpu_pass.fades);
                let key = if faded.is_some() { gpu_pass.key.faded() } else { gpu_pass.key };
                let key = PipelineKey { turned: turn.is_some(), ..key };
                let Some(pipeline) = self.pipelines.statics(&key) else { continue };
                self.textures.evaluate_material(&self.queue, gpu_pass.slot, f64::from(self.time));
                if previous_pipeline!=Some(key) {
                    pass.set_pipeline(pipeline);
                    previous_pipeline=Some(key);
                }
                if let Some(slot) = faded {
                    let offset = u64::from(slot) * size_of::<f32>() as u64;
                    pass.set_vertex_buffer(1, self.fade_buffer.slice(offset..offset + size_of::<f32>() as u64));
                }
                if let Some(slot) = turn {
                    self.set_turn(pass, if faded.is_some() { 2 } else { 1 }, slot);
                }
                if previous_material!=Some(gpu_pass.slot) {
                    pass.set_bind_group(1, &gpu_pass.bind_group, &[0]);
                    previous_material=Some(gpu_pass.slot);
                }
                pass.draw_indexed(draw.first_index..draw.first_index + draw.index_count, draw.base_vertex, 0..draw.instance_count);
            }
        }
    }
}

/// The samplers of a texture stage by `[UClampMode, VClampMode]`, read as the low and the high bit of the index.
fn stage_samplers(device: &wgpu::Device, filtering: crate::video::TextureFiltering) -> [wgpu::Sampler; 4] {
    use wgpu::AddressMode::{ClampToEdge, Repeat};
    [[Repeat, Repeat], [ClampToEdge, Repeat], [Repeat, ClampToEdge], [ClampToEdge, ClampToEdge]].map(|[u, v]| {
        device.create_sampler(&wgpu::SamplerDescriptor { address_mode_u: u, address_mode_v: v, ..filtering.sampler(u) })
    })
}

fn bind_material(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, samplers: &[wgpu::Sampler; 4], materials: &MaterialSlots, slot: u32, views: &PassViews) -> wgpu::BindGroup {
    let sampler = |[u, v]: [bool; 2]| &samplers[usize::from(u) | usize::from(v) << 1];
    let (buffer, offset) = materials.place(slot);
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views.textures[0]) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[0])) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views.textures[1]) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[1])) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&views.textures[2]) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[2])) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&views.cube) },
            wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(sampler([true; 2])) },
            wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&views.mask) },
            wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::Sampler(sampler([false; 2])) },
            wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&views.lightmap) },
            wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::Sampler(sampler([true; 2])) },
            wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(&views.textures[3]) },
            wgpu::BindGroupEntry { binding: 14, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[3])) },
            wgpu::BindGroupEntry { binding: 15, resource: wgpu::BindingResource::TextureView(&views.textures[4]) },
            wgpu::BindGroupEntry { binding: 16, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[4])) },
            wgpu::BindGroupEntry { binding: 17, resource: wgpu::BindingResource::TextureView(&views.textures[5]) },
            wgpu::BindGroupEntry { binding: 18, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[5])) },
            wgpu::BindGroupEntry { binding: 19, resource: wgpu::BindingResource::TextureView(&views.textures[6]) },
            wgpu::BindGroupEntry { binding: 20, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[6])) },
            wgpu::BindGroupEntry { binding: 21, resource: wgpu::BindingResource::TextureView(&views.textures[7]) },
            wgpu::BindGroupEntry { binding: 22, resource: wgpu::BindingResource::Sampler(sampler(views.clamps[7])) },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset, size: NonZeroU64::new(size_of::<MaterialGpu>() as u64) }),
            },
        ],
    })
}

fn object_buffers(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, stride: u64, slots: u64, matrices: u64) -> ObjectBuffers {
    let objects = device.create_buffer(&wgpu::BufferDescriptor { label: Some("objects"), size: stride * slots.max(1), usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let palette = device.create_buffer(&wgpu::BufferDescriptor { label: Some("palette"), size: 64 * matrices.max(1), usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("object"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: objects.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: palette.as_entire_binding() },
        ],
    });
    ObjectBuffers { stride, objects, palette, bind_group }
}

fn zone_buffer(device: &wgpu::Device, zones: &[ZoneLighting], highest_zone: usize) -> wgpu::Buffer {
    let count = zones.len().max(highest_zone + 1);
    let uniforms: Vec<ZoneUniform> = (0..count).map(|id| ZoneUniform::from(&zones.get(id).copied().unwrap_or_default())).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("zones"), contents: bytemuck::cast_slice(&uniforms), usage: wgpu::BufferUsages::STORAGE })
}

fn turn_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("actor turns"), size: (capacity * size_of::<TurnInstance>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// The turn from the pose `from`, at which the draws hold the mesh, to the pose `to`.
fn turn_instance(from: Placement, to: Placement) -> TurnInstance {
    use killer_assets::scene::transform::rotator_matrix;
    let turn = rotator_matrix(to.rotation) * rotator_matrix(from.rotation).transpose();
    TurnInstance::new(from.location.into(), turn, to.location.into())
}

fn fade_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("actor alpha"), size: (capacity * size_of::<f32>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn begin_pass<'a>(encoder: &'a mut wgpu::CommandEncoder, label: &str, color: &'a wgpu::TextureView, depth: &'a wgpu::TextureView, color_load: wgpu::LoadOp<wgpu::Color>, depth_load: wgpu::LoadOp<f32>) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: color, resolve_target: None, ops: wgpu::Operations { load: color_load, store: wgpu::StoreOp::Store }, depth_slice: None })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: depth_load, store: wgpu::StoreOp::Store }), stencil_ops: None }),
        ..Default::default()
    })
}

/// The pixels a world box can touch, cut at the near side of the camera. `None` when it is off screen.
fn box_scissor(min: glam::Vec3, max: glam::Vec3, camera: Mat4, size: (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    const NEAR: f32 = 1.0;
    let (width, height) = (size.0.max(1), size.1.max(1));
    let corners: [glam::Vec4; 8] = std::array::from_fn(|corner| {
        let pick = glam::BVec3::new(corner & 1 != 0, corner & 2 != 0, corner & 4 != 0);
        camera * glam::Vec3::select(pick, max, min).extend(1.0)
    });
    let (mut low, mut high) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
    let mut add = |clip: glam::Vec4| {
        let point = clip.truncate().truncate() / clip.w;
        low = low.min(point);
        high = high.max(point);
    };
    for (index, &corner) in corners.iter().enumerate() {
        if corner.w >= NEAR { add(corner); }
        for axis in [1, 2, 4] {
            let other = corners[index | axis];
            if index & axis == 0 && (corner.w < NEAR) != (other.w < NEAR) {
                add(corner.lerp(other, (NEAR - corner.w) / (other.w - corner.w)));
            }
        }
    }
    if low.x > high.x { return None; }
    let pixel_x = |ndc: f32| ((ndc * 0.5 + 0.5) * width as f32).clamp(0.0, width as f32);
    let pixel_y = |ndc: f32| ((0.5 - ndc * 0.5) * height as f32).clamp(0.0, height as f32);
    let (x0, x1) = (pixel_x(low.x).floor() as u32, pixel_x(high.x).ceil() as u32);
    let (y0, y1) = (pixel_y(high.y).floor() as u32, pixel_y(low.y).ceil() as u32);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

/// The draws in their order: the solid ones, then those that blend with what is behind them, from far to near.
fn ordered<'a>(
    draws: impl Iterator<Item = &'a GpuDraw>,
    eye: glam::Vec3,
    fading: impl Fn(&GpuDraw) -> bool,
) -> (Vec<&'a GpuDraw>, Vec<&'a GpuDraw>) {
    let mut opaque = Vec::new();
    let mut layers = Vec::new();
    let mut translucent = Vec::new();
    let mut projectors = Vec::new();
    for draw in draws {
        match draw.pass {
            Pass::Opaque if fading(draw) => translucent.push(draw),
            Pass::Opaque => opaque.push(draw),
            Pass::Layer(_) => layers.push(draw),
            Pass::Translucent => translucent.push(draw),
            Pass::Projector => projectors.push(draw),
        }
    }
    let replaces = |draw: &&GpuDraw| {
        draw.material.passes.first().is_some_and(|pass| {
            pass.key.dst == l2_catalog::BlendFactor::Zero && pass.key.src == l2_catalog::BlendFactor::One && pass.key.z_write && pass.key.z_test && !pass.fades
        })
    };
    // The level's BSP goes first: its shell lies flush with the static meshes, closer than the depth buffer resolves.
    let after_the_shell = |draw: &&GpuDraw| draw.material.context.kind != DrawKind::Bsp;
    opaque.sort_by_key(after_the_shell);
    for run in opaque.chunk_by_mut(|a, b| replaces(a) == replaces(b)) {
        if run.first().is_some_and(replaces) {
            run.sort_by_key(|d| (after_the_shell(d), d.material.passes.first().map_or(u32::MAX, |pass| pass.slot)));
        }
    }
    layers.sort_by_key(|d| match d.pass {
        Pass::Layer(i) => i,
        _ => 0,
    });
    translucent.sort_by(|a, b| {
        let da = (a.center - eye).length_squared();
        let db = (b.center - eye).length_squared();
        db.total_cmp(&da).then(a.sort_level.cmp(&b.sort_level))
    });
    effects_after_what_they_stand_on(&mut translucent, eye);
    (opaque.into_iter().chain(layers).chain(projectors).collect(), translucent)
}

/// The middle of a wide surface can be nearer than an effect that stands on it: the effect goes after such a surface.
fn effects_after_what_they_stand_on(sorted: &mut [&GpuDraw], eye: glam::Vec3) {
    for index in (0..sorted.len()).rev() {
        let effect = sorted[index];
        if !effect.emitted {
            continue;
        }
        let middle = (effect.bounds.0 + effect.bounds.1) / 2.0;
        let stands_on = |surface: &&GpuDraw| {
            !surface.emitted
                && middle.distance_squared(surface.center) < (surface.radius + effect.radius).powi(2)
                && beyond_one_face(surface.bounds, eye, middle)
        };
        if let Some(last) = sorted[index + 1..].iter().rposition(stands_on) {
            sorted[index..=index + 1 + last].rotate_left(1);
        }
    }
}

/// Whether both points are outside the same face of the box, so that nothing in it is between them.
fn beyond_one_face((min, max): (glam::Vec3, glam::Vec3), a: glam::Vec3, b: glam::Vec3) -> bool {
    (a.cmpgt(max) & b.cmpgt(max)).any() || (a.cmplt(min) & b.cmplt(min)).any()
}

#[cfg(test)]
mod box_scissor_tests {
    use super::box_scissor;
    use glam::{Mat4, Vec3};

    fn camera() -> Mat4 {
        crate::camera::Camera { eye: Vec3::ZERO, target: Vec3::X, fov_x_deg: 60.0, near: 1.0, far: 10000.0 }.view_proj(1.0)
    }

    #[test]
    fn a_small_box_ahead_gets_a_small_scissor() {
        let (x, y, width, height) = box_scissor(Vec3::new(490.0, -20.0, -20.0), Vec3::new(510.0, 20.0, 20.0), camera(), (1000, 1000)).unwrap();
        assert!(width < 200 && height < 200, "{width}x{height}");
        assert!((400..600).contains(&(x + width / 2)) && (400..600).contains(&(y + height / 2)), "{x},{y}");
    }

    #[test]
    fn ground_that_runs_behind_the_camera_keeps_only_the_part_below_the_horizon() {
        let (_, y, width, height) = box_scissor(Vec3::new(-500.0, -500.0, -110.0), Vec3::new(500.0, 500.0, -100.0), camera(), (1000, 1000)).unwrap();
        assert_eq!((width, y + height), (1000, 1000));
        assert!(y > 500, "{y}");
    }

    #[test]
    fn boxes_behind_or_beside_the_camera_are_dropped() {
        assert_eq!(box_scissor(Vec3::new(-510.0, -20.0, -20.0), Vec3::new(-490.0, 20.0, 20.0), camera(), (1000, 1000)), None);
        assert_eq!(box_scissor(Vec3::new(490.0, 5000.0, -20.0), Vec3::new(510.0, 5040.0, 20.0), camera(), (1000, 1000)), None);
    }
}

#[cfg(test)]
mod shared_material_tests {
    use super::*;
    use killer_assets::scene::Vertex;

    struct White;

    impl TextureSource for White {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            let format = killer_assets::textures::TextureFormatKind::Rgba8;
            Arc::new(TextureData { width: 1, height: 1, format, mips: vec![vec![255; 4]] })
        }
    }

    fn draw(texture: &str, zone: u8) -> MeshDraw {
        let corner = Vertex { position: [0.0; 3], normal: [0.0; 3], uv: [0.0; 2], mask_uv: [0.0; 2], color: [1.0; 4] };
        MeshDraw {
            instances: Vec::new(),
            vertices: vec![corner; 3],
            indices: vec![0, 1, 2],
            material: texture_material(texture),
            mask: None,
            kind: DrawKind::StaticMesh,
            sun_affect: false,
            pass: Pass::Opaque,
            zone,
            lightmap: None,
            modulate_2x: false,
            sector: None,
            fade: None,
            tint: None,
            actor: None,
        }
    }

    #[test]
    fn instances_that_share_a_palette_upload_it_once() {
        let Ok(mut headless) = crate::headless::Headless::new(1, 1) else { return };
        let renderer = headless.renderer_mut();
        let mesh = renderer.upload_character(&killer_assets::characters::CharacterMesh::empty(), &mut White);
        let palettes: [Arc<[Mat4]>; 2] = [vec![Mat4::IDENTITY; 3].into(), vec![Mat4::IDENTITY; 2].into()];
        let instance = |palette: &Arc<[Mat4]>| CharacterInstance {
            actor_id: 1,
            actor_position: glam::Vec3::ZERO,
            collision_height: 1.0,
            shadow_caster: false,
            light_sphere: [0.0; 4],
            mesh,
            world: Mat4::IDENTITY,
            palette: palette.clone(),
            zone: 0,
            lights: Vec::new(),
            pawn_lights: Vec::new(),
            ambient: [0; 3],
            sun_affect: false,
            overlay: [0.0; 4],
        };
        renderer.set_instances(&[&palettes[0], &palettes[1], &palettes[0]].map(instance));
        assert_eq!(renderer.palette_matrices.len(), 5);
        let places: Vec<_> = renderer.instances.iter().map(|instance| instance.palette).collect();
        assert_eq!(places, [(0, 3), (3, 2), (0, 3)]);
    }

    #[test]
    fn draws_of_a_tile_share_a_material_until_the_last_of_them_is_gone() {
        let Ok(mut headless) = crate::headless::Headless::new(16, 16) else { return };
        let renderer = &mut headless.renderer;
        let used = |renderer: &Renderer| renderer.materials.users.iter().sum::<u32>();
        let slots = |renderer: &Renderer| -> Vec<u32> {
            renderer.draws.iter().map(|draw| draw.material.passes[0].slot).collect()
        };
        let animated = || MeshDraw { tint: Some(SkyTint::SkyBox), ..draw("a", 0) };
        let scene = Scene {
            draws: vec![draw("a", 0), draw("b", 0), draw("a", 0), draw("a", 1), animated(), animated()],
            ..Scene::default()
        };
        renderer.add_tile("20_18", &scene, &mut White);
        renderer.add_tile("21_18", &scene, &mut White);
        let [first, second, third, other_zone, animated, animated_too] = slots(renderer)[..6] else { panic!() };
        assert_eq!(first, third);
        let distinct = std::collections::HashSet::from([first, second, other_zone, animated, animated_too]);
        assert_eq!((distinct.len(), used(renderer)), (5, 12));
        let kept = slots(renderer)[6..].to_vec();
        let groups = |renderer: &Renderer| -> Vec<_> {
            renderer.draws.iter().map(|draw| (draw.zone, draw.material.passes[0].bind_group.clone())).collect()
        };
        let places = groups(renderer)[6..].to_vec();
        assert!(kept.iter().all(|slot| !distinct.contains(slot)));

        renderer.remove_tile("20_18");
        assert_eq!((slots(renderer), used(renderer)), (kept.clone(), 6));
        assert!(groups(renderer) == places, "a dropped tile leaves the bind groups and the zones of the others");
        assert_eq!(renderer.draws[0].material.passes[0].bind_group, renderer.draws[2].material.passes[0].bind_group);
        assert!(distinct.iter().all(|slot| renderer.materials.free.contains(slot)));

        renderer.remove_tile("21_18");
        assert_eq!(used(renderer), 0);
        assert_eq!(renderer.materials.free.len(), renderer.materials.users.len());
    }

    #[test]
    fn a_material_buffer_holds_as_many_slots_as_all_before_it() {
        let slots = [0, 1, 2, 4].map(|starts| starts * MATERIAL_SLOTS);
        assert_eq!(slots.map(material_place), [(0, 0), (1, 0), (2, 0), (3, 0)]);
        let last = MATERIAL_SLOTS - 1;
        assert_eq!([last, last + MATERIAL_SLOTS].map(material_place), [(0, last), (1, last)]);
        assert_eq!(material_place(4 * MATERIAL_SLOTS - 1), (2, 2 * MATERIAL_SLOTS - 1));
    }

    #[test]
    fn more_materials_than_a_buffer_holds_leave_the_bound_ones_alone() {
        let Ok(mut headless) = crate::headless::Headless::new(16, 16) else { return };
        let renderer = &mut headless.renderer;
        let tinted = || MeshDraw { tint: Some(SkyTint::SkyBox), ..draw("a", 0) };
        let scene = |draws| Scene { draws: vec![tinted(); draws], ..Scene::default() };
        renderer.add_tile("20_18", &scene(3), &mut White);
        let first = renderer.draws[0].material.passes[0].bind_group.clone();
        renderer.add_tile("21_18", &scene(MATERIAL_SLOTS as usize), &mut White);
        assert_eq!(renderer.materials.buffers.len(), 2);
        assert_eq!(renderer.draws[0].material.passes[0].bind_group, first);
    }

    #[test]
    fn a_tile_takes_the_zones_of_a_dropped_one_when_they_fit() {
        let Ok(mut headless) = crate::headless::Headless::new(16, 16) else { return };
        let renderer = &mut headless.renderer;
        let add = |renderer: &mut Renderer, name: &str, zones| {
            renderer.add_tile(name, &Scene { zones: vec![Default::default(); zones], ..Scene::default() }, &mut White);
            renderer.tiles.iter().find(|tile| tile.name == name).map(|tile| tile.zone_base)
        };
        assert_eq!(["a", "b", "c"].map(|name| add(renderer, name, 3)), [Some(0), Some(3), Some(6)]);
        renderer.remove_tile("b");
        assert_eq!(add(renderer, "large", 4), Some(9));
        assert_eq!(add(renderer, "small", 2), Some(3));
        assert_eq!(renderer.tiles[1].zone_base, 6);
    }

    #[test]
    fn a_tile_that_takes_the_place_of_another_is_looked_for_where_it_is() {
        let Ok(mut headless) = crate::headless::Headless::new(16, 16) else { return };
        let renderer = headless.renderer_mut();
        let scene = |x: f32| {
            let mut draw = draw("a", 0);
            draw.vertices.iter_mut().for_each(|vertex| vertex.position = [x, 0.0, 0.0]);
            Scene { draws: vec![draw; 2], ..Scene::default() }
        };
        let ahead = |x: f32| {
            let (eye, target) = (glam::Vec3::ZERO, glam::Vec3::X * x);
            crate::camera::Camera { eye, target, fov_x_deg: 60.0, near: 1.0, far: 1000.0 }.frustum(1.0)
        };
        renderer.add_tile("20_18", &scene(500.0), &mut White);
        renderer.add_tile("21_18", &scene(-500.0), &mut White);
        assert_eq!(renderer.draws_in_view(&ahead(1.0)), [0, 1]);
        assert_eq!(renderer.draws_in_view(&ahead(-1.0)), [2, 3]);

        renderer.remove_tile("20_18");
        renderer.add_tile("22_18", &scene(500.0), &mut White);
        assert_eq!(renderer.draws_in_view(&ahead(1.0)), [2, 3]);
        assert_eq!(renderer.draws_in_view(&ahead(-1.0)), [0, 1]);
    }
}
