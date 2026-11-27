//! `Enhancements::sun_shadows`: one orthographic shadow map of the sun (the depth of what stands between the
//! scene's focus and the sun) and the box of the world it covers. The map is driven like a camera: the depth-only
//! pipelines of `sun_shadow.wgsl` rasterize the casters with `camera.view_proj` = `SunLight::view_proj`, and
//! `shader_common.wgsl`'s `sun_shadow` looks the receiving point up by the same matrix, carried in
//! `EnvironmentUniform::sun_map`.
use glam::{Mat4, Vec3, Vec4};

/// How much of the sun term a full shadow takes away. The original lights interiors with the same unshadowed sun
/// term as the open air (the sun "shines through the roof"), so a shadow at full strength leaves rooms far darker
/// than they were drawn to be. It travels to the shader as the on-flag of the feature: zero is off.
pub const STRENGTH: f32 = 0.6;
/// Side of the square shadow map, in texels.
pub const SUN_SHADOW_MAP: u32 = 4096;
/// Half extent of the covered box, perpendicular to the sun direction, in world units: the box spans
/// `2 * SUN_SHADOW_EXTENT` across the focus.
pub const SUN_SHADOW_EXTENT: f32 = 2500.0;
/// How far back from the focus the light camera sits, along the sun direction (the map's depth starts there).
/// Tall buildings and hills stand between the box and the sky only through this much light travel.
pub const SUN_SHADOW_BACK: f32 = 8000.0;
/// How far past the focus the map's depth reaches: it sees hills and basements this deep below the focus.
pub const SUN_SHADOW_FAR: f32 = 16000.0;
/// World units a surface is pushed toward the sun before its shadow lookup, per unit of slope; a flat surface
/// facing the sun gets this much, one leaning away gets more (`shader_common.wgsl` adds the slope factor). Two
/// texels: the lookups of a flat receiver tap up to one and a half texels around themselves, and a ground plane
/// leaning out of the light frame changes its own depth by up to a texel of slope per texel of distance.
pub const SUN_SHADOW_BIAS: f32 = 2.5;
/// The part of the box's half extent over which the shadow fades out to none: outside it no shadow, from there
/// inward it grows to full, so the end of the map has no hard line.
pub const SUN_SHADOW_FADE_BAND: f32 = 0.15;

/// The sun's light of one frame: its ortho projection over the covered box and the axes the caster culling needs.
#[derive(Clone, Copy, Debug)]
pub struct SunLight {
    /// World to the map's clip space, to be rasterized with the depth-only pipelines and looked up by
    /// `sun_shadow` in the shading shaders.
    pub view_proj: Mat4,
    /// World to the light's own space (`x`/`y` across the box, `z` along the sun's travel), for the caster test.
    pub view: Mat4,
    /// The light camera, `SUN_SHADOW_BACK` behind the focus.
    pub eye: Vec3,
    /// World units per shadow-map texel; also the meaning of the bias.
    pub texel: f32,
}

impl SunLight {
    pub(crate) fn new(focus: Vec3, sun_dir: Vec3) -> SunLight {
        let direction = sun_dir.normalize_or(Vec3::Z);
        let up = if direction.z.abs() < 0.999 { Vec3::Z } else { Vec3::Y };
        // The light's own frame: `z` along the travel of the light, `x` across it.
        let forward = direction;
        let right = up.cross(forward).normalize_or(Vec3::Y);
        let upper = forward.cross(right);
        let texel = 2.0 * SUN_SHADOW_EXTENT / SUN_SHADOW_MAP as f32;
        // The box is centred on the focus, whose `x`/`y` are snapped to whole texels, so a focus that moves by
        // less than a texel keeps the same box and the shadows do not shimmer.
        let in_light = |point: Vec3| Vec3::new(right.dot(point), upper.dot(point), forward.dot(point));
        let offset = in_light(focus).truncate();
        let snapped = (offset / texel).round() * texel - offset;
        let eye = focus - forward * SUN_SHADOW_BACK + right * snapped.x + upper * snapped.y;
        // The matrix turns world points into light-space coordinates, so its rows carry the light frame; stored
        // column-major, that is the frame's transpose over the columns, with the light camera as the fourth one.
        let view = Mat4::from_cols(
            Vec4::new(right.x, upper.x, forward.x, 0.0),
            Vec4::new(right.y, upper.y, forward.y, 0.0),
            Vec4::new(right.z, upper.z, forward.z, 0.0),
            Vec4::new(-right.dot(eye), -upper.dot(eye), -forward.dot(eye), 1.0),
        );
        let projection = Mat4::from_cols(
            Vec4::new(1.0 / SUN_SHADOW_EXTENT, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 1.0 / SUN_SHADOW_EXTENT, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0 / SUN_SHADOW_FAR, 0.0),
            Vec4::new(0.0, 0.0, 0.0, 1.0),
        );
        SunLight { view_proj: projection * view, view, eye, texel }
    }

    /// Whether a sphere of the world touches the covered box, in the light's own space.
    pub fn covers(&self, center: Vec3, radius: f32) -> bool {
        let at = self.view.transform_point3(center);
        at.x.abs() <= SUN_SHADOW_EXTENT + radius
            && at.y.abs() <= SUN_SHADOW_EXTENT + radius
            && at.z >= -radius
            && at.z <= SUN_SHADOW_FAR + radius
    }
}

/// The `(flag, texel size, slope bias, edge fade band)` vector `EnvironmentUniform::sun_shadow` carries to the
/// shaders.
pub fn sun_shadow_params() -> [f32; 4] {
    [STRENGTH, 1.0 / SUN_SHADOW_MAP as f32, SUN_SHADOW_BIAS / SUN_SHADOW_FAR, SUN_SHADOW_FADE_BAND]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noon_dir() -> Vec3 {
        Vec3::new(0.4330127, 0.6495191, -0.625).normalize()
    }

    #[test]
    fn the_focus_lands_within_a_texel_of_the_middle_of_the_map() {
        let focus = Vec3::new(46865.0, 51807.0, -2850.0);
        let light = SunLight::new(focus, noon_dir());
        let ndc = light.view_proj * focus.extend(1.0);
        let ndc = ndc.truncate() / ndc.w;
        let texel_ndc = light.texel / SUN_SHADOW_EXTENT;
        assert!(ndc.x.abs() <= texel_ndc && ndc.y.abs() <= texel_ndc, "{ndc:?}");
    }

    #[test]
    fn a_focus_that_moves_by_less_than_a_texel_keeps_the_same_box() {
        let focus = Vec3::new(46865.0, 51807.0, -2850.0);
        let light = SunLight::new(focus, noon_dir());
        let small = y_axis(focus) * 0.1;
        let moved = SunLight::new(focus + small, noon_dir());
        assert_eq!(light.view_proj, moved.view_proj);
        let big = SunLight::new(focus + y_axis(focus) * 3.0 * light.texel, noon_dir());
        assert_ne!(light.view_proj, big.view_proj);
    }

    fn y_axis(focus: Vec3) -> Vec3 {
        let light = SunLight::new(focus, noon_dir());
        // The light frame's `upper`, straight out of the view's middle row.
        Vec3::new(light.view.x_axis.y, light.view.y_axis.y, light.view.z_axis.y)
    }

    #[test]
    fn the_map_reaches_up_to_the_sky_over_the_focus_and_down_below_it() {
        let focus = Vec3::new(46865.0, 51807.0, -2850.0);
        let dir = noon_dir();
        let light = SunLight::new(focus, dir);
        // The sun sits over +z, so a point above the focus arrives sooner in light travel than the focus itself,
        // and one below leaves later; both must stay within the map's depth.
        let above = (light.view * (focus + 2000.0 * Vec3::Z).extend(1.0)).z;
        let middle = (light.view * focus.extend(1.0)).z;
        let below = (light.view * (focus - 2000.0 * Vec3::Z).extend(1.0)).z;
        assert!(above < middle && middle < below, "{above} {middle} {below}");
        assert!(above > 0.0 && below < SUN_SHADOW_FAR);
        assert!(light.covers(focus + 2000.0 * Vec3::Z, 0.0));
        assert!(light.covers(focus - 2000.0 * Vec3::Z, 0.0));
        assert!(!light.covers(focus + (SUN_SHADOW_EXTENT + 3000.0) * Vec3::X, 0.0));
    }

    #[test]
    fn a_zenith_sun_still_picks_a_perpendicular_frame() {
        let focus = Vec3::new(0.0, 0.0, 0.0);
        let light = SunLight::new(focus, Vec3::new(0.0, 0.001, -1.0));
        let ndc = light.view_proj * (focus + 100.0 * Vec3::Z).extend(1.0);
        assert!(ndc.w > 0.0 && ndc.z / ndc.w > 0.0 && ndc.z / ndc.w < 1.0);
    }
}
