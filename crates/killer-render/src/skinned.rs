use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4};
use killer_assets::characters::{CharacterMesh, CharacterSection};
use killer_assets::scene::lights::{MAX_HARDWARE_LIGHTS, PointLight};
use std::sync::Arc;
use ue2_assets::SkinVertex;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct SkinnedVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub bones: [u32; 4],
    pub weights: [f32; 4],
}

impl From<&SkinVertex> for SkinnedVertex {
    fn from(v: &SkinVertex) -> Self {
        Self { position: v.position, normal: v.normal, uv: v.uv, bones: v.bones.map(u32::from), weights: v.weights }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CharacterId(pub usize);

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterInstance {
    pub actor_id: i32,
    pub actor_position: glam::Vec3,
    pub collision_height: f32,
    pub shadow_caster: bool,
    pub light_sphere: [f32; 4],
    pub mesh: CharacterId,
    pub world: Mat4,
    /// Goes to the GPU once for all instances that hold the same `Arc`.
    pub palette: Arc<[Mat4]>,
    pub zone: u8,
    pub lights: Vec<PointLight>,
    pub pawn_lights: Vec<PointLight>,
    pub ambient: [u8; 3],
    pub sun_affect: bool,
    pub overlay: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct ObjectUniform {
    pub world: [[f32; 4]; 4],
    pub normal: [[f32; 4]; 3],
    pub palette_offset: u32,
    pub bone_count: u32,
    pub zone: u32,
    pub sun_affect: u32,
    pub light_count: u32,
    pub sun_visible: u32,
    pub _pad: [u32; 2],
    pub light_position: [[f32; 4]; MAX_HARDWARE_LIGHTS],
    pub light_color: [[f32; 4]; MAX_HARDWARE_LIGHTS],
    pub light_direction: [[f32; 4]; MAX_HARDWARE_LIGHTS],
    pub light_attenuation: [[f32; 4]; MAX_HARDWARE_LIGHTS],
    pub ambient: [f32; 4],
    pub overlay: [f32; 4],
}

impl ObjectUniform {
    pub fn new(world: Mat4, palette_offset: u32, bone_count: u32, zone: u32, sun_affect: bool, lights: &[PointLight]) -> Self {
        let normal = Mat3::from_mat4(world).inverse().transpose();
        let mut light_position = [[0.0; 4]; MAX_HARDWARE_LIGHTS];
        let mut light_color = [[0.0; 4]; MAX_HARDWARE_LIGHTS];
        let mut light_direction = [[0.0; 4]; MAX_HARDWARE_LIGHTS];
        for (slot, light) in lights.iter().take(MAX_HARDWARE_LIGHTS).enumerate() {
            light_position[slot] = light.position.extend(light.radius).to_array();
            light_color[slot] = [light.color[0], light.color[1], light.color[2], 0.0];
            light_direction[slot] = light.direction.extend(f32::from(matches!(light.effect, 8 | 12))).to_array();
        }
        Self {
            world: world.to_cols_array_2d(),
            normal: [normal.x_axis.extend(0.0).to_array(), normal.y_axis.extend(0.0).to_array(), normal.z_axis.extend(0.0).to_array()],
            palette_offset,
            bone_count,
            zone,
            sun_affect: u32::from(sun_affect),
            light_count: lights.len().min(MAX_HARDWARE_LIGHTS) as u32,
            sun_visible: 1,
            _pad: [1.0f32.to_bits(), 0],
            light_position,
            light_color,
            light_direction,
            light_attenuation: [[0.0; 4]; MAX_HARDWARE_LIGHTS],
            ambient: [0.0; 4],
            overlay: [0.0; 4],
        }
    }

    /// The share of the pixels drawn: below 1.0 the character shows through (a stealthed one).
    pub fn set_visibility(&mut self, visibility: f32) {
        self._pad[0] = visibility.clamp(0.0, 1.0).to_bits();
    }

    pub fn set_light_sphere(&mut self, sphere: [f32; 4], lights: &[PointLight]) {
        let center = glam::Vec3::new(sphere[0], sphere[1], sphere[2]);
        for (slot, light) in lights.iter().take(MAX_HARDWARE_LIGHTS).enumerate() {
            let [a0, a1] = killer_assets::scene::lights::hardware_attenuation(light, center, sphere[3]);
            self.light_attenuation[slot] = [a0, a1, 0.0, 0.0];
        }
    }
}

pub fn aligned_stride(size: u64, alignment: u64) -> u64 {
    size.div_ceil(alignment.max(1)) * alignment.max(1)
}

pub fn valid_sections(mesh: &CharacterMesh) -> impl Iterator<Item = &CharacterSection> {
    let total = mesh.indices.len() as u64;
    mesh.sections.iter().filter(move |s| s.index_count > 0 && u64::from(s.first_index) + u64::from(s.index_count) <= total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::environment::{Environment, TIMEENV_FIXTURE};
    use crate::headless::{CLEAR_RGBA, Headless};
    use crate::textures::TextureSource;
    use glam::{Vec3, vec3};
    use killer_assets::scene::{Pass, Scene, ZoneLighting, texture_material};
    use killer_assets::textures::{TextureData, TextureFormatKind, checker_image};
    use killer_assets::timeenv::TimeEnv;
    use std::sync::Arc;
    use std::time::Instant;
    use ue2_assets::Bone;

    struct Checker;

    impl TextureSource for Checker {
        fn texture(&mut self, _: &str) -> Arc<TextureData> {
            static DATA: std::sync::OnceLock<Arc<TextureData>> = std::sync::OnceLock::new();
            DATA.get_or_init(|| Arc::new(TextureData { width: 8, height: 8, format: TextureFormatKind::Rgba8, mips: vec![checker_image().rgba] })).clone()
        }
    }

    fn noon() -> Environment {
        Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 12.0)
    }

    fn camera() -> Camera {
        Camera { eye: vec3(0.0, -300.0, 0.0), target: vec3(0.0, 0.0, 0.0), fov_x_deg: 60.0, near: 1.0, far: 5000.0 }
    }

    fn bone(name: &str) -> Bone {
        Bone { name: name.into(), parent: 0, rotation: [0.0, 0.0, 0.0, 1.0], position: [0.0; 3] }
    }

    fn vertex(x: f32, z: f32, bone: u16) -> SkinVertex {
        SkinVertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0], bones: [bone, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0] }
    }

    fn section(first_index: u32, index_count: u32) -> CharacterSection {
        CharacterSection { first_index, index_count, material: texture_material(""), pass: Pass::Opaque }
    }

    fn two_quads_two_bones() -> CharacterMesh {
        let quad = |x0: f32, x1: f32, bone: u16| vec![vertex(x0, -50.0, bone), vertex(x1, -50.0, bone), vertex(x1, 50.0, bone), vertex(x0, 50.0, bone)];
        let mut vertices = quad(20.0, 60.0, 0);
        vertices.extend(quad(-60.0, -20.0, 1));
        CharacterMesh {
            bones: vec![bone("Bip01"), bone("Bip01_Spine")],
            vertices,
            indices: vec![0, 2, 1, 0, 3, 2, 4, 6, 5, 4, 7, 6],
            sections: vec![section(0, 12)],
            bind: vec![Mat4::IDENTITY; 2],
            inverse_bind: vec![Mat4::IDENTITY; 2],
            ..CharacterMesh::empty()
        }
    }

    fn covered(rgba: &[u8], x: usize, y: usize) -> bool {
        rgba[(y * 64 + x) * 4..][..4] != CLEAR_RGBA
    }

    fn instance(id: CharacterId, x: f32, palette: Vec<Mat4>) -> CharacterInstance {
        CharacterInstance { overlay: [0.0; 4], actor_id: 1, actor_position: Vec3::new(x, 0.0, 0.0), collision_height: 22.0, shadow_caster: true, light_sphere: [x, 0.0, 0.0, 78.1025], mesh: id, world: Mat4::from_translation(Vec3::new(x, 0.0, 0.0)), palette: palette.into(), zone: 0, ambient: [0; 3], sun_affect: true, lights: Vec::new(), pawn_lights: Vec::new() }
    }

    const LIFT: f32 = 1000.0;

    #[test]
    fn model_smoothing_leaves_a_flat_skinned_quad_exactly_where_it_was() {
        use crate::video::Enhancements;
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mesh = two_quads_two_bones();
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let env = noon();
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![Mat4::IDENTITY; 2])]);
        let plain = headless.render(&camera(), &env).unwrap();
        assert!(covered(&plain, 24, 32) && covered(&plain, 40, 32) && !covered(&plain, 32, 32));
        // Smoothing makes four times the triangles, but a flat surface with flat normals has nothing to round.
        let accepted = headless.set_enhancements(Enhancements { model_smoothing: 1, ..Default::default() });
        assert_eq!(accepted.model_smoothing, 1);
        let smoothed = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        assert_ne!(smoothed, id, "the smoothed mesh is uploaded again");
        headless.renderer_mut().set_instances(&[instance(smoothed, 0.0, vec![Mat4::IDENTITY; 2])]);
        let rounded = headless.render(&camera(), &env).unwrap();
        assert_eq!(rounded, plain, "the subdivided flat quad draws the same picture");
    }

    #[test]
    fn two_bone_quads_move_with_the_palette() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        let env = noon();
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![Mat4::IDENTITY; 2])]);
        let a = headless.render(&camera(), &env).unwrap();
        assert!(covered(&a, 24, 32) && covered(&a, 40, 32) && !covered(&a, 32, 32));
        let lifted = vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::new(0.0, 0.0, LIFT))];
        headless.renderer_mut().set_instances(&[instance(id, 0.0, lifted)]);
        let b = headless.render(&camera(), &env).unwrap();
        assert_ne!(a, b);
        assert!(covered(&b, 24, 32) && !covered(&b, 40, 32));
    }

    fn blended_sheet(second_pass_tests_depth: bool) -> CharacterMesh {
        let cells = 24usize;
        let mut vertices = Vec::new();
        for row in 0..=cells {
            for column in 0..=cells {
                let x = -120.0 + 240.0 * column as f32 / cells as f32;
                let z = -120.0 + 240.0 * row as f32 / cells as f32;
                let weight = row as f32 / cells as f32;
                vertices.push(SkinVertex { position: [x, 0.0, z], normal: [0.0, -1.0, 0.0], uv: [column as f32 / cells as f32, row as f32 / cells as f32], bones: [0, 1, 0, 0], weights: [1.0 - weight, weight, 0.0, 0.0] });
            }
        }
        let mut indices = Vec::new();
        for row in 0..cells {
            for column in 0..cells {
                let a = (row * (cells + 1) + column) as u32;
                let b = a + 1;
                let c = a + (cells + 1) as u32;
                let d = c + 1;
                indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        let mut material = texture_material("");
        let mut shine = material.passes[0].clone();
        shine.src = l2_catalog::BlendFactor::SrcAlpha;
        shine.dst = l2_catalog::BlendFactor::One;
        shine.alpha_blend = true;
        shine.z_write = false;
        shine.z_test = second_pass_tests_depth;
        material.passes.push(shine);
        let count = indices.len() as u32;
        CharacterMesh {
            bones: vec![bone("Bip01"), bone("Bip01_Spine")],
            vertices,
            indices,
            sections: vec![CharacterSection { first_index: 0, index_count: count, material, pass: Pass::Opaque }],
            bind: vec![Mat4::IDENTITY; 2],
            inverse_bind: vec![Mat4::IDENTITY; 2],
            ..CharacterMesh::empty()
        }
    }

    fn render_sheet(second_pass_tests_depth: bool, frame: u32) -> Option<Vec<u8>> {
        let mut headless = Headless::new(160, 160).ok()?;
        let id = headless.renderer_mut().upload_character(&blended_sheet(second_pass_tests_depth), &mut Checker);
        let anchor = vec3(98000.0, 146000.0, -3300.0);
        let tilt = Mat4::from_rotation_x(0.31 + frame as f32 * 0.0007) * Mat4::from_rotation_z(0.2);
        let palette = vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::new(3.0, 0.0, 0.0)) * Mat4::from_rotation_y(0.05 + frame as f32 * 0.001)];
        let mut sheet = instance(id, 0.0, palette);
        sheet.world = Mat4::from_translation(anchor) * tilt;
        headless.renderer_mut().set_instances(&[sheet]);
        let camera = Camera { eye: anchor + vec3(0.0, -700.0, 40.0), target: anchor, fov_x_deg: 60.0, near: 10.0, far: 60000.0 };
        headless.render(&camera, &noon()).ok()
    }

    #[test]
    fn a_second_pass_over_the_same_skinned_surface_is_not_cut_by_the_depth_test() {
        let mut cut = 0;
        for frame in 0..8 {
            let (Some(tested), Some(untested)) = (render_sheet(true, frame), render_sheet(false, frame)) else { return };
            cut += tested.chunks(4).zip(untested.chunks(4)).filter(|(a, b)| a != b).count();
        }
        assert_eq!(cut, 0, "{cut} pixels of the second pass lost the depth test against the first pass");
    }

    #[test]
    fn a_character_far_from_the_origin_is_drawn_like_the_same_character_at_it() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        let grid = |v: f32| (v * 64.0).round() / 64.0;
        let mut frames: Vec<Vec<Vec<u8>>> = Vec::new();
        for at in [Vec3::ZERO, vec3(55312.0, 219168.0, -3223.0)] {
            let placed = CharacterInstance { actor_position: at, light_sphere: [at.x, at.y, at.z, 78.1025], world: Mat4::from_translation(at), shadow_caster: false, ..instance(id, 0.0, vec![Mat4::IDENTITY; 2]) };
            headless.renderer_mut().set_instances(&[placed]);
            frames.push((0..48).map(|step| {
                let angle = step as f32 * 0.004;
                let target = at + vec3(60.0, 0.0, 50.0);
                let eye = target + vec3(grid(40.0 * angle.sin()), grid(-40.0 * angle.cos()), 12.0);
                headless.render(&Camera { eye, target, fov_x_deg: 60.0, near: 10.0, far: 65536.0 }, &noon()).unwrap()
            }).collect());
        }
        let mut differing = 0;
        for (near, far) in frames[0].iter().zip(&frames[1]) {
            assert!((0..64).any(|x| covered(near, x, 40)) && !(0..64).all(|x| covered(near, x, 40)), "the corner is in view");
            differing += near.as_chunks::<4>().0.iter().zip(far.as_chunks::<4>().0.iter()).filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| a.abs_diff(*b) > 8)).count();
        }
        assert_eq!(differing, 0, "pixels that differ between the two places");
    }

    #[test]
    fn pawn_shadow_capture_uses_one_native_target_when_in_range() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        headless.renderer_mut().set_viewer(crate::renderer::Viewer { zone: 0, position: Vec3::new(0.0, -300.0, 0.0), dt: 0.0, veil: None });
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![Mat4::IDENTITY; 2])]);
        headless.render(&camera(), &noon()).unwrap();
        assert_eq!(headless.renderer_mut().shadow_count(), 1);
    }

    fn floor(z: f32, normal: Vec3) -> killer_assets::scene::MeshDraw {
        use killer_assets::scene::{DrawKind, MeshDraw, Pass, Vertex, texture_material};
        let corner = |x: f32, y: f32| Vertex { position: [x, y, z], normal: normal.to_array(), uv: [0.5; 2], mask_uv: [0.0; 2], color: [0.5, 0.5, 0.5, 1.0] };
        MeshDraw {
            instances: Vec::new(),
            vertices: vec![corner(-300.0, -300.0), corner(300.0, -300.0), corner(300.0, 300.0), corner(-300.0, 300.0)],
            indices: vec![0, 2, 1, 0, 3, 2, 0, 1, 2, 0, 2, 3],
            material: texture_material("floor"),
            mask: None,
            kind: DrawKind::StaticMesh,
            sun_affect: false,
            pass: Pass::Opaque,
            zone: 0,
            lightmap: None,
            modulate_2x: true,
            sector: None,
            fade: None,
            tint: None,
            actor: None,
        }
    }

    /// How much darker the shadow of two flat plates, at the heights -15 and 15 of an actor at zero, makes points.
    fn shadow_on(hour: f32, draws: Vec<killer_assets::scene::MeshDraw>, points: &[Vec3]) -> Option<Vec<i32>> {
        shadow_in_a_crowd(&[], None, hour, draws, points)
    }

    /// `shadow_on` in `fog`, with other actors at `crowd`, which come before the actor of the plates.
    fn shadow_in_a_crowd(
        crowd: &[Vec3],
        fog: Option<killer_assets::scene::FogParams>,
        hour: f32,
        draws: Vec<killer_assets::scene::MeshDraw>,
        points: &[Vec3],
    ) -> Option<Vec<i32>> {
        use killer_assets::scene::{Scene, ZoneLighting};
        const SIZE: u32 = 256;
        let mut headless = Headless::new(SIZE, SIZE).ok()?;
        let zones = vec![ZoneLighting { sun_affect: false, fog, ..ZoneLighting::default() }];
        headless.upload(&Scene { zones, draws, ..Default::default() }, &mut Checker);
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        headless.renderer_mut().set_viewer(crate::renderer::Viewer { zone: 0, position: Vec3::ZERO, dt: 1.0, veil: None });
        let camera = Camera { eye: vec3(40.0, -200.0, 260.0), target: vec3(40.0, 20.0, -25.0), ..camera() };
        let environment = Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), hour);
        let mut draw = |shadow_caster: bool| {
            let flat = Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_scale(Vec3::splat(0.4));
            let plate = |x: f32, z: f32| CharacterInstance {
                actor_position: Vec3::ZERO,
                world: Mat4::from_translation(vec3(x, 0.0, z)) * flat,
                shadow_caster,
                ..instance(id, 0.0, vec![Mat4::IDENTITY; 2])
            };
            let others = crowd.iter().zip(2..).map(|(&at, actor_id)| CharacterInstance {
                actor_id,
                actor_position: at,
                world: Mat4::from_translation(at) * flat,
                ..plate(0.0, 0.0)
            });
            let instances: Vec<_> = others.chain([plate(0.0, -15.0), plate(60.0, 15.0)]).collect();
            headless.renderer_mut().set_instances(&instances);
            headless.render(&camera, &environment).unwrap()
        };
        // The first frame starts with the fog of the terrain, and the next ones change to the fog of the zone.
        draw(false);
        let (plain, shadowed) = (draw(false), draw(true));
        Some(points.iter().map(|point| {
            let clip = camera.view_proj(1.0) * point.extend(1.0);
            let pixel = |v: f32| ((v / clip.w * 0.5 + 0.5) * SIZE as f32) as usize;
            let at = (pixel(-clip.y) * SIZE as usize + pixel(clip.x)) * 4;
            i32::from(plain[at]) - i32::from(shadowed[at])
        }).collect())
    }

    /// `shadow_on` a floor of some layers, 25 units below the actor.
    fn shadow_at(hour: f32, layers: u16, points: &[Vec3]) -> Option<Vec<i32>> {
        use killer_assets::scene::{MeshDraw, Pass};
        let layer = |layer| MeshDraw { pass: if layer == 0 { Pass::Opaque } else { Pass::Layer(layer) }, ..floor(-25.0, Vec3::Z) };
        shadow_on(hour, (0..layers).map(layer).collect(), points)
    }

    #[test]
    fn a_shadow_is_not_between_its_actor_and_the_light() {
        let Some(below) = shadow_on(3.0, vec![floor(-25.0, Vec3::Z)], &[vec3(80.0, 0.0, -25.0)]) else { return };
        assert!(below[0] > 20, "{below:?}");
        assert_eq!(shadow_on(3.0, vec![floor(30.0, Vec3::Z)], &[vec3(74.0, 0.0, 30.0)]), Some(vec![0]));
    }

    #[test]
    fn a_shadow_is_as_dark_as_its_surface_faces_the_light() {
        let drop = |normal| shadow_on(3.0, vec![floor(-25.0, normal)], &[vec3(80.0, 0.0, -25.0)]).map(|drops| drops[0]);
        let Some(flat) = drop(Vec3::Z) else { return };
        let tilted = drop(vec3(0.0, 0.866, 0.5)).unwrap();
        assert!(tilted > 20 && flat > tilted + 20, "{flat} {tilted}");
        assert_eq!(drop(Vec3::NEG_Z), Some(0));
    }

    #[test]
    fn a_shadow_fades_with_its_ground_into_the_fog() {
        let drop = |end| {
            let fog = killer_assets::scene::FogParams { color: [0.8; 3], start: 0.0, end, blend_time: 1.0 };
            let ground = vec![floor(-25.0, Vec3::Z)];
            shadow_in_a_crowd(&[], Some(fog), 3.0, ground, &[vec3(80.0, 0.0, -25.0)]).map(|drops| drops[0])
        };
        let Some(near) = drop(100_000.0) else { return };
        let half = drop(700.0).unwrap();
        assert!(near > 20 && half > 0 && half < near, "{near} {half}");
        assert_eq!(drop(100.0), Some(0));
    }

    #[test]
    fn a_shadow_is_not_on_the_cards_of_leaves() {
        use killer_assets::scene::Pass;
        let drop = |leaves| shadow_on(3.0, vec![leaves], &[vec3(80.0, 0.0, -25.0)]);
        let mut cutout = floor(-25.0, Vec3::Z);
        cutout.material.passes[0].alpha_test = Some(10);
        let Some(drops) = drop(cutout) else { return };
        assert_eq!(drops, [0]);
        assert_eq!(drop(killer_assets::scene::MeshDraw { pass: Pass::Translucent, ..floor(-25.0, Vec3::Z) }), Some(vec![0]));
    }

    #[test]
    fn every_part_of_an_actor_casts_its_shadow_where_the_light_takes_it() {
        // The middles of the plates' right halves, at X 16 and 76, on the floor as the light at (-528, -384, 264)
        // sees them.
        let Some(drops) = shadow_at(8.15, 1, &[vec3(35.5, 13.8, -25.0), vec3(173.0, 61.7, -25.0), vec3(-60.0, -60.0, -25.0)]) else { return };
        assert!(drops[0] > 20 && drops[1] > 20 && drops[2] == 0, "{drops:?}");
    }

    #[test]
    fn the_sun_in_the_sky_casts_the_shadow_until_midnight() {
        // The middle of the upper plate's right half, as the sun at (593, 236, 297) sees it.
        let Some(drops) = shadow_at(23.0, 1, &[vec3(2.5, -33.5, -25.0), vec3(150.0, 30.0, -25.0)]) else { return };
        assert!(drops[0] > 20 && drops[1] == 0, "{drops:?}");
    }

    #[test]
    fn the_nearest_actors_in_view_get_the_shadow_targets() {
        let in_view = vec3(40.0, 150.0, 0.0);
        let behind_the_camera = vec3(40.0, -400.0, 0.0);
        for place in [in_view, behind_the_camera] {
            let crowd = [place; crate::shadow::SHADOW_TARGETS];
            let ground = vec![floor(-25.0, Vec3::Z)];
            let Some(drops) = shadow_in_a_crowd(&crowd, None, 3.0, ground, &[vec3(80.0, 0.0, -25.0)]) else { return };
            assert!(drops[0] > 20, "a crowd at {place}: {drops:?}");
        }
    }

    #[test]
    fn a_ground_of_layers_is_shadowed_once() {
        let drops = |layers| shadow_at(3.0, layers, &[vec3(80.0, 0.0, -25.0)]);
        let Some(single) = drops(1) else { return };
        assert!(single[0] > 20);
        assert_eq!(drops(3), Some(single));
    }

    #[test]
    fn the_shadow_is_right_below_at_night() {
        let Some(drops) = shadow_at(3.0, 1, &[vec3(80.0, 0.0, -25.0), vec3(63.0, 0.0, -25.0), vec3(-60.0, -60.0, -25.0)]) else { return };
        assert!(drops[0] > 20 && drops[1..] == [0, 0], "{drops:?}");
    }

    #[test]
    fn instances_share_one_mesh_at_two_places() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        let env = noon();
        let at = |x: f32| instance(id, x, vec![Mat4::IDENTITY; 2]);
        headless.renderer_mut().set_instances(&[at(-80.0), at(80.0)]);
        let two = headless.render(&camera(), &env).unwrap();
        assert!(covered(&two, 10, 32) && covered(&two, 24, 32) && covered(&two, 40, 32) && covered(&two, 54, 32));
        assert!(!covered(&two, 32, 32) && !covered(&two, 17, 32) && !covered(&two, 47, 32));
        headless.renderer_mut().set_instances(&[]);
        let none = headless.render(&camera(), &env).unwrap();
        assert!(!covered(&none, 24, 32) && !covered(&none, 40, 32));
    }

    #[test]
    fn set_instances_between_frames_only_keeps_the_last_call() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        let at = |x: f32| instance(id, x, vec![Mat4::IDENTITY; 2]);
        headless.renderer_mut().set_instances(&[at(-80.0)]);
        let left = headless.render(&camera(), &noon()).unwrap();
        headless.renderer_mut().set_instances(&[at(80.0)]);
        let right = headless.render(&camera(), &noon()).unwrap();
        assert_ne!(left, right);
        for i in 0..2000 {
            headless.renderer_mut().set_instances(&[at(if i % 2 == 0 { 80.0 } else { -80.0 })]);
        }
        assert_eq!(headless.renderer_mut().instance_count(), 1);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), left);
    }

    #[test]
    fn palettes_of_different_sizes_are_offset_per_instance() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        let env = noon();
        let wide = instance(id, 80.0, vec![Mat4::IDENTITY; 5]);
        let lifted = instance(id, -80.0, vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::new(0.0, 0.0, LIFT))]);
        headless.renderer_mut().set_instances(&[wide, lifted]);
        let rgba = headless.render(&camera(), &env).unwrap();
        assert!(covered(&rgba, 10, 32) && covered(&rgba, 24, 32) && covered(&rgba, 40, 32) && !covered(&rgba, 54, 32));
    }

    #[test]
    fn character_textures_remain_shared_until_the_last_user_is_removed() {
        let mut headless = Headless::new(64, 64).unwrap();
        let mut mesh = two_quads_two_bones();
        mesh.sections[0].material = texture_material("shared.character");
        let first = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let textures = headless.renderer_mut().texture_count();
        assert!(textures > 0);
        let second = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        assert_eq!(headless.renderer_mut().texture_count(), textures);
        headless.renderer_mut().set_instances(&[instance(second, 0.0, vec![Mat4::IDENTITY; 2])]);
        let expected = headless.render(&camera(), &noon()).unwrap();
        headless.renderer_mut().remove_character(first);
        assert_eq!(headless.renderer_mut().texture_count(), textures);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), expected);
        headless.renderer_mut().remove_character(second);
        assert_eq!(headless.renderer_mut().texture_count(), 0);
        let reloaded = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        headless.renderer_mut().set_instances(&[instance(reloaded, 0.0, vec![Mat4::IDENTITY; 2])]);
        assert_eq!(headless.render(&camera(), &noon()).unwrap(), expected);
        assert_eq!(headless.renderer_mut().texture_count(), textures);
    }

    #[test]
    fn removed_characters_and_empty_palettes_are_not_drawn() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        let env = noon();
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![])]);
        let empty = headless.render(&camera(), &env).unwrap();
        assert!(!covered(&empty, 24, 32) && !covered(&empty, 40, 32));
        headless.renderer_mut().remove_character(id);
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![Mat4::IDENTITY; 2])]);
        let gone = headless.render(&camera(), &env).unwrap();
        assert!(!covered(&gone, 24, 32) && !covered(&gone, 40, 32));
        let again = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        assert_eq!(again, id);
    }

    #[test]
    fn overlay_modulates_the_lit_color_and_keeps_the_rest() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut Checker);
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![Mat4::IDENTITY; 2])]);
        let plain = headless.render(&camera(), &noon()).unwrap();
        let tinted = CharacterInstance { overlay: [0.0, 1.0, 0.0, 1.0], ..instance(id, 0.0, vec![Mat4::IDENTITY; 2]) };
        headless.renderer_mut().set_instances(&[tinted]);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let pixel = |image: &[u8]| image[(32 * 64 + 24) * 4..][..4].to_vec();
        assert_ne!(pixel(&plain), pixel(&rgba));
        assert_eq!(pixel(&rgba)[0], 0);
        assert_eq!(pixel(&rgba)[2], 0);
        assert!(pixel(&rgba)[1] <= pixel(&plain)[1]);
    }

    #[test]
    fn sections_past_the_index_buffer_are_skipped() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut mesh = two_quads_two_bones();
        mesh.sections = vec![section(0, 6), section(6, 12)];
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        headless.renderer_mut().set_instances(&[instance(id, 0.0, vec![Mat4::IDENTITY; 2])]);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        assert!(covered(&rgba, 24, 32) && !covered(&rgba, 40, 32));
    }

    #[test]
    fn a_crowd_of_instances_renders_and_set_instances_is_cheap() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut mesh = two_quads_two_bones();
        mesh.bones = (0..70).map(|i| bone(&format!("b{i}"))).collect();
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let crowd: Vec<CharacterInstance> = (0..100).map(|i| instance(id, i as f32 * 4.0 - 200.0, vec![Mat4::IDENTITY; 70])).collect();
        headless.renderer_mut().set_instances(&crowd);
        let start = Instant::now();
        for _ in 0..10 {
            headless.renderer_mut().set_instances(&crowd);
        }
        let per_call = start.elapsed() / 10;
        eprintln!("set_instances(100 x 70): {per_call:?}");
        let rgba = headless.render(&camera(), &noon()).unwrap();
        assert!(covered(&rgba, 32, 32));
        assert!(per_call.as_millis() < 20, "{per_call:?}");
    }

    #[test]
    fn object_uniform_is_256_byte_aligned_and_carries_the_inverse_transpose() {
        assert_eq!(size_of::<ObjectUniform>(), 688);
        assert_eq!(aligned_stride(400, 256), 512);
        assert_eq!(aligned_stride(256, 256), 256);
        assert_eq!(aligned_stride(300, 256), 512);
        let world = Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0));
        let lamp = PointLight { position: Vec3::new(1.0, 2.0, 3.0), radius: 500.0, color: [0.3, 0.2, 0.1], brightness: 64.0, ..Default::default() };
        let uniform = ObjectUniform::new(world, 7, 70, 3, true, &[lamp; 9]);
        assert_eq!(uniform.normal[0], [0.5, 0.0, 0.0, 0.0]);
        assert_eq!(uniform.normal[1], [0.0, 1.0, 0.0, 0.0]);
        assert_eq!((uniform.palette_offset, uniform.bone_count, uniform.zone, uniform.sun_affect), (7, 70, 3, 1));
        assert_eq!(uniform.light_count, 8);
        assert_eq!(uniform.light_position[7], [1.0, 2.0, 3.0, 500.0]);
        assert_eq!(uniform.light_color[0], [0.3, 0.2, 0.1, 0.0]);
        assert_eq!(ObjectUniform::new(world, 0, 1, 0, false, &[]).light_count, 0);
    }

    #[test]
    fn a_point_light_lights_the_side_of_a_character_facing_it() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut mesh = two_quads_two_bones();
        for vertex in &mut mesh.vertices {
            vertex.normal = [0.0, 0.0, -1.0];
        }
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let env = noon();
        let zones = vec![ZoneLighting { sun_affect: false, ..ZoneLighting::default() }];
        headless.upload(&Scene { zones, ..Default::default() }, &mut Checker);
        let dark = |lights: Vec<PointLight>| CharacterInstance { overlay: [0.0; 4], lights, sun_affect: false, ..instance(id, 0.0, vec![Mat4::IDENTITY; 2]) };
        headless.renderer_mut().set_instances(&[dark(Vec::new())]);
        let unlit = headless.render(&camera(), &env).unwrap();
        let lamp = PointLight { position: Vec3::new(40.0, 0.0, -60.0), radius: 150.0, color: [1.0, 1.0, 1.0], brightness: 64.0, ..Default::default() };
        headless.renderer_mut().set_instances(&[dark(vec![lamp])]);
        let lit = headless.render(&camera(), &env).unwrap();
        assert!(covered(&lit, 24, 32));
        let brightness = |rgba: &[u8], x: usize| rgba[(32 * 64 + x) * 4] as i32 + rgba[(32 * 64 + x) * 4 + 1] as i32 + rgba[(32 * 64 + x) * 4 + 2] as i32;
        assert!(brightness(&lit, 24) > brightness(&unlit, 24), "{} vs {}", brightness(&lit, 24), brightness(&unlit, 24));
        assert!(brightness(&lit, 24) > brightness(&lit, 40), "{} vs {}", brightness(&lit, 24), brightness(&lit, 40));
    }

    #[test]
    fn pixel_lights_light_the_middle_of_a_large_surface_whose_vertices_the_light_never_reaches() {
        use crate::video::Enhancements;
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
        // One quad of two triangles, wide enough that the light's whole radius lives inside it, farther from every
        // vertex than from the middle: per-vertex light can never touch the middle, per-pixel light can. The normal
        // is the default `[0, -1, 0]`, facing the camera, so the light right in front of the middle lights it.
        // Midnight keeps the shaded surface well below saturation, so the light shows in the byte.
        let extent = 120.0f32;
        let corner = |x: f32, z: f32| vertex(x, z, 0);
        let mesh = CharacterMesh {
            bones: vec![bone("Bip01")],
            vertices: vec![corner(-extent, -extent), corner(extent, -extent), corner(extent, extent), corner(-extent, extent)],
            indices: vec![0, 2, 1, 0, 3, 2],
            sections: vec![section(0, 6)],
            bind: vec![Mat4::IDENTITY],
            inverse_bind: vec![Mat4::IDENTITY],
            ..CharacterMesh::empty()
        };
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let env = Environment::from_time(&TimeEnv::parse(TIMEENV_FIXTURE), 0.0);
        headless.upload(&Scene { zones: vec![ZoneLighting::default()], ..Default::default() }, &mut Checker);
        let with_lights = |lights: Vec<PointLight>| CharacterInstance { overlay: [0.0; 4], lights, ..instance(id, 0.0, vec![Mat4::IDENTITY]) };
        let lamp = PointLight { position: Vec3::new(0.0, -100.0, 0.0), radius: 150.0, color: [1.0, 1.0, 1.0], brightness: 64.0, ..Default::default() };
        let brightness_total = |rgba: &[u8]| {
            let base = (32 * 64 + 32) * 4;
            (rgba[base] as i32) + (rgba[base + 1] as i32) + (rgba[base + 2] as i32)
        };
        headless.renderer_mut().set_instances(&[with_lights(Vec::new())]);
        let unlit = headless.render(&camera(), &env).unwrap();
        assert!(covered(&unlit, 32, 32), "the quad covers the middle of the surface");
        headless.renderer_mut().set_instances(&[with_lights(vec![lamp])]);
        let vertex_only = headless.render(&camera(), &env).unwrap();
        // The flag off must leave the frame exactly as it was before any enhancement was touched and give the middle
        // of the surface the unlit look: the vertex sum is zero everywhere on it.
        assert_eq!(headless.renderer_mut().set_enhancements(&adapter, Enhancements::default()), Enhancements::default());
        assert_eq!(headless.render(&camera(), &env).unwrap(), unlit);
        assert_eq!(headless.render(&camera(), &env).unwrap(), vertex_only, "the middle does not see the point light");
        headless.renderer_mut().set_enhancements(&adapter, Enhancements { pixel_lights: true, ..Enhancements::default() });
        let per_pixel = headless.render(&camera(), &env).unwrap();
        assert!(brightness_total(&per_pixel) > brightness_total(&vertex_only), "{} vs {}", brightness_total(&per_pixel), brightness_total(&vertex_only));
    }

    #[test]
    fn pawn_lights_take_the_hardware_slots_after_the_level_lights_1069b051() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut mesh = two_quads_two_bones();
        for vertex in &mut mesh.vertices {
            vertex.normal = [0.0, 0.0, -1.0];
        }
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let env = noon();
        let zones = vec![ZoneLighting { sun_affect: false, ..ZoneLighting::default() }];
        headless.upload(&Scene { zones, ..Default::default() }, &mut Checker);
        let black = PointLight { position: Vec3::new(40.0, 0.0, -60.0), radius: 150.0, color: [0.0; 3], ..Default::default() };
        let lamp = PointLight { position: Vec3::new(40.0, 0.0, -60.0), radius: 150.0, color: [1.0, 1.0, 1.0], effect: 0x11, ..Default::default() };
        let with = |pawn_lights: Vec<PointLight>| CharacterInstance { overlay: [0.0; 4], lights: vec![black; 4], pawn_lights, sun_affect: false, ..instance(id, 0.0, vec![Mat4::IDENTITY; 2]) };
        headless.renderer_mut().set_instances(&[with(Vec::new())]);
        let unlit = headless.render(&camera(), &env).unwrap();
        headless.renderer_mut().set_instances(&[with(vec![lamp])]);
        let lit = headless.render(&camera(), &env).unwrap();
        headless.renderer_mut().set_instances(&[CharacterInstance { lights: vec![black; 8], ..with(vec![lamp]) }]);
        let level_only = headless.render(&camera(), &env).unwrap();
        let brightness = |rgba: &[u8], x: usize| rgba[(32 * 64 + x) * 4] as i32 + rgba[(32 * 64 + x) * 4 + 1] as i32 + rgba[(32 * 64 + x) * 4 + 2] as i32;
        assert!(brightness(&lit, 24) > brightness(&unlit, 24), "{} vs {}", brightness(&lit, 24), brightness(&unlit, 24));
        assert_eq!(level_only.len(), lit.len());
        assert!(brightness(&level_only, 24) > brightness(&unlit, 24), "MaxLights cuts the level's lights at 4, those of the pawn take the rest up to 8");
    }

    #[test]
    fn occluding_the_sun_keeps_the_actor_ambient() {
        let Ok(mut headless) = Headless::new(64, 64) else { return };
        let mut mesh = two_quads_two_bones();
        for vertex in &mut mesh.vertices { vertex.normal = [0.0, 0.0, 1.0]; }
        let id = headless.renderer_mut().upload_character(&mesh, &mut Checker);
        let instances = [instance(id, 0.0, vec![Mat4::IDENTITY; 2])];
        let env = noon();
        headless.renderer_mut().set_time(1.0);
        headless.renderer_mut().update_sun_visibility(Vec3::ZERO, env.sun_dir, &instances, |_, _| false);
        headless.renderer_mut().set_instances(&instances);
        let occluded = headless.render(&camera(), &env).unwrap();
        let mut ambient = noon();
        ambient.sun_brightness = 0.0;
        let reference = headless.render(&camera(), &ambient).unwrap();
        assert_eq!(occluded, reference);
        assert!(occluded[(32 * 64 + 24) * 4..][..3].iter().any(|c| *c > 0));
    }

    #[test]
    fn skeletal_render_1069aff9_uses_full_zone_ambient_before_modulate2x() {
        struct White;
        impl TextureSource for White {
            fn texture(&mut self, _: &str) -> Arc<TextureData> {
                Arc::new(TextureData { width: 1, height: 1, format: TextureFormatKind::Rgba8, mips: vec![vec![255; 4]] })
            }
        }
        let mut headless = Headless::new(64, 64).unwrap();
        let id = headless.renderer_mut().upload_character(&two_quads_two_bones(), &mut White);
        let mut pawn = instance(id, 0.0, vec![Mat4::IDENTITY; 2]);
        pawn.sun_affect = false;
        pawn.ambient = [70, 50, 30];
        headless.renderer_mut().set_instances(&[pawn.clone()]);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        let rgb = &rgba[(32 * 64 + 24) * 4..][..3];
        assert_eq!(rgb, [140, 100, 60]);
        pawn.ambient = [0; 3];
        headless.renderer_mut().set_instances(&[pawn]);
        let rgba = headless.render(&camera(), &noon()).unwrap();
        assert_eq!(&rgba[(32 * 64 + 24) * 4..][..3], [0; 3]);
    }

    #[test]
    fn skinned_vertex_widens_bone_indices() {
        let v = SkinVertex { position: [1.0; 3], normal: [0.0, 0.0, 1.0], uv: [0.5; 2], bones: [3, 700, 0, 0], weights: [0.5, 0.5, 0.0, 0.0] };
        let s = SkinnedVertex::from(&v);
        assert_eq!(s.bones, [3, 700, 0, 0]);
        assert_eq!(size_of::<SkinnedVertex>(), 64);
    }

    #[test]
    fn valid_sections_drop_ranges_past_the_indices() {
        let mut mesh = two_quads_two_bones();
        mesh.sections = vec![section(0, 6), section(6, 6), section(6, 12), section(12, 0)];
        let kept: Vec<u32> = valid_sections(&mesh).map(|s| s.first_index).collect();
        assert_eq!(kept, [0, 6]);
    }
}
