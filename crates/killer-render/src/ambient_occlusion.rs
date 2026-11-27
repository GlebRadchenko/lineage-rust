use wgpu::util::DeviceExt;

/// Radius of the occlusion search around each pixel, in world units (a character is roughly 45-55 units tall).
const RADIUS: f32 = 40.0;
/// How strongly occlusion darkens the scene, from 0 (nothing) to 1 (black creases).
const STRENGTH: f32 = 0.6;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    proj: [[f32; 4]; 4],
    inv_proj: [[f32; 4]; 4],
    // The eye in the space the effect works in (view space, so the origin), and x: near plane, y: far plane, z: occlusion radius, w: strength.
    eye_range: [[f32; 4]; 2],
    // The scene's fog in view depth: x where it starts, y where it is complete; all zero without fog.
    fog: [f32; 4],
}

struct Frame {
    size: (u32, u32),
    scene_format: wgpu::TextureFormat,
    /// The AO term and its blurred version, both single channel at the output size.
    term: wgpu::TextureView,
    blurred: wgpu::TextureView,
    /// The copy of the scene depth the term and the blur read.
    depth: wgpu::TextureView,
    composite_group: wgpu::BindGroup,
}

/// Screen-space ambient occlusion as three full-screen steps over the finished scene: the term estimated from a copy
/// of the scene depth, a depth-aware blur over it, and the composite that multiplies the scene colour the target
/// already holds by the term through its blending. Not part of the original client.
pub(crate) struct AmbientOcclusion {
    term_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    term_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    composite_pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    frame: Option<Frame>,
}

impl AmbientOcclusion {
    pub fn new(device: &wgpu::Device) -> Self {
        let depth_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let float_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let uniform_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let term_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ambient occlusion"),
            entries: &[depth_entry, uniform_entry(1)],
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ambient occlusion blur"),
            entries: &[depth_entry, float_entry(1), uniform_entry(2)],
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ambient occlusion composite"),
            entries: &[float_entry(0)],
        });
        let term_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ambient occlusion"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ambient occlusion"),
                bind_group_layouts: &[Some(&term_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &term_shader(device),
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &term_shader(device),
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R8Unorm, blend: None, write_mask: wgpu::ColorWrites::RED })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ambient occlusion blur"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ambient occlusion blur"),
                bind_group_layouts: &[Some(&blur_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &blur_shader(device),
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &blur_shader(device),
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R8Unorm, blend: None, write_mask: wgpu::ColorWrites::RED })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            term_pipeline,
            blur_pipeline,
            term_layout,
            blur_layout,
            composite_layout,
            composite_pipelines: Vec::new(),
            frame: None,
        }
    }

    /// (Re)builds the targets of the output size and returns the depth copy of the frame.
    fn sync_frame(&mut self, device: &wgpu::Device, size: (u32, u32), scene_format: wgpu::TextureFormat) -> wgpu::TextureView {
        if let Some(frame) = &self.frame
            && frame.size == size
            && frame.scene_format == scene_format
        {
            return frame.depth.clone();
        }
        let single = |format, label: &'static str| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let term = single(wgpu::TextureFormat::R8Unorm, "ambient occlusion term");
        let blurred = single(wgpu::TextureFormat::R8Unorm, "ambient occlusion blurred");
        let depth = single(crate::pipeline::DEPTH_FORMAT, "ambient occlusion depth");
        let composite_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ambient occlusion composite"),
            layout: &self.composite_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&blurred) }],
        });
        self.frame = Some(Frame { size, scene_format, term, blurred, depth: depth.clone(), composite_group });
        depth
    }

    /// The single-sample, output-sized copy of the scene depth the term is estimated from.
    pub fn depth_target(&mut self, device: &wgpu::Device, size: (u32, u32), scene_format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.sync_frame(device, size, scene_format)
    }

    fn composite_pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> usize {
        if let Some(index) = self.composite_pipelines.iter().position(|(known, _)| *known == format) {
            return index;
        }
        let shader = composite_shader(device);
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ambient occlusion composite"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ambient occlusion composite"),
                bind_group_layouts: &[Some(&self.composite_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Multiplicative: the written term scales the scene colour already in the target, and the alpha
                    // of the target stays untouched.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Dst, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add },
                        alpha: wgpu::BlendComponent::REPLACE,
                    }),
                    write_mask: wgpu::ColorWrites::RED | wgpu::ColorWrites::GREEN | wgpu::ColorWrites::BLUE,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        self.composite_pipelines.push((format, pipeline));
        self.composite_pipelines.len() - 1
    }

    /// Runs the three steps, multiplying the scene colour the target already holds by the blurred term; the
    /// projection is the camera's own (view space to clip space) at the output size.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        camera: &crate::camera::Camera,
        aspect: f32,
        (format, target): (wgpu::TextureFormat, &wgpu::TextureView),
        fog: Option<(f32, f32)>,
    ) {
        let index = self.composite_pipeline(device, format);
        let Some(frame) = &self.frame else { return };
        // The projection alone: the effect works in view space, where positions are small numbers around the
        // camera. In world space, tens of thousands of units from the origin, the difference between two
        // neighbouring pixels drowns in the rounding of their positions and the reconstructed normals turn to noise.
        let proj = camera.projection(aspect);
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ambient occlusion"),
            contents: bytemuck::bytes_of(&Params {
                proj: proj.to_cols_array_2d(),
                inv_proj: proj.inverse().to_cols_array_2d(),
                eye_range: [[0.0, 0.0, 0.0, 1.0], [camera.near, camera.far, RADIUS, STRENGTH]],
                fog: fog.map_or([0.0; 4], |(start, end)| [start, end, 0.0, 0.0]),
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bounds = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ambient occlusion blur"),
            contents: bytemuck::cast_slice(&[camera.near, camera.far, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let term_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ambient occlusion"),
            layout: &self.term_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&frame.depth) },
                wgpu::BindGroupEntry { binding: 1, resource: params.as_entire_binding() },
            ],
        });
        let blur_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ambient occlusion blur"),
            layout: &self.blur_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&frame.depth) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&frame.term) },
                wgpu::BindGroupEntry { binding: 2, resource: bounds.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ambient occlusion"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &frame.term,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.term_pipeline);
        pass.set_bind_group(0, &term_group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ambient occlusion blur"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &frame.blurred,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.blur_pipeline);
        pass.set_bind_group(0, &blur_group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ambient occlusion composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.composite_pipelines[index].1);
        pass.set_bind_group(0, &frame.composite_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn term_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ambient occlusion"),
        source: wgpu::ShaderSource::Wgsl(include_str!("ambient_occlusion.wgsl").into()),
    })
}

fn blur_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ambient occlusion blur"),
        source: wgpu::ShaderSource::Wgsl(include_str!("ambient_occlusion_blur.wgsl").into()),
    })
}

fn composite_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ambient occlusion composite"),
        source: wgpu::ShaderSource::Wgsl(include_str!("ambient_occlusion_composite.wgsl").into()),
    })
}
