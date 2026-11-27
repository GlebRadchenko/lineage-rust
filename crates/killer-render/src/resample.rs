use crate::pipeline::DEPTH_FORMAT;
use wgpu::util::DeviceExt;

const MAX_TAPS: f32 = 4.0;

/// The passes that take a scene rasterised into its own targets (see `video::SceneFrame`) back to the output: its
/// colour resampled to the output size, its depth copied for the interface pass. Not part of the original client.
pub(crate) struct Resampler {
    color_shader: wgpu::ShaderModule,
    color_layout: wgpu::BindGroupLayout,
    color_pipeline_layout: wgpu::PipelineLayout,
    color_pipelines: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    sampler: wgpu::Sampler,
    depth: [Option<DepthCopy>; 2],
}

struct DepthCopy {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

/// How many bilinear taps per axis cover one output pixel of a scene `source` wide shown `target` wide.
pub(crate) fn taps(source: (u32, u32), target: (u32, u32)) -> f32 {
    let ratio = |source: u32, target: u32| source as f32 / target.max(1) as f32;
    ratio(source.0, target.0).max(ratio(source.1, target.1)).ceil().clamp(1.0, MAX_TAPS)
}

impl Resampler {
    pub fn new(device: &wgpu::Device) -> Self {
        let color_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resample"),
            source: wgpu::ShaderSource::Wgsl(include_str!("resample.wgsl").into()),
        });
        let color_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("resample"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let color_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("resample"),
            bind_group_layouts: &[Some(&color_layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("resample"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { color_shader, color_layout, color_pipeline_layout, color_pipelines: Vec::new(), sampler, depth: [None, None] }
    }

    fn color_pipeline(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) -> usize {
        if let Some(index) = self.color_pipelines.iter().position(|(known, _)| *known == format) {
            return index;
        }
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("resample"),
            layout: Some(&self.color_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.color_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.color_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        self.color_pipelines.push((format, pipeline));
        self.color_pipelines.len() - 1
    }

    /// Draws the single-sample scene `source` over the whole of `target`, which has the given `format`.
    pub fn color(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: (&wgpu::TextureView, (u32, u32)),
        target: (&wgpu::TextureView, (u32, u32)),
        format: wgpu::TextureFormat,
    ) {
        let index = self.color_pipeline(device, format);
        let footprint = [taps(source.1, target.1), 1.0 / target.1.0.max(1) as f32, 1.0 / target.1.1.max(1) as f32, 0.0];
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("resample"),
            contents: bytemuck::cast_slice(&footprint),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resample"),
            layout: &self.color_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source.0) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("resample"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.0,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.color_pipelines[index].1);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Fills a depth buffer from the scene's depth: its nearest texel, or its first sample when the scene is
    /// multisampled. `near` and `far` are the camera's planes, which the copy mixes the depth through.
    pub fn depth(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, copy: DepthCopyArgs) {
        let DepthCopyArgs { source, target, multisampled, near, far } = copy;
        let copy_pipeline = self.depth[usize::from(multisampled)].get_or_insert_with(|| depth_copy(device, multisampled));
        let scales = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("depth copy"),
            contents: bytemuck::cast_slice(&[near, far, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("depth copy"),
            layout: &copy_pipeline.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 1, resource: scales.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("depth copy"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: target,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&copy_pipeline.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The arguments of a depth copy: the scene's depth as `source`, the buffer to fill as `target`, whether the source is
/// multisampled, and the camera planes.
pub struct DepthCopyArgs<'a> {
    pub source: &'a wgpu::TextureView,
    pub target: &'a wgpu::TextureView,
    pub multisampled: bool,
    pub near: f32,
    pub far: f32,
}

fn depth_copy(device: &wgpu::Device, multisampled: bool) -> DepthCopy {
    let source = include_str!("depth_copy.wgsl");
    let source = if multisampled {
        source.replace("texture_depth_2d", "texture_depth_multisampled_2d")
    } else {
        source.to_owned()
    };
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("depth copy"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("depth copy"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("depth copy"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("depth copy"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[],
        }),
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    DepthCopy { layout, pipeline }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_cover_the_footprint_of_an_output_pixel() {
        assert_eq!(taps((1920, 1080), (1920, 1080)), 1.0);
        assert_eq!(taps((960, 540), (1920, 1080)), 1.0);
        assert_eq!(taps((2880, 1620), (1920, 1080)), 2.0);
        assert_eq!(taps((3840, 2160), (1920, 1080)), 2.0);
        assert_eq!(taps((8192, 8192), (64, 64)), MAX_TAPS);
        assert_eq!(taps((4, 4), (0, 0)), MAX_TAPS);
    }

    #[test]
    fn the_multisampled_depth_copy_only_swaps_the_texture_type() {
        let source = include_str!("depth_copy.wgsl");
        assert_eq!(source.matches("texture_depth_2d").count(), 1);
    }
}
