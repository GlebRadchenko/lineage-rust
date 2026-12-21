use wgpu::util::DeviceExt;

/// The fractions 0..1 of the bytes of a `DistanceFogColor`; the frame is `Rgba8Unorm`, so no sRGB conversion.
pub type Veil = [f32; 4];

pub fn from_bytes([r, g, b, a]: [u8; 4]) -> Veil {
    [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, f32::from(a) / 255.0]
}

pub struct VeilRenderer {
    layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    color: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    target: (wgpu::TextureFormat, u32),
}

impl VeilRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            // ASCII: no DX12 o wgpu passa o rótulo do módulo ao DXC como nome do arquivo, e com acento ele falha ("error reading 'véu'").
            label: Some("veil"),
            source: wgpu::ShaderSource::Wgsl(include_str!("veil.wgsl").into()),
        });
        let group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("véu"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("véu"),
            bind_group_layouts: &[Some(&group_layout)],
            immediate_size: 0,
        });
        let color = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("véu"),
            contents: bytemuck::bytes_of(&[0.0_f32; 4]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("véu"),
            layout: &group_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: color.as_entire_binding() }],
        });
        let target = (wgpu::TextureFormat::Rgba8Unorm, 1);
        let pipeline = pipeline(device, &layout, &shader, target);
        Self { layout, shader, color, bind_group, pipeline, target }
    }

    fn retarget(&mut self, device: &wgpu::Device, target: (wgpu::TextureFormat, u32)) {
        if self.target != target {
            self.pipeline = pipeline(device, &self.layout, &self.shader, target);
            self.target = target;
        }
    }

    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView, target: (wgpu::TextureFormat, u32), veil: Option<Veil>,
    ) {
        let Some(veil) = veil else { return };
        if veil[3] <= 0.0 {
            return;
        }
        self.retarget(device, target);
        queue.write_buffer(&self.color, 0, bytemuck::bytes_of(&veil));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("véu do volume"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn pipeline(
    device: &wgpu::Device, layout: &wgpu::PipelineLayout, shader: &wgpu::ShaderModule,
    (format, samples): (wgpu::TextureFormat, u32),
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("véu"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
        multiview_mask: None,
        cache: None,
    })
}
