//! Frames that the desktop compositor does not interrupt.
//!
//! The Adreno driver for Windows now and then loses a frame that DWM stopped halfway to compose the desktop,
//! and the browser then loses the device. DWM composes right after every vertical blank, when animation frames start
//! as well. So a frame is recorded into a texture of ours and goes to the GPU first thing in the next animation frame,
//! right behind DWM, and the world is drawn smaller when it would not end before DWM comes back.

use killer_render::renderer::Renderer;
use killer_render::resolution::Resolution;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// GPU time of a frame: a timestamp in front of its first pass and one behind its last.
struct Timer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readback: Arc<wgpu::Buffer>,
    /// Nanoseconds of the last frame read back, `IDLE` or `WAITING`.
    state: Arc<AtomicU64>,
    period: f32,
    recorded: bool,
    frame: u32,
}

/// Every fourth frame is measured: a measurement adds two passes.
const MEASURED: u32 = 4;
const IDLE: u64 = u64::MAX;
const WAITING: u64 = u64::MAX - 1;

impl Timer {
    fn new(renderer: &Renderer) -> Option<Self> {
        let device = renderer.device();
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) { return None; }
        let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some("frame time"), size: 16, usage, mapped_at_creation: false });
        Some(Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("frame time"), ty: wgpu::QueryType::Timestamp, count: 2 }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            readback: Arc::new(buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ)),
            state: Arc::new(AtomicU64::new(IDLE)),
            period: renderer.queue().get_timestamp_period(),
            recorded: false,
            frame: 0,
        })
    }

    fn mark(&self, encoder: &mut wgpu::CommandEncoder, index: u32) {
        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("frame time"), timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: (index == 0).then_some(0),
            end_of_pass_write_index: (index == 1).then_some(1),
        }) });
    }

    /// The time of a finished measurement, once.
    fn take(&self) -> Option<f32> {
        let ns = self.state.load(Ordering::Relaxed);
        if ns >= WAITING { return None; }
        self.state.store(IDLE, Ordering::Relaxed);
        Some(ns as f32 * self.period / 1.0e6)
    }

    fn read_back(&mut self) {
        if !std::mem::take(&mut self.recorded) { return; }
        self.state.store(WAITING, Ordering::Relaxed);
        let (state, buffer) = (self.state.clone(), self.readback.clone());
        self.readback.map_async(wgpu::MapMode::Read, .., move |result| {
            let mut ns = IDLE;
            if result.is_ok() {
                if let Ok(bytes) = buffer.get_mapped_range(..) {
                    let ticks: Vec<u64> = bytes.chunks_exact(8).map(|tick| u64::from_le_bytes(tick.try_into().expect("eight bytes"))).collect();
                    // The browser may hand out zeros or clocks that ran backwards
                    if ticks[1] > ticks[0] { ns = ticks[1] - ticks[0]; }
                }
                buffer.unmap();
            }
            state.store(ns, Ordering::Relaxed);
        });
    }
}

struct Targets {
    size: (u32, u32),
    world_size: (u32, u32),
    frame: wgpu::TextureView,
    /// The smaller world with its depth; at full size it is drawn straight to `frame`.
    world: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

pub struct Paced {
    resolution: Resolution,
    timer: Option<Timer>,
    blitter: wgpu::util::TextureBlitter,
    format: wgpu::TextureFormat,
    targets: Option<Targets>,
    held: Vec<wgpu::CommandBuffer>,
    last_ms: f32,
}

impl Paced {
    pub fn new(renderer: &Renderer, format: wgpu::TextureFormat) -> Self {
        Self {
            resolution: Resolution::default(),
            timer: Timer::new(renderer),
            blitter: wgpu::util::TextureBlitterBuilder::new(renderer.device(), format).sample_type(wgpu::FilterMode::Linear).build(),
            format, targets: None, held: Vec::new(), last_ms: 0.0,
        }
    }

    pub fn scale(&self) -> f32 { self.resolution.scale() }

    pub fn gpu_ms(&self) -> f32 { self.last_ms }

    /// Whether a recorded frame of this size waits for the GPU.
    pub fn waiting(&self, size: (u32, u32)) -> bool {
        !self.held.is_empty() && self.targets.as_ref().is_some_and(|targets| targets.size == size)
    }

    /// Sends the recorded frame to the GPU and shows it in `output`.
    pub fn submit(&mut self, renderer: &Renderer, output: &wgpu::TextureView) {
        let Some(targets) = &self.targets else { return };
        let mut encoder = renderer.device().create_command_encoder(&Default::default());
        self.blitter.copy(renderer.device(), &mut encoder, &targets.frame, output);
        if let Some(timer) = &self.timer && timer.recorded {
            timer.mark(&mut encoder, 1);
            encoder.resolve_query_set(&timer.queries, 0..2, &timer.resolved, 0);
            encoder.copy_buffer_to_buffer(&timer.resolved, 0, &timer.readback, 0, 16);
        }
        renderer.queue().submit(self.held.drain(..).chain([encoder.finish()]));
        if let Some(timer) = &mut self.timer { timer.read_back(); }
    }

    /// Drops a frame that no longer fits the canvas.
    pub fn discard(&mut self) {
        self.held.clear();
        if let Some(timer) = &mut self.timer { timer.recorded = false; }
    }

    /// Starts recording: the whole frame, the world inside it with its depth, and the size of the world.
    pub fn begin(&mut self, renderer: &Renderer, encoder: &mut wgpu::CommandEncoder, size: (u32, u32)) -> (wgpu::TextureView, wgpu::TextureView, wgpu::TextureView, (u32, u32)) {
        // The canvas had no texture for the previous frame: this one replaces it
        if !self.held.is_empty() { self.discard(); }
        if let Some(timer) = &mut self.timer {
            if let Some(ms) = timer.take() {
                self.last_ms = ms;
                self.resolution.measured(ms);
            }
            timer.frame = timer.frame.wrapping_add(1);
            if timer.frame.is_multiple_of(MEASURED) && timer.state.load(Ordering::Relaxed) == IDLE {
                timer.mark(encoder, 0);
                timer.recorded = true;
            }
        }
        let scale = self.resolution.scale();
        let world_size = scaled(size, scale);
        if self.targets.as_ref().is_none_or(|targets| targets.size != size || targets.world_size != world_size) {
            let texture = |label, (width, height), format, usage| renderer.device().create_texture(&wgpu::TextureDescriptor {
                label: Some(label), size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
            }).create_view(&Default::default());
            let color = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            self.targets = Some(Targets {
                size, world_size,
                frame: texture("paced frame", size, self.format, color),
                world: (world_size != size).then(|| texture("paced world", world_size, self.format, color)),
                depth: texture("paced depth", world_size, killer_render::pipeline::DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT),
            });
        }
        let targets = self.targets.as_ref().expect("targets were just made");
        (targets.frame.clone(), targets.world.clone().unwrap_or_else(|| targets.frame.clone()), targets.depth.clone(), world_size)
    }

    /// Enlarges the finished world to the whole frame; the interface goes on top of it at full size.
    pub fn enlarge(&self, renderer: &Renderer, encoder: &mut wgpu::CommandEncoder) {
        if let Some(Targets { frame, world: Some(world), .. }) = &self.targets {
            self.blitter.copy(renderer.device(), encoder, world, frame);
        }
    }

    pub fn hold(&mut self, commands: impl IntoIterator<Item = wgpu::CommandBuffer>) { self.held.extend(commands); }
}

fn scaled(size: (u32, u32), scale: f32) -> (u32, u32) {
    let side = |length: u32| ((length as f32 * scale).round() as u32).max(1);
    (side(size.0), side(size.1))
}
