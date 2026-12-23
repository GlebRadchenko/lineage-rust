#[derive(Clone, Copy, Debug)]
pub struct Viewer {
    pub controller: [f32; 3],
    pub pawn: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightInfo {
    pub blob: bool,
    pub direction: [f32; 3],
    pub distance: f32,
    pub max_trace_distance: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct Sun {
    pub hour: f64,
    pub direction: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct LightContext {
    pub default_shadow: i32,
    pub has_viewport: bool,
    pub pawn: Option<[f32; 3]>,
    pub projector: [f32; 3],
    pub owner: Option<[f32; 3]>,
    pub clipping_range: f32,
    pub sun: Option<Sun>,
    pub has_actor: bool,
    pub collision_height: f32,
}

impl LightInfo {
    pub fn update(&mut self, context: LightContext) {
        if context.default_shadow >= 2 {
            self.blob = true;
            return;
        }
        self.blob = false;
        if context.default_shadow == 1 {
            if !context.has_viewport {
                return;
            }
            if let Some(pawn) = context.pawn {
                let location = context.owner.unwrap_or(context.projector);
                let dx = f64::from(pawn[0]) - f64::from(location[0]);
                let dy = f64::from(pawn[1]) - f64::from(location[1]);
                let range = (f64::from(context.clipping_range) * f64::from(f32::from_bits(0x3f2aaaab)) * 2048.0) as f32;
                self.blob = (dx * dx + dy * dy).sqrt() > f64::from(range);
            }
        }
        let Some(sun) = context.sun else { return };
        let [x, y, z] = sun.direction.map(f64::from);
        let length = (x * x + y * y + z * z).sqrt();
        self.direction = if (6.0..=24.0).contains(&sun.hour) && length != 0.0 {
            sun.direction
        } else {
            [0.0, 0.0, 10.0]
        };
        let [x, y, z] = self.direction.map(f64::from);
        let squared = x * x + y * y + z * z;
        if squared >= 1e-8 {
            let inverse = 1.0 / squared.sqrt();
            self.direction = [x, y, z].map(|v| (v * inverse) as f32);
        }
        let minimum_z = self.direction[0].abs() * 0.5;
        if self.direction[2].abs() <= minimum_z {
            self.direction[2] = if self.direction[2] < 0.0 { -minimum_z } else { minimum_z };
        }
        let distance = if context.has_actor { f64::from(context.collision_height) * 32.0 } else { 1500.0 };
        self.distance = distance as f32;
        self.max_trace_distance = if (-9223372036854775808.0..9223372036854775808.0).contains(&distance) {
            (distance as i64) as i32
        } else {
            0
        };
    }
}

pub fn hidden(
    previous: bool,
    has_actor: bool,
    projector: [f32; 3],
    owner: Option<[f32; 3]>,
    viewer: Option<Viewer>,
    clipping_range: f32,
) -> bool {
    if !has_actor {
        return previous;
    }
    let Some(viewer) = viewer else { return true };
    let viewer = viewer.pawn.unwrap_or(viewer.controller);
    let location = owner.unwrap_or(projector);
    let [dx, dy, dz] = std::array::from_fn(|i| f64::from(viewer[i]) - f64::from(location[i]));
    let range = (f64::from(clipping_range) * 2048.0) as f32;
    !(dz > -200.0 && dz < 200.0 && (dx * dx + dy * dy).sqrt() <= f64::from(range))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewer(position: [f32; 3]) -> Option<Viewer> {
        Some(Viewer { controller: position, pawn: None })
    }

    fn light_context() -> LightContext {
        LightContext {
            default_shadow: 0,
            has_viewport: true,
            pawn: Some([0.0; 3]),
            projector: [0.0; 3],
            owner: None,
            clipping_range: 0.2,
            sun: Some(Sun { hour: 12.0, direction: [1.0, 0.0, 0.0] }),
            has_actor: true,
            collision_height: 22.123,
        }
    }

    fn light_info() -> LightInfo {
        LightInfo { blob: false, direction: [0.1, 0.2, 0.3], distance: 1520.0, max_trace_distance: 1520 }
    }

    #[test]
    fn a_shadow_falls_on_the_ground_under_its_actor_and_not_on_what_is_above_or_aside() {
        let volume = projection(Vec3::new(1000.0, 2000.0, 25.0), 30.0, Vec3::new(1.0, 0.0, 1.0), 700.0).volume((Vec2::NEG_ONE, Vec2::ONE));
        let ground = (Vec3::new(-9000.0, -9000.0, -5.0), Vec3::new(9000.0, 9000.0, 0.0));
        let (min, max) = volume.overlap(ground).unwrap();
        assert!(min.cmple(Vec3::new(975.0, 2000.0, 0.0)).all() && max.cmpge(Vec3::new(975.0, 2000.0, 0.0)).all(), "{min} {max}");
        assert!((max - min).max_element() < 450.0, "{min} {max}");
        assert!(volume.overlap((Vec3::new(-9000.0, -9000.0, 400.0), Vec3::new(9000.0, 9000.0, 500.0))).is_none());
        assert!(volume.overlap((Vec3::new(1000.0, 4000.0, -5.0), Vec3::new(1100.0, 4100.0, 0.0))).is_none());
    }

    #[test]
    fn a_flat_floor_takes_the_shadow_from_every_side() {
        let floor = (Vec3::new(-500.0, -500.0, -25.0), Vec3::new(500.0, 500.0, -25.0));
        for step in 0..2000 {
            let (y, x) = (step as f32 * std::f32::consts::TAU / 2000.0).sin_cos();
            let volume = projection(Vec3::ZERO, 90.0, Vec3::new(593.0 * x, 593.0 * y, 297.0), 700.0).volume((Vec2::NEG_ONE, Vec2::ONE));
            assert!(volume.overlap(floor).is_some(), "step {step}");
        }
    }

    #[test]
    fn the_volume_of_a_silhouette_covers_the_shadow_of_its_points_and_little_more() {
        let projection = projection(Vec3::new(1000.0, 2000.0, 25.0), 17.0, Vec3::new(1.0, 0.0, 1.0), 768.0);
        let body = |corner: i32| Vec3::new(if corner & 1 == 0 { 985.0 } else { 1015.0 }, if corner & 2 == 0 { 1985.0 } else { 2015.0 }, if corner & 4 == 0 { 0.0 } else { 50.0 });
        let volume = projection.volume(projection.silhouette((0..8).map(body)));
        let ground = (Vec3::new(-9000.0, -9000.0, -5.0), Vec3::new(9000.0, 9000.0, 0.0));
        let (min, max) = volume.overlap(ground).unwrap();
        // The light comes from +X at 45 degrees: the top of the body falls 50 further to -X, out of the light's rays.
        for point in [Vec3::new(940.0, 1986.0, 0.0), Vec3::new(940.0, 2014.0, 0.0)] {
            assert!(min.cmple(point).all() && max.cmpge(point).all(), "{point} {min} {max}");
        }
        assert!((max - min).max_element() < 150.0, "{min} {max}");
        assert_eq!(projection.silhouette(std::iter::empty()), (Vec2::NEG_ONE, Vec2::ONE));
    }

    #[test]
    fn update_light_preserves_geometry_on_early_returns() {
        for context in [
            LightContext { default_shadow: 2, ..light_context() },
            LightContext { default_shadow: 1, has_viewport: false, ..light_context() },
            LightContext { sun: None, ..light_context() },
        ] {
            let mut light = light_info();
            light.update(context);
            assert_eq!(light.direction, light_info().direction);
            assert_eq!(light.distance, light_info().distance);
            assert_eq!(light.max_trace_distance, light_info().max_trace_distance);
            assert_eq!(light.blob, context.default_shadow >= 2);
        }
    }

    #[test]
    fn update_light_limits_sun_angle_and_truncates_projector_height() {
        let mut light = light_info();
        light.update(light_context());
        assert_eq!(light.direction, [1.0, 0.0, 0.5]);
        assert_eq!(light.distance, 22.123 * 32.0);
        assert_eq!(light.max_trace_distance, 707);
        light.update(LightContext { has_actor: false, ..light_context() });
        assert_eq!(light.distance, 1500.0);
        assert_eq!(light.max_trace_distance, 1500);
    }

    #[test]
    fn update_light_blob_threshold_does_not_use_controller_fallback() {
        let mut light = light_info();
        for (pawn, expected) in [(None, false), (Some([0.0; 3]), false), (Some([274.0, 0.0, 0.0]), true)] {
            light.update(LightContext { default_shadow: 1, pawn, ..light_context() });
            assert_eq!(light.blob, expected);
        }
    }

    #[test]
    fn check_visible_1066de80_preserves_state_without_actor() {
        for previous in [false, true] {
            assert_eq!(hidden(previous, false, [0.0; 3], None, viewer([0.0; 3]), 0.2), previous);
        }
    }

    #[test]
    fn check_visible_1066de80_uses_owner_and_strict_vertical_limits() {
        assert!(hidden(false, true, [0.0; 3], None, None, 0.2));
        for dz in [-200.0, 200.0] {
            assert!(hidden(false, true, [0.0; 3], None, viewer([0.0, 0.0, dz]), 0.2));
        }
        assert!(!hidden(true, true, [0.0; 3], None, viewer([409.6, 0.0, 199.999]), 0.2));
        assert!(hidden(false, true, [0.0; 3], None, viewer([409.601, 0.0, 0.0]), 0.2));
        assert!(!hidden(true, true, [5000.0; 3], Some([0.0; 3]), viewer([0.0; 3]), 0.2));
    }

    #[test]
    fn check_visible_1066de80_prefers_pawn_over_controller() {
        for (controller, pawn, expected) in [([5000.0; 3], [0.0; 3], false), ([0.0; 3], [5000.0; 3], true)] {
            assert_eq!(
                hidden(false, true, [0.0; 3], None, Some(Viewer { controller, pawn: Some(pawn) }), 0.2),
                expected
            );
        }
    }

    #[test]
    fn shadow_projection_uses_native_fov_margin_and_draw_scale() {
        let projection = projection(Vec3::new(10.0, 20.0, 30.0), 78.0, Vec3::new(1.0, 2.0, 5.0), 704.0);
        let expected_fov = (316.0f32).atan2(704.0).to_degrees() + 5.0;
        assert!((projection.fov_deg - expected_fov).abs() < 1e-5);
        assert!((projection.draw_scale - 704.0 * (expected_fov.to_radians() * 0.5).tan() / 128.0).abs() < 1e-5);
        assert!((projection.direction.length() - 1.0).abs() < 1e-6);
        assert_eq!(projection.camera, projection.origin + projection.direction * 704.0);
        let uv = projection.texture_matrix * projection.origin.extend(1.0);
        assert!((uv.x / uv.z - 0.5).abs() < 1e-5);
        assert!((uv.y / uv.z - 0.5).abs() < 1e-5);
        let above = projection.texture_matrix * (projection.origin + Vec3::Z * 20.0).extend(1.0);
        assert!(above.y / above.z < 0.5);
    }

    #[test]
    fn a_shadow_goes_from_its_actor_to_the_distance_of_its_light() {
        let projection = projection(Vec3::new(-56236.0, 120926.0, -2960.0), 78.0, Vec3::new(1.0, 2.0, 5.0), 704.0);
        for (behind, depth) in [(-704.0, -1.0), (0.0, 0.0), (352.0, 0.5), (704.0, 1.0)] {
            let point = projection.texture_matrix * (projection.origin - projection.direction * behind).extend(1.0);
            assert!((point.w - depth).abs() < 1e-3, "{behind}: {point}");
        }
        assert!((projection.normal_matrix.transform_vector3(projection.direction) - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn a_light_right_above_has_a_projection() {
        let projection = projection(Vec3::ZERO, 78.0, Vec3::new(0.0, 0.0, 10.0), 704.0);
        assert_eq!(projection.camera, Vec3::new(0.0, 0.0, 704.0));
        assert!(projection.view_proj.is_finite());
    }

    #[test]
    fn shadow_target_geometry_keeps_the_c4_pool_size() {
        assert_eq!(SHADOW_TARGETS, 20);
        assert_eq!(SHADOW_SIZE, 256);
    }
}
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};

pub const SHADOW_TARGETS: usize = 20;
pub const SHADOW_SIZE: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    pub origin: Vec3,
    pub camera: Vec3,
    pub direction: Vec3,
    pub distance: f32,
    pub fov_deg: f32,
    pub draw_scale: f32,
    pub view_proj: Mat4,
    /// To the texture's coordinates times the distance from the light, that distance, and how far behind the actor a
    /// point is: 0 at the actor, 1 at the end of its shadow (the first and the last plane of `AProjector::CalcMatrix`).
    pub texture_matrix: Mat4,
    /// Turns a normal so that its Z is how much it faces the light.
    pub normal_matrix: Mat4,
}

/// The part of a projection a shadow can fall on: from the actor to the far end.
pub struct ShadowVolume {
    frustum: crate::camera::Frustum,
    /// The four corners at the actor, then the same four at the far end.
    corners: [Vec3; 8],
    min: Vec3,
    max: Vec3,
}

impl Projection {
    /// The part of the projection's square the actor covers, for `volume`: `points` are corners of boxes around all of it.
    pub fn silhouette(&self, points: impl Iterator<Item = Vec3>) -> (Vec2, Vec2) {
        const WHOLE: (Vec2, Vec2) = (Vec2::NEG_ONE, Vec2::ONE);
        // The blur takes the edge 1.5 texels out and the filter one more, on each of the two samplings.
        const MARGIN: f32 = 4.0 * 2.0 / SHADOW_SIZE as f32;
        let (mut min, mut max) = (Vec2::MAX, Vec2::MIN);
        for point in points {
            let clip = self.view_proj * point.extend(1.0);
            if !clip.is_finite() || clip.w <= 1.0 { return WHOLE; }
            let point = clip.truncate().truncate() / clip.w;
            (min, max) = (min.min(point), max.max(point));
        }
        let (min, max) = ((min - MARGIN).max(Vec2::NEG_ONE), (max + MARGIN).min(Vec2::ONE));
        if min.cmplt(max).all() { (min, max) } else { WHOLE }
    }

    pub fn volume(&self, (low, high): (Vec2, Vec2)) -> ShadowVolume {
        // The projection of that part alone.
        let (scale, middle) = (2.0 / (high - low), (low + high) * 0.5);
        let crop = Mat4::from_scale(scale.extend(1.0)) * Mat4::from_translation(-middle.extend(0.0));
        let view_proj = crop * self.view_proj;
        let inverse = view_proj.inverse();
        let corners: [Vec3; 8] = std::array::from_fn(|corner| {
            let (x, y) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][corner % 4];
            let end = inverse.project_point3(Vec3::new(x, y, 1.0));
            // The far end is at twice the distance of the actor.
            if corner < 4 { self.camera.midpoint(end) } else { end }
        });
        let min = corners.into_iter().fold(Vec3::MAX, Vec3::min);
        let max = corners.into_iter().fold(Vec3::MIN, Vec3::max);
        ShadowVolume { frustum: crate::camera::Frustum::new(view_proj), corners, min, max }
    }
}

impl ShadowVolume {
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (self.min, self.max)
    }

    /// The cheap test before `overlap`: whether the boxes meet at all.
    pub fn near(&self, (min, max): (Vec3, Vec3)) -> bool {
        min.cmple(self.max).all() && max.cmpge(self.min).all()
    }

    /// The box in which the ground of a box can take the shadow. The volume leans, so its own box is far larger than
    /// the part at the height of the ground: it is cut to the box one axis at a time.
    pub fn overlap(&self, (mut min, mut max): (Vec3, Vec3)) -> Option<(Vec3, Vec3)> {
        if !self.frustum.contains_box(min, max) { return None; }
        for axis in [2, 0, 1] {
            let (low, high) = (min[axis], max[axis]);
            let (mut cut_min, mut cut_max) = (Vec3::MAX, Vec3::MIN);
            let mut add = |point: Vec3| (cut_min, cut_max) = (cut_min.min(point), cut_max.max(point));
            for i in 0..4 {
                for (a, b) in [(i, i + 4), (i, (i + 1) % 4), (i + 4, (i + 1) % 4 + 4)] {
                    let (a, b) = (self.corners[a], self.corners[b]);
                    for point in [a, b] {
                        if (low..=high).contains(&point[axis]) { add(point); }
                    }
                    for side in [low, high] {
                        if (a[axis] < side) != (b[axis] < side) {
                            let mut cut = a.lerp(b, (side - a[axis]) / (b[axis] - a[axis]));
                            // Rounding would put the cut beside a flat floor, whose box has no height, and leave nothing.
                            cut[axis] = side;
                            add(cut);
                        }
                    }
                }
            }
            (min, max) = (min.max(cut_min), max.min(cut_max));
            if min.cmpgt(max).any() { return None; }
        }
        self.frustum.contains_box(min, max).then_some((min, max))
    }
}

/// The view of an actor from its light, which is in `direction` (Engine `UShadowBitmapMaterial::Get` 106acec0).
pub fn projection(origin: Vec3, radius: f32, direction: Vec3, distance: f32) -> Projection {
    let direction = direction.normalize_or_zero();
    let fov_deg = (2.0 * radius + 160.0).atan2(distance).to_degrees() + 5.0;
    let draw_scale = distance * (0.5 * fov_deg.to_radians()).tan() / 128.0;
    let camera = origin + direction * distance;
    let camera_model = crate::camera::Camera { eye: camera, target: origin, fov_x_deg: fov_deg, near: 1.0, far: distance * 2.0 };
    let up = if direction.truncate() == Vec2::ZERO { Vec3::X } else { Vec3::Z };
    let view = glam::camera::lh::view::look_at_mat4(camera, origin, up);
    let view_proj = camera_model.projection(1.0) * view;
    // The rows of a texture go down.
    let texture_bias = Mat4::from_cols(
        Vec4::new(0.5, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -0.5, 0.0, 0.0),
        Vec4::ZERO,
        Vec4::new(0.5, 0.5, 1.0, 1.0 / distance),
    );
    let mut texture_matrix = texture_bias * view_proj;
    texture_matrix.w_axis.w -= 1.0;
    let normal_matrix = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * Mat4::from_mat3(Mat3::from_mat4(view));
    Projection { origin, camera, direction, distance, fov_deg, draw_scale, view_proj, texture_matrix, normal_matrix }
}
