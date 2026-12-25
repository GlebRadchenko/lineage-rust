use crate::camera::Camera;
use crate::environment::Environment;
use crate::pipeline::{COLOR_FORMAT, DEPTH_FORMAT};
use crate::renderer::Renderer;
use crate::textures::TextureSource;
use killer_assets::scene::Scene;
use thiserror::Error;

pub const CLEAR_RGBA: [u8; 4] = [0, 0, 0, 255];

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("no GPU adapter")]
    NoAdapter,
    #[error("device: {0}")]
    Device(String),
    #[error("readback: {0}")]
    Readback(String),
}

pub struct Headless {
    pub(crate) renderer: Renderer,
    adapter: wgpu::Adapter,
    color: wgpu::Texture,
    depth: wgpu::Texture,
    width: u32,
    height: u32,
}

impl Headless {
    pub fn new(width: u32, height: u32) -> Result<Self, RenderError> {
        let instance = crate::adapter::instance();
        let adapter = pollster::block_on(crate::adapter::request(&instance, None)).map_err(|_| RenderError::NoAdapter)?;
        let required_features = adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features, ..Default::default() })).map_err(|e| RenderError::Device(e.to_string()))?;
        let color = target(&device, width, height, COLOR_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = target(&device, width, height, DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let renderer = Renderer::new(device, queue, COLOR_FORMAT);
        Ok(Self { renderer, adapter, color, depth, width, height })
    }

    /// Applies the non-original rendering options, as the windowed client does; returns what the adapter allows.
    pub fn set_enhancements(&mut self, enhancements: crate::video::Enhancements) -> crate::video::Enhancements {
        self.renderer.set_enhancements(&self.adapter, enhancements)
    }

    pub fn renderer_mut(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    pub fn upload(&mut self, scene: &Scene, textures: &mut dyn TextureSource) {
        self.renderer.upload(scene, textures);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn targets(&self) -> (wgpu::TextureView, wgpu::TextureView) {
        (self.color.create_view(&Default::default()), self.depth.create_view(&Default::default()))
    }

    pub fn render(&mut self, camera: &Camera, environment: &Environment) -> Result<Vec<u8>, RenderError> {
        let color_view = self.color.create_view(&Default::default());
        let depth_view = self.depth.create_view(&Default::default());
        let mut encoder = self.renderer.device().create_command_encoder(&Default::default());
        self.renderer.render(&mut encoder, &color_view, &depth_view, (self.width, self.height), camera, environment);
        let bytes_per_row = (self.width * 4).div_ceil(256) * 256;
        let readback = self.renderer.device().create_buffer(&wgpu::BufferDescriptor { label: None, size: (bytes_per_row * self.height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        encoder.copy_texture_to_buffer(
            self.color.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: None } },
            wgpu::Extent3d { width: self.width, height: self.height, depth_or_array_layers: 1 },
        );
        self.renderer.queue().submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.renderer.device().poll(wgpu::PollType::wait_indefinitely()).map_err(|e| RenderError::Readback(format!("{e:?}")))?;
        rx.recv().map_err(|e| RenderError::Readback(e.to_string()))?.map_err(|e| RenderError::Readback(e.to_string()))?;
        let data = slice.get_mapped_range().map_err(|e| RenderError::Readback(e.to_string()))?;
        let mut rgba = Vec::with_capacity((self.width * self.height * 4) as usize);
        for row in 0..self.height as usize {
            let start = row * bytes_per_row as usize;
            rgba.extend_from_slice(&data[start..start + (self.width * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        Ok(rgba)
    }
}

fn target(device: &wgpu::Device, width: u32, height: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment::TIMEENV_FIXTURE;
    use crate::postprocess::PostProcessSettings;
    use glam::{Mat4, Vec3, vec3};
    use killer_assets::characters::{CharacterMesh, CharacterSection};
    use crate::renderer::Viewer;
    use killer_assets::scene::{ActorCull, DrawKind, FogParams, GlobalFog, LodSelect, MeshDraw, Pass, SectorBounds, Vertex, ZoneLighting, texture_material};
    use l2_catalog::{BlendFactor, Material, UvModifier};
    use killer_assets::textures::{TextureData, TextureFormatKind, checker_image};
    use killer_assets::timeenv::TimeEnv;
    use std::sync::Arc;

    struct Checker;

    impl TextureSource for Checker {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            static DATA: std::sync::OnceLock<Arc<TextureData>> = std::sync::OnceLock::new();
            DATA.get_or_init(|| {
                Arc::new(TextureData { width: 8, height: 8, format: TextureFormatKind::Rgba8, mips: vec![checker_image().rgba] })
            })
            .clone()
        }

        fn alpha_map(&mut self, _: &str) -> Arc<TextureData> {
            let mut rgba = checker_image().rgba;
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel[3] = pixel[0];
            }
            Arc::new(TextureData { width: 8, height: 8, format: TextureFormatKind::Rgba8, mips: vec![rgba] })
        }
    }

    struct White;

    impl TextureSource for White {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            Arc::new(TextureData { width: 4, height: 4, format: TextureFormatKind::Rgba8, mips: vec![[255u8; 4].repeat(16)] })
        }
    }

    struct SyntheticMip;

    impl TextureSource for SyntheticMip {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            static DATA: std::sync::OnceLock<Arc<TextureData>> = std::sync::OnceLock::new();
            DATA.get_or_init(|| {
                Arc::new(TextureData {
                    width: 4,
                    height: 4,
                    format: TextureFormatKind::Rgba8,
                    mips: vec![vec![255u8; 4 * 4 * 4], vec![0u8; 2 * 2 * 4]],
                })
            })
            .clone()
        }
    }

    const GRAY: u8 = 128;

    struct Gray;

    impl TextureSource for Gray {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            static DATA: std::sync::OnceLock<Arc<TextureData>> = std::sync::OnceLock::new();
            DATA.get_or_init(|| Arc::new(TextureData { width: 4, height: 4, format: TextureFormatKind::Rgba8, mips: vec![gray_rgba()] })).clone()
        }
    }

    /// A sharp luminance step across the texture's columns: the left half `STEP_DARK`, the right half
    /// `STEP_LIGHT`, uniform along a column, for the texture-relief tests (`Enhancements::normal_maps`). The
    /// step runs across the screen horizontally, and the tests look at a morning hour, whose sun has a
    /// horizontal share the horizontal relief tilts against (noon's sun has none).
    const STEP_DARK: u8 = 40;
    const STEP_LIGHT: u8 = 215;

    struct Step;

    impl TextureSource for Step {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            static DATA: std::sync::OnceLock<Arc<TextureData>> = std::sync::OnceLock::new();
            DATA.get_or_init(|| {
                let mut rgba = Vec::with_capacity(64 * 4 * 4);
                for _ in 0..4 {
                    for x in 0..64u32 {
                        let value = if x < 32 { STEP_DARK } else { STEP_LIGHT };
                        rgba.extend_from_slice(&[value, value, value, 255]);
                    }
                }
                Arc::new(TextureData { width: 64, height: 4, format: TextureFormatKind::Rgba8, mips: vec![rgba] })
            })
            .clone()
        }
    }

    /// Four texel columns whose luminance climbs faster and faster (`CURVE`), uniform along a column: stretched over
    /// many screen pixels, the slope between two columns differs from the next pair's, which is what the relief of a
    /// magnified texture has to carry smoothly across a texel border.
    const CURVE: [u8; 4] = [20, 60, 140, 255];

    struct Curve;

    impl TextureSource for Curve {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            static DATA: std::sync::OnceLock<Arc<TextureData>> = std::sync::OnceLock::new();
            DATA.get_or_init(|| {
                let rgba = (0..4).flat_map(|_| CURVE).flat_map(|value| [value, value, value, 255]).collect();
                Arc::new(TextureData { width: 4, height: 4, format: TextureFormatKind::Rgba8, mips: vec![rgba] })
            })
            .clone()
        }
    }

    struct WhiteOverBlackMips;

    impl TextureSource for WhiteOverBlackMips {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            let mips = vec![[255u8, 255, 255, 255].repeat(64 * 64), [0u8, 0, 0, 255].repeat(32 * 32), [0u8, 0, 0, 255].repeat(16 * 16)];
            Arc::new(TextureData { width: 64, height: 64, format: TextureFormatKind::Rgba8, mips })
        }
    }

    fn gray_rgba() -> Vec<u8> {
        [GRAY, GRAY, GRAY, 255].repeat(4 * 4)
    }

    fn noon() -> Environment {
        Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 12.0)
    }

    fn quad_vertices(color: [f32; 4], mask_uv: [f32; 2]) -> Vec<Vertex> {
        quad_vertices_facing(color, mask_uv, [0.0, -1.0, 0.0])
    }

    fn quad_vertices_facing(color: [f32; 4], mask_uv: [f32; 2], normal: [f32; 3]) -> Vec<Vertex> {
        let v = |x: f32, z: f32| Vertex { position: [x, 0.0, z], normal, uv: [0.0, 0.0], mask_uv, color };
        vec![v(-100.0, -100.0), v(100.0, -100.0), v(100.0, 100.0), v(-100.0, 100.0)]
    }

    fn draw_of(vertices: Vec<Vertex>, kind: DrawKind, sun_affect: bool, texture: &str, zone: u8) -> MeshDraw {
        let indices = if kind == DrawKind::Bsp { vec![0, 1, 2, 0, 2, 3] } else { vec![0, 2, 1, 0, 3, 2] };
        MeshDraw { instances: Vec::new(), vertices, indices, material: texture_material(texture), mask: None, kind, sun_affect, pass: Pass::Opaque, zone, lightmap: None, modulate_2x: true, sector: None, fade: None, tint: None, actor: None }
    }

    fn blended(texture: &str, src: BlendFactor, dst: BlendFactor) -> Material {
        let mut material = texture_material(texture);
        let pass = &mut material.passes[0];
        pass.src = src;
        pass.dst = dst;
        pass.alpha_blend = true;
        pass.z_write = false;
        material.sorting_level = 2;
        material
    }

    fn alpha_material(texture: &str) -> Material {
        blended(texture, BlendFactor::SrcAlpha, BlendFactor::InvSrcAlpha)
    }

    fn flat(vertices: Vec<Vertex>, zone: u8) -> MeshDraw {
        draw_of(vertices, DrawKind::StaticMesh, false, "", zone)
    }

    fn unlit_zone() -> ZoneLighting {
        ZoneLighting { sun_affect: false, ..ZoneLighting::default() }
    }

    fn quad(color: [f32; 4]) -> Scene {
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.draws.push(flat(quad_vertices(color, [0.0, 0.0]), 0));
        scene
    }

    fn camera() -> Camera {
        Camera { eye: vec3(0.0, -300.0, 0.0), target: vec3(0.0, 0.0, 0.0), fov_x_deg: 60.0, near: 1.0, far: 5000.0 }
    }

    #[test]
    fn a_static_mesh_flush_against_the_level_shell_is_the_one_seen() {
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let pixel = |rgba: &[u8]| -> [u8; 4] { rgba[(32 * 64 + 32) * 4..][..4].try_into().unwrap() };
        let panel = || flat(quad_vertices([1.0, 0.0, 0.0, 1.0], [0.0, 0.0]), 0);
        let shell = || draw_of(quad_vertices([0.0, 1.0, 0.0, 1.0], [0.0, 0.0]), DrawKind::Bsp, false, "", 0);
        let alone = Scene { zones: vec![unlit_zone()], draws: vec![panel()], ..Default::default() };
        gpu.upload(&alone, &mut White);
        let wanted = pixel(&gpu.render(&camera(), &noon()).unwrap());
        for draws in [vec![shell(), panel()], vec![panel(), shell()]] {
            let scene = Scene { zones: vec![unlit_zone()], draws, ..Default::default() };
            gpu.upload(&scene, &mut White);
            assert_eq!(pixel(&gpu.render(&camera(), &noon()).unwrap()), wanted);
        }
    }

    #[test]
    fn a_scene_far_from_the_origin_is_drawn_like_the_same_scene_at_it() {
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let grid = |v: f32| (v * 64.0).round() / 64.0;
        let mut differing = 0;
        let mut frames: Vec<Vec<Vec<u8>>> = Vec::new();
        for at in [Vec3::ZERO, vec3(55312.0, 219168.0, -3223.0)] {
            let mut vertices = quad_vertices([1.0, 0.0, 0.0, 1.0], [0.0, 0.0]);
            for vertex in &mut vertices {
                vertex.position = [at.x + vertex.position[0], at.y, at.z + vertex.position[2]];
            }
            gpu.upload(&Scene { zones: vec![unlit_zone()], draws: vec![flat(vertices, 0)], ..Default::default() }, &mut White);
            frames.push((0..48).map(|step| {
                let angle = step as f32 * 0.004;
                let target = at + vec3(100.0, 0.0, 100.0);
                let eye = target + vec3(grid(40.0 * angle.sin()), grid(-40.0 * angle.cos()), 12.0);
                gpu.render(&Camera { eye, target, fov_x_deg: 60.0, near: 10.0, far: 65536.0 }, &noon()).unwrap()
            }).collect());
        }
        for (near, far) in frames[0].iter().zip(&frames[1]) {
            assert!(near.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 200) && near.as_chunks::<4>().0.iter().any(|pixel| pixel[0] < 50), "the corner is in view");
            differing += near.as_chunks::<4>().0.iter().zip(far.as_chunks::<4>().0.iter()).filter(|(a, b)| a != b).count();
        }
        assert_eq!(differing, 0, "pixels that differ between the two places");
    }

    #[test]
    fn only_the_sectors_of_the_new_terrain_draws_are_replaced() {
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let sector = |x: f32, raised: f32| {
            let mut draw = draw_of(quad_vertices([1.0; 4], [0.0, 0.0]), DrawKind::Terrain, false, "", 0);
            for vertex in &mut draw.vertices {
                vertex.position[0] += x;
                vertex.position[2] += raised;
            }
            let (min, max) = ([x - 100.0, 0.0, raised - 100.0], [x + 100.0, 0.0, raised + 100.0]);
            MeshDraw { sector: Some(SectorBounds { location: [x, 0.0, 0.0], min, max }), ..draw }
        };
        let mut frame = |raised: f32, stitched: &[MeshDraw]| {
            let draws = vec![sector(-100.0, 0.0), sector(100.0, raised)];
            let scene = Scene { zones: vec![unlit_zone()], draws, terrain_range: 1000.0, ..Default::default() };
            gpu.upload(&scene, &mut White);
            gpu.renderer.replace_terrain("", stitched, &mut White);
            gpu.render(&camera(), &noon()).unwrap()
        };
        let stitched = frame(0.0, &[sector(100.0, 50.0)]);
        assert!(stitched == frame(50.0, &[]));
        assert!(stitched != frame(0.0, &[]));
    }

    #[test]
    fn the_decorations_stay_when_the_terrain_is_replaced() {
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let ground = draw_of(quad_vertices([1.0, 0.0, 0.0, 1.0], [0.0, 0.0]), DrawKind::Terrain, false, "", 0);
        let mut grass = draw_of(quad_vertices([0.0, 1.0, 0.0, 1.0], [0.0, 0.0]), DrawKind::Terrain, false, "", 0);
        grass.vertices.iter_mut().for_each(|vertex| vertex.position[1] = -50.0);
        grass.fade = Some([200.0, 600.0]);
        grass.pass = Pass::Layer(u16::MAX);
        gpu.upload(&Scene { zones: vec![unlit_zone()], draws: vec![ground.clone(), grass], ..Default::default() }, &mut White);
        let render = |gpu: &mut Headless| center_pixel(&gpu.render(&camera(), &noon()).unwrap()).to_vec();
        let with_grass = render(&mut gpu);
        gpu.renderer.replace_terrain("", &[ground], &mut White);
        assert_eq!(render(&mut gpu), with_grass);
        gpu.renderer.replace_decorations("", &[], &mut White);
        assert_ne!(render(&mut gpu), with_grass);
    }

    #[test]
    fn instanced_decorations_match_expanded_pixels() {
        use killer_assets::scene::DecorationInstance;
        let mut gpu = Headless::new(128, 128).unwrap();
        for translucent in [false, true] {
            let mut scene = quad([1.0; 4]);
            let draw = &mut scene.draws[0];
            draw.kind = DrawKind::Terrain;
            draw.material.passes[0].two_sided = true;
            draw.material.passes[0].lit = false;
            draw.fade = Some([200.0, 600.0]);
            if translucent {
                draw.material = alpha_material("");
                draw.material.passes[0].two_sided = true;
                draw.material.passes[0].lit = false;
                draw.pass = Pass::Translucent;
            }
            draw.instances = (0..6).map(|i| DecorationInstance {
                world: glam::Mat4::from_scale_rotation_translation(
                    vec3(if i % 2 == 0 { -0.5 } else { 0.5 }, 1.0, 0.5),
                    glam::Quat::from_rotation_y(i as f32 * 0.15),
                    vec3((i % 3) as f32 * 80.0 - 80.0, (i / 3) as f32 * 40.0, (i / 3) as f32 * 80.0 - 40.0),
                ).to_cols_array_2d(),
                mask_uv: [0.25, 0.75], color: [0.2 + i as f32 * 0.1, 0.6, 0.8, 0.75],
            }).collect();
            let mut expanded = scene.clone();
            let draw = &mut expanded.draws[0];
            let vertices = draw.world_vertices().collect();
            let indices = draw.world_indices().collect();
            draw.vertices = vertices;
            draw.indices = indices;
            draw.instances.clear();
            gpu.upload(&expanded, &mut White);
            let expected = gpu.render(&camera(), &noon()).unwrap();
            gpu.upload(&scene, &mut White);
            let actual = gpu.render(&camera(), &noon()).unwrap();
            assert!(expected.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 10));
            let mismatches = actual.iter().zip(&expected).filter(|(a, b)| a.abs_diff(**b) > 1).count();
            assert_eq!(mismatches, 0, "translucent={translucent}");
        }
    }

    struct CountedMips {
        data: Arc<TextureData>,
        calls: usize,
    }

    impl CountedMips {
        fn new(width: u32) -> Self {
            let mips = [[220, 40, 20, 255], [20, 220, 40, 255], [40, 20, 220, 255]].into_iter().enumerate().map(|(level, color)| {
                color.repeat(((width >> level) * (width >> level)) as usize)
            }).collect();
            Self { data: Arc::new(TextureData { width, height: width, format: TextureFormatKind::Rgba8, mips }), calls: 0 }
        }
    }

    impl TextureSource for CountedMips {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            self.calls += 1;
            self.data.clone()
        }
    }

    fn mip_scene(count: usize) -> Scene {
        let draws = (0..count).map(|index| draw_of(quad_vertices([1.0; 4], [0.0; 2]), DrawKind::StaticMesh, false, &format!("mip{index}"), 0)).collect();
        Scene { draws, zones: vec![unlit_zone()], ..Default::default() }
    }

    #[test]
    fn initial_texture_detail_matches_reload_pixels_without_double_reads() {
        let scene = mip_scene(4);
        for detail in [0, 1, 2] {
            let mut old = Headless::new(64, 64).unwrap();
            let mut old_source = CountedMips::new(256);
            old.upload(&scene, &mut old_source);
            old.renderer.reload_texture_detail(detail, &mut old_source);
            let expected = old.render(&camera(), &noon()).unwrap();
            let mut new = Headless::new(64, 64).unwrap();
            let mut new_source = CountedMips::new(256);
            new.renderer.upload_with_texture_detail(&scene, &mut new_source, detail);
            assert_eq!(new.render(&camera(), &noon()).unwrap(), expected);
            assert_eq!(old_source.calls, new_source.calls * 2);
            for changed in [2, 0, 1] {
                old.renderer.reload_texture_detail(changed, &mut old_source);
                new.renderer.reload_texture_detail(changed, &mut new_source);
                assert_eq!(old.render(&camera(), &noon()).unwrap(), new.render(&camera(), &noon()).unwrap());
            }
        }
    }

    #[test]
    #[ignore]
    fn initial_full_texture_upload_cost() {
        let scene = mip_scene(32);
        let mut times = [Vec::new(), Vec::new()];
        for sample in 0..8 {
            for mode in [sample % 2, 1 - sample % 2] {
                let mut headless = Headless::new(64, 64).unwrap();
                let mut source = CountedMips::new(1024);
                let started = std::time::Instant::now();
                if mode == 0 {
                    headless.upload(&scene, &mut source);
                    headless.renderer.reload_texture_detail(0, &mut source);
                } else {
                    headless.renderer.upload_with_texture_detail(&scene, &mut source, 0);
                }
                headless.renderer.queue().submit([]);
                headless.renderer.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
                if sample > 0 { times[mode].push(started.elapsed().as_secs_f64() * 1000.0); }
                assert_eq!(source.calls, if mode == 0 {128} else {64});
            }
        }
        for samples in &mut times { samples.sort_by(f64::total_cmp); }
        eprintln!("Full 32 textures 1024x1024, 3 mips: {:.3} -> {:.3} ms; 128 -> 64 requests to the source", times[0][3], times[1][3]);
    }

    #[test]
    fn bsp_projector_depth_bias_keeps_native_float_units() {
        struct Colors;
        impl TextureSource for Colors {
            fn texture(&mut self, path: &str) -> Arc<TextureData> {
                if path == "projected" { White.texture(path) } else { Gray.texture(path) }
            }
        }
        let mut gpu = Headless::new(64, 64).unwrap();
        let mut base = quad([0.25; 4]);
        base.draws[0].material = texture_material("base");
        base.draws[0].material.passes[0].lit = false;
        for (distance, slope, visible) in [(0.03, 0.0, true), (0.3, 0.0, false), (0.3, 0.2, true)] {
            let mut material = texture_material("projected");
            material.root_class = "projectormaterial".into();
            material.passes[0].lit = false;
            material.passes[0].z_write = false;
            let mut scene = base.clone();
            let mut draw = quad_at_depth([1.0; 4], distance, material, Pass::Projector);
            draw.kind = DrawKind::Projector;
            scene.draws.push(draw);
            for draw in &mut scene.draws {
                for vertex in &mut draw.vertices {
                    vertex.position[1] += slope * vertex.position[0];
                }
            }
            gpu.upload(&scene, &mut Colors);
            gpu.renderer_mut().set_projectors(false);
            let background = gpu.render(&camera(), &noon()).unwrap();
            gpu.renderer_mut().set_projectors(true);
            let biased = gpu.render(&camera(), &noon()).unwrap();
            if visible {
                assert_ne!(center_pixel(&biased), center_pixel(&background));
            } else {
                assert_eq!(biased, background);
            }
        }
    }

    #[test]
    fn eight_material_stages_bind_each_texture_and_survive_cache() {
        use killer_assets::cache::{CachedScene, SourceStamp, decode, encode_to_vec};
        use killer_assets::textures::TextureBank;
        struct Colors;
        impl TextureSource for Colors {
            fn texture(&mut self, path: &str) -> Arc<TextureData> {
                let index: u8 = path.parse().unwrap();
                let color = [24 + index * 24, 192 - index * 16, 32 + index * 16, 255];
                Arc::new(TextureData { width: 2, height: 2, format: TextureFormatKind::Rgba8, mips: vec![color.repeat(4)] })
            }
        }
        let mut gpu = Headless::new(64, 64).unwrap();
        for count in 1..=8 {
            let mut material = texture_material("0");
            for index in 1..count {
                material.stages.push(texture_material(&index.to_string()).stages.remove(0));
            }
            material.passes[0].stages = 0..count;
            material.passes[0].lit = false;
            let scene = Scene { draws: vec![quad_at_depth([1.0; 4], 0.0, material, Pass::Opaque)], ..Default::default() };
            gpu.upload(&scene, &mut Colors);
            let pixels = gpu.render(&camera(), &noon()).unwrap();
            let index = (count - 1) as u8;
            assert_eq!(center_pixel(&pixels), [24 + index * 24, 192 - index * 16, 32 + index * 16, 255]);
            let stamp = SourceStamp::of(b"eight-stage-material");
            let bytes = encode_to_vec(&stamp, &CachedScene::from_bank(scene, &TextureBank::new()));
            let cached = decode(bytes.as_slice(), &stamp).unwrap();
            gpu.upload(&cached.scene, &mut Colors);
            assert_eq!(gpu.render(&camera(), &noon()).unwrap(), pixels);
        }
    }

    #[test]
    fn four_material_stages_preserve_texture_binding_and_diffuse_attenuation() {
        use l2_catalog::{AlphaOp, ColorOp, StageSource};
        use killer_assets::cache::{CachedScene, SourceStamp, decode, encode_to_vec};
        use killer_assets::textures::TextureBank;
        struct Colors;
        impl TextureSource for Colors {
            fn texture(&mut self, path: &str) -> Arc<TextureData> {
                let color = match path {
                    "base" => [64, 96, 128, 255],
                    "projected" => [128, 96, 64, 128],
                    "opacity" => [255, 255, 255, 128],
                    "fourth" => [192, 64, 32, 64],
                    _ => [255; 4],
                };
                Arc::new(TextureData { width: 2, height: 2, format: TextureFormatKind::Rgba8, mips: vec![color.repeat(4)] })
            }
        }
        let mut headless = Headless::new(64, 64).unwrap();
        for textured in [false, true] {
            let mut material = texture_material("base");
            let mut projection = texture_material("projected").stages.remove(0);
            projection.color_op = ColorOp::Modulate2X;
            let mut opacity = texture_material("opacity").stages.remove(0);
            opacity.color_op = ColorOp::SelectCurrent;
            opacity.alpha_op = AlphaOp::Modulate;
            let mut fourth = texture_material("fourth").stages.remove(0);
            if !textured {
                fourth.source = StageSource::Diffuse;
                fourth.color_op = ColorOp::SelectCurrent;
                fourth.alpha_op = AlphaOp::Modulate;
            }
            material.stages.extend([projection, opacity, fourth]);
            material.passes[0].stages = 0..4;
            material.passes[0].lit = false;
            let mut draw = quad_at_depth([0.5; 4], 0.0, material, Pass::Opaque);
            draw.kind = DrawKind::Projector;
            let scene = Scene { draws: vec![draw], ..Default::default() };
            headless.upload(&scene, &mut Colors);
            let pixels = headless.render(&camera(), &noon()).unwrap();
            let expected = if textured { [192, 64, 32, 64] } else { [64, 72, 64, 32] };
            let actual = center_pixel(&pixels);
            for i in 0..4 {
                assert!(actual[i].abs_diff(expected[i]) <= 1, "textured={textured}: {actual:?}, expected {expected:?}");
            }
            let stamp = SourceStamp::of(b"four-stage-material");
            let bytes = encode_to_vec(&stamp, &CachedScene::from_bank(scene, &TextureBank::new()));
            let cached = decode(bytes.as_slice(), &stamp).unwrap();
            headless.upload(&cached.scene, &mut Colors);
            assert_eq!(headless.render(&camera(), &noon()).unwrap(), pixels);
        }
    }

    #[test]
    fn projector_1000c9a0_front_and_back_faces_use_native_cube() {
        use killer_assets::scene::projectors::{calc_matrix, terrain_material};
        use ue2_level::{Placement, projectors::Projector};
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let base = quad([0.25, 0.25, 0.25, 1.0]);
        headless.upload(&base, &mut White);
        let before = headless.render(&camera(), &noon()).unwrap();
        for (normal, expected) in [([0.0, -1.0, 0.0], 254u8), ([0.0, 1.0, 0.0], 0)] {
            let def = Projector {
                placement: Placement { location: [0.0, -50.0, 0.0], rotation: [0, 16384, 0] },
                frame_blend: 2, draw_scale: 2.0, ..Default::default()
            };
            let projection = calc_matrix(&def, [128, 128], None);
            let material = terrain_material(&def, &projection, texture_material("white"), None);
            let mut draw = quad_at_depth([1.0; 4], 0.0, material, Pass::Projector);
            draw.kind = DrawKind::Projector;
            for vertex in &mut draw.vertices { vertex.normal = normal; }
            let mut scene = base.clone();
            scene.draws.push(draw);
            headless.upload(&scene, &mut White);
            let image = headless.render(&camera(), &noon()).unwrap();
            let background = center_pixel(&before);
            let expected = std::array::from_fn(|i| byte(f32::from(expected) / 255.0 + f32::from(background[i]) / 255.0 * (1.0 - f32::from(expected) / 255.0)));
            expect_rgb(center_pixel(&image), expected, 2);
            if normal[1] > 0.0 { assert_eq!(image, before); }
        }
    }

    #[test]
    fn projector_uv_orientation_and_z_divide_match_world_projection() {
        use killer_assets::scene::projectors::{calc_matrix, terrain_material};
        use ue2_level::{Placement, projectors::{Projector, ON_BACKFACES}};
        struct Gradient;
        impl TextureSource for Gradient {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                let data = (0..4u8).flat_map(|y| (0..4u8).flat_map(move |x| [x * 64, y * 64, (3 - x) * 64, 255])).collect();
                Arc::new(TextureData { width: 4, height: 4, format: TextureFormatKind::Rgba8, mips: vec![data] })
            }
        }
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        for fov in [0, 45] {
            let def = Projector { placement: Placement { location: [0.0, -50.0, 0.0], rotation: [0, 16384, 0] }, fov, draw_scale: 2.0,
                frame_blend: 2, flags: ON_BACKFACES, ..Default::default() };
            let projection = calc_matrix(&def, [128, 128], None);
            let mut material = texture_material("gradient");
            if let l2_catalog::StageSource::Texture(texture) = &mut material.stages[0].source { texture.clamp = [true; 2]; }
            let material = terrain_material(&def, &projection, material, None);
            let mut draw = quad_at_depth([1.0; 4], 0.0, material, Pass::Projector);
            draw.kind = DrawKind::Projector;
            let scene = Scene { draws: vec![draw], zones: vec![unlit_zone()], ..Default::default() };
            headless.upload(&scene, &mut Gradient);
            let camera = camera();
            let rgba = headless.render(&camera, &noon()).unwrap();
            let inverse = camera.view_proj(1.0).inverse();
            for y in [20, 32, 44] {
                for x in [20, 32, 44] {
                    let ndc = glam::Vec4::new((x as f32 + 0.5) / 32.0 - 1.0, 1.0 - (y as f32 + 0.5) / 32.0, 0.5, 1.0);
                    let p = inverse * ndc;
                    let ray = p.truncate() / p.w - camera.eye;
                    let world = camera.eye + ray * (-camera.eye.y / ray.y);
                    let projected = projection.matrix * world.extend(1.0);
                    let uv = projected.truncate().truncate() / if fov == 0 { 1.0 } else { projected.z };
                    let s = (uv * 4.0 - glam::Vec2::splat(0.5)).clamp(glam::Vec2::ZERO, glam::Vec2::splat(3.0));
                    let expected = [byte(s.x * 64.0 / 255.0), byte(s.y * 64.0 / 255.0), byte((3.0 - s.x) * 64.0 / 255.0)];
                    let offset = ((y * 64 + x) * 4) as usize;
                    expect_rgb(rgba[offset..offset + 4].try_into().unwrap(), expected, 2);
                }
            }
        }
    }

    #[test]
    fn projector_10005f20_blends_and_projective_uv_survive_cache() {
        use killer_assets::scene::projectors::{calc_matrix, terrain_material};
        use killer_assets::textures::TextureBank;
        use killer_assets::cache::CachedScene;
        use ue2_level::{Placement, projectors::{Projector, ON_BACKFACES}};
        struct Projected;
        impl TextureSource for Projected {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                Arc::new(TextureData { width: 2, height: 2, format: TextureFormatKind::Rgba8,
                    mips: vec![[64, 128, 192, 128].repeat(4)] })
            }
        }
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let base = quad([0.25, 0.25, 0.25, 1.0]);
        headless.upload(&base, &mut Checker);
        let before = headless.render(&camera(), &noon()).unwrap();
        let background = center_pixel(&before);
        for frame_blend in [1, 2, 3] {
            for (fov, material_blend) in [0, 45].into_iter().flat_map(|fov| [0, 1, 2].map(|blend| (fov, blend))) {
                let def = Projector { placement: Placement { location: [0.0, -50.0, 0.0], rotation: [0, 16384, 0] }, fov, draw_scale: 2.0,
                    frame_blend, material_blend, flags: ON_BACKFACES, ..Default::default() };
                let projection = calc_matrix(&def, [128, 128], None);
                let material = terrain_material(&def, &projection, texture_material("projected"), None);
                let mut scene = base.clone();
                let mut draw = quad_at_depth([1.0; 4], 0.0, material, Pass::Projector);
                draw.kind = DrawKind::Projector;
                scene.draws.push(draw);
                headless.upload(&scene, &mut Projected);
                let rgba = headless.render(&camera(), &noon()).unwrap();
                let expected: [u8; 3] = std::array::from_fn(|i| {
                    let dst = f32::from(background[i]) / 255.0;
                    let src = f32::from([64u8, 128, 192][i]) / 255.0;
                    let src = match material_blend {
                        1 => (2.0 * src).min(1.0),
                        2 => src,
                        _ => src,
                    };
                    byte(match frame_blend { 1 => dst * src * 2.0, 2 => src * (128.0 / 255.0) + dst * (127.0 / 255.0), _ => src + dst })
                });
                expect_rgb(center_pixel(&rgba), expected, 2);
                let cached = CachedScene::from_bank(scene.clone(), &TextureBank::new());
                let stamp = killer_assets::cache::SourceStamp::of(b"projectors");
                let encoded = killer_assets::cache::encode_to_vec(&stamp, &cached);
                let cached = killer_assets::cache::decode(encoded.as_slice(), &stamp).unwrap();
                assert_eq!(cached.scene, scene);
                headless.upload(&cached.scene, &mut Projected);
                assert_eq!(headless.render(&camera(), &noon()).unwrap(), rgba);
                headless.renderer_mut().set_projectors(false);
                assert_eq!(headless.render(&camera(), &noon()).unwrap(), before);
                headless.renderer_mut().set_projectors(true);
            }
        }
    }

    #[test]
    fn mover_gpu_open_reverse_damage_cache_and_neighbour_removal() {
        use crate::renderer::DoorSound;
        use killer_assets::scene::movers::MovingAsset;
        use ue2_level::{Placement, movers::Mover};
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = quad([0.8, 0.2, 0.2, 1.0]);
        let origin = Placement { location: [0.0; 3], rotation: [0; 3] };
        let mut def = Mover { base: origin, key_pos: [[0.0; 3]; 8], key_rot: [[0; 3]; 8], meshes: std::array::from_fn(|_| None), server_id: Some(24180029), move_time: 1.0, glide: true, sounds: ["opening", "opened", "closing", "closed"].map(|name| Some(name.to_owned())) };
        def.key_pos[1] = [400.0, 0.0, 0.0];
        def.meshes[3] = Some("damaged".into());
        let mut grades = std::array::from_fn(|_| Vec::new());
        grades[3] = quad([0.2, 0.8, 0.2, 1.0]).draws;
        scene.moving.push(MovingAsset { billboard: false, spin: None, attached: Vec::new(), name: "Mover33".into(), mesh: Some("door".into()), origin, mover: Some(def), movement: None, draws: std::mem::take(&mut scene.draws), grades });
        let stamp = killer_assets::cache::SourceStamp::of(b"gpu-door");
        let cached = killer_assets::cache::CachedScene::from_bank(scene, &Default::default());
        let encoded = killer_assets::cache::encode_to_vec(&stamp, &cached);
        let scene = killer_assets::cache::decode(encoded.as_slice(), &stamp).unwrap().scene;
        headless.renderer.add_tile("empty", &Scene::default(), &mut White);
        headless.renderer.add_tile("24_18", &scene, &mut White);
        let closed = headless.render(&camera(), &noon()).unwrap();
        assert_ne!(center_pixel(&closed), CLEAR_RGBA);
        headless.renderer.door_status(100, false, 0, false);
        headless.renderer.tick_movers(1.0);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), closed);
        headless.renderer.door_info(100, 24180029);
        headless.renderer.door_status(100, false, 0, false);
        headless.renderer.tick_movers(0.5);
        assert_eq!(headless.renderer.take_door_sounds(), [], "the first status is no change");
        let half = headless.render(&camera(), &noon()).unwrap();
        assert_ne!(half, closed);
        headless.renderer.door_status(100, true, 0, false);
        headless.renderer.tick_movers(0.25);
        assert_eq!(headless.renderer.door_positions().map(|(id, _)| id).collect::<Vec<_>>(), [100]);
        let names = |sounds: Vec<DoorSound>| sounds.into_iter().map(|sound| (sound.object_id, sound.name)).collect::<Vec<_>>();
        assert_eq!(names(headless.renderer.take_door_sounds()), [(100, "closing".to_owned())]);
        headless.renderer.tick_movers(0.25);
        assert_eq!(names(headless.renderer.take_door_sounds()), [(100, "closed".to_owned())]);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), closed);
        headless.renderer.door_status(100, true, 3, true);
        let damaged = headless.render(&camera(), &noon()).unwrap();
        assert_ne!(damaged, closed);
        headless.renderer.door_status(100, true, 4, true);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), damaged);
        headless.renderer.remove_tile("empty");
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), damaged);
        headless.renderer.door_status(100, true, 6, false);
        assert_eq!(center_pixel(&headless.render(&camera(), &noon()).unwrap()), CLEAR_RGBA);
        headless.renderer.remove_tile("24_18");
        assert_eq!(headless.renderer.moving_actors().count(), 0);
        headless.renderer.door_info(100, 24180029);
        headless.renderer.door_status(100, false, 0, false);
        headless.renderer.add_tile("24_18", &scene, &mut White);
        headless.renderer.tick_movers(1.0);
        assert_eq!(center_pixel(&headless.render(&camera(), &noon()).unwrap()), CLEAR_RGBA);
    }

    #[test]
    fn terrain_sectors_are_culled_by_xy_distance_from_the_view_target_to_their_location() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let cam = camera();
        let color = [0.3, 0.3, 0.3, 1.0];
        let sector_at = |x: f32| {
            let mut draw = flat(quad_vertices(color, [0.0, 0.0]), 0);
            draw.sector = Some(SectorBounds { location: [x, 0.0, 0.0], min: [-100.0, 0.0, -100.0], max: [100.0, 0.0, 100.0] });
            draw
        };
        let scene_with = |x: f32| {
            let mut scene = Scene { zones: vec![unlit_zone()], terrain_range: 16384.0, ..Default::default() };
            scene.draws.push(sector_at(x));
            scene
        };
        headless.upload(&scene_with(1000.0), &mut Checker);
        assert_ne!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
        headless.upload(&scene_with(17000.0), &mut Checker);
        assert_eq!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
        headless.renderer.set_view_target(Some(vec3(16000.0, 0.0, 0.0)));
        assert_ne!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
        headless.renderer.set_view_target(None);
        let mut boxed = scene_with(1000.0);
        boxed.draws[0].sector.as_mut().unwrap().min = [5000.0, 0.0, -100.0];
        boxed.draws[0].sector.as_mut().unwrap().max = [5200.0, 0.0, 100.0];
        headless.upload(&boxed, &mut Checker);
        assert_eq!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
    }

    #[test]
    fn static_mesh_actors_are_cut_by_pawn_distance_and_switch_lod_meshes() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let cam = camera();
        let actor_at = |xy: [f32; 2], lod: Option<LodSelect>, time_reactor: Option<[f32; 2]>, color: [f32; 4]| {
            let mut draw = flat(quad_vertices(color, [0.0, 0.0]), 0);
            draw.actor = Some(ActorCull { id: 1, ambient: Default::default(), xy, range: 8192.0, ignored_range: false, time_reactor, lod, sway: None });
            draw
        };
        let scene_of = |draws: Vec<MeshDraw>| Scene { zones: vec![unlit_zone()], draws, ..Default::default() };
        let red = [0.5, 0.0, 0.0, 1.0];
        let green = [0.0, 0.5, 0.0, 1.0];
        headless.upload(&scene_of(vec![actor_at([0.0, 0.0], None, None, red)]), &mut Checker);
        headless.renderer.set_view_target(Some(vec3(8000.0, 0.0, 0.0)));
        assert_ne!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
        headless.renderer.set_view_target(Some(vec3(8448.0, 0.0, 0.0)));
        assert_eq!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
        let lods = vec![
            actor_at([0.0, 0.0], Some(LodSelect { level: 0, blend: false, ranges: [4096.0, 8192.0] }), None, red),
            actor_at([0.0, 0.0], Some(LodSelect { level: 1, blend: false, ranges: [4096.0, 8192.0] }), None, green),
        ];
        headless.upload(&scene_of(lods), &mut Checker);
        headless.renderer.set_view_target(Some(vec3(4000.0, 0.0, 0.0)));
        let near = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        assert!(near[0] > near[1], "{near:?}");
        headless.renderer.set_view_target(Some(vec3(4100.0, 0.0, 0.0)));
        let mid = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        assert!(mid[1] > mid[0], "{mid:?}");
        headless.upload(&scene_of(vec![actor_at([0.0, 0.0], None, Some([20.0, 6.0]), red)]), &mut Checker);
        headless.renderer.set_view_target(None);
        assert_eq!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..]);
        let night = Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 23.0);
        assert_ne!(center_pixel(&headless.render(&cam, &night).unwrap()), &CLEAR_RGBA[..]);
    }

    #[test]
    fn a_lod_scale_of_two_keeps_level_zero_at_a_distance_that_used_to_switch_meshes() {
        use crate::video::Enhancements;
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let cam = camera();
        let actor_at = |level: u8, color: [f32; 4]| {
            let mut draw = flat(quad_vertices(color, [0.0, 0.0]), 0);
            draw.actor = Some(ActorCull { id: 1, ambient: Default::default(), xy: [0.0, 0.0], range: 8192.0, ignored_range: false, time_reactor: None, lod: Some(LodSelect { level, blend: false, ranges: [4096.0, 8192.0] }), sway: None });
            draw
        };
        let lods = vec![actor_at(0, [0.5, 0.0, 0.0, 1.0]), actor_at(1, [0.0, 0.5, 0.0, 1.0])];
        headless.upload(&Scene { zones: vec![unlit_zone()], draws: lods, ..Default::default() }, &mut Checker);
        let applied = headless.renderer.set_enhancements(&adapter, Enhancements { lod_scale: 2.0, ..Default::default() });
        assert_eq!(applied.lod_scale, 2.0);
        headless.renderer.set_view_target(None);
        let near = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        assert!(near[0] > near[1], "near the pawn level 0 draws: {near:?}");
        headless.renderer.set_view_target(Some(vec3(4100.0, 0.0, 0.0)));
        let scaled = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        assert!(scaled[0] > scaled[1], "with lod_scale 2 the pawn at 4100 still draws level 0: {scaled:?}");
        headless.renderer.set_view_target(Some(vec3(8448.0, 0.0, 0.0)));
        assert_eq!(center_pixel(&headless.render(&cam, &noon()).unwrap()), &CLEAR_RGBA[..], "the draw-distance cut does not scale");
        assert_eq!(headless.renderer.set_enhancements(&adapter, Enhancements::default()), Enhancements::default());
        headless.renderer.set_view_target(Some(vec3(4100.0, 0.0, 0.0)));
        let restored = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        assert!(restored[1] > restored[0], "back at 1.0 the original switch returns: {restored:?}");
    }

    fn fading_actor(id: u32, lod: Option<LodSelect>, color: [f32; 4]) -> MeshDraw {
        let mut draw = flat(quad_vertices(color, [0.0, 0.0]), 0);
        draw.actor = Some(ActorCull { id, ambient: Default::default(), xy: [0.0, 0.0], range: 8192.0, ignored_range: false, time_reactor: None, lod, sway: None });
        draw
    }

    fn swaying_frames(wind: Option<killer_assets::scene::sway::Wind>) -> (Vec<u8>, Vec<Vec<u8>>) {
        let Ok(mut headless) = Headless::new(64, 64) else { return (Vec::new(), Vec::new()) };
        let mut draw = fading_actor(1, None, [0.9, 0.9, 0.9, 1.0]);
        let sway = killer_assets::scene::SwayCull { location: [0.0, 0.0, -2000.0], rotation: [0, 0, 0], frequency: 15.0, max_angle: 10.0 };
        draw.actor = draw.actor.map(|actor| ActorCull { sway: Some(sway), ..actor });
        let scene = Scene { zones: vec![unlit_zone()], draws: vec![draw], wind, ..Default::default() };
        headless.upload(&scene, &mut Checker);
        headless.renderer.set_view_target(None);
        let first = headless.render(&camera(), &noon()).unwrap();
        let later = (0..40).map(|_| headless.render(&camera(), &noon()).unwrap()).collect();
        (first, later)
    }

    #[test]
    fn a_sway_object_turns_in_the_wind_and_stands_still_without_it() {
        let wind = killer_assets::scene::sway::Wind { strength: 48.0, direction: vec3(0.0, 1.0, 0.0) };
        let (first, later) = swaying_frames(Some(wind));
        if first.is_empty() { return; }
        assert!(later.iter().any(|frame| *frame != first), "the tree moved in the wind");
        let (calm, still) = swaying_frames(None);
        assert!(still.iter().all(|frame| *frame == calm), "no wind, no sway");
    }

    fn render_with_dt(headless: &mut Headless, dt: f32) -> Vec<u8> {
        headless.renderer.set_viewer(Viewer { zone: 0, position: camera().eye, dt, veil: None });
        center_pixel(&headless.render(&camera(), &noon()).unwrap()).to_vec()
    }

    #[test]
    fn a_static_mesh_in_the_range_band_draws_one_frame_untouched_then_fades_in_through_the_alpha_pipeline() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let scene = Scene { zones: vec![unlit_zone()], draws: vec![fading_actor(1, None, [0.9, 0.9, 0.9, 1.0])], ..Default::default() };
        headless.upload(&scene, &mut Checker);
        headless.renderer.set_view_target(Some(vec3(8192.0 - 100.0, 0.0, 0.0)));
        let first = render_with_dt(&mut headless, 0.5);
        assert_ne!(first[..3], CLEAR_RGBA[..3]);
        let half = render_with_dt(&mut headless, 0.5);
        for channel in 0..3 {
            let (low, high) = (first[channel].min(CLEAR_RGBA[channel]), first[channel].max(CLEAR_RGBA[channel]));
            assert!(half[channel] > low && half[channel] < high, "channel {channel}: {half:?} between {first:?} and {CLEAR_RGBA:?}");
        }
        let full = render_with_dt(&mut headless, 0.5);
        assert_eq!(full[..3], first[..3]);
    }

    #[test]
    fn a_prop_that_fades_in_shows_the_prop_behind_it() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let prop = fading_actor(1, None, [0.4, 0.2, 0.1, 1.0]);
        let mut behind = flat(quad_vertices([0.1, 0.4, 0.1, 1.0], [0.0, 0.0]), 0);
        behind.vertices.iter_mut().for_each(|vertex| vertex.position[1] = 40.0);
        let mut pixels = |draws: Vec<MeshDraw>| {
            headless.upload(&Scene { zones: vec![unlit_zone()], draws, ..Default::default() }, &mut White);
            headless.renderer.set_view_target(Some(vec3(8192.0 - 100.0, 0.0, 0.0)));
            [0.5; 2].map(|dt| render_with_dt(&mut headless, dt))
        };
        let [_, background] = pixels(vec![behind.clone()]);
        let [whole, half] = pixels(vec![prop, behind]);
        for channel in 0..3 {
            let expected = (f32::from(whole[channel]) + f32::from(background[channel])) / 2.0;
            assert!((f32::from(half[channel]) - expected).abs() <= 3.0, "{half:?}: {whole:?} over {background:?}");
        }
    }

    #[test]
    fn a_blended_lod_change_shows_both_meshes_until_the_cross_fade_ends() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let (red, green) = ([0.5, 0.0, 0.0, 1.0], [0.0, 0.5, 0.0, 1.0]);
        let level = |level| Some(LodSelect { level, blend: true, ranges: [4096.0, 8192.0] });
        let scene = Scene { zones: vec![unlit_zone()], draws: vec![fading_actor(1, level(0), red), fading_actor(1, level(1), green)], ..Default::default() };
        headless.upload(&scene, &mut Checker);
        headless.renderer.set_view_target(Some(vec3(1000.0, 0.0, 0.0)));
        let near = render_with_dt(&mut headless, 0.9);
        assert!(near[0] > near[1], "{near:?}");
        headless.renderer.set_view_target(Some(vec3(5000.0, 0.0, 0.0)));
        let start = render_with_dt(&mut headless, 0.9);
        assert!(start[0] > start[1], "the old mesh is still opaque on the first blended frame: {start:?}");
        let middle = render_with_dt(&mut headless, 0.9);
        assert!(middle[0] > CLEAR_RGBA[0] && middle[1] > CLEAR_RGBA[1], "both meshes show mid-blend: {middle:?}");
        let end = render_with_dt(&mut headless, 0.9);
        let done = render_with_dt(&mut headless, 0.9);
        assert!(done[1] > done[0], "{end:?} then {done:?}");
    }

    #[test]
    fn decoration_fade_scales_alpha_by_camera_distance_between_min_and_max() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let cam = camera();
        let color = [0.3, 0.3, 0.3, 1.0];
        let faded = |range: [f32; 2]| {
            let mut draw = MeshDraw { material: alpha_material(""), pass: Pass::Translucent, ..flat(quad_vertices(color, [0.0, 0.0]), 0) };
            draw.fade = Some(range);
            let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
            scene.draws.push(draw);
            scene
        };
        headless.upload(&faded([100.0, 500.0]), &mut Checker);
        let half = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        headless.upload(&faded([400.0, 500.0]), &mut Checker);
        let full = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        headless.upload(&faded([100.0, 200.0]), &mut Checker);
        let gone = center_pixel(&headless.render(&cam, &noon()).unwrap()).to_vec();
        assert_eq!(gone, CLEAR_RGBA.to_vec());
        assert_ne!(full, gone);
        for channel in 0..3 {
            let expected = (f32::from(full[channel]) + f32::from(gone[channel])) / 2.0;
            assert!((f32::from(half[channel]) - expected).abs() <= 3.0, "{half:?} {full:?} {gone:?}");
        }
    }

    fn red_pool_veil() -> crate::veil::Veil {
        [184.0 / 255.0, 12.0 / 255.0, 37.0 / 255.0, 64.0 / 255.0]
    }

    fn veiled_byte(base: u8, channel: usize, veil: crate::veil::Veil) -> u8 {
        byte((1.0 - veil[3]) * f32::from(base) / 255.0 + veil[3] * veil[channel])
    }

    #[test]
    fn a_water_veil_blends_in_over_a_second_and_out_again() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        headless.upload(&quad([1.0; 4]), &mut White);
        headless.renderer.set_viewer(veil_viewer(1.0, None));
        let plain = headless.render(&camera(), &noon()).unwrap();
        let plain_center = center_pixel(&plain).to_vec();
        fn corner(rgba: &[u8]) -> &[u8] {
            pixel(rgba, 2, 2)
        }
        let plain_corner = corner(&plain).to_vec();
        assert_eq!(plain_corner[..3], CLEAR_RGBA[..3], "the corner is the clear background");
        headless.renderer.set_viewer(veil_viewer(0.5, Some(red_pool_veil())));
        let half = headless.render(&camera(), &noon()).unwrap();
        headless.renderer.set_viewer(veil_viewer(0.5, Some(red_pool_veil())));
        let full = headless.render(&camera(), &noon()).unwrap();
        let veil = red_pool_veil();
        for (got, base) in [(center_pixel(&full), &plain_center[..]), (corner(&full), &plain_corner[..])] {
            expect_rgb(got, std::array::from_fn(|channel| veiled_byte(base[channel], channel, veil)), 3);
        }
        let center = center_pixel(&half).to_vec();
        for channel in 0..3 {
            let plain = f32::from(plain_center[channel]);
            let veiled = f32::from(veiled_byte(plain_center[channel], channel, veil));
            assert!((f32::from(center[channel]) - (plain + veiled) / 2.0).abs() <= 3.0, "channel {channel}: {center:?} near halfway {plain:.0}..{veiled:.0}");
        }
        headless.renderer.set_viewer(veil_viewer(0.5, None));
        headless.render(&camera(), &noon()).unwrap();
        headless.renderer.set_viewer(veil_viewer(0.5, None));
        let gone = headless.render(&camera(), &noon()).unwrap();
        expect_rgb(center_pixel(&gone), std::array::from_fn(|channel| plain_center[channel]), 1);
        expect_rgb(corner(&gone), std::array::from_fn(|channel| plain_corner[channel]), 1);
    }

    #[test]
    fn a_water_veil_skips_the_interface_quad_drawn_over_the_frame() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        headless.upload(&quad([0.2, 0.2, 0.2, 1.0]), &mut White);
        let mut labels = killer_ui::draw::DrawList::default();
        labels.draw_texture(0, 0, 64, 8, 0, 0, 1, 1, "white", 1.0);
        headless.renderer.set_ui(&labels, &mut White);
        headless.renderer.set_viewer(veil_viewer(1.0, None));
        let plain = headless.render(&camera(), &noon()).unwrap();
        assert_eq!(pixel(&plain, 2, 4), [255; 4], "the interface quad draws its white texture");
        headless.renderer.set_viewer(veil_viewer(1.0, Some(red_pool_veil())));
        let veiled = headless.render(&camera(), &noon()).unwrap();
        assert_eq!(pixel(&veiled, 2, 4), [255; 4], "the interface keeps its colour under the veil");
        assert_ne!(pixel(&veiled, 32, 40), pixel(&plain, 32, 40), "the world picture under it does not");
    }

    fn center_pixel(rgba: &[u8]) -> &[u8] {
        &rgba[(32 * 64 + 32) * 4..][..4]
    }

    fn byte(value: f32) -> u8 {
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    }

    fn expect_rgb(actual: &[u8], expected: [u8; 3], tolerance: i32) {
        for i in 0..3 {
            assert!((actual[i] as i32 - expected[i] as i32).abs() <= tolerance, "{actual:?} vs {expected:?}");
        }
    }

    fn sun_toward(env: &Environment) -> [f32; 3] {
        (-env.sun_dir).to_array()
    }

    fn scaled(rgb: [f32; 3], k: f32) -> [f32; 3] {
        rgb.map(|c| c * k)
    }

    fn sum(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
    }

    fn pixel_of(tex: f32, d: [f32; 3]) -> [u8; 3] {
        d.map(|c| byte(tex * 2.0 * c.clamp(0.0, 1.0)))
    }

    fn quad_at_depth(color: [f32; 4], y: f32, material: Material, pass: Pass) -> MeshDraw {
        let vertices = quad_vertices(color, [0.0; 2]).into_iter().map(|mut v| {
            v.position[1] = y;
            v
        });
        MeshDraw { material, pass, ..flat(vertices.collect(), 0) }
    }

    #[test]
    fn alpha_blending_happens_in_gamma_space_like_the_d3d_target() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.draws.push(quad_at_depth([0.25, 0.25, 0.25, 1.0], 50.0, texture_material(""), Pass::Opaque));
        scene.draws.push(quad_at_depth([0.5, 0.5, 0.5, 0.5], 0.0, alpha_material(""), Pass::Translucent));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        expect_rgb(center_pixel(&rgba), [191, 191, 191], 1);
    }

    #[test]
    fn draws_sharing_one_tile_buffer_each_use_their_own_vertices_and_indices() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        for nearest in 0..3 {
            let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
            for (index, color) in colors.into_iter().enumerate() {
                let depth = if index == nearest { 0.0 } else { 200.0 + index as f32 * 10.0 };
                scene.draws.push(quad_at_depth(color, depth, texture_material(""), Pass::Opaque));
            }
            headless.upload(&scene, &mut Checker);
            let rgba = headless.render(&camera(), &noon()).unwrap();
            let expected = colors[nearest].map(|channel| (channel * 255.0) as i32);
            expect_rgb(center_pixel(&rgba), [expected[0] as u8, expected[1] as u8, expected[2] as u8], 2);
        }
    }

    #[test]
    fn more_draws_than_material_slots_still_all_upload() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        for index in 0..1100 {
            scene.draws.push(quad_at_depth([0.5, 0.5, 0.5, 1.0], 20.0 + index as f32 * 0.01, texture_material(""), Pass::Opaque));
        }
        headless.upload(&scene, &mut Checker);
        assert_eq!(headless.renderer_mut().visible_draw_count(&camera(), 1.0), 1100);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        expect_rgb(center_pixel(&rgba), [255, 255, 255], 0);
        let id = headless.renderer_mut().upload_character(&CharacterMesh::empty(), &mut Checker);
        headless.renderer_mut().remove_character(id);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), rgba);
    }

    #[test]
    fn ob_translucent_adds_the_source_to_what_is_behind() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.draws.push(quad_at_depth([0.25, 0.25, 0.25, 1.0], 50.0, texture_material(""), Pass::Opaque));
        scene.draws.push(quad_at_depth([0.5, 0.5, 0.5, 0.5], 0.0, blended("", BlendFactor::One, BlendFactor::One), Pass::Translucent));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        expect_rgb(center_pixel(&rgba), [255, 255, 255], 0);
        let mut darken = Scene { zones: vec![unlit_zone()], ..Default::default() };
        darken.draws.push(quad_at_depth([0.25, 0.25, 0.25, 1.0], 50.0, texture_material(""), Pass::Opaque));
        darken.draws.push(quad_at_depth([0.25, 0.25, 0.25, 1.0], 0.0, blended("", BlendFactor::DstColor, BlendFactor::SrcColor), Pass::Translucent));
        headless.upload(&darken, &mut Checker);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        expect_rgb(center_pixel(&rgba), [128, 128, 128], 1);
    }

    struct Halves;

    impl TextureSource for Halves {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            let mut rgba = Vec::with_capacity(8 * 8 * 4);
            for _ in 0..8 {
                for x in 0..8 {
                    rgba.extend_from_slice(if x < 4 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
                }
            }
            Arc::new(TextureData { width: 8, height: 8, format: TextureFormatKind::Rgba8, mips: vec![rgba] })
        }
    }

    #[test]
    fn a_tex_panner_moves_the_texture_by_rate_per_second() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let v = |x: f32, z: f32, u: f32| Vertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [u, 0.5], mask_uv: [0.0; 2], color: [0.5, 0.5, 0.5, 1.0] };
        let vertices = vec![v(-100.0, -100.0, 0.0), v(100.0, -100.0, 1.0), v(100.0, 100.0, 1.0), v(-100.0, 100.0, 0.0)];
        let mut material = texture_material("Synthetic.Halves");
        material.stages[0].uv.push(UvModifier::Panner { direction: [0, 0, 0], rate: 0.5 });
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.draws.push(MeshDraw { material, ..flat(vertices, 0) });
        headless.upload(&scene, &mut Halves);
        headless.renderer_mut().set_time(0.0);
        let at_zero = headless.render(&camera(), &noon()).unwrap();
        let east = pixel(&at_zero, 24, 32);
        let west = pixel(&at_zero, 40, 32);
        assert!(east[2] > 200 && east[0] < 50, "{east:?}");
        assert!(west[0] > 200 && west[2] < 50, "{west:?}");
        headless.renderer_mut().set_time(1.0);
        let at_one = headless.render(&camera(), &noon()).unwrap();
        let east = pixel(&at_one, 24, 32);
        let west = pixel(&at_one, 40, 32);
        assert!(east[0] > 200 && east[2] < 50, "{east:?}");
        assert!(west[2] > 200 && west[0] < 50, "{west:?}");
        headless.renderer_mut().set_time(2.0);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), at_zero);
    }

    #[test]
    #[ignore]
    fn water_utexoscillator_105a9750_matches_original_uv_at_zero_one_two_seconds_on_gpu() {
        use killer_assets::{client::Client, textures::{BankSource, TextureBank}};
        let root = std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR is required");
        let mut client = Client::open(std::path::Path::new(&root)).unwrap();
        let material = client.catalog().material("FX_E_T.WaterSurfaceShaderSet.WaterShader01").unwrap();
        let mut headless = Headless::new(64, 64).unwrap();
        let mut bank = TextureBank::new();
        let mut source = BankSource { bank: &mut bank, catalog: client.catalog() };
        for time in [0.0f32, 1.0, 2.0] {
            let offset = (((f64::from(time) * 0.1).fract() + 0.1) * std::f64::consts::TAU).sin() * 0.05;
            for stage in &material.stages {
                let uv = stage.matrix(time).apply([0.25, 0.75]);
                assert!((f64::from(uv[0]) - 0.25 - offset).abs() < 1.0 / 256.0);
                assert!((f64::from(uv[1]) - 0.75 - offset).abs() < 1.0 / 256.0);
            }
            let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
            scene.draws.push(quad_at_depth([0.5, 0.5, 0.5, 1.0], 0.0, material.clone(), Pass::Translucent));
            headless.upload(&scene, &mut source);
            headless.renderer_mut().set_time(time);
            let actual = headless.render(&camera(), &noon()).unwrap();
            for stage in &mut scene.draws[0].material.stages {
                stage.uv = vec![
                    UvModifier::Panner { direction: [0, 0, 0], rate: offset as f32 },
                    UvModifier::Panner { direction: [0, 16384, 0], rate: offset as f32 },
                ];
            }
            headless.upload(&scene, &mut source);
            headless.renderer_mut().set_time(1.0);
            let expected = headless.render(&camera(), &noon()).unwrap();
            assert!(actual.iter().zip(&expected).all(|(&a, &b)| a.abs_diff(b) <= 1), "t={time}");
            assert!(actual.as_chunks::<4>().0.iter().any(|p| *p != CLEAR_RGBA));
        }
    }

    #[test]
    fn clearing_the_renderer_drops_the_uploaded_textures() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([1.0; 4], [0.0; 2]), DrawKind::StaticMesh, false, "Pack.Tex", 0));
        headless.upload(&scene, &mut Checker);
        assert_eq!(headless.renderer_mut().texture_count(), 1);
        headless.renderer_mut().clear();
        assert_eq!(headless.renderer_mut().texture_count(), 0);
        headless.upload(&scene, &mut Checker);
        assert_eq!(headless.renderer_mut().texture_count(), 1);
    }

    #[test]
    #[ignore]
    fn wettexture_procedural_pixels_reach_the_gpu_for_all_original_exports() {
        use killer_assets::{client::Client, textures::{BankSource, TextureBank}};
        let root=std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR");
        let mut client=Client::open(std::path::Path::new(&root)).unwrap();
        struct Pixels(Arc<TextureData>);
        impl TextureSource for Pixels {
            fn texture(&mut self,_: &str) -> Arc<TextureData> { self.0.clone() }
        }
        let mut actual=Headless::new(128,128).unwrap();
        let mut expected=Headless::new(128,128).unwrap();
        for name in ["2f_water_proshader","2SP_PRO_000","eeee"] {
            actual.renderer_mut().set_no_fractal_anim(false);
            let path=format!("speaking2F_t.Effect.{name}");
            let definition=client.catalog().wet_texture(&path).unwrap();
            let material=client.catalog().material(&path).unwrap();
            let mut scene=Scene { zones:vec![unlit_zone()],..Default::default() };
            scene.draws.push(quad_at_depth([0.5,0.5,0.5,1.0],0.0,material,Pass::Opaque));
            for (vertex,uv) in scene.draws[0].vertices.iter_mut().zip([[0.0,1.0],[1.0,1.0],[1.0,0.0],[0.0,0.0]]) { vertex.uv=uv; }
            let mut bank=TextureBank::new();
            bank.texture(client.catalog(),&path);
            let stamp=killer_assets::cache::SourceStamp::of(name.as_bytes());
            let cached=killer_assets::cache::CachedScene::from_bank(scene,&bank);
            let bytes=killer_assets::cache::encode_to_vec(&stamp,&cached);
            let (scene,mut bank)=killer_assets::cache::decode(&bytes[..],&stamp).unwrap().into_bank();
            let mut source=BankSource { bank:&mut bank,catalog:client.catalog() };
            actual.upload(&scene,&mut source);
            let mut state=definition.simulation.clone();
            let mut random=ue2_assets::wet::FireRandom::from_seed(1);
            let mut prime=0;
            let mut first=None;
            for frame in 1..=30 {
                definition.evaluate(&mut state,&mut prime,0.0,&mut random);
                let a=actual.render(&camera(),&noon()).unwrap();
                let mut pixels=Pixels(Arc::new(TextureData { width:state.width as u32,height:state.height as u32,format:TextureFormatKind::Rgba8,mips:vec![definition.rgba(&state.pixels)] }));
                expected.upload(&scene,&mut pixels);
                let b=expected.render(&camera(),&noon()).unwrap();
                assert_eq!(a,b,"{name} frame {frame}");
                if frame==1 { first=Some(a.clone()); }
                if frame==30 { assert_ne!(Some(a.clone()),first,"{name} did not animate"); }
                if [1,2,30].contains(&frame) {
                    let file=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../docs/renders/wet-{name}-{frame}.png"));
                    killer_assets::textures::write_png(&file,128,128,&a).unwrap();
                }
            }
            actual.upload(&scene,&mut source);
            actual.renderer_mut().set_no_fractal_anim(true);
            let mut frozen=definition.simulation.clone();
            definition.evaluate_with_animation(&mut frozen,&mut 0,0.0,&mut random,true);
            let mut pixels=Pixels(Arc::new(TextureData { width:frozen.width as u32,height:frozen.height as u32,format:TextureFormatKind::Rgba8,mips:vec![definition.rgba(&frozen.pixels)] }));
            expected.upload(&scene,&mut pixels);
            let reference=expected.render(&camera(),&noon()).unwrap();
            assert_eq!(actual.render(&camera(),&noon()).unwrap(),reference);
            assert_eq!(actual.render(&camera(),&noon()).unwrap(),reference);
            let mut twice=scene.clone();
            twice.draws.push(twice.draws[0].clone());
            for (index,draw) in twice.draws.iter_mut().enumerate() {
                for vertex in &mut draw.vertices { vertex.position[0]=vertex.position[0]*0.5+if index==0 { -50.0 } else { 50.0 }; }
            }
            actual.renderer_mut().set_no_fractal_anim(false);
            actual.upload(&twice,&mut source);
            let mut expected_scene=twice.clone();
            for (index,draw) in expected_scene.draws.iter_mut().enumerate() {
                for stage in &mut draw.material.stages {
                    if let l2_catalog::StageSource::Texture(texture)=&mut stage.source { texture.path=format!("snapshot{index}"); }
                }
            }
            struct Snapshots(Vec<Arc<TextureData>>);
            impl TextureSource for Snapshots {
                fn texture(&mut self,path:&str) -> Arc<TextureData> { self.0[usize::from(path=="snapshot1")].clone() }
            }
            let mut shared=definition.simulation.clone();
            for frame in 1..=10 {
                let snapshots=(0..2).map(|_| {
                    definition.evaluate(&mut shared,&mut 0,0.0,&mut random);
                    Arc::new(TextureData { width:shared.width as u32,height:shared.height as u32,format:TextureFormatKind::Rgba8,mips:vec![definition.rgba(&shared.pixels)] })
                }).collect();
                expected.upload(&expected_scene,&mut Snapshots(snapshots));
                assert_eq!(actual.render(&camera(),&noon()).unwrap(),expected.render(&camera(),&noon()).unwrap(),"{name}: shared state, two evaluations, frame {frame}");
            }
        }
    }

    #[test]
    fn draws_behind_the_camera_are_left_out_of_the_frame() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = quad([1.0; 4]);
        let behind = quad_vertices([1.0; 4], [0.0; 2]).into_iter().map(|mut v| {
            v.position[1] = -600.0;
            v
        });
        scene.draws.push(flat(behind.collect(), 0));
        headless.upload(&scene, &mut Gray);
        assert_eq!(headless.renderer_mut().visible_draw_count(&camera(), 1.0), 1);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        assert_ne!(center_pixel(&rgba), &CLEAR_RGBA);
    }

    #[test]
    fn canvas_projected_labels_obey_world_depth_with_msaa_and_postprocess() {
        let mut gpu=Headless::new(64,64).unwrap();
        let adapter=pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let camera=camera();
        let depth=|y| {let clip=camera.view_proj(1.0)*vec3(0.0,y,0.0).extend(1.0);clip.z/clip.w};
        let pixel=|rgba:&[u8],x:usize,y:usize| -> [u8;4] {rgba[(y*64+x)*4..(y*64+x)*4+4].try_into().unwrap()};
        gpu.upload(&quad([0.2,0.2,0.2,1.0]),&mut White);
        let off=crate::postprocess::PostProcessSettings::read(0,false,&killer_ui::ini::parse_ini(""));
        for (aa,post) in [(0,false),(2,false),(0,true)] {
            if aa>crate::video::multisample_capability(&adapter,gpu.renderer.device()) {continue;}
            gpu.renderer.set_postprocess(off).unwrap();
            gpu.renderer.set_antialiasing(&adapter,aa).unwrap();
            if post {
                let settings=crate::postprocess::PostProcessSettings::read(1,false,&killer_ui::ini::parse_ini("[S1]\nGlow=true\nHdr=true"));
                assert!(settings.active());
                gpu.renderer.set_postprocess(settings).unwrap();
            }
            gpu.renderer.clear_ui();
            let baseline=gpu.render(&camera,&noon()).unwrap();
            let mut labels=killer_ui::draw::DrawList::default();
            labels.draw_texture(0,28,64,8,0,0,1,1,"white",1.0);
            labels.quads[0].depth=depth(200.0);
            gpu.renderer.set_ui(&labels,&mut White);
            let hidden=gpu.render(&camera,&noon()).unwrap();
            assert_eq!(pixel(&hidden,32,32),pixel(&baseline,32,32),"aa={aa} post={post}");
            assert_eq!(pixel(&hidden,2,32),[255;4]);
            labels.quads[0].depth=depth(-100.0);
            gpu.renderer.set_ui(&labels,&mut White);
            let front=gpu.render(&camera,&noon()).unwrap();
            assert_eq!(pixel(&front,32,32),[255;4]);
            labels.quads[0].depth=0.0;
            gpu.renderer.set_ui(&labels,&mut White);
            assert_eq!(pixel(&gpu.render(&camera,&noon()).unwrap(),32,32),[255;4]);
            gpu.renderer.clear_ui();
            let texture=target(gpu.renderer.device(),1,1,COLOR_FORMAT,wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::COPY_DST);
            gpu.renderer.queue().write_texture(texture.as_image_copy(),&[255;4],wgpu::TexelCopyBufferLayout {offset:0,bytes_per_row:Some(4),rows_per_image:None},wgpu::Extent3d {width:1,height:1,depth_or_array_layers:1});
            let mut mesh=crate::ui::UiMesh {vertices:Vec::new(),indices:vec![0,1,2,0,2,3],clips:vec![(0..3,[0,0,64,64]),(3..6,[0,0,64,64])]};
            mesh.vertices=[(0.0,28.0),(64.0,28.0),(64.0,36.0),(0.0,36.0)].into_iter().map(|(x,y)|crate::ui::UiVertex {position:[x,y,depth(200.0)],uv:[0.0;2],color:[1.0;4],uv_rect:crate::ui::UiVertex::UNBOUNDED,alpha_floor:0.0}).collect();
            gpu.renderer.update_world_text(&mesh,&texture.create_view(&Default::default()));
            assert_eq!(gpu.render(&camera,&noon()).unwrap(),hidden);
            for vertex in &mut mesh.vertices {vertex.position[2]=depth(-100.0);vertex.color=[0.0,1.0,0.0,1.0];}
            mesh.vertices.extend(mesh.vertices.clone().into_iter().map(|mut vertex| {vertex.position[2]=depth(-50.0);vertex.color=[1.0,0.0,0.0,1.0];vertex}));
            mesh.indices.extend([4,5,6,4,6,7]);mesh.clips=vec![(0..12,[0,0,64,64])];
            gpu.renderer.update_world_text(&mesh,&texture.create_view(&Default::default()));
            assert_eq!(pixel(&gpu.render(&camera,&noon()).unwrap(),32,32),[255,0,0,255]);
            gpu.renderer.clear_world_text();
            assert_eq!(gpu.render(&camera,&noon()).unwrap(),baseline);
        }
    }

    #[test]
    fn enhanced_scene_paths_keep_flat_areas_and_the_label_depth_test() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let camera = camera();
        let depth = |y| {
            let clip = camera.view_proj(1.0) * vec3(0.0, y, 0.0).extend(1.0);
            clip.z / clip.w
        };
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 64 + x) * 4..][..4].try_into().unwrap() };
        gpu.upload(&quad([0.2, 0.2, 0.2, 1.0]), &mut White);
        let plain = gpu.render(&camera, &noon()).unwrap();
        assert_ne!(pixel(&plain, 32, 32), CLEAR_RGBA);
        assert_eq!(pixel(&plain, 2, 2), CLEAR_RGBA);
        let off = crate::postprocess::PostProcessSettings::read(0, false, &killer_ui::ini::parse_ini(""));
        let hdr = crate::postprocess::PostProcessSettings::read(1, false, &killer_ui::ini::parse_ini("[S1]\nGlow=true\nHdr=true"));
        let default = Enhancements::default();
        let cases = [
            Enhancements { fxaa: true, ..default },
            Enhancements { multisample: 4, alpha_to_coverage: true, ..default },
            Enhancements { multisample: 4, fxaa: true, ..default },
            Enhancements { render_scale: 2.0, ..default },
            Enhancements { render_scale: 1.5, multisample: 4, ..default },
            Enhancements { render_scale: 0.5, fxaa: true, ..default },
            Enhancements { anisotropy: 16, multisample: 8, alpha_to_coverage: true, fxaa: true, render_scale: 2.0, ..default },
            Enhancements { sharpen: 1.0, ..default },
            Enhancements { sharpen: 0.5, multisample: 4, fxaa: true, render_scale: 1.5, ..default },
            Enhancements { ambient_occlusion: true, ..default },
            Enhancements { ambient_occlusion: true, multisample: 4, render_scale: 1.5, fxaa: true, ..default },
            Enhancements { soft_particles: true, ..default },
            Enhancements { soft_particles: true, multisample: 4, render_scale: 1.5, ..default },
            Enhancements { sun_shadows: true, ..default },
            // The quad's texture is uniform white, so the texture-derived relief has nothing to see.
            Enhancements { normal_maps: true, ..default },
        ];
        for post in [false, true] {
            for case in cases {
                gpu.renderer.set_postprocess(if post { hdr } else { off }).unwrap();
                let applied = gpu.renderer.set_enhancements(&adapter, case);
                assert_eq!(gpu.renderer.enhancements(), applied);
                assert_eq!(gpu.renderer.texture_filtering().anisotropy, case.anisotropy);
                gpu.renderer.clear_ui();
                let baseline = gpu.render(&camera, &noon()).unwrap();
                if !post {
                    assert_eq!(pixel(&baseline, 32, 32), pixel(&plain, 32, 32), "{applied:?}");
                    assert_eq!(pixel(&baseline, 2, 2), CLEAR_RGBA, "{applied:?}");
                }
                let mut labels = killer_ui::draw::DrawList::default();
                labels.draw_texture(0, 28, 64, 8, 0, 0, 1, 1, "white", 1.0);
                labels.quads[0].depth = depth(200.0);
                gpu.renderer.set_ui(&labels, &mut White);
                let hidden = gpu.render(&camera, &noon()).unwrap();
                assert_eq!(pixel(&hidden, 32, 32), pixel(&baseline, 32, 32), "post={post} {applied:?}");
                assert_eq!(pixel(&hidden, 2, 32), [255; 4], "post={post} {applied:?}");
                labels.quads[0].depth = depth(-100.0);
                gpu.renderer.set_ui(&labels, &mut White);
                assert_eq!(pixel(&gpu.render(&camera, &noon()).unwrap(), 32, 32), [255; 4], "post={post} {applied:?}");
            }
        }
        gpu.renderer.clear_ui();
        gpu.renderer.set_postprocess(off).unwrap();
        assert_eq!(gpu.renderer.set_enhancements(&adapter, default), default);
        assert_eq!(gpu.render(&camera, &noon()).unwrap(), plain);
    }

    #[test]
    fn ambient_occlusion_shades_a_crease_and_leaves_flat_areas_alone() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 64 + x) * 4..][..4].try_into().unwrap() };
        // A second quad turned into a side wall receding from the camera, meeting the facing one along its right
        // edge: an inside corner through the middle of the view.
        let mut corner = quad([0.4, 0.4, 0.4, 1.0]);
        let mut wall = flat(quad_vertices([0.4, 0.4, 0.4, 1.0], [0.0, 0.0]), 0);
        for vertex in &mut wall.vertices {
            let [x, _, z] = vertex.position;
            vertex.position = [-100.0, x, z];
            vertex.normal = [1.0, 0.0, 0.0];
        }
        corner.draws.push(wall);
        gpu.upload(&corner, &mut White);
        let plain = gpu.render(&camera(), &noon()).unwrap();
        assert_ne!(pixel(&plain, 47, 32), CLEAR_RGBA);
        assert_ne!(pixel(&plain, 57, 32), CLEAR_RGBA);
        // The facing quad's pixels beside the corner shade themselves against the wall; the ones far along either
        // surface keep their colour to the byte, the term is exactly 1.0 there and the composite is a pass-through.
        gpu.renderer.set_enhancements(&adapter, Enhancements { ambient_occlusion: true, ..Default::default() });
        let shaded = gpu.render(&camera(), &noon()).unwrap();
        assert!(pixel(&shaded, 47, 32)[0] < pixel(&plain, 47, 32)[0] - 3, "beside the corner: {shaded:?}");
        assert_eq!(pixel(&shaded, 30, 32), pixel(&plain, 30, 32), "far along the facing quad");
        assert_eq!(pixel(&shaded, 57, 32), pixel(&plain, 57, 32), "far along the side wall");
    }

    #[test]
    fn ambient_occlusion_leaves_fogged_scenery_alone() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 64 + x) * 4..][..4].try_into().unwrap() };
        // The inside corner of the crease test, in a zone whose fog is complete well before the corner.
        let mut corner = quad([0.4, 0.4, 0.4, 1.0]);
        let mut wall = flat(quad_vertices([0.4, 0.4, 0.4, 1.0], [0.0, 0.0]), 0);
        for vertex in &mut wall.vertices {
            let [x, _, z] = vertex.position;
            vertex.position = [-100.0, x, z];
            vertex.normal = [1.0, 0.0, 0.0];
        }
        corner.draws.push(wall);
        let fog = FogParams { color: [0.5, 0.6, 0.5], start: 100.0, end: 200.0, blend_time: 1.0 };
        corner.zones = vec![unlit_zone(), ZoneLighting { fog: Some(fog), ..unlit_zone() }];
        gpu.upload(&corner, &mut White);
        gpu.renderer.set_viewer(viewer_in(1));
        gpu.render(&camera(), &noon()).unwrap();
        let plain = gpu.render(&camera(), &noon()).unwrap();
        assert!(gpu.renderer.fog().unwrap().enabled);
        gpu.renderer.set_enhancements(&adapter, Enhancements { ambient_occlusion: true, ..Default::default() });
        let shaded = gpu.render(&camera(), &noon()).unwrap();
        // Beside the corner, where the occlusion is strongest without fog, the fog's colour stays as it was.
        assert_eq!(pixel(&shaded, 47, 32), pixel(&plain, 47, 32), "beside the corner");
        assert_eq!(shaded, plain);
    }

    #[test]
    fn ambient_occlusion_keeps_a_wall_clean_far_from_the_world_origin_at_a_fine_pixel_footprint() {
        use crate::video::Enhancements;
        // The conditions of the real client that a scene around the origin never meets: world coordinates in the tens
        // of thousands and a pixel footprint of a fraction of a unit. Reconstructing positions in world space there
        // loses the difference between neighbouring pixels to rounding, and a flat wall comes out covered in noise.
        let Ok(mut gpu) = Headless::new(1024, 1024) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 1024 + x) * 4..][..4].try_into().unwrap() };
        let origin = vec3(46934.0, 51467.0, -2977.0);
        let mut wall = quad([0.4, 0.4, 0.4, 1.0]);
        for vertex in &mut wall.draws[0].vertices {
            let [x, _, z] = vertex.position;
            let (sine, cosine) = (0.8660254, 0.5);
            let slanted = vec3(x * 20.0, -z * 15.0 * sine, z * 15.0 * cosine) + origin;
            vertex.position = slanted.to_array();
            vertex.normal = [0.0, -cosine, -sine];
        }
        gpu.upload(&wall, &mut White);
        let camera = Camera { eye: origin + vec3(0.0, -300.0, 0.0), target: origin, fov_x_deg: 60.0, near: 10.0, far: 65536.0 };
        let interior = pixel(&gpu.render(&camera, &noon()).unwrap(), 512, 512);
        assert_ne!(interior, CLEAR_RGBA, "the wall misses the gaze");
        for multisample in [0, 4] {
            gpu.renderer.set_enhancements(&adapter, Enhancements::default());
            let plain = gpu.render(&camera, &noon()).unwrap();
            gpu.renderer.set_enhancements(&adapter, Enhancements { ambient_occlusion: true, multisample, ..Default::default() });
            let shaded = gpu.render(&camera, &noon()).unwrap();
            let mut changed = 0usize;
            for y in (8..1016usize).step_by(3) {
                for x in (8..1016usize).step_by(3) {
                    let base = pixel(&plain, x, y);
                    if base == interior && pixel(&shaded, x, y).iter().zip(base.iter()).any(|(shaded, base)| shaded.abs_diff(*base) > 1) {
                        changed += 1;
                    }
                }
            }
            assert_eq!(changed, 0, "multisample {multisample}: flat wall pixels changed by ambient occlusion");
        }
    }

    #[test]
    fn ambient_occlusion_keeps_a_slanted_plane_clean_from_far_away() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(512, 512) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 512 + x) * 4..][..4].try_into().unwrap() };
        // A big plane tilted to recede from a camera with the game's near and far planes, from about seven hundred to
        // three and a half thousand units away over the height of the view.
        let mut plane = quad([0.4, 0.4, 0.4, 1.0]);
        for vertex in &mut plane.draws[0].vertices {
            let [x, _, z] = vertex.position;
            let (sine, cosine) = (0.8660254, 0.5);
            vertex.position = [x * 20.0, -z * 15.0 * sine, z * 15.0 * cosine];
            vertex.normal = [0.0, -cosine, -sine];
        }
        gpu.upload(&plane, &mut White);
        let far_camera = Camera { eye: vec3(0.0, -2000.0, 0.0), target: vec3(0.0, 0.0, 0.0), fov_x_deg: 60.0, near: 10.0, far: 60000.0 };
        let interior = pixel(&gpu.render(&far_camera, &noon()).unwrap(), 256, 256);
        assert_ne!(interior, CLEAR_RGBA, "the plane misses the gaze");
        let cases = [
            Enhancements { ambient_occlusion: true, ..Default::default() },
            Enhancements { ambient_occlusion: true, multisample: 4, ..Default::default() },
            Enhancements { ambient_occlusion: true, multisample: 4, render_scale: 1.5, ..Default::default() },
            Enhancements { ambient_occlusion: true, render_scale: 1.5, ..Default::default() },
        ];
        for case in cases {
            gpu.renderer.set_enhancements(&adapter, crate::video::Enhancements::default());
            let plain = gpu.render(&far_camera, &noon()).unwrap();
            gpu.renderer.set_enhancements(&adapter, case);
            let shaded = gpu.render(&far_camera, &noon()).unwrap();
            // The plane's interior, a pixel in from its edges, keeps its colour within a single step of the quantised
            // output: nothing occludes a flat plane, however slanted or far away.
            let mut kept = 0usize;
            for y in 1..511usize {
                for x in 1..511usize {
                    let base = pixel(&plain, x, y);
                    if base != interior
                        || pixel(&plain, x - 1, y) != interior
                        || pixel(&plain, x + 1, y) != interior
                        || pixel(&plain, x, y - 1) != interior
                        || pixel(&plain, x, y + 1) != interior
                    {
                        continue;
                    }
                    kept += 1;
                    let shaded_pixel = pixel(&shaded, x, y);
                    assert!(
                        shaded_pixel.iter().zip(base.iter()).all(|(shaded, base)| shaded.abs_diff(*base) <= 1),
                        "{case:?} at {x},{y}: {shaded_pixel:?} against {base:?}"
                    );
                }
            }
            assert!(kept > 10000, "{case:?}: only {kept} interior pixels");
        }
    }

    #[test]
    fn soft_particles_fade_a_sprite_against_the_scene_behind_it() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let camera = camera();
        let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 64 + x) * 4..][..4].try_into().unwrap() };
        // An opaque wall quad facing the camera from 300 units, and an additive sprite card leaning against it: its
        // top edge lies in the wall's plane (nothing between sprite and wall) and its bottom edge stands 30 units in
        // front, so on the centre column the fade grows from almost nothing at the contact line to full strength.
        // From the camera geometry the card crosses screen rows 14 to 31, all inside the wall, and the fade reaches
        // one around row 28, so the contact row is faint and the rows past it keep the sprite whole.
        let mut with_sprite = quad([0.2, 0.2, 0.2, 1.0]);
        let corners = [(-100.0, 0.0, 100.0), (100.0, 0.0, 100.0), (100.0, -30.0, 0.0), (-100.0, -30.0, 0.0)];
        with_sprite.draws.push(MeshDraw {
            instances: Vec::new(),
            vertices: corners.map(|(x, y, z)| Vertex { position: [x, y, z], normal: [0.0, -1.0, 0.0], uv: [0.0; 2], mask_uv: [0.0; 2], color: [1.0; 4] }).into(),
            indices: vec![0, 1, 2, 0, 2, 3],
            material: blended("", BlendFactor::One, BlendFactor::One),
            mask: None,
            kind: DrawKind::Sprite,
            sun_affect: false,
            pass: Pass::Translucent,
            zone: 0,
            lightmap: None,
            modulate_2x: true,
            sector: None,
            fade: None,
            tint: None,
            actor: None,
        });
        with_sprite.draws[1].material.passes[0].two_sided = true;
        let (faint, whole) = (16, 31);
        let mut first_plain = None;
        for (multisample, render_scale) in [(0, 1.0), (4, 1.0), (0, 1.5)] {
            let base = Enhancements { multisample, render_scale, ..Default::default() };
            if multisample != 0 && gpu.renderer.set_enhancements(&adapter, base).multisample != multisample {
                continue;
            }
            gpu.upload(&with_sprite, &mut White);
            gpu.renderer.set_enhancements(&adapter, base);
            let off = gpu.render(&camera, &noon()).unwrap();
            gpu.renderer.set_enhancements(&adapter, Enhancements { soft_particles: true, ..base });
            let on = gpu.render(&camera, &noon()).unwrap();
            gpu.upload(&quad([0.2, 0.2, 0.2, 1.0]), &mut White);
            let plain = gpu.render(&camera, &noon()).unwrap();
            if first_plain.is_none() {
                first_plain = Some(plain.clone());
            }
            // At the contact line the sprite is there without the option and much fainter with it.
            for channel in 0..3 {
                let (plain_c, off_c, on_c) = (f32::from(pixel(&plain, 32, faint)[channel]), f32::from(pixel(&off, 32, faint)[channel]), f32::from(pixel(&on, 32, faint)[channel]));
                assert!(off_c > plain_c, "multisample {multisample} scale {render_scale}: the sprite misses the contact line ({off_c} over {plain_c})");
                assert!(on_c < off_c - 20.0 && on_c > plain_c, "multisample {multisample} scale {render_scale}: the fade missed the contact line ({on_c} between {plain_c} and {off_c})");
                assert!((on_c - plain_c).abs() < (off_c - plain_c).abs(), "multisample {multisample} scale {render_scale}: the faded pixel is not closer to the plain one");
            }
            // Past the fade the sprite is whole: bit-identical to the render without the option.
            assert_eq!(pixel(&on, 32, whole), pixel(&off, 32, whole), "multisample {multisample} scale {render_scale}");
            // A pixel without sprite is untouched by the option.
            assert_eq!(pixel(&on, 32, 45), pixel(&off, 32, 45), "multisample {multisample} scale {render_scale}");
        }
        // And with the option off again the frame is the plain one it started as.
        gpu.upload(&quad([0.2, 0.2, 0.2, 1.0]), &mut White);
        gpu.renderer.set_enhancements(&adapter, Default::default());
        assert_eq!(gpu.render(&camera, &noon()).unwrap(), first_plain.unwrap());
    }

    #[test]
    fn supersampling_and_fxaa_soften_the_edge_of_a_quad() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        // Rotated so its edges cross the pixel grid at an angle.
        let mut scene = quad([1.0; 4]);
        for vertex in &mut scene.draws[0].vertices {
            let [x, _, z] = vertex.position;
            vertex.position = [x * 0.8 - z * 0.6, 0.0, x * 0.6 + z * 0.8];
        }
        gpu.upload(&scene, &mut White);
        let shades = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect::<std::collections::HashSet<_>>().len();
        let default = Enhancements::default();
        assert_eq!(shades(&gpu.render(&camera(), &noon()).unwrap()), 2);
        for case in [Enhancements { fxaa: true, ..default }, Enhancements { render_scale: 2.0, ..default }, Enhancements { multisample: 4, fxaa: true, ..default }] {
            gpu.renderer.set_enhancements(&adapter, case);
            assert!(shades(&gpu.render(&camera(), &noon()).unwrap()) > 2, "{case:?}");
        }
    }

    #[test]
    fn sharpening_raises_contrast_on_an_antialiased_edge_and_leaves_flat_areas_alone() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let default = Enhancements::default();
        if gpu.renderer.set_enhancements(&adapter, Enhancements { multisample: 4, ..default }).multisample != 4 {
            return;
        }
        let render_at = |gpu: &mut Headless, sharpen: f32| {
            gpu.renderer.set_enhancements(&adapter, Enhancements { multisample: 4, sharpen, ..default });
            gpu.render(&camera(), &noon()).unwrap()
        };
        // Total variation of the row with the most adjacent change, one unsigned byte per channel component.
        let row_contrast = |rgba: &[u8]| {
            rgba.as_chunks::<4>().0.chunks(64)
                .map(|row| row.windows(2).map(|pair| u32::from(pair[0][0].abs_diff(pair[1][0]))).sum::<u32>())
                .max().unwrap()
        };
        // The pass only works on neighbourhoods that stay away from 0 and 1, so the edge sits between two mid-tone
        // quads and crosses the pixel grid at an angle, resolved by multisampling.
        let mut edges = quad([0.2, 0.2, 0.2, 1.0]);
        let mut on_top = flat(quad_vertices([0.6, 0.6, 0.6, 1.0], [0.0, 0.0]), 0);
        for vertex in &mut on_top.vertices {
            let [x, _, z] = vertex.position;
            vertex.position = [x * 0.8 - z * 0.6, 0.0, x * 0.6 + z * 0.8];
        }
        edges.draws.push(on_top);
        gpu.upload(&edges, &mut White);
        let sharpened = row_contrast(&render_at(&mut gpu, 1.0));
        let plain = row_contrast(&render_at(&mut gpu, 0.0));
        assert!(sharpened > plain, "sharpened {sharpened} == plain {plain}");
        // Every texel of a fully flat frame keeps its value at the strongest sharpening.
        let mut flat_scene = quad([0.4, 0.4, 0.4, 1.0]);
        for vertex in &mut flat_scene.draws[0].vertices {
            let [x, _, z] = vertex.position;
            vertex.position = [x * 8.0, 0.0, z * 8.0];
        }
        gpu.upload(&flat_scene, &mut White);
        assert_eq!(render_at(&mut gpu, 1.0), render_at(&mut gpu, 0.0));
    }

    #[test]
    fn alpha_to_coverage_keeps_a_cutout_solid_inside_and_empty_outside() {
        use crate::video::Enhancements;
        struct HalfCut;
        impl TextureSource for HalfCut {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                let rgba = (0..64 * 64).flat_map(|index| [255, 255, 255, if index % 64 < 32 { 255 } else { 0 }]).collect();
                Arc::new(TextureData { width: 64, height: 64, format: TextureFormatKind::Rgba8, mips: vec![rgba] })
            }
        }
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let pixel = |rgba: &[u8], x: usize| -> [u8; 4] { rgba[(32 * 64 + x) * 4..][..4].try_into().unwrap() };
        let mut scene = quad([1.0; 4]);
        let draw = &mut scene.draws[0];
        for (vertex, uv) in draw.vertices.iter_mut().zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]) {
            vertex.uv = uv;
        }
        draw.material = texture_material("cut");
        draw.material.passes[0].alpha_test = Some(127);
        gpu.upload(&scene, &mut HalfCut);
        let plain = gpu.render(&camera(), &noon()).unwrap();
        let (solid, empty) = if pixel(&plain, 24) == CLEAR_RGBA { (40, 24) } else { (24, 40) };
        assert_ne!(pixel(&plain, solid), CLEAR_RGBA);
        assert_eq!(pixel(&plain, empty), CLEAR_RGBA);
        let applied = gpu.renderer.set_enhancements(&adapter, Enhancements { multisample: 4, alpha_to_coverage: true, ..Default::default() });
        if applied.multisample != 4 {
            return;
        }
        let covered = gpu.render(&camera(), &noon()).unwrap();
        assert_eq!(pixel(&covered, solid), pixel(&plain, solid));
        assert_eq!(pixel(&covered, empty), CLEAR_RGBA);
    }

    #[test]
    fn a_clear_texel_of_an_alpha_tested_material_with_reference_zero_hides_nothing() {
        struct Faint(u8);
        impl TextureSource for Faint {
            fn texture(&mut self, path: &str) -> Arc<TextureData> {
                let alpha = if path == "faint" { self.0 } else { 255 };
                Arc::new(TextureData { width: 1, height: 1, format: TextureFormatKind::Rgba8, mips: vec![vec![255, 255, 255, alpha]] })
            }
        }
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let mut behind = flat(quad_vertices([1.0, 0.0, 0.0, 1.0], [0.0, 0.0]), 0);
        behind.pass = Pass::Layer(1);
        let mut front = flat(quad_vertices([1.0; 4], [0.0, 0.0]), 0);
        front.vertices.iter_mut().for_each(|vertex| vertex.position[1] = -50.0);
        front.material = alpha_material("faint");
        front.material.passes[0].z_write = true;
        front.material.passes[0].alpha_test = Some(0);
        front.pass = Pass::Layer(0);
        let mut render = |alpha: u8, draws: Vec<MeshDraw>| {
            gpu.upload(&Scene { zones: vec![unlit_zone()], draws, ..Default::default() }, &mut Faint(alpha));
            center_pixel(&gpu.render(&camera(), &noon()).unwrap()).to_vec()
        };
        let alone = render(0, vec![behind.clone()]);
        assert_ne!(alone, CLEAR_RGBA);
        assert_eq!(render(0, vec![front.clone(), behind.clone()]), alone);
        assert_ne!(render(1, vec![front, behind]), alone);
    }

    #[test]
    fn renders_a_vertex_colored_quad_over_the_clear_color() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        headless.upload(&quad([0.4, 0.4, 0.4, 1.0]), &mut Checker);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        assert_eq!(rgba.len(), 64 * 64 * 4);
        let center = center_pixel(&rgba);
        let corner = &rgba[..4];
        assert!(center[0] > corner[0], "{center:?} vs {corner:?}");
        assert_eq!(corner, CLEAR_RGBA);
    }

    #[test]
    fn terrain_layers_above_the_base_draw_over_the_coplanar_opaque_pass() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let cam = camera();

        let base = flat(quad_vertices([0.4, 0.4, 0.4, 1.0], [0.0, 0.0]), 0);
        let mut scene_a = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene_a.draws.push(base.clone());
        headless.upload(&scene_a, &mut Checker);
        let a = headless.render(&cam, &noon()).unwrap();

        let mut scene_b = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene_b.draws.push(base);
        scene_b.draws.push(MeshDraw {
            instances: Vec::new(), vertices: quad_vertices([1.0, 0.0, 0.0, 1.0], [0.06, 0.06]),
            indices: vec![0, 2, 1, 0, 3, 2],
            material: alpha_material(""),
            mask: Some("Nope.Missing".to_string()),
            kind: DrawKind::StaticMesh,
            sun_affect: false,
            pass: Pass::Layer(1),
            zone: 0,
            lightmap: None,
            modulate_2x: true,
            sector: None,
            fade: None,
            tint: None,
            actor: None,
        });
        headless.upload(&scene_b, &mut Checker);
        let b = headless.render(&cam, &noon()).unwrap();

        let pixel_a = center_pixel(&a);
        let pixel_b = center_pixel(&b);
        assert_ne!(pixel_a, pixel_b, "{pixel_a:?} == {pixel_b:?}");
        assert!(pixel_b[0] > pixel_b[1], "{pixel_b:?}");
    }

    #[test]
    fn masked_alpha_uses_the_alpha_maps_alpha_channel_to_cut_out() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let cam = camera();
        let color = [0.3, 0.3, 0.3, 1.0];
        let masked = |mask_uv: [f32; 2]| MeshDraw {
            instances: Vec::new(), vertices: quad_vertices(color, mask_uv),
            indices: vec![0, 2, 1, 0, 3, 2],
            material: alpha_material(""),
            mask: Some("Nope.Missing".to_string()),
            kind: DrawKind::StaticMesh,
            sun_affect: false,
            pass: Pass::Translucent,
            zone: 0,
            lightmap: None,
            modulate_2x: true,
            sector: None,
            fade: None,
            tint: None,
            actor: None,
        };

        let mut visible = Scene { zones: vec![unlit_zone()], ..Default::default() };
        visible.draws.push(masked([0.0625, 0.0625]));
        headless.upload(&visible, &mut Checker);
        let visible_rgba = headless.render(&cam, &noon()).unwrap();

        headless.upload(&quad(color), &mut Checker);
        let opaque_rgba = headless.render(&cam, &noon()).unwrap();

        let visible_center = center_pixel(&visible_rgba);
        let opaque_center = center_pixel(&opaque_rgba);
        for i in 0..3 {
            assert!((visible_center[i] as i32 - opaque_center[i] as i32).abs() <= 4, "{visible_center:?} vs {opaque_center:?}");
        }
        expect_rgb(opaque_center, [byte(0.6); 3], 3);

        let mut cut = Scene { zones: vec![unlit_zone()], ..Default::default() };
        cut.draws.push(masked([0.1875, 0.0625]));
        headless.upload(&cut, &mut Checker);
        let cut_rgba = headless.render(&cam, &noon()).unwrap();
        let cut_center = center_pixel(&cut_rgba);
        for i in 0..4 {
            assert!((cut_center[i] as i32 - CLEAR_RGBA[i] as i32).abs() <= 25, "{cut_center:?}");
        }
    }

    #[test]
    fn textures_sample_half_a_mip_sharper_as_the_clients_default_mip_bias() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let v = |x: f32, z: f32, u: f32, w: f32| Vertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [u, w], mask_uv: [0.0; 2], color: [0.25, 0.25, 0.25, 1.0] };
        let vertices = vec![v(-100.0, -100.0, 0.0, 0.0), v(100.0, -100.0, 1.0, 0.0), v(100.0, 100.0, 1.0, 1.0), v(-100.0, 100.0, 0.0, 1.0)];
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.draws.push(draw_of(vertices, DrawKind::StaticMesh, false, "Synthetic.Mips", 0));
        headless.upload(&scene, &mut WhiteOverBlackMips);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let center = center_pixel(&rgba);
        let texels_per_pixel = 64.0f32 / 37.0;
        let white_share = 1.0 - texels_per_pixel.log2().clamp(0.0, 1.0);
        let unbiased = byte(white_share * 0.5);
        assert!(center[0] > unbiased + 30, "{center:?} vs {unbiased}");
    }

    // `sun_shadows`: one opaque static mesh standing between the sun and a sun-lit surface takes the surface's sun
    // term away under itself and leaves the rest of it alone. The blocker is a smaller copy of the receiver's wall
    // translated straight back towards the sun, so its shadow falls on exactly the footprint it spans, and it
    // stands past the camera's eye, so the frame still shows the receiver.
    fn rgba_rgb(rgba: &[u8], x: usize, y: usize) -> [u8; 3] {
        let start = (y * 64 + x) * 4;
        rgba[start..start + 3].try_into().unwrap()
    }

    fn blocker_between_the_sun(height: f32, fraction: f32) -> impl Fn(&Environment) -> MeshDraw {
        move |env: &Environment| {
            let toward = sun_toward(env);
            let mut blocker = draw_of(quad_vertices_facing([0.0; 4], [0.0; 2], toward), DrawKind::StaticMesh, true, "", 0);
            for vertex in &mut blocker.vertices {
                let [x, _, z] = vertex.position;
                vertex.position = (Vec3::new(x * fraction, 0.0, z * fraction) - env.sun_dir * height).to_array();
            }
            blocker
        }
    }

    #[test]
    fn a_blocker_between_the_sun_and_a_static_mesh_takes_the_sun_term_away_under_it() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([0.0; 4], [0.0; 2]), DrawKind::StaticMesh, true, "", 0));
        scene.draws.push(blocker_between_the_sun(500.0, 0.6)(&env));
        gpu.upload(&scene, &mut Checker);
        let baseline = gpu.render(&camera(), &env).unwrap();
        gpu.renderer_mut().set_enhancements(&adapter, Enhancements { sun_shadows: true, ..Default::default() });
        let shadowed = gpu.render(&camera(), &env).unwrap();
        let mut no_sun = env;
        no_sun.sun_brightness = 0.0;
        let without_sun = gpu.render(&camera(), &no_sun).unwrap();
        // The middle of the wall sits inside the blocker's footprint: the sun term is gone there, back to what the
        // surface shows on a sunless day; the wall beside it keeps the lit value the option-off frame had.
        let covered = rgba_rgb(&shadowed, 32, 32);
        let uncovered = rgba_rgb(&shadowed, 48, 32);
        let sunless = rgba_rgb(&without_sun, 32, 32);
        let plain = rgba_rgb(&baseline, 48, 32);
        let lit = rgba_rgb(&baseline, 32, 32);
        for channel in 0..3 {
            // A full shadow takes `STRENGTH` of the way from the lit value to the sunless one.
            let expected = f32::from(lit[channel]) - crate::sun_shadow::STRENGTH * (f32::from(lit[channel]) - f32::from(sunless[channel]));
            assert!((f32::from(covered[channel]) - expected).abs() <= 3.0, "covered {covered:?} vs lit {lit:?} and sunless {sunless:?}");
            assert!(lit[channel] > sunless[channel] && covered[channel] < lit[channel], "no sun term to shadow: lit {lit:?} sunless {sunless:?}");
            assert!((uncovered[channel] as i32 - plain[channel] as i32).abs() <= 1, "uncovered {uncovered:?} vs baseline {plain:?}");
        }
        gpu.renderer_mut().set_enhancements(&adapter, Enhancements::default());
        assert_eq!(gpu.render(&camera(), &env).unwrap(), baseline);
    }

    #[test]
    fn the_sun_shadow_of_a_moved_mesh_falls_where_the_mesh_stands() {
        use crate::video::Enhancements;
        use ue2_level::Placement;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([0.0; 4], [0.0; 2]), DrawKind::StaticMesh, true, "", 0));
        gpu.renderer_mut().add_tile("20_18", &scene, &mut Checker);
        gpu.renderer_mut().set_enhancements(&adapter, Enhancements { sun_shadows: true, ..Default::default() });
        // The blocker in the way of the sun, once built there and once built aside and moved in.
        let blocker = blocker_between_the_sun(500.0, 0.6)(&env);
        let aside = Vec3::new(3000.0, 0.0, 0.0);
        let mut away = blocker.clone();
        for vertex in &mut away.vertices {
            vertex.position = (Vec3::from(vertex.position) + aside).to_array();
        }
        let place = |location: Vec3| Placement { location: location.to_array(), rotation: [0; 3] };
        let bare = gpu.render(&camera(), &env).unwrap();
        assert!(gpu.renderer_mut().add_moving_spawned(1, "20_18", &[blocker], &mut Checker));
        let expected = gpu.render(&camera(), &env).unwrap();
        gpu.renderer_mut().remove_spawned(1);
        assert!(gpu.renderer_mut().add_moving_spawned(1, "20_18", &[away], &mut Checker));
        assert_eq!(gpu.render(&camera(), &env).unwrap(), bare);
        assert!(gpu.renderer_mut().move_spawned(1, place(aside), place(Vec3::ZERO)));
        let moved = gpu.render(&camera(), &env).unwrap();
        assert_ne!(rgba_rgb(&expected, 32, 32), rgba_rgb(&bare, 32, 32), "a shadow is there at all");
        assert_eq!(rgba_rgb(&moved, 32, 32), rgba_rgb(&expected, 32, 32));
        assert_eq!(rgba_rgb(&moved, 48, 32), rgba_rgb(&expected, 48, 32));
    }

    // The sun's shadow pass and the lens flare's pass both take their camera uniform from the pooled group-0 slots
    // with the flags `(no scene depth, no shadow map)`. The pool is rewound to its first slot before the sun's pass,
    // so the flare, later in the same frame, must land on a different one: were the rewind to run after the sun's
    // pass instead, the flare would be given the very buffer the sun's pass already bound and its write would
    // replace the sun's camera for the whole submission, leaving the shadow map of that frame empty.
    #[test]
    fn the_lens_flare_camera_request_does_not_replace_the_sun_shadow_pass_camera() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let env = noon();
        let sky_location = [100_000.0, 0.0, 0.0];
        let mut scene = Scene { zones: vec![ZoneLighting::default(), ZoneLighting { is_sky: true, sky_location, ..ZoneLighting::default() }], ..Default::default() };
        scene.draws.push(draw_of(quad_vertices([0.0; 4], [0.0; 2]), DrawKind::StaticMesh, true, "", 0));
        scene.draws.push(blocker_between_the_sun(500.0, 0.6)(&env));
        // The noon sun sits behind this camera (`sun_body` points into -y), so the sun body borrows a negative
        // radius to put its sprite in front of it: only `sun_pixel`'s yes matters, to fire the flare's request. A
        // scale of 0 makes every flare quad degenerate, so the flare's own pixels cannot touch the frame.
        let material = killer_assets::scene::sky::body_material("Sun");
        scene.sky_bodies.push(killer_assets::scene::sky::SkyBodyDraw { kind: killer_assets::scene::sky::BodyKind::Sun, env_type: 0, origin: sky_location, radius: -350.0, half_width_per_scale: 128.0, material, zone: 1 });
        scene.flares.push(killer_assets::scene::sky::Flare { texture: String::new(), offset: 0.0, scale: 0.0 });
        gpu.upload(&scene, &mut White);
        // The flare may ask for its camera only on the frame under test: an earlier request would park a pooled
        // slot of its flags that the flare then keeps reusing, out of the sun's reach.
        gpu.renderer_mut().set_lens_flare_clear(false);
        let baseline = gpu.render(&camera(), &env).unwrap();
        gpu.set_enhancements(Enhancements { sun_shadows: true, ..Default::default() });
        // Two frames with the sun's pass but without the flare steady the pool: the sun's slot settles on the first
        // pooled group of its flags.
        gpu.render(&camera(), &env).unwrap();
        gpu.render(&camera(), &env).unwrap();
        gpu.renderer_mut().set_lens_flare_clear(true);
        let flared = gpu.render(&camera(), &env).unwrap();
        gpu.renderer_mut().set_lens_flare_clear(false);
        let shadowed = gpu.render(&camera(), &env).unwrap();
        // The frame with the flare's camera request must be pixel-identical to the same frame without it.
        assert_eq!(flared, shadowed);
        let mut no_sun = env;
        no_sun.sun_brightness = 0.0;
        let without_sun = gpu.render(&camera(), &no_sun).unwrap();
        gpu.set_enhancements(Enhancements::default());
        let plain = gpu.render(&camera(), &env).unwrap();
        let covered = rgba_rgb(&shadowed, 32, 32);
        let lit = rgba_rgb(&plain, 32, 32);
        let sunless = rgba_rgb(&without_sun, 32, 32);
        for channel in 0..3 {
            // A full shadow takes `STRENGTH` of the way from the lit value to the sunless one.
            let expected = f32::from(lit[channel]) - crate::sun_shadow::STRENGTH * (f32::from(lit[channel]) - f32::from(sunless[channel]));
            assert!((f32::from(covered[channel]) - expected).abs() <= 3.0, "covered {covered:?} vs lit {lit:?} and sunless {sunless:?}");
            assert!(lit[channel] > sunless[channel] && covered[channel] < lit[channel], "no sun term to shadow: lit {lit:?} sunless {sunless:?}");
        }
        assert_eq!(plain, baseline);
    }

    #[test]
    fn the_lightmapped_kinds_catch_no_second_shadow_from_the_map() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        for kind in [DrawKind::Bsp, DrawKind::Terrain] {
            let mut scene = Scene::default();
            scene.draws.push(draw_of(quad_vertices([0.5; 4], [0.0; 2]), kind, true, "Synthetic.Gray", 0));
            scene.draws.push(blocker_between_the_sun(500.0, 0.6)(&noon()));
            gpu.upload(&scene, &mut Gray);
            gpu.renderer_mut().set_enhancements(&adapter, Enhancements { sun_shadows: true, ..Default::default() });
            let shadowed = gpu.render(&camera(), &noon()).unwrap();
            gpu.renderer_mut().set_enhancements(&adapter, Enhancements::default());
            let plain = gpu.render(&camera(), &noon()).unwrap();
            assert_eq!(shadowed, plain, "{kind:?}");
        }
    }

    fn sun_walk_mesh() -> CharacterMesh {
        let vertex = |x: f32, z: f32, bone: u16| ue2_assets::SkinVertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0], bones: [bone, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0] };
        let quad = |x0: f32, x1: f32, bone: u16| vec![vertex(x0, -50.0, bone), vertex(x1, -50.0, bone), vertex(x1, 50.0, bone), vertex(x0, 50.0, bone)];
        let mut vertices = quad(-40.0, -10.0, 0);
        vertices.extend(quad(80.0, 110.0, 1));
        CharacterMesh {
            bones: vec![ue2_assets::Bone { name: "Bip01".into(), parent: 0, rotation: [0.0, 0.0, 0.0, 1.0], position: [0.0; 3] }, ue2_assets::Bone { name: "Bip01_Spine".into(), parent: 0, rotation: [0.0, 0.0, 0.0, 1.0], position: [0.0; 3] }],
            vertices,
            indices: vec![0, 2, 1, 0, 3, 2, 4, 6, 5, 4, 7, 6],
            sections: vec![CharacterSection { first_index: 0, index_count: 12, material: texture_material(""), pass: Pass::Opaque }],
            bind: vec![Mat4::IDENTITY; 2],
            inverse_bind: vec![Mat4::IDENTITY; 2],
            ..CharacterMesh::empty()
        }
    }

    fn sun_walk_instance(id: crate::skinned::CharacterId) -> crate::skinned::CharacterInstance {
        crate::skinned::CharacterInstance {
            overlay: [0.0; 4],
            actor_id: 1,
            actor_position: Vec3::ZERO,
            collision_height: 22.0,
            shadow_caster: false,
            light_sphere: [0.0, 0.0, 0.0, 100.0],
            mesh: id,
            world: Mat4::IDENTITY,
            palette: vec![Mat4::IDENTITY; 2].into(),
            zone: 0,
            lights: Vec::new(),
            pawn_lights: Vec::new(),
            ambient: [0; 3],
            sun_affect: true,
        }
    }

    #[test]
    fn a_blocker_between_the_sun_and_a_character_takes_the_sun_term_away_under_it() {
        use crate::video::Enhancements;
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let env = noon();
        let id = gpu.renderer_mut().upload_character(&sun_walk_mesh(), &mut White);
        let mut scene = Scene::default();
        // A wide blocker whose footprint covers the left sheet of the character (world x -40..-10, screen columns
        // 34..39) but not the right one (world x 80..110, columns 12..17).
        scene.draws.push(blocker_between_the_sun(500.0, 0.6)(&env));
        gpu.upload(&scene, &mut White);
        gpu.renderer_mut().set_instances(&[sun_walk_instance(id)]);
        let baseline = gpu.render(&camera(), &env).unwrap();
        gpu.renderer_mut().set_enhancements(&adapter, Enhancements { sun_shadows: true, ..Default::default() });
        let shadowed = gpu.render(&camera(), &env).unwrap();
        let mut no_sun = env;
        no_sun.sun_brightness = 0.0;
        let without_sun = gpu.render(&camera(), &no_sun).unwrap();
        let covered = rgba_rgb(&shadowed, 36, 32);
        let uncovered = rgba_rgb(&shadowed, 14, 32);
        let sunless = rgba_rgb(&without_sun, 36, 32);
        let plain = rgba_rgb(&baseline, 14, 32);
        let lit = rgba_rgb(&baseline, 36, 32);
        for channel in 0..3 {
            // The sun-lit character saturates the output, so the shadow's exact share cannot be read back here (the
            // static-mesh test does that): the covered part is darker than lit and, the shadow being partial, not as
            // dark as on a sunless day.
            assert!(sunless[channel] < covered[channel] && covered[channel] < lit[channel], "covered {covered:?} vs lit {lit:?} and sunless {sunless:?}");
            assert!((i32::from(uncovered[channel]) - i32::from(plain[channel])).abs() <= 1, "uncovered {uncovered:?} vs baseline {plain:?}");
        }
        // The right sheet keeps its full sun; only the pixel columns its quads fill are non-clear.
        for x in 12..17 {
            assert_ne!(rgba_rgb(&shadowed, x, 32), [0; 3], "the sheet out of the shadow is lit");
        }
        gpu.renderer_mut().set_enhancements(&adapter, Enhancements::default());
        assert_eq!(gpu.render(&camera(), &env).unwrap(), baseline);
    }

    #[test]
    fn static_mesh_facing_the_noon_sun_gets_half_ambient_plus_half_sun() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices_facing([0.0, 0.0, 0.0, 1.0], [0.0; 2], sun_toward(&env)), DrawKind::StaticMesh, true, "", 0));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &env).unwrap();
        let sun = scaled(env.sun_color, env.sun_brightness * 0.5 * 0.875);
        let d = sum(scaled(env.static_mesh_ambient, 0.5), sun);
        expect_rgb(center_pixel(&rgba), pixel_of(1.0, d), 3);
        assert_eq!(pixel_of(1.0, d), [235, 235, 235]);
    }

    #[test]
    fn static_mesh_facing_away_from_the_sun_shows_the_table_ambient() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices_facing([0.0, 0.0, 0.0, 1.0], [0.0; 2], env.sun_dir.to_array()), DrawKind::StaticMesh, true, "", 0));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &env).unwrap();
        expect_rgb(center_pixel(&rgba), [120, 120, 120], 3);
    }

    #[test]
    fn static_mesh_outside_a_sun_zone_keeps_only_its_color_stream() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.zones.push(unlit_zone());
        scene.draws.push(draw_of(quad_vertices_facing([0.25, 0.25, 0.25, 1.0], [0.0; 2], sun_toward(&env)), DrawKind::StaticMesh, false, "", 0));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &env).unwrap();
        expect_rgb(center_pixel(&rgba), [128, 128, 128], 3);
    }

    #[test]
    fn static_mesh_with_its_own_sun_affect_in_a_zone_without_sun_gets_the_ambient_alone() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.zones.push(unlit_zone());
        scene.draws.push(draw_of(quad_vertices_facing([0.0, 0.0, 0.0, 1.0], [0.0; 2], sun_toward(&env)), DrawKind::StaticMesh, true, "", 0));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &env).unwrap();
        expect_rgb(center_pixel(&rgba), [120, 120, 120], 3);
    }

    #[test]
    fn static_mesh_without_its_own_sun_affect_in_a_sun_zone_gets_the_sun_alone() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.zones.push(ZoneLighting::default());
        scene.draws.push(draw_of(quad_vertices_facing([0.0, 0.0, 0.0, 1.0], [0.0; 2], sun_toward(&env)), DrawKind::StaticMesh, false, "", 0));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &env).unwrap();
        let sun = scaled(env.sun_color, env.sun_brightness * 0.5 * 0.875);
        expect_rgb(center_pixel(&rgba), pixel_of(1.0, sun), 3);
    }

    #[test]
    fn static_mesh_render_1063d6a3_halves_ambient_bytes_and_animates_glow() {
        use killer_assets::scene::actor_lighting::Ambient;
        let mut headless = Headless::new(64, 64).unwrap();
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        let mut draw = draw_of(quad_vertices([0.0, 0.0, 0.0, 1.0], [0.0; 2]), DrawKind::StaticMesh, false, "", 0);
        draw.actor = Some(ActorCull { id: 1, ambient: Ambient { vector: [0.0; 3], glow: 71 }, xy: [0.0; 2], range: f32::INFINITY, ignored_range: true, time_reactor: None, lod: None, sway: None });
        scene.draws.push(draw);
        headless.upload(&scene, &mut White);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        assert_eq!(&center_pixel(&rgba)[..3], [70; 3]);
        scene.draws[0].actor.as_mut().unwrap().ambient.glow = 255;
        headless.upload(&scene, &mut White);
        for (time, expected) in [(0.0, 62), (std::f32::consts::FRAC_PI_2 / 8.0, 114), (3.0 * std::f32::consts::FRAC_PI_2 / 8.0, 12)] {
            headless.renderer_mut().set_time(time);
            let rgba = headless.render(&camera(), &noon()).unwrap();
            assert_eq!(&center_pixel(&rgba)[..3], [expected; 3]);
        }
    }

    #[test]
    fn actor_facing_the_noon_sun_gets_half_ambient_plus_full_sun() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices_facing([0.0, 0.0, 0.0, 1.0], [0.0; 2], sun_toward(&env)), DrawKind::Actor, true, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let rgba = headless.render(&camera(), &env).unwrap();
        let sun = scaled(env.sun_color, env.sun_brightness * 0.875);
        let d = sum(scaled(env.actor_ambient, 0.5), sun);
        let expected = pixel_of(GRAY as f32 / 255.0, d);
        expect_rgb(center_pixel(&rgba), expected, 3);
        assert!(expected[0] > GRAY && expected[0] < 255, "{expected:?}");
    }

    #[test]
    fn bsp_without_sun_affect_and_half_lightmap_leaves_the_texture_unchanged() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([1.0; 4], [0.0; 2]), DrawKind::Bsp, false, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        expect_rgb(center_pixel(&rgba), [GRAY; 3], 2);
    }

    fn lightmap_slices(values: &[u8]) -> Vec<Vec<Vec<u8>>> {
        values.iter().map(|&value| vec![[value, value, value, 255].repeat(4), [value, value, value, 255].to_vec()]).collect()
    }

    #[test]
    fn bsp_lightmap_slice_of_the_hour_multiplies_the_texture_twice() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.lightmaps.push(killer_assets::scene::LightmapGroup { width: 2, height: 2, format: TextureFormatKind::Rgba8, slices: lightmap_slices(&[64, 128, 255, 32, 32, 32, 32, 32]) });
        let mut draw = draw_of(quad_vertices([1.0; 4], [0.5; 2]), DrawKind::Bsp, false, "Synthetic.Gray", 0);
        draw.lightmap = Some(0);
        scene.draws.push(draw);
        headless.upload(&scene, &mut Gray);
        let mut env = noon();
        env.hour = 0.0;
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [byte(GRAY as f32 / 255.0 * 2.0 * 64.0 / 255.0); 3], 2);
        env.hour = 2.99;
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [byte(GRAY as f32 / 255.0 * 2.0 * 64.0 / 255.0); 3], 2);
        env.hour = 3.0;
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [byte(GRAY as f32 / 255.0 * 2.0 * 128.0 / 255.0); 3], 2);
        env.hour = 6.5;
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [255; 3], 0);
        let mut half = scene.clone();
        half.draws[0].modulate_2x = false;
        headless.upload(&half, &mut Gray);
        env.hour = 3.0;
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [byte(GRAY as f32 / 255.0 * 128.0 / 255.0); 3], 2);
        let mut unlit = scene.clone();
        for pass in &mut unlit.draws[0].material.passes {
            pass.lit = false;
        }
        headless.upload(&unlit, &mut Gray);
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [GRAY; 3], 1);
    }

    #[test]
    fn regenerated_lightmap_group_replaces_the_texture_the_bsp_draws_sample() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.lightmaps.push(killer_assets::scene::LightmapGroup { width: 2, height: 2, format: TextureFormatKind::Rgba8, slices: lightmap_slices(&[64, 128, 255, 32, 32, 32, 32, 32]) });
        let mut draw = draw_of(quad_vertices([1.0; 4], [0.5; 2]), DrawKind::Bsp, false, "Synthetic.Gray", 0);
        draw.lightmap = Some(0);
        scene.draws.push(draw);
        headless.upload(&scene, &mut Gray);
        let mut env = noon();
        env.hour = 0.0;
        let frame = headless.render(&camera(), &env).unwrap();
        let before = center_pixel(&frame);
        expect_rgb(before, [byte(GRAY as f32 / 255.0 * 2.0 * 64.0 / 255.0); 3], 2);
        let regenerated = killer_assets::scene::LightmapGroup { width: 2, height: 2, format: TextureFormatKind::Rgba8, slices: lightmap_slices(&[200, 128, 255, 32, 32, 32, 32, 32]) };
        headless.renderer_mut().replace_lightmap_group("", 0, &regenerated);
        let frame = headless.render(&camera(), &env).unwrap();
        let after = center_pixel(&frame);
        expect_rgb(after, [byte(GRAY as f32 / 255.0 * 2.0 * 200.0 / 255.0); 3], 2);
        assert_ne!(before, after);
    }

    #[test]
    fn unlit_static_mesh_shows_the_texture_without_ambient_sun_or_the_double_modulation() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene { zones: vec![unlit_zone()], ..Default::default() };
        scene.draws.push(draw_of(quad_vertices([0.25; 4], [0.0; 2]), DrawKind::StaticMesh, true, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let rgba = headless.render(&camera(), &env).unwrap();
        let lit = center_pixel(&rgba);
        assert_ne!(lit[..3], [GRAY; 3]);
        scene.draws[0].modulate_2x = false;
        headless.upload(&scene, &mut Gray);
        expect_rgb(center_pixel(&headless.render(&camera(), &env).unwrap()), [GRAY; 3], 1);
    }

    #[test]
    fn a_viewport_target_receives_the_world_without_the_overlay_and_feeds_a_ui_quad() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([1.0; 4], [0.0; 2]), DrawKind::Bsp, true, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let direct = headless.render(&camera(), &env).unwrap();
        let expected = center_pixel(&direct).to_vec();
        assert_ne!(expected[..3], CLEAR_RGBA[..3]);
        let mut overlay = killer_ui::draw::DrawList::default();
        overlay.draw_texture(0, 0, 64, 64, 0, 0, 1, 1, "Synthetic.Gray", 1.0);
        headless.renderer_mut().set_ui(&overlay, &mut Gray);
        let renderer = headless.renderer_mut();
        let mut target = renderer.viewport_target((32, 32));
        assert!(renderer.render_viewport(&mut target, &camera(), &env));
        renderer.set_ui(&killer_ui::draw::DrawList::default(), &mut Gray);
        let device = renderer.device().clone();
        let queue = renderer.queue().clone();
        let readback = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 256 * 32, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.texture().as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: None } },
            wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| ());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = slice.get_mapped_range().unwrap();
        let inside = data[16 * 256 + 16 * 4..][..4].to_vec();
        drop(data);
        expect_rgb(&inside, [expected[0], expected[1], expected[2]], 4);
        let mut list = killer_ui::draw::DrawList::default();
        list.draw_texture(0, 0, 64, 64, 0, 0, 32, 32, "fishing:viewport", 1.0);
        renderer.set_ui_external_texture("fishing:viewport", target.view(), [32.0, 32.0]);
        renderer.set_ui(&list, &mut Gray);
        let away = Camera { eye: vec3(0.0, -300.0, 0.0), target: vec3(0.0, -600.0, 0.0), fov_x_deg: 60.0, near: 1.0, far: 5000.0 };
        let shown = headless.render(&away, &env).unwrap();
        expect_rgb(center_pixel(&shown), [expected[0], expected[1], expected[2]], 4);
        assert_eq!(shown[..4], CLEAR_RGBA);
    }

    #[test]
    fn bsp_with_sun_affect_is_tinted_by_twice_the_bsp_ambient() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([1.0; 4], [0.0; 2]), DrawKind::Bsp, true, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let rgba = headless.render(&camera(), &env).unwrap();
        let expected = env.bsp_ambient.map(|c| byte(GRAY as f32 / 255.0 * 2.0 * c));
        expect_rgb(center_pixel(&rgba), expected, 3);
    }

    #[test]
    fn terrain_adds_half_sun_by_intensity_and_half_ambient_to_the_vertex_color() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([0.0, 0.0, 0.0, 1.0], [0.0; 2]), DrawKind::Terrain, true, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let rgba = headless.render(&camera(), &env).unwrap();
        let sun = scaled(env.terrain_sun.0, env.terrain_sun.1 * 0.5);
        let d = sum(sun, scaled(env.terrain_ambient, 0.5));
        expect_rgb(center_pixel(&rgba), pixel_of(GRAY as f32 / 255.0, d), 3);
    }

    #[test]
    fn terrain_intensity_zero_leaves_only_the_ambient() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.draws.push(draw_of(quad_vertices([0.0, 0.0, 0.0, 0.0], [0.0; 2]), DrawKind::Terrain, true, "Synthetic.Gray", 0));
        headless.upload(&scene, &mut Gray);
        let rgba = headless.render(&camera(), &env).unwrap();
        let d = scaled(env.terrain_ambient, 0.5);
        expect_rgb(center_pixel(&rgba), pixel_of(GRAY as f32 / 255.0, d), 3);
        assert_eq!(center_pixel(&rgba)[3], 255);
    }

    fn intensity_slices(values: [u8; 8]) -> Vec<Vec<Vec<u8>>> {
        values.iter().map(|&value| vec![[value, value, value, 255].repeat(3 * 3)]).collect()
    }

    #[test]
    fn terrain_intensity_comes_from_the_two_slices_around_the_hour() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let env = noon();
        let mut scene = Scene::default();
        scene.lightmaps.push(killer_assets::scene::LightmapGroup { width: 3, height: 3, format: TextureFormatKind::Rgba8, slices: intensity_slices([0, 0, 0, 153, 131, 0, 0, 52]) });
        let mut draw = draw_of(quad_vertices([0.0, 0.0, 0.0, 1.0], [1.5 / 2.0; 2]), DrawKind::Terrain, true, "Synthetic.Gray", 0);
        draw.lightmap = Some(0);
        scene.draws.push(draw);
        headless.upload(&scene, &mut Gray);
        let expected = |intensity: f32, hour: f32| {
            let env = Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), hour);
            let sun = scaled(env.terrain_sun.0, env.terrain_sun.1 * 0.5 * intensity);
            pixel_of(GRAY as f32 / 255.0, sum(sun, scaled(env.terrain_ambient, 0.5)))
        };
        let render = |headless: &mut Headless, hour: f32| {
            let mut env = env;
            env.hour = hour;
            headless.render(&camera(), &env).unwrap()
        };
        expect_rgb(center_pixel(&render(&mut headless, 12.0)), expected(142.0 / 255.0, 12.0), 3);
        expect_rgb(center_pixel(&render(&mut headless, 10.5)), expected(153.0 / 255.0, 12.0), 3);
        expect_rgb(center_pixel(&render(&mut headless, 13.5)), expected(131.0 / 255.0, 12.0), 3);
        expect_rgb(center_pixel(&render(&mut headless, 23.0)), expected(43.0 / 255.0, 12.0), 3);
    }

    // The texture-relief tests (`Enhancements::normal_maps`). The quad spans 200 units across 37 or so screen
    // pixels, so `u` runs 0..1 horizontally and `Step`'s luminance step lands around the middle column.
    fn step_quad(kind: DrawKind) -> Scene {
        let v = |x: f32, z: f32, u: f32| Vertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [u, 0.0], mask_uv: [0.0; 2], color: [0.0, 0.0, 0.0, 1.0] };
        let mut scene = Scene::default();
        scene.draws.push(draw_of(vec![v(-100.0, -100.0, 0.0), v(100.0, -100.0, 1.0), v(100.0, 100.0, 1.0), v(-100.0, 100.0, 0.0)], kind, true, "Synthetic.Step", 0));
        scene
    }

    /// A morning hour: the sun stands to the side, so a horizontally-running luminance step answers first-order.
    fn morning() -> Environment {
        Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 8.0)
    }

    fn adapter() -> wgpu::Adapter {
        pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap()
    }

    fn set_relief(adapter: &wgpu::Adapter, headless: &mut Headless, on: bool) {
        use crate::video::Enhancements;
        let applied = headless.renderer_mut().set_enhancements(adapter, Enhancements { normal_maps: on, ..Default::default() });
        assert_eq!(applied.normal_maps, on);
    }

    fn row_pixel(rgba: &[u8], x: usize) -> [u8; 3] {
        rgba[(32 * 64 + x) * 4..][..3].try_into().unwrap()
    }

    #[test]
    fn a_uniform_texture_renders_the_same_with_the_relief_on_and_back_off() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let adapter = adapter();
        let env = noon();
        for kind in [DrawKind::StaticMesh, DrawKind::Actor, DrawKind::Bsp, DrawKind::Terrain] {
            let mut scene = Scene::default();
            scene.draws.push(draw_of(quad_vertices([0.0, 0.0, 0.0, 1.0], [0.0; 2]), kind, true, "Synthetic.Gray", 0));
            headless.upload(&scene, &mut Gray);
            let original = headless.render(&camera(), &env).unwrap();
            set_relief(&adapter, &mut headless, true);
            assert_eq!(headless.render(&camera(), &env).unwrap(), original, "{kind:?}");
            set_relief(&adapter, &mut headless, false);
            assert_eq!(headless.render(&camera(), &env).unwrap(), original, "{kind:?}");
        }
    }

    #[test]
    fn a_luminance_step_in_a_static_mesh_texture_shades_the_step_and_leaves_the_halves() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let adapter = adapter();
        let env = morning();
        headless.upload(&step_quad(DrawKind::StaticMesh), &mut Step);
        let base = headless.render(&camera(), &env).unwrap();
        set_relief(&adapter, &mut headless, true);
        let relief = headless.render(&camera(), &env).unwrap();
        // Well inside each half every height tap sees the same texels, so the screen-space height is flat and the
        // pixel keeps the plain lighting; at the step the gradient tilts the normal and the slanted sun answers.
        expect_rgb(&relief[(32 * 64 + 18) * 4..][..4], row_pixel(&base, 18), 1);
        expect_rgb(&relief[(32 * 64 + 46) * 4..][..4], row_pixel(&base, 46), 1);
        assert!(
            (28..=35).any(|x| row_pixel(&relief, x) != row_pixel(&base, x)),
            "the step does not answer to the relief: {}",
            (14..=50).map(|x| format!("{x}:{}->{}", row_pixel(&base, x)[0], row_pixel(&relief, x)[0])).collect::<Vec<_>>().join(" ")
        );
        set_relief(&adapter, &mut headless, false);
        assert_eq!(headless.render(&camera(), &env).unwrap(), base);
    }

    #[test]
    fn a_luminance_step_moves_the_baked_light_of_bsp_and_terrain_at_the_step_only() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let adapter = adapter();
        let env = morning();
        for kind in [DrawKind::Bsp, DrawKind::Terrain] {
            headless.upload(&step_quad(kind), &mut Step);
            let base = headless.render(&camera(), &env).unwrap();
            set_relief(&adapter, &mut headless, true);
            let relief = headless.render(&camera(), &env).unwrap();
            expect_rgb(&relief[(32 * 64 + 18) * 4..][..4], row_pixel(&base, 18), 1);
            expect_rgb(&relief[(32 * 64 + 46) * 4..][..4], row_pixel(&base, 46), 1);
            assert!(
                (28..=35).any(|x| row_pixel(&relief, x) != row_pixel(&base, x)),
                "the step does not answer at {kind:?}: {}",
                (14..=50).map(|x| format!("{x}:{}->{}", row_pixel(&base, x)[0], row_pixel(&relief, x)[0])).collect::<Vec<_>>().join(" ")
            );
            set_relief(&adapter, &mut headless, false);
            assert_eq!(headless.render(&camera(), &env).unwrap(), base, "{kind:?}");
        }
    }

    #[test]
    fn the_relief_of_a_magnified_texture_changes_gradually_across_a_texel_border() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let adapter = adapter();
        let env = morning();
        // A close look at the ground: the quad is 20 units across some 37 pixels and carries four texels, so each
        // texel covers about 9 pixels. Texel centres sit near the columns 18, 27, 37 and 46.
        let near = Camera { eye: vec3(0.0, -30.0, 0.0), ..camera() };
        let v = |x: f32, z: f32, u: f32| Vertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [u, 0.0], mask_uv: [0.0; 2], color: [0.0, 0.0, 0.0, 1.0] };
        for kind in [DrawKind::Terrain, DrawKind::Bsp] {
            let mut scene = Scene::default();
            scene.draws.push(draw_of(vec![v(-10.0, -10.0, 0.0), v(10.0, -10.0, 1.0), v(10.0, 10.0, 1.0), v(-10.0, 10.0, 0.0)], kind, true, "Synthetic.Curve", 0));
            headless.upload(&scene, &mut Curve);
            let base = headless.render(&near, &env).unwrap();
            set_relief(&adapter, &mut headless, true);
            let relief = headless.render(&near, &env).unwrap();
            set_relief(&adapter, &mut headless, false);
            // The factor the relief multiplies the baked light by, between the first and the third texel centre.
            let factor: Vec<f32> = (20..=36).map(|x| f32::from(row_pixel(&relief, x)[0]) / f32::from(row_pixel(&base, x)[0].max(1))).collect();
            let range = factor.iter().copied().fold(f32::MIN, f32::max) - factor.iter().copied().fold(f32::MAX, f32::min);
            let jump = factor.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max);
            let shown = || factor.iter().map(|value| format!("{value:.3}")).collect::<Vec<_>>().join(" ");
            assert!(range > 0.03, "the relief does not answer at {kind:?}: {}", shown());
            // Read one pixel apart, the slope of the stretched texture is one value inside a texel and another in
            // the next, and the border between them shows as a square; it has to move over the texel's width.
            assert!(jump < range * 0.4, "{kind:?}: a jump of {jump:.3} in a range of {range:.3}: {}", shown());
        }
    }

    fn textured_quad(uv_scale: f32) -> Scene {
        let v = |x: f32, z: f32, u: f32, w: f32| Vertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [u, w], mask_uv: [0.0, 0.0], color: [1.0; 4] };
        let mut scene = Scene::default();
        scene.draws.push(flat(vec![v(-100.0, -100.0, 0.0, 0.0), v(100.0, -100.0, uv_scale, 0.0), v(100.0, 100.0, uv_scale, uv_scale), v(-100.0, 100.0, 0.0, uv_scale)], 0));
        scene.draws[0].material = texture_material("Synthetic.Mip");
        scene
    }

    #[test]
    fn mip_chain_upload_renders() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let cam = camera();

        headless.upload(&textured_quad(1.0), &mut SyntheticMip);
        let near = headless.render(&cam, &noon()).unwrap();
        let near_center = center_pixel(&near);
        assert!(near_center[0] > 200, "{near_center:?}");

        headless.upload(&textured_quad(64.0), &mut SyntheticMip);
        let far = headless.render(&cam, &noon()).unwrap();
        let far_center = center_pixel(&far);
        assert!(far_center[0] < 60, "{far_center:?}");
    }

    fn facing_south(x0: f32, x1: f32, y: f32, color: [f32; 4]) -> Vec<Vertex> {
        let v = |x: f32, z: f32| Vertex { position: [x, y, z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0], mask_uv: [0.0; 2], color };
        vec![v(x0, -1000.0), v(x1, -1000.0), v(x1, 1000.0), v(x0, 1000.0)]
    }

    fn pixel(rgba: &[u8], x: usize, y: usize) -> &[u8] {
        &rgba[(y * 64 + x) * 4..][..4]
    }

    fn veil_viewer(dt: f32, veil: Option<crate::veil::Veil>) -> Viewer {
        Viewer { zone: 0, position: camera().eye, dt, veil }
    }

    fn viewer_in(zone: u8) -> Viewer {
        Viewer { zone, position: camera().eye, dt: 1.0, veil: None }
    }

    #[test]
    fn the_viewers_zone_fog_fades_to_its_color_between_start_and_end_in_view_depth() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone(), ZoneLighting { fog: Some(FogParams { color: [1.0, 0.0, 0.0], start: 100.0, end: 200.0, blend_time: 1.0 }), ..unlit_zone() }], ..Default::default() };
        scene.draws.push(flat(facing_south(0.0, 100.0, -250.0, [0.0, 1.0, 0.0, 1.0]), 0));
        scene.draws.push(flat(facing_south(-1000.0, 1000.0, 0.0, [0.0, 0.0, 1.0, 1.0]), 0));
        headless.upload(&scene, &mut Checker);
        headless.renderer.set_viewer(viewer_in(1));
        headless.render(&camera(), &noon()).unwrap();
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let near = pixel(&rgba, 16, 32);
        let far = pixel(&rgba, 48, 32);
        assert!(near[0] <= 2 && near[1] >= 253 && near[2] <= 2, "{near:?}");
        assert!(far[0] >= 253 && far[1] <= 2 && far[2] <= 2, "{far:?}");
        let fog = headless.renderer.fog().unwrap().clone();
        assert!(fog.enabled && fog.values.start == 100.0 && fog.values.end == 200.0);
        headless.renderer.set_viewer(viewer_in(0));
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let far = pixel(&rgba, 48, 32);
        assert!(far[0] <= 2 && far[1] <= 2 && far[2] >= 253, "{far:?}");
        assert!(!headless.renderer.fog().unwrap().enabled);
    }

    #[test]
    fn a_terrain_zone_viewer_takes_the_global_fog_and_the_hazering_color() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let terrain = ZoneLighting { terrain_zone: true, fog: Some(FogParams { color: [0.0; 3], start: 3000.0, end: 15000.0, blend_time: 1.0 }), ..unlit_zone() };
        let mut scene = Scene { zones: vec![unlit_zone(), terrain], global_fog: GlobalFog { start: 100.0, end: 200.0, speed: 1.0, level: 4 }, ..Default::default() };
        scene.draws.push(flat(facing_south(-1000.0, 1000.0, 0.0, [0.0, 0.0, 1.0, 1.0]), 0));
        headless.upload(&scene, &mut Checker);
        headless.renderer.set_viewer(viewer_in(1));
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let far = pixel(&rgba, 48, 32);
        expect_rgb(far, [188, 203, 224], 2);
        let fog = headless.renderer.fog().unwrap().clone();
        assert_eq!((fog.values.start, fog.values.end), (100.0, 200.0));
    }

    #[test]
    fn translucent_draws_fade_to_black_and_modulated_ones_to_gray_not_to_the_fog_color() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let fogged = ZoneLighting { fog: Some(FogParams { color: [1.0, 0.0, 0.0], start: 100.0, end: 200.0, blend_time: 1.0 }), ..unlit_zone() };
        let mut scene = Scene { zones: vec![unlit_zone(), fogged], ..Default::default() };
        let mut translucent = MeshDraw { material: blended("", BlendFactor::One, BlendFactor::InvSrcColor), pass: Pass::Translucent, ..flat(facing_south(-1000.0, 1000.0, 0.0, [1.0; 4]), 0) };
        translucent.material.passes[0].fog = l2_catalog::FogMode::Black;
        scene.draws.push(translucent);
        headless.upload(&scene, &mut Checker);
        headless.renderer.set_viewer(viewer_in(1));
        headless.render(&camera(), &noon()).unwrap();
        let far = pixel(&headless.render(&camera(), &noon()).unwrap(), 48, 32).to_vec();
        assert_eq!(&far[..3], &CLEAR_RGBA[..3], "{far:?}");
    }

    #[test]
    fn tiles_keep_their_own_zones_when_added_and_removed() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let sunlit = ZoneLighting::default();
        let mut plain = Scene { zones: vec![unlit_zone(), unlit_zone()], ..Default::default() };
        plain.draws.push(flat(facing_south(-1000.0, 1000.0, 0.0, [0.0, 0.0, 0.3, 1.0]), 1));
        let mut lit = Scene { zones: vec![unlit_zone(), sunlit], ..Default::default() };
        lit.draws.push(flat(facing_south(-1000.0, 1000.0, 0.0, [0.0, 0.0, 0.3, 1.0]), 1));
        headless.renderer.clear();
        headless.renderer.add_tile("a", &plain, &mut Checker);
        headless.renderer.add_tile("b", &lit, &mut Checker);
        assert_eq!(headless.renderer.tiles().collect::<Vec<_>>(), ["a", "b"]);
        headless.renderer.set_tile_visible("a", false);
        let lit_pixel = center_pixel(&headless.render(&camera(), &noon()).unwrap()).to_vec();
        headless.renderer.set_tile_visible("a", true);
        headless.renderer.set_tile_visible("b", false);
        let plain_pixel = center_pixel(&headless.render(&camera(), &noon()).unwrap()).to_vec();
        assert!(lit_pixel[0] > plain_pixel[0] + 20 && lit_pixel[2] > plain_pixel[2], "{lit_pixel:?} vs {plain_pixel:?}");
        headless.renderer.remove_tile("a");
        headless.renderer.set_tile_visible("b", true);
        assert_eq!(headless.renderer.tiles().collect::<Vec<_>>(), ["b"]);
        assert_eq!(center_pixel(&headless.render(&camera(), &noon()).unwrap()), &lit_pixel[..]);
        headless.renderer.remove_tile("b");
        assert_eq!(center_pixel(&headless.render(&camera(), &noon()).unwrap()), &CLEAR_RGBA[..]);
    }

    #[test]
    fn a_tile_uploaded_in_parts_is_not_drawn_before_the_last_one_and_then_looks_like_a_tile_added_at_once() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let color = [0.0, 0.0, 0.3, 1.0];
        let mut west = Scene { zones: vec![unlit_zone(), unlit_zone()], ..Default::default() };
        west.draws.push(flat(facing_south(-1000.0, 0.0, 0.0, color), 1));
        let zones = vec![ZoneLighting::default(), unlit_zone(), unlit_zone()];
        let mut east = Scene { zones, ..Default::default() };
        east.draws.push(flat(facing_south(0.0, 50.0, 0.0, color), 0));
        east.draws.push(flat(facing_south(50.0, 1000.0, 0.0, color), 2));
        headless.upload(&east, &mut Checker);
        let whole = headless.render(&camera(), &noon()).unwrap();

        headless.renderer.clear();
        headless.renderer.add_tile("west", &west, &mut Checker);
        let alone = headless.render(&camera(), &noon()).unwrap();
        headless.renderer.begin_tile("east", &east);
        assert!(!headless.renderer.continue_tile("east", &east, &mut Checker, || false));
        headless.renderer.set_tile_visible("east", true);
        assert!(headless.render(&camera(), &noon()).unwrap() == alone);
        headless.renderer.remove_tile("west");
        assert!(!headless.renderer.continue_tile("east", &east, &mut Checker, || false));
        assert!(headless.renderer.continue_tile("east", &east, &mut Checker, || true));
        assert!(headless.render(&camera(), &noon()).unwrap() == whole);

        headless.renderer.begin_tile("west", &west);
        headless.renderer.remove_tile("west");
        assert!(headless.renderer.continue_tile("west", &west, &mut Checker, || true));
        assert_eq!(headless.renderer.tiles().collect::<Vec<_>>(), ["east"]);
    }

    #[test]
    fn sky_zone_is_seen_from_the_sky_location_with_the_camera_rotation_only() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let sky_location = [100_000.0, 0.0, 0.0];
        let mut scene = Scene { zones: vec![ZoneLighting::default(), ZoneLighting { is_sky: true, sky_location, ..ZoneLighting::default() }], ..Default::default() };
        let v = |x: f32, z: f32| Vertex { position: [100_000.0 + x, 300.0, z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0], mask_uv: [0.0; 2], color: [1.0, 0.5, 0.0, 1.0] };
        scene.draws.push(flat(vec![v(-100.0, -100.0), v(100.0, -100.0), v(100.0, 100.0), v(-100.0, 100.0)], 1));
        headless.upload(&scene, &mut Checker);
        let here = headless.render(&camera(), &noon()).unwrap();
        let moved = Camera { eye: vec3(5000.0, 700.0, 100.0), target: vec3(5000.0, 1000.0, 100.0), ..camera() };
        let there = headless.render(&moved, &noon()).unwrap();
        assert_eq!(center_pixel(&here), center_pixel(&there));
        assert_ne!(center_pixel(&here), &CLEAR_RGBA[..]);
        assert_eq!(&here[..4], &CLEAR_RGBA[..]);
    }

    fn sky_box_material() -> Material {
        let mut material = texture_material("");
        material.stages.push(l2_catalog::Stage { source: l2_catalog::StageSource::Factor, uv: Vec::new(), coord_source: l2_catalog::CoordSource::Stream(0), color_op: l2_catalog::ColorOp::Modulate, alpha_op: l2_catalog::AlphaOp::Modulate, swapped: false });
        material.passes[0].stages = 0..2;
        material.passes[0].tfactor = Some([206, 150, 0, 255]);
        material.passes[0].lit = false;
        material.color_modifier = Some("L2_Skies.Shaders.SkybackgroundColor".into());
        material
    }

    #[test]
    fn the_sky_box_takes_the_hours_sky_box_color_instead_of_the_stored_one() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let sky_location = [100_000.0, 0.0, 0.0];
        let mut scene = Scene { zones: vec![unlit_zone(), ZoneLighting { is_sky: true, sky_location, ..ZoneLighting::default() }], ..Default::default() };
        let v = |x: f32, z: f32| Vertex { position: [100_000.0 + x, 300.0, z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0], mask_uv: [0.0; 2], color: [1.0; 4] };
        let vertices = vec![v(-100.0, -100.0), v(100.0, -100.0), v(100.0, 100.0), v(-100.0, 100.0)];
        let mut draw = MeshDraw { material: sky_box_material(), ..flat(vertices, 1) };
        draw.tint = Some(killer_assets::scene::sky::SkyTint::SkyBox);
        scene.draws.push(draw);
        headless.upload(&scene, &mut White);
        let env = noon();
        let rgba = headless.render(&camera(), &env).unwrap();
        expect_rgb(center_pixel(&rgba), [66, 124, 176], 2);
        let midnight = Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 0.0);
        let rgba = headless.render(&camera(), &midnight).unwrap();
        expect_rgb(center_pixel(&rgba), [40, 49, 70], 2);
    }

    #[test]
    fn the_sun_sprite_is_an_additive_quad_of_the_hours_scale_and_color() {
        let Ok(mut headless) = Headless::new(256, 256) else { return };
        let sky_location = [100_000.0, 0.0, 0.0];
        let mut scene = Scene { zones: vec![unlit_zone(), ZoneLighting { is_sky: true, sky_location, ..unlit_zone() }], ..Default::default() };
        let material = killer_assets::scene::sky::body_material("Sun");
        scene.sky_bodies.push(killer_assets::scene::sky::SkyBodyDraw { kind: killer_assets::scene::sky::BodyKind::Sun, env_type: 0, origin: sky_location, radius: 350.0, half_width_per_scale: 128.0, material, zone: 1 });
        headless.upload(&scene, &mut White);
        let env = noon();
        let sun_center = Vec3::from(sky_location) + env.sky.sun_body * 350.0;
        let cam = Camera { eye: Vec3::from(sky_location), target: sun_center, fov_x_deg: 60.0, near: 1.0, far: 5000.0 };
        let rgba = headless.render(&cam, &env).unwrap();
        let center = &rgba[(128 * 256 + 128) * 4..][..3];
        let added = |i: usize| (CLEAR_RGBA[i] as i32 + [255, 219, 151][i]).min(255) as u8;
        expect_rgb(center, [added(0), added(1), added(2)], 3);
        let lit = |x: usize| rgba[(128 * 256 + x) * 4] > 100;
        let width = (0..256).filter(|&x| lit(x)).count() as f32;
        let expected = 2.0 * (128.0 * env.sky.sun_scale / 350.0) * (128.0 / 30f32.to_radians().tan());
        assert!((width - expected).abs() <= 4.0, "{width} vs {expected}");
        let small_hours = Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 3.0);
        let rgba = headless.render(&cam, &small_hours).unwrap();
        assert_eq!(&rgba[(128 * 256 + 128) * 4..][..3], &CLEAR_RGBA[..3]);
    }

    #[test]
    fn world_draws_cover_the_sky() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut scene = Scene { zones: vec![unlit_zone(), ZoneLighting { is_sky: true, sky_location: [100_000.0, 0.0, 0.0], ..ZoneLighting::default() }], ..Default::default() };
        let v = |x: f32, z: f32| Vertex { position: [100_000.0 + x, 10.0, z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0], mask_uv: [0.0; 2], color: [1.0, 0.5, 0.0, 1.0] };
        scene.draws.push(flat(vec![v(-100.0, -100.0), v(100.0, -100.0), v(100.0, 100.0), v(-100.0, 100.0)], 1));
        scene.draws.push(flat(facing_south(-1000.0, 1000.0, 0.0, [0.0, 0.0, 1.0, 1.0]), 0));
        headless.upload(&scene, &mut Checker);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let c = center_pixel(&rgba);
        assert!(c[0] <= 2 && c[1] <= 2 && c[2] >= 253, "{c:?}");
    }

    /// The frame with each scene target: plain, multisampled, glow, HDR and glow with HDR.
    fn frames_by_target(gpu: &mut Headless, camera: &Camera) -> Vec<(&'static str, Vec<u8>)> {
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        let samples = crate::video::multisample_capability(&adapter, gpu.renderer.device());
        let settings = |preset: &str| PostProcessSettings::read(1, false, &killer_ui::ini::parse_ini(preset));
        let targets = [
            ("plain", 0, ""),
            ("multisample", 2, ""),
            ("glow", 0, "[S1]\nGlow=true\n"),
            ("hdr", 0, "[S1]\nHdr=true\n"),
            ("both", 0, "[S1]\nGlow=true\nHdr=true\n"),
        ];
        let mut frames = Vec::new();
        for (name, aa, preset) in targets.into_iter().filter(|target| target.1 <= samples) {
            gpu.renderer.set_postprocess(settings("")).unwrap();
            gpu.renderer.set_antialiasing(&adapter, aa).unwrap();
            gpu.renderer.set_postprocess(settings(preset)).unwrap();
            frames.push((name, gpu.render(camera, &noon()).unwrap()));
        }
        frames
    }

    /// A mesh that covers the viewport of the radar.
    fn radar_quad() -> CharacterMesh {
        use killer_assets::characters::CharacterSection;
        use ue2_assets::{Bone, SkinVertex};
        let corner = |x: f32, y: f32| {
            let weights = [1.0, 0.0, 0.0, 0.0];
            SkinVertex { position: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.0; 2], bones: [0; 4], weights }
        };
        let material = texture_material("Radar.Back");
        let section = CharacterSection { first_index: 0, index_count: 6, material, pass: Pass::Opaque };
        CharacterMesh {
            bones: vec![Bone { name: "Bip01".into(), parent: 0, rotation: [0.0, 0.0, 0.0, 1.0], position: [0.0; 3] }],
            vertices: vec![corner(-30.0, -30.0), corner(30.0, -30.0), corner(30.0, 30.0), corner(-30.0, 30.0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            sections: vec![section],
            bind: vec![glam::Mat4::IDENTITY],
            inverse_bind: vec![glam::Mat4::IDENTITY],
            ..CharacterMesh::empty()
        }
    }

    #[test]
    fn the_radar_is_the_same_with_every_scene_target() {
        use crate::radar::{RadarClear, RadarMesh, RadarStep, VIEWPORT, orbit_camera};
        // The window is as large as the viewport of the radar.
        let Ok(mut gpu) = Headless::new(VIEWPORT.0, VIEWPORT.1) else { return };
        gpu.upload(&quad([0.2, 0.1, 0.1, 1.0]), &mut White);
        gpu.renderer.set_radar_meshes(&[(RadarMesh::Back, radar_quad())], &mut White);
        let orbit = orbit_camera([-0x1800, 0, 0]);
        let draw = RadarStep::Draw { mesh: RadarMesh::Back, location: Vec3::ZERO, rotation: [0; 3], camera: orbit };
        let center = |rgba: &[u8]| -> [u8; 4] {
            let at = (VIEWPORT.1 / 2 * VIEWPORT.0 + VIEWPORT.0 / 2) as usize * 4;
            rgba[at..at + 4].try_into().unwrap()
        };
        for veil in [None, Some([0.1, 0.2, 0.4, 0.2])] {
            gpu.renderer.set_viewer(Viewer { zone: 0, position: Vec3::ZERO, dt: 1.0, veil });
            gpu.renderer.set_radar(Vec::new());
            let without = frames_by_target(&mut gpu, &camera());
            gpu.renderer.set_radar(vec![RadarStep::Clear(RadarClear::Depth), draw]);
            let with = frames_by_target(&mut gpu, &camera());
            let plain = center(&with[0].1);
            for ((name, without), (_, with)) in without.iter().zip(&with) {
                assert_ne!(center(with), center(without), "{name} {veil:?}");
                assert_eq!(center(with), plain, "{name} {veil:?}");
            }
        }
    }

    #[test]
    fn the_tint_of_the_radar_is_added_to_its_back_only() {
        use crate::radar::{RadarClear, RadarMesh, RadarStep, VIEWPORT, orbit_camera};
        let Ok(mut gpu) = Headless::new(VIEWPORT.0, VIEWPORT.1) else { return };
        let meshes = [RadarMesh::Back, RadarMesh::Center].map(|mesh| (mesh, radar_quad()));
        gpu.renderer.set_radar_meshes(&meshes, &mut Gray);
        let center = |gpu: &mut Headless, mesh: RadarMesh, tint: [u8; 3]| -> [u8; 3] {
            let orbit = orbit_camera([-0x1800, 0, 0]);
            let draw = RadarStep::Draw { mesh, location: Vec3::ZERO, rotation: [0; 3], camera: orbit };
            gpu.renderer.set_radar(vec![RadarStep::Clear(RadarClear::Depth), draw]);
            gpu.renderer.set_radar_tint(tint);
            let rgba = gpu.render(&camera(), &noon()).unwrap();
            let at = (VIEWPORT.1 / 2 * VIEWPORT.0 + VIEWPORT.0 / 2) as usize * 4;
            rgba[at..at + 3].try_into().unwrap()
        };
        assert_eq!(center(&mut gpu, RadarMesh::Back, [0; 3]), [GRAY; 3]);
        assert_eq!(center(&mut gpu, RadarMesh::Back, [60, 30, 0]), [GRAY + 60, GRAY + 30, GRAY]);
        assert_eq!(center(&mut gpu, RadarMesh::Center, [60, 30, 0]), [GRAY; 3]);
        // A tile with more materials than there is room for moves them all to a larger buffer.
        let mut tile = quad([1.0; 4]);
        tile.draws = vec![tile.draws[0].clone(); 2000];
        gpu.upload(&tile, &mut Gray);
        assert_eq!(center(&mut gpu, RadarMesh::Back, [60, 30, 0]), [GRAY + 60, GRAY + 30, GRAY]);
        assert_eq!(center(&mut gpu, RadarMesh::Back, [0, 0, 50]), [GRAY, GRAY, GRAY + 50]);
    }

    #[test]
    fn lines_are_drawn_with_every_scene_target() {
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        gpu.upload(&quad([0.2, 0.2, 0.2, 1.0]), &mut White);
        let without = frames_by_target(&mut gpu, &camera());
        let across = |z: f32| {
            crate::lines::Line { start: vec3(-200.0, -10.0, z), end: vec3(200.0, -10.0, z), color: [0, 255, 0, 255] }
        };
        gpu.renderer.set_lines(&(-8..8).map(|z| across(z as f32)).collect::<Vec<_>>());
        for ((name, without), (_, with)) in without.iter().zip(&frames_by_target(&mut gpu, &camera())) {
            let (before, after) = (pixel(without, 32, 32), pixel(with, 32, 32));
            assert!(after[1] > before[1] && after[1] > after[0], "{name}: {before:?} -> {after:?}");
        }
    }

    #[test]
    fn a_glow_or_blur_type_without_a_pass_leaves_the_scene_as_it_is() {
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        gpu.upload(&quad([0.25, 0.2, 0.15, 1.0]), &mut White);
        let plain = gpu.render(&camera(), &noon()).unwrap();
        let mut frame = |glow: i32, blur: i32| {
            let types = format!("GlowType={glow}\nFinalBlendBlurType={blur}");
            let preset = format!("[S1]\nGlow=true\n{types}\nRGBCutoff=0.3\nBloomScale=1\n");
            let settings = PostProcessSettings::read(1, false, &killer_ui::ini::parse_ini(&preset));
            gpu.renderer_mut().set_postprocess(settings).unwrap();
            gpu.render(&camera(), &noon()).unwrap()
        };
        let center = |rgba: &[u8]| -> [u8; 3] { rgba[(32 * 64 + 32) * 4..][..3].try_into().unwrap() };
        assert!(frame(0, 0) == plain, "neither effect: {:?}, wanted {:?}", center(&frame(0, 0)), center(&plain));
        let bloom = center(&frame(2, 0))[0];
        assert!(bloom > center(&plain)[0], "bloom alone: {bloom}");
        // The bloom of the last frame is still in its target.
        assert_eq!(center(&frame(0, 2)), center(&plain), "blur alone");
        assert!(frame(0, 0) == plain, "neither effect, after both");
    }

    #[test]
    fn a_texture_clamped_on_one_axis_repeats_on_the_other() {
        const TEXELS: [[u8; 4]; 4] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]];
        struct Corners;
        impl TextureSource for Corners {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                let mips = vec![TEXELS.concat()];
                Arc::new(TextureData { width: 2, height: 2, format: TextureFormatKind::Rgba8, mips })
            }
        }
        let Ok(mut gpu) = Headless::new(64, 64) else { return };
        gpu.renderer_mut().set_texture_filtering(crate::video::TextureFiltering { trilinear: false, mipmaps: false, anisotropy: 1 });
        // The whole quad has the coordinate (1.25, 1.25): the first texel if repeated, the last one if clamped.
        for (clamp, texel) in [([false, false], 0), ([true, false], 1), ([false, true], 2), ([true, true], 3)] {
            let mut vertices = quad_vertices([0.5, 0.5, 0.5, 1.0], [0.0; 2]);
            vertices.iter_mut().for_each(|vertex| vertex.uv = [1.25, 1.25]);
            let mut draw = flat(vertices, 0);
            let l2_catalog::StageSource::Texture(texture) = &mut draw.material.stages[0].source else { unreachable!() };
            (texture.path, texture.clamp) = ("Corners".into(), clamp);
            gpu.upload(&Scene { zones: vec![unlit_zone()], draws: vec![draw], ..Default::default() }, &mut Corners);
            let rgba = gpu.render(&camera(), &noon()).unwrap();
            assert_eq!(rgba[(32 * 64 + 32) * 4..][..4], TEXELS[texel], "clamp {clamp:?}");
        }
    }
}
