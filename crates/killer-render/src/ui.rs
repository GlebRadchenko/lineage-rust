use crate::textures::{GpuTextures, SharedView, TextureSource};
use bytemuck::{Pod, Zeroable};
use killer_font::sharp::{Letter, SharpFont};
use killer_ui::draw::{DrawList, Quad};
use std::collections::HashMap;
use std::mem::size_of;
use std::ops::Range;
use std::sync::Arc;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct UiVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    /// The part of the texture the quad shows (min u, min v, max u, max v); the fragment shader keeps its samples half a
    /// texel inside it, so a UI scaled to 125% does not blend in the texel across the `Repeat` edge (a seam).
    pub uv_rect: [f32; 4],
    /// 1 for a texture whose alpha is not used, 0 otherwise.
    pub alpha_floor: f32,
}

impl UiVertex {
    pub const UNBOUNDED: [f32; 4] = [-1.0e9, -1.0e9, 1.0e9, 1.0e9];
}

#[derive(Default)]
pub struct UiMesh {
    pub vertices: Vec<UiVertex>,
    pub indices: Vec<u32>,
    pub clips: Vec<(Range<u32>,[u32;4])>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScreenUniform {
    /// The target in UI units, unrounded: a rounded one stretches the UI, and its rows leave those of the pixels.
    size: [f32; 2],
    /// Physical pixels per UI unit: vertices snap to the physical pixel grid. 0 or 1 leaves positions untouched.
    snap: [f32; 2],
}

struct Resolved {
    key: Arc<str>,
    size: [f32; 2],
    uses_alpha: bool,
}

struct Batch {
    texture: Arc<str>,
    indices: Range<u32>,
    clip: Option<[u32;4]>,
    additive: bool,
}

pub struct UiRenderer {
    pipeline: wgpu::RenderPipeline,
    depth_pipeline: wgpu::RenderPipeline,
    additive_pipeline: wgpu::RenderPipeline,
    additive_depth_pipeline: wgpu::RenderPipeline,
    premultiplied: bool,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    filtering: crate::video::TextureFiltering,
    mag_nearest: bool,
    screen_buffer: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_quads: usize,
    vertex_scratch: Vec<UiVertex>,
    bind_groups: HashMap<String, wgpu::BindGroup>,
    texture_views: HashMap<String, SharedView>,
    external: HashMap<String, (SharedView, [f32; 2])>,
    resolved: HashMap<String, Resolved>,
    used: Vec<Arc<str>>,
    batches: Vec<Batch>,
    radar_batch: Option<usize>,
    /// Screen pixels per interface unit of the last frame, which the letters of the next one are drawn for.
    scale: f32,
}

impl UiRenderer {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        Self::with_samples(device, color_format, 1, false)
    }

    pub fn new_premultiplied(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        Self::with_samples(device,color_format,1,true)
    }

    pub fn set_sample_count(&mut self, device: &wgpu::Device, color_format: wgpu::TextureFormat, count: u32) {
        let replacement = Self::with_samples(device, color_format, count, self.premultiplied);
        self.pipeline = replacement.pipeline;
        self.depth_pipeline = replacement.depth_pipeline;
        self.additive_pipeline = replacement.additive_pipeline;
        self.additive_depth_pipeline = replacement.additive_depth_pipeline;
    }

    fn with_samples(device: &wgpu::Device, color_format: wgpu::TextureFormat, sample_count: u32, premultiplied: bool) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui.wgsl").into()),
        });
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui screen"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui"),
            bind_group_layouts: &[Some(&screen_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: if premultiplied {wgpu::BlendFactor::One} else {wgpu::BlendFactor::SrcAlpha},
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let additive_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let make_pipeline = |depth, blend: wgpu::BlendState| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_layout())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: depth,
            multisample: wgpu::MultisampleState { count: sample_count, ..Default::default() },
            multiview_mask: None,
            cache: None,
        });
        let depth_state = || Some(wgpu::DepthStencilState {
            format: crate::pipeline::DEPTH_FORMAT,
            depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(), bias: Default::default(),
        });
        let pipeline = make_pipeline(None, blend);
        let depth_pipeline = make_pipeline(depth_state(), blend);
        let additive_pipeline = make_pipeline(None, additive_blend);
        let additive_depth_pipeline = make_pipeline(depth_state(), additive_blend);
        let sampler = Self::sampler_descriptor(crate::video::TextureFiltering { trilinear: true, mipmaps: true, anisotropy: 1 }, false);
        let sampler = device.create_sampler(&sampler);
        let screen_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ui screen"),
            contents: bytemuck::bytes_of(&ScreenUniform { size: [1.0, 1.0], snap: [1.0, 0.0] }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let screen_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui screen"),
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen_buffer.as_entire_binding() }],
        });
        let vertices = growable(device, wgpu::BufferUsages::VERTEX, size_of::<UiVertex>() as u64 * 4);
        let indices = growable(device, wgpu::BufferUsages::INDEX, size_of::<u32>() as u64 * 6);
        Self {
            pipeline, depth_pipeline, additive_pipeline, additive_depth_pipeline, premultiplied,
            texture_layout,
            sampler,
            filtering: crate::video::TextureFiltering { trilinear: true, mipmaps: true, anisotropy: 1 },
            mag_nearest: false,
            screen_buffer,
            screen_group,
            vertices,
            indices,
            index_quads: 0,
            vertex_scratch: Vec::new(),
            bind_groups: HashMap::new(),
            texture_views: HashMap::new(),
            external: HashMap::new(),
            resolved: HashMap::new(),
            used: Vec::new(),
            batches: Vec::new(),
            radar_batch: None,
            scale: 1.0,
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    pub fn set_texture_filtering(&mut self, device: &wgpu::Device, filtering: crate::video::TextureFiltering) {
        self.filtering = filtering;
        self.rebuild_sampler(device);
    }

    pub fn set_mag_nearest(&mut self, device: &wgpu::Device, mag_nearest: bool) {
        if self.mag_nearest == mag_nearest { return; }
        self.mag_nearest = mag_nearest;
        self.rebuild_sampler(device);
    }

    fn rebuild_sampler(&mut self, device: &wgpu::Device) {
        self.sampler = device.create_sampler(&Self::sampler_descriptor(self.filtering, self.mag_nearest));
        for (path, view) in &self.texture_views {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ui texture"), layout: &self.texture_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            self.bind_groups.insert(path.clone(), group);
        }
    }

    fn sampler_descriptor(filtering: crate::video::TextureFiltering, mag_nearest: bool) -> wgpu::SamplerDescriptor<'static> {
        let mut descriptor = filtering.sampler(wgpu::AddressMode::Repeat);
        if mag_nearest {
            descriptor.mag_filter = wgpu::FilterMode::Nearest;
        }
        descriptor
    }

    pub fn set_external_texture(&mut self, name: &str, view: SharedView, size: [f32; 2]) {
        let key = name.to_lowercase();
        self.bind_groups.remove(&key);
        self.texture_views.remove(&key);
        self.resolved.retain(|_, resolved| *resolved.key != *key);
        self.external.insert(key, (view, size));
    }

    pub fn clear_external_texture(&mut self, name: &str) {
        let key = name.to_lowercase();
        self.external.remove(&key);
        self.bind_groups.remove(&key);
        self.texture_views.remove(&key);
        self.resolved.retain(|_, resolved| *resolved.key != *key);
    }

    pub fn reload_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, textures: &mut GpuTextures, source: &mut dyn TextureSource) {
        self.resolved.clear();
        for (path, group) in &mut self.bind_groups {
            if self.external.contains_key(path) {
                continue;
            }
            let view = textures.view(device, queue, source, path);
            self.texture_views.insert(path.clone(), view.clone());
            *group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ui texture"), layout: &self.texture_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
        }
    }

    pub fn clear(&mut self) {
        self.batches.clear();
        self.bind_groups.clear();
        self.texture_views.clear();
        self.resolved.clear();
    }

    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        list: &DrawList,
        textures: &mut GpuTextures,
        source: &mut dyn TextureSource,
    ) {
        self.batches.clear();
        self.used.clear();
        let mut vertices = std::mem::take(&mut self.vertex_scratch);
        vertices.clear();
        self.radar_batch = None;
        let split = list.radar_at.map(|at| at.min(list.quads.len()));
        let (head, tail) = list.quads.split_at(split.unwrap_or(0));
        let mut fresh = false;
        let same = |a: &Quad, b: &Quad| a.texture == b.texture && a.additive == b.additive;
        let runs = head.chunk_by(same).map(|run| (run, false)).chain(tail.chunk_by(same).enumerate().map(|(index, run)| (run, index == 0 && split.is_some())));
        for (run, boundary) in runs {
            if boundary {
                self.radar_batch = Some(self.batches.len());
                fresh = true;
            }
            let texture = run[0].texture.as_str();
            let sharp = killer_font::sharp::font(texture, self.scale).filter(|_| !run[0].additive);
            let Some(font) = sharp else {
                let (key, size, uses_alpha) = self.texture(device, queue, textures, source, texture);
                let additive = run[0].additive;
                self.batch(&mut vertices, key, additive, &mut fresh, run.iter().map(|quad| quad_vertices(quad, size, uses_alpha)));
                continue;
            };
            let (words, plain) = sharp_words(&font, run);
            if !plain.is_empty() {
                let (key, size, uses_alpha) = self.texture(device, queue, textures, source, texture);
                self.batch(&mut vertices, key, false, &mut fresh, plain.into_iter().map(|quad| quad_vertices(quad, size, uses_alpha)));
            }
            if !words.is_empty() {
                let (key, size, uses_alpha) = self.texture(device, queue, textures, source, &font.texture);
                let quads = word_quads(&font, &words, self.scale);
                self.batch(&mut vertices, key, false, &mut fresh, quads.iter().map(|quad| quad_vertices(quad, size, uses_alpha)));
            }
        }
        if split.is_some() && self.radar_batch.is_none() {
            self.radar_batch = Some(self.batches.len());
        }
        self.used.sort_unstable();
        self.used.dedup();
        let used = &self.used;
        let listed = |key: &str| used.binary_search_by(|u| (**u).cmp(key)).is_ok();
        self.bind_groups.retain(|key, _| listed(key));
        self.texture_views.retain(|key, _| listed(key));
        self.resolved.retain(|_, r| listed(&r.key));
        write_growable(device, queue, &mut self.vertices, wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices));
        let quads = vertices.len() / 4;
        self.vertex_scratch = vertices;
        if quads > self.index_quads {
            let indices: Vec<u32> = (0..quads as u32).flat_map(|quad| {
                let base = quad * 4;
                [base, base + 1, base + 2, base, base + 2, base + 3]
            }).collect();
            write_growable(device, queue, &mut self.indices, wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&indices));
            self.index_quads = quads;
        }
    }

    /// The key and the size in texels of an interface texture, and whether the client blends it by its alpha; uploaded when
    /// it is new.
    fn texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, textures: &mut GpuTextures, source: &mut dyn TextureSource, name: &str) -> (Arc<str>, [f32; 2], bool) {
        if let Some(known) = self.resolved.get(name).filter(|r| self.bind_groups.contains_key(&*r.key)) {
            return (known.key.clone(), known.size, known.uses_alpha);
        }
        let (view, size, uses_alpha) = match self.external.get(&name.to_lowercase()) {
            Some((view, size)) => (view.clone(), *size, true),
            None => {
                let (view, size) = textures.sized_view(device, queue, source, name);
                (view, size, source.texture_uses_alpha(name))
            }
        };
        let key: Arc<str> = name.to_lowercase().into();
        if !self.bind_groups.contains_key(&*key) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ui texture"),
                layout: &self.texture_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            self.texture_views.insert(key.to_string(), view);
            self.bind_groups.insert(key.to_string(), group);
        }
        self.resolved.insert(name.to_string(), Resolved { key: key.clone(), size, uses_alpha });
        (key, size, uses_alpha)
    }

    /// Adds quads of one texture, to the last batch when it can go on; `fresh` keeps it from doing so once.
    fn batch(&mut self, vertices: &mut Vec<UiVertex>, key: Arc<str>, additive: bool, fresh: &mut bool, quads: impl Iterator<Item = [UiVertex; 4]>) {
        let start = (vertices.len() / 4 * 6) as u32;
        vertices.extend(quads.flatten());
        let end = (vertices.len() / 4 * 6) as u32;
        match self.batches.last_mut() {
            Some(batch) if batch.texture == key && batch.additive == additive && !*fresh => batch.indices.end = end,
            _ => self.batches.push(Batch { texture: key.clone(), indices: start..end, clip: None, additive }),
        }
        *fresh = false;
        if self.used.last() != Some(&key) { self.used.push(key); }
    }

    pub fn upload_mesh(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mesh: &UiMesh, texture: &wgpu::TextureView) {
        self.batches.clear();
        if mesh.indices.is_empty() {return;}
        let key: Arc<str> = Arc::from("");
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world font"), layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(texture) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.bind_groups.insert(key.to_string(),group);
        write_growable(device,queue,&mut self.vertices,wgpu::BufferUsages::VERTEX,bytemuck::cast_slice(&mesh.vertices));
        write_growable(device,queue,&mut self.indices,wgpu::BufferUsages::INDEX,bytemuck::cast_slice(&mesh.indices));
        self.index_quads=0;
        for (indices,clip) in &mesh.clips {
            match self.batches.last_mut() {
                Some(batch) if batch.clip==Some(*clip) && batch.indices.end==indices.start => batch.indices.end=indices.end,
                _ => self.batches.push(Batch {texture:key.clone(),indices:indices.clone(),clip:Some(*clip),additive:false}),
            }
        }
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder, queue: &wgpu::Queue, color: &wgpu::TextureView, size: (u32,u32)) {
        self.render_depth(encoder,queue,color,size,None);
    }

    pub fn radar_batch(&self) -> usize {
        self.radar_batch.unwrap_or(0)
    }

    pub fn render_depth(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        color: &wgpu::TextureView,
        size: (u32, u32),
        depth: Option<&wgpu::TextureView>,
    ) {
        self.render_part(encoder, queue, color, size, depth, 0..self.batches.len(), 1.0);
    }

    #[expect(clippy::too_many_arguments, reason = "one render entry for the whole interface: pass limits, batches and the snap factor")]
    pub fn render_part(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        color: &wgpu::TextureView,
        size: (u32, u32),
        depth: Option<&wgpu::TextureView>,
        batches: Range<usize>,
        snap: f32,
    ) {
        let batches = batches.start.min(self.batches.len())..batches.end.min(self.batches.len());
        if batches.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: depth.map(|view|wgpu::RenderPassDepthStencilAttachment {
                view, depth_ops: None, stencil_ops: None,
            }),
            ..Default::default()
        });
        self.draw_part(&mut pass, queue, (size, size), depth.is_some(), batches, snap);
    }

    /// Draws the batches in a pass that is already open, with a depth buffer or without one. `size` is in pixels,
    /// `snap` of them per unit of the interface, and is stretched over the `target` of the pass.
    pub fn draw_part(&self, pass: &mut wgpu::RenderPass<'_>, queue: &wgpu::Queue, (size, target): ((u32, u32), (u32, u32)), depth: bool, batches: Range<usize>, snap: f32) {
        let batches = batches.start.min(self.batches.len())..batches.end.min(self.batches.len());
        if batches.is_empty() {
            return;
        }
        queue.write_buffer(
            &self.screen_buffer,
            0,
            bytemuck::bytes_of(&ScreenUniform { size: [size.0 as f32 / snap, size.1 as f32 / snap], snap: [snap, 0.0] }),
        );
        let mut additive = false;
        let mut clipped = false;
        pass.set_pipeline(if depth {&self.depth_pipeline} else {&self.pipeline});
        pass.set_bind_group(0, &self.screen_group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for batch in &self.batches[batches] {
            let Some(group) = self.bind_groups.get(&*batch.texture) else { continue };
            if let Some(clip)=batch.clip {
                let Some([x,y,w,h])=stretched(clip,size,target) else {continue;};
                pass.set_scissor_rect(x,y,w,h);
                clipped=true;
            }
            if batch.additive != additive {
                additive = batch.additive;
                let (plain, brighten) = if depth { (&self.depth_pipeline, &self.additive_depth_pipeline) } else { (&self.pipeline, &self.additive_pipeline) };
                pass.set_pipeline(if additive { brighten } else { plain });
            }
            pass.set_bind_group(1, group, &[]);
            pass.draw_indexed(batch.indices.clone(), 0, 0..1);
        }
        if clipped {pass.set_scissor_rect(0,0,target.0,target.1);}
    }
}

/// A clip rectangle of the interface in pixels of the target, `None` when nothing of it is left.
fn stretched([x,y,w,h]: [u32;4], size: (u32,u32), target: (u32,u32)) -> Option<[u32;4]> {
    if w==0 || h==0 {return None;}
    if size==target {return Some([x,y,w,h]);}
    let side=|start: u32,length: u32,from: u32,to: u32| {
        let scale=to as f32/from.max(1) as f32;
        let low=((start as f32*scale).floor() as u32).min(to);
        let high=(((start+length) as f32*scale).ceil() as u32).min(to);
        (high>low).then_some((low,high-low))
    };
    let (x,w)=side(x,w,size.0,target.0)?;
    let (y,h)=side(y,h,size.1,target.1)?;
    Some([x,y,w,h])
}

#[cfg(test)]
mod stretched_tests {
    use super::stretched;

    #[test]
    fn clips_follow_the_target_and_stay_inside_it() {
        assert_eq!(stretched([10,20,30,40],(100,100),(100,100)),Some([10,20,30,40]));
        assert_eq!(stretched([10,20,30,40],(100,100),(50,50)),Some([5,10,15,20]));
        assert_eq!(stretched([90,90,10,10],(100,100),(33,33)),Some([29,29,4,4]));
        assert_eq!(stretched([100,0,10,10],(100,100),(50,50)),None);
        assert_eq!(stretched([0,0,0,10],(100,100),(50,50)),None);
    }
}

/// The rectangle of the texture a quad shows texel for unit, unless it is turned, resized or between texels.
fn unscaled_part(quad: &Quad) -> Option<[i32; 4]> {
    let part = [quad.u, quad.v, quad.uw, quad.vh];
    let plain = quad.rotation == 0.0 && quad.w == quad.uw && quad.h == quad.vh && part.iter().all(|v| v.fract() == 0.0);
    plain.then(|| part.map(|v| v as i32))
}

/// A quad that shows `part` of a letter's cell, all of it or what a clip left.
struct LetterQuad<'a> {
    quad: &'a Quad,
    part: [i32; 4],
    letter: &'a Letter,
}

impl LetterQuad<'_> {
    /// Where the whole cell would begin.
    fn origin(&self) -> [f32; 2] {
        [self.quad.x - (self.part[0] - self.letter.cell[0]) as f32, self.quad.y - (self.part[1] - self.letter.cell[1]) as f32]
    }

    /// Whether the cell begins where the one of `last` ends.
    fn follows(&self, last: &LetterQuad) -> bool {
        let [x, y] = last.origin();
        self.origin() == [x + last.letter.cell[2] as f32, y]
    }
}

/// The letters of a run of the bitmap font that can be drawn sharp, in words of cells that touch, and its other quads.
fn sharp_words<'a>(font: &'a SharpFont, run: &'a [Quad]) -> (Vec<Vec<LetterQuad<'a>>>, Vec<&'a Quad>) {
    let mut words: Vec<Vec<LetterQuad>> = Vec::new();
    let mut plain = Vec::new();
    for quad in run {
        let Some((part, letter)) = unscaled_part(quad).and_then(|part| Some((part, font.letter(part)?))) else {
            plain.push(quad);
            continue;
        };
        let found = LetterQuad { quad, part, letter };
        match words.last_mut() {
            Some(word) if word.last().is_some_and(|last| found.follows(last)) => word.push(found),
            _ => words.push(vec![found]),
        }
    }
    (words, plain)
}

/// The quads of words drawn for the screen, texel to pixel: what is behind the letters comes before all of them.
fn word_quads(font: &SharpFont, words: &[Vec<LetterQuad>], scale: f32) -> Vec<Quad> {
    let margin = font.margin as f32;
    let (mut quads, mut letters) = (Vec::new(), Vec::new());
    for word in words {
        let Some(first) = word.first() else { continue };
        let places = font.place(first.origin()[0] * scale, &word.iter().map(|found| found.letter).collect::<Vec<_>>());
        for (found, (left, phase)) in word.iter().zip(places) {
            let top = (found.origin()[1] * scale + 0.5).floor() + found.letter.top;
            let [r, g, b, a] = found.quad.color;
            let color = [r * font.back_color[0], g * font.back_color[1], b * font.back_color[2], a];
            let back = letter_quad(found, found.letter.backs[phase], [left - margin, top - margin], scale);
            quads.extend(back.map(|quad| Quad { color, ..quad }));
            letters.extend(letter_quad(found, found.letter.shapes[phase], [left, top], scale));
        }
    }
    quads.append(&mut letters);
    quads
}

/// The quad that shows a rectangle of the new atlas at a pixel; `None` when the clip leaves nothing of it.
fn letter_quad(found: &LetterQuad, rect: [u32; 4], [left, top]: [f32; 2], scale: f32) -> Option<Quad> {
    let LetterQuad { quad, part, letter } = found;
    let [x, y, w, h] = rect.map(|v| v as f32);
    let pixel = |v: f32| (v * scale + 0.5).floor();
    let [cell_x, cell_y, cell_w, cell_h] = letter.cell;
    // The letter may reach past its cell, but not past the sides a clip has cut.
    let x0 = if part[0] > cell_x { left.max(pixel(quad.x)) } else { left };
    let y0 = if part[1] > cell_y { top.max(pixel(quad.y)) } else { top };
    let x1 = if part[0] + part[2] < cell_x + cell_w { (left + w).min(pixel(quad.x + quad.w)) } else { left + w };
    let y1 = if part[1] + part[3] < cell_y + cell_h { (top + h).min(pixel(quad.y + quad.h)) } else { top + h };
    (x1 > x0 && y1 > y0).then(|| Quad {
        x: x0 / scale,
        y: y0 / scale,
        w: (x1 - x0) / scale,
        h: (y1 - y0) / scale,
        u: x + x0 - left,
        v: y + y0 - top,
        uw: x1 - x0,
        vh: y1 - y0,
        ..(*quad).clone()
    })
}

fn quad_vertices(quad: &Quad, size: [f32; 2], uses_alpha: bool) -> [UiVertex; 4] {
    let (u0, v0) = (quad.u / size[0], quad.v / size[1]);
    let (u1, v1) = ((quad.u + quad.uw) / size[0], (quad.v + quad.vh) / size[1]);
    let (x0, y0, x1, y1) = (quad.x, quad.y, quad.x + quad.w, quad.y + quad.h);
    let (cx, cy) = (quad.x + quad.w / 2.0, quad.y + quad.h / 2.0);
    let (sin, cos) = quad.rotation.sin_cos();
    let place = |x: f32, y: f32| {
        if quad.rotation == 0.0 {
            return [x, y];
        }
        let (dx, dy) = (x - cx, y - cy);
        [cx + dx * cos - dy * sin, cy + dx * sin + dy * cos]
    };
    let uv_rect = [u0.min(u1), v0.min(v1), u0.max(u1), v0.max(v1)];
    let alpha_floor = if quad.page_image && !uses_alpha { 1.0 } else { 0.0 };
    let vertex = |position: [f32; 2], uv: [f32; 2]| UiVertex { position: [position[0],position[1],quad.depth], uv, color: quad.color, uv_rect, alpha_floor };
    [
        vertex(place(x0, y0), [u0, v0]),
        vertex(place(x1, y0), [u1, v0]),
        vertex(place(x1, y1), [u1, v1]),
        vertex(place(x0, y1), [u0, v1]),
    ]
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32];
    wgpu::VertexBufferLayout {
        array_stride: size_of::<UiVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn growable(device: &wgpu::Device, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui"),
        size: size.max(4),
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn write_growable(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    usage: wgpu::BufferUsages,
    bytes: &[u8],
) {
    if bytes.is_empty() {
        return;
    }
    if buffer.size() < bytes.len() as u64 {
        *buffer = growable(device, usage, (bytes.len() as u64).next_power_of_two());
    }
    queue.write_buffer(buffer, 0, bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::environment::{Environment, TIMEENV_FIXTURE};
    use crate::headless::{CLEAR_RGBA, Headless};
    use glam::vec3;
    use killer_assets::textures::{TextureData, TextureFormatKind};
    use killer_assets::timeenv::TimeEnv;
    use std::sync::Arc;

    struct Checker;

    fn solid(width: u32, height: u32, rgba: [u8; 4]) -> TextureData {
        TextureData {
            width,
            height,
            format: TextureFormatKind::Rgba8,
            mips: vec![rgba.repeat((width * height) as usize)],
        }
    }

    fn halves() -> TextureData {
        let mut rgba = Vec::new();
        for _ in 0..8 {
            for x in 0..8 {
                rgba.extend_from_slice(if x < 4 { &[255, 255, 255, 255] } else { &[0, 0, 0, 255] });
            }
        }
        TextureData { width: 8, height: 8, format: TextureFormatKind::Rgba8, mips: vec![rgba] }
    }

    impl TextureSource for Checker {
        fn texture(&mut self, path: &str) -> Arc<TextureData> {
            Arc::new(match path {
                "white" => solid(1, 1, [255, 255, 255, 255]),
                "checker8" => halves(),
                _ => solid(2, 2, [255, 0, 0, 255]),
            })
        }
    }

    fn camera() -> Camera {
        Camera { eye: vec3(0.0, -300.0, 0.0), target: vec3(0.0, 0.0, 0.0), fov_x_deg: 60.0, near: 1.0, far: 5000.0 }
    }

    fn env() -> Environment {
        Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 12.0)
    }

    fn pixel(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
        let p = &rgba[(y * 64 + x) * 4..][..4];
        [p[0], p[1], p[2], p[3]]
    }

    fn covered(rgba: &[u8], x: usize, y: usize) -> bool {
        pixel(rgba, x, y) != CLEAR_RGBA
    }

    #[test]
    fn quad_vertices_map_texels_to_normalized_uv() {
        let quad = Quad {
            x: 16.0,
            y: 0.0,
            w: 268.0,
            h: 20.0,
            u: 0.0,
            v: 0.0,
            uw: 32.0,
            vh: 20.0,
            texture: "mid".into(),
            color: [1.0; 4],
            rotation: 0.0, depth: 0.0, additive: false, page_image: false,
        };
        let v = quad_vertices(&quad, [16.0, 32.0], true);
        assert_eq!(v[0].position, [16.0, 0.0, 0.0]);
        assert_eq!(v[2].position, [284.0, 20.0, 0.0]);
        assert_eq!(v[0].uv, [0.0, 0.0]);
        assert_eq!(v[2].uv, [2.0, 0.625]);
        assert!(v.iter().all(|vertex| vertex.uv_rect == [0.0, 0.0, 2.0, 0.625]));
        let turned = Quad { x: 0.0, y: 0.0, w: 10.0, h: 10.0, rotation: std::f32::consts::FRAC_PI_2, ..quad };
        let v = quad_vertices(&turned, [16.0, 32.0], true);
        assert!((v[0].position[0] - 10.0).abs() < 1e-4 && v[0].position[1].abs() < 1e-4);
        assert!((v[1].position[0] - 10.0).abs() < 1e-4 && (v[1].position[1] - 10.0).abs() < 1e-4);
    }

    const LETTER: Letter = Letter {
        cell: [40, 0, 7, 13],
        top: 5.0,
        left: 0.0,
        advance: 10.0,
        shapes: [[100, 1, 9, 12]; killer_font::sharp::PHASES],
        backs: [[200, 1, 15, 18]; killer_font::sharp::PHASES],
    };

    fn letter_fixture() -> Quad {
        Quad {
            x: 11.0, y: 20.0, w: 7.0, h: 13.0, u: 40.0, v: 0.0, uw: 7.0, vh: 13.0,
            texture: "font".into(), color: [0.5, 1.0, 1.0, 0.75], rotation: 0.0, depth: 0.25, additive: false, page_image: false,
        }
    }

    fn found(quad: &Quad) -> LetterQuad<'_> {
        LetterQuad { quad, part: unscaled_part(quad).unwrap(), letter: &LETTER }
    }

    fn clipped(dx: f32, dy: f32, w: f32, h: f32) -> Quad {
        let whole = letter_fixture();
        Quad { x: whole.x + dx, y: whole.y + dy, w, h, u: whole.u + dx, v: whole.v + dy, uw: w, vh: h, ..whole }
    }

    #[test]
    fn a_sharp_letter_covers_whole_screen_pixels_one_texel_each() {
        let quad = letter_fixture();
        let drawn = letter_quad(&found(&quad), LETTER.shapes[0], [17.0, 35.0], 1.5).unwrap();
        assert_eq!([drawn.x * 1.5, drawn.y * 1.5, drawn.w * 1.5, drawn.h * 1.5].map(f32::round), [17.0, 35.0, 9.0, 12.0]);
        assert_eq!([drawn.u, drawn.v, drawn.uw, drawn.vh], [100.0, 1.0, 9.0, 12.0]);
        assert_eq!((drawn.color, drawn.depth), (quad.color, quad.depth));
    }

    #[test]
    fn a_clip_cuts_a_sharp_letter_where_it_cuts_the_cell() {
        let drawn = |quad: &Quad| {
            assert_eq!(found(quad).origin(), [11.0, 20.0]);
            letter_quad(&found(quad), LETTER.shapes[0], [17.0, 35.0], 1.5)
        };
        let bottom = drawn(&clipped(0.0, 0.0, 7.0, 6.0)).unwrap();
        assert_eq!([bottom.y * 1.5, bottom.h * 1.5, bottom.v, bottom.vh].map(f32::round), [35.0, 4.0, 1.0, 4.0]);
        let right = drawn(&clipped(3.0, 0.0, 4.0, 13.0)).unwrap();
        assert_eq!([right.x * 1.5, right.w * 1.5, right.u, right.uw].map(f32::round), [21.0, 5.0, 104.0, 5.0]);
        assert!(drawn(&clipped(0.0, 0.0, 7.0, 3.0)).is_none());
    }

    #[test]
    fn letters_whose_cells_touch_are_one_word() {
        let follows = |x: f32, y: f32| found(&Quad { x, y, ..letter_fixture() }).follows(&found(&letter_fixture()));
        assert!(follows(18.0, 20.0));
        assert!(!follows(21.0, 20.0), "a space");
        assert!(!follows(18.0, 37.0), "the next line");
        assert!(found(&Quad { x: 18.0, ..letter_fixture() }).follows(&found(&clipped(3.0, 0.0, 4.0, 13.0))));
    }

    #[test]
    fn resized_or_turned_text_keeps_the_bitmap_font() {
        let quad = letter_fixture();
        assert_eq!(unscaled_part(&quad), Some([40, 0, 7, 13]));
        assert_eq!(unscaled_part(&Quad { w: 14.0, ..quad.clone() }), None);
        assert_eq!(unscaled_part(&Quad { rotation: 1.0, ..quad.clone() }), None);
        assert_eq!(unscaled_part(&Quad { u: 40.5, ..quad }), None);
    }

    #[test]
    fn a_pack_texture_of_twice_the_texels_shows_its_own_level_when_enlarged_less_than_that() {
        struct Doubled;
        impl TextureSource for Doubled {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                let level = |size: usize, rgba: [u8; 4]| rgba.repeat(size * size);
                Arc::new(TextureData {
                    width: 16,
                    height: 16,
                    format: TextureFormatKind::Rgba8,
                    mips: vec![level(16, [0, 255, 0, 255]), level(8, [255, 0, 0, 255])],
                })
            }

            fn logical_size(&mut self, _: &str) -> Option<[f32; 2]> {
                Some([8.0, 8.0])
            }
        }
        let Ok(mut headless) = Headless::new(96, 96) else { return };
        headless.renderer_mut().set_ui_size(Some((64, 64)));
        let mut list = DrawList::default();
        list.draw_texture(8, 8, 8, 8, 0, 0, 8, 8, "doubled", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Doubled);
        let rgba = headless.render(&camera(), &env()).unwrap();
        assert_eq!(rgba[(18 * 96 + 18) * 4..][..4], [0, 255, 0, 255]);
    }

    #[test]
    fn a_window_height_the_scale_does_not_divide_keeps_rows_of_texels_on_rows_of_pixels() {
        struct Rows;
        impl TextureSource for Rows {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                let rgba = (0..8u8).flat_map(|row| [row * 30, 255 - row * 30, 0, 255].repeat(8)).collect();
                Arc::new(TextureData { width: 8, height: 8, format: TextureFormatKind::Rgba8, mips: vec![rgba] })
            }
        }
        // 98 pixels are 65.33 units, which the interface counts as 65.
        let Ok(mut headless) = Headless::new(96, 98) else { return };
        headless.renderer_mut().set_ui_size(Some((64, 65)));
        let mut list = DrawList::default();
        list.draw_texture(8, 56, 8, 8, 0, 0, 8, 8, "rows", 1.0);
        (list.quads[0].w, list.quads[0].h) = (8.0 / 1.5, 8.0 / 1.5);
        headless.renderer_mut().set_ui(&list, &mut Rows);
        let rgba = headless.render(&camera(), &env()).unwrap();
        let rows: Vec<u8> = (84..92).map(|y| rgba[(y * 96 + 16) * 4]).collect();
        assert_eq!(rows, [0, 30, 60, 90, 120, 150, 180, 210]);
    }

    #[test]
    fn a_scaled_ui_samples_a_quad_only_inside_its_part_of_the_texture() {
        let mut headless = Headless::new(80, 80).unwrap();
        headless.renderer_mut().set_ui_size(Some((64, 64)));
        let mut list = DrawList::default();
        list.draw_texture(8, 8, 4, 8, 0, 0, 4, 8, "checker8", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let rgba = headless.render(&camera(), &env()).unwrap();
        let at = |x: usize| {
            let p = &rgba[(15 * 80 + x) * 4..][..4];
            [p[0], p[1], p[2], p[3]]
        };
        let middle = at(12);
        assert_ne!(middle, CLEAR_RGBA);
        for x in 10..15 {
            assert_eq!(at(x), middle, "column {x}");
        }
    }

    #[test]
    fn ui_releases_hidden_textures_and_preserves_live_views_when_the_scene_changes() {
        let mut headless = Headless::new(64, 64).unwrap();
        let mut list = DrawList::default();
        list.draw_texture(0, 0, 32, 32, 0, 0, 8, 8, "checker8", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        assert_eq!(headless.renderer_mut().texture_count(), 1);
        let expected = headless.render(&camera(), &env()).unwrap();
        headless.renderer_mut().clear();
        assert_eq!(headless.renderer_mut().texture_count(), 1);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        assert_eq!(headless.render(&camera(), &env()).unwrap(), expected);
        headless.renderer_mut().set_ui(&DrawList::default(), &mut Checker);
        assert_eq!(headless.renderer_mut().texture_count(), 0);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        assert_eq!(headless.render(&camera(), &env()).unwrap(), expected);
        headless.renderer_mut().clear_ui();
        assert_eq!(headless.renderer_mut().texture_count(), 0);
    }

    #[test]
    fn ui_quad_covers_exactly_its_pixel_rect() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut list = DrawList::default();
        list.draw_texture(10, 20, 30, 8, 0, 0, 30, 8, "white", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let rgba = headless.render(&camera(), &env()).unwrap();
        assert!(covered(&rgba, 10, 20) && covered(&rgba, 39, 27));
        assert!(!covered(&rgba, 9, 20) && !covered(&rgba, 40, 20) && !covered(&rgba, 10, 28));
    }

    #[test]
    fn ui_alpha_blends_over_the_world() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut list = DrawList::default();
        list.draw_texture(0, 0, 64, 64, 0, 0, 64, 64, "white", 0.5);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let rgba = headless.render(&camera(), &env()).unwrap();
        let p = pixel(&rgba, 32, 32);
        assert!(p[0] > CLEAR_RGBA[0] && p[0] < 255, "{p:?}");
    }

    #[test]
    fn a_page_image_ignores_the_alpha_of_a_texture_without_the_alpha_flags() {
        struct Clear(bool);
        impl TextureSource for Clear {
            fn texture(&mut self, _path: &str) -> Arc<TextureData> { Arc::new(solid(2, 2, [200, 100, 40, 0])) }
            fn texture_uses_alpha(&mut self, _path: &str) -> bool { self.0 }
        }
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut list = DrawList::default();
        list.draw_page_image(0, 0, 20, 20, "picture", 1.0);
        list.draw_page_image(20, 0, 20, 20, "picture", 0.5);
        list.draw_texture(40, 0, 20, 20, 0, 0, 20, 20, "picture", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Clear(false));
        let rgba = headless.render(&camera(), &env()).unwrap();
        assert_eq!(pixel(&rgba, 10, 10)[..3], [200, 100, 40]);
        let faded = pixel(&rgba, 30, 10)[0];
        assert!(faded > CLEAR_RGBA[0] && faded < 200, "{faded}");
        assert!(!covered(&rgba, 50, 10));
        headless.renderer_mut().clear_ui();
        headless.renderer_mut().set_ui(&list, &mut Clear(true));
        assert!(!covered(&headless.render(&camera(), &env()).unwrap(), 10, 10));
    }

    #[test]
    fn a_brighten_quad_adds_its_tint_over_the_pixels_below_instead_of_covering_them() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut list = DrawList::default();
        list.draw_texture(0, 0, 64, 64, 0, 0, 64, 64, "white", 0.5);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let base = pixel(&headless.render(&camera(), &env()).unwrap(), 32, 32);
        list.draw_brighten_texture(0, 0, 64, 64, "white", killer_ui::color::Argb(0xFF008080));
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let lit = pixel(&headless.render(&camera(), &env()).unwrap(), 32, 32);
        assert_eq!(lit[0], base[0], "the red of 0xFF008080 is zero: nothing added");
        assert!(lit[1] > base[1] && lit[2] > base[2], "{base:?} -> {lit:?}");
        let batches: Vec<bool> = headless.renderer_mut().ui.batches.iter().map(|b| b.additive).collect();
        assert_eq!(batches, [false, true]);
    }

    #[test]
    fn stretched_middle_repeats_the_texture() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut list = DrawList::default();
        list.draw_texture(0, 0, 64, 8, 0, 0, 64, 8, "checker8", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let rgba = headless.render(&camera(), &env()).unwrap();
        assert_ne!(pixel(&rgba, 2, 2), pixel(&rgba, 6, 2));
        assert_eq!(pixel(&rgba, 2, 2), pixel(&rgba, 10, 2));
    }

    #[test]
    fn consecutive_quads_of_one_texture_form_a_single_batch() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut list = DrawList::default();
        list.draw_texture(0, 0, 8, 8, 0, 0, 8, 8, "white", 1.0);
        list.draw_texture(8, 0, 8, 8, 0, 0, 8, 8, "White", 1.0);
        list.draw_texture(16, 0, 8, 8, 0, 0, 8, 8, "checker8", 1.0);
        list.draw_texture(24, 0, 8, 8, 0, 0, 8, 8, "white", 1.0);
        headless.renderer_mut().set_ui(&list, &mut Checker);
        let batches: Vec<(String, Range<u32>)> =
            headless.renderer_mut().ui.batches.iter().map(|b| (b.texture.to_string(), b.indices.clone())).collect();
        assert_eq!(
            batches,
            vec![("white".to_string(), 0..12), ("checker8".to_string(), 12..18), ("white".to_string(), 18..24)]
        );
    }

    #[test]
    #[ignore]
    fn ui_upload_cost_for_text_runs() {
        use std::hash::{Hash, Hasher};
        let mut headless = Headless::new(64, 64).unwrap();
        for run in [1, 64, 10000] {
            let mut list = DrawList::default();
            for index in 0..10000 {
                let texture = if (index / run) % 2 == 0 { "white" } else { "checker8" };
                list.draw_texture(index % 64, index / 64 % 64, 4, 4, 0, 0, 1, 1, texture, 0.5);
            }
            let mut samples = Vec::new();
            for sample in 0..8 {
                let start = std::time::Instant::now();
                for _ in 0..20 {
                    let renderer = headless.renderer_mut();
                    renderer.set_ui(&list, &mut Checker);
                    renderer.queue().submit([]);
                    renderer.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
                }
                if sample > 0 { samples.push(start.elapsed().as_secs_f64() * 1000.0 / 20.0); }
            }
            samples.sort_by(f64::total_cmp);
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            headless.render(&camera(), &env()).unwrap().hash(&mut hash);
            eprintln!("UI 10000 quads, run={run}, median {:.3} ms/upload frame, pixels {:016x}", samples[3], hash.finish());
        }
    }

    #[test]
    fn reused_ui_geometry_matches_fresh_buffers_after_growth_shrink_and_clear() {
        let mut reused = Headless::new(64, 64).unwrap();
        for count in [0, 20, 1, 0, 80, 3] {
            let mut list = DrawList::default();
            for index in 0..count {
                let texture = if index % 3 == 0 { "checker8" } else { "white" };
                list.draw_texture(index % 8 * 8, index / 8 * 6, 8, 6, 0, 0, 8, 8, texture, 0.5);
            }
            reused.renderer_mut().set_ui(&list, &mut Checker);
            let mut fresh = Headless::new(64, 64).unwrap();
            fresh.renderer_mut().set_ui(&list, &mut Checker);
            assert_eq!(reused.render(&camera(), &env()).unwrap(), fresh.render(&camera(), &env()).unwrap(), "{count} quads");
            if count == 0 { reused.renderer_mut().clear_ui(); }
        }
    }

    #[test]
    fn an_empty_list_leaves_the_world_untouched() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        headless.renderer_mut().set_ui(&DrawList::default(), &mut Checker);
        let rgba = headless.render(&camera(), &env()).unwrap();
        assert_eq!(pixel(&rgba, 32, 32), CLEAR_RGBA);
    }
}
