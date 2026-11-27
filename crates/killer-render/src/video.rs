#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GammaSettings {
    pub gamma: f32,
    pub brightness: f32,
    pub contrast: f32,
}

impl GammaSettings {
    pub fn ramp(self) -> [u16; 256] {
        std::array::from_fn(|index| {
            let power = (index as f64 * f64::from(f32::from_bits(0x3b808081))).powf(1.0 / f64::from(self.gamma));
            let value = ((f64::from(self.contrast) + 0.5) * power * 65535.0
                + (f64::from(self.brightness) - 0.5) * 32768.0
                - f64::from(self.contrast) * 32768.0
                + 16384.0) as f32;
            let rounded = (f64::from(value) + 0.5).floor();
            if !rounded.is_finite() || rounded < f64::from(i32::MIN) || rounded >= 2147483648.0 {
                0
            } else {
                (rounded as i32).clamp(0, 65535) as u16
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureFiltering {
    pub trilinear: bool,
    pub mipmaps: bool,
    /// Maximum anisotropy; 1 is the original client's plain trilinear filtering.
    pub anisotropy: u16,
}

pub const MAX_ANISOTROPY: u16 = 16;

impl TextureFiltering {
    pub fn sampler(self, address: wgpu::AddressMode) -> wgpu::SamplerDescriptor<'static> {
        let filter = if self.trilinear { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest };
        wgpu::SamplerDescriptor {
            address_mode_u: address,
            address_mode_v: address,
            mag_filter: filter,
            min_filter: filter,
            mipmap_filter: if self.trilinear {
                wgpu::MipmapFilterMode::Linear
            } else {
                wgpu::MipmapFilterMode::Nearest
            },
            lod_max_clamp: if self.mipmaps { 32.0 } else { 0.0 },
            anisotropy_clamp: if self.trilinear { self.anisotropy.clamp(1, MAX_ANISOTROPY) } else { 1 },
            ..Default::default()
        }
    }
}

pub fn multisample_capability(adapter: &wgpu::Adapter, device: &wgpu::Device) -> i32 {
    let flags = |format: wgpu::TextureFormat| {
        if device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES) {
            adapter.get_texture_format_features(format).flags
        } else {
            format.guaranteed_format_features(device.features()).flags
        }
    };
    let color = flags(crate::pipeline::COLOR_FORMAT);
    let depth = flags(crate::pipeline::DEPTH_FORMAT);
    if !color.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
        || !color.sample_count_supported(2)
        || !depth.sample_count_supported(2)
    {
        return 0;
    }
    if color.sample_count_supported(4) && depth.sample_count_supported(4) { 2 } else { 1 }
}

/// Rendering options the original client does not have. The defaults leave the original picture untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enhancements {
    /// Maximum anisotropy of the world samplers; 1 turns it off.
    pub anisotropy: u16,
    /// Sample count used instead of the client's own antialiasing option; 0 follows the option.
    pub multisample: u32,
    /// Alpha-tested materials write their edge as multisample coverage.
    pub alpha_to_coverage: bool,
    pub fxaa: bool,
    /// Scene resolution relative to the output; the interface stays at the output resolution.
    pub render_scale: f32,
    /// Contrast-adaptive sharpening of the finished scene, from 0 (off) to 1.
    pub sharpen: f32,
    /// Screen-space ambient occlusion.
    pub ambient_occlusion: bool,
    /// Point lights on characters are evaluated per pixel instead of per vertex.
    pub pixel_lights: bool,
    /// Particles fade out where they meet the scene instead of cutting into it.
    pub soft_particles: bool,
    /// Multiplier of the distances at which meshes switch to their coarser levels of detail.
    pub lod_scale: f32,
    /// Shadows cast by the sun from a shadow map.
    pub sun_shadows: bool,
    /// Relief derived from the surface's own base texture: its luminance stands in for a height and perturbs the
    /// shading normal (the surface-gradient method, which needs no tangents), and the baked lightmap kinds answer
    /// to it as well. No extra textures exist for this; the game's own maps carry no normal maps.
    pub normal_maps: bool,
    /// Static meshes whose cards blend by alpha (tree crowns) are drawn as cutouts instead. Read when a scene is
    /// uploaded, so a change takes effect on the next load.
    pub foliage_cutout: bool,
    /// Skinned meshes (characters, monsters) are subdivided this many times when they are uploaded, rounding
    /// low-polygon silhouettes along their vertex normals; 0 keeps the original client's meshes. Read when a model
    /// is uploaded, so a change takes effect for models loaded after it.
    pub model_smoothing: u32,
}

impl Default for Enhancements {
    fn default() -> Self {
        Self {
            anisotropy: 1,
            multisample: 0,
            alpha_to_coverage: false,
            fxaa: false,
            render_scale: 1.0,
            sharpen: 0.0,
            ambient_occlusion: false,
            pixel_lights: false,
            soft_particles: false,
            lod_scale: 1.0,
            sun_shadows: false,
            normal_maps: false,
            foliage_cutout: false,
            model_smoothing: 0,
        }
    }
}

pub const RENDER_SCALE_RANGE: (f32, f32) = (0.5, 2.0);
pub const LOD_SCALE_RANGE: (f32, f32) = (1.0, 8.0);
pub const SAMPLE_COUNTS: [u32; 4] = [1, 2, 4, 8];

impl Enhancements {
    pub fn sanitized(self) -> Self {
        Self {
            anisotropy: self.anisotropy.clamp(1, MAX_ANISOTROPY),
            multisample: SAMPLE_COUNTS.into_iter().rev().find(|count| *count > 1 && *count <= self.multisample).unwrap_or(0),
            render_scale: if self.render_scale.is_finite() {
                self.render_scale.clamp(RENDER_SCALE_RANGE.0, RENDER_SCALE_RANGE.1)
            } else {
                1.0
            },
            sharpen: if self.sharpen.is_finite() { self.sharpen.clamp(0.0, 1.0) } else { 0.0 },
            lod_scale: if self.lod_scale.is_finite() { self.lod_scale.clamp(LOD_SCALE_RANGE.0, LOD_SCALE_RANGE.1) } else { 1.0 },
            model_smoothing: self.model_smoothing.min(killer_assets::mesh_smoothing::MAX_LEVELS),
            ..self
        }
    }
}

pub fn scaled_size(size: (u32, u32), scale: f32, limit: u32) -> (u32, u32) {
    let axis = |value: u32| ((value.max(1) as f32 * scale).round() as u32).clamp(1, limit.max(1));
    (axis(size.0), axis(size.1))
}

/// The entries of `SAMPLE_COUNTS` a scene of this colour format can be rendered and resolved with, one bit per count.
pub fn sample_count_mask(adapter: Option<&wgpu::Adapter>, device: &wgpu::Device, color: wgpu::TextureFormat) -> u32 {
    let flags = |format: wgpu::TextureFormat| match adapter {
        Some(adapter) if device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES) => {
            adapter.get_texture_format_features(format).flags
        }
        _ => format.guaranteed_format_features(device.features()).flags,
    };
    let (color, depth) = (flags(color), flags(crate::pipeline::DEPTH_FORMAT));
    let resolves = color.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE);
    SAMPLE_COUNTS
        .into_iter()
        .filter(|count| *count == 1 || (resolves && color.sample_count_supported(*count) && depth.sample_count_supported(*count)))
        .fold(0, |mask, count| mask | count)
}

pub fn highest_sample_count(mask: u32, wanted: u32) -> u32 {
    SAMPLE_COUNTS.into_iter().rev().find(|count| *count <= wanted && mask & count != 0).unwrap_or(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SceneFrameKey {
    pub size: (u32, u32),
    pub samples: u32,
    pub format: wgpu::TextureFormat,
    /// The scene is read back as a texture, to be resampled to the output size.
    pub sampled: bool,
    /// The depth is read back as a texture, to hand it to the interface pass.
    pub depth_sampled: bool,
}

/// The targets a scene is rasterised into when it does not go straight to the output: multisampled, or at another
/// resolution.
pub(crate) struct SceneFrame {
    pub key: SceneFrameKey,
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    /// The single-sample image of a multisampled scene that still has to be resampled.
    pub resolved: Option<wgpu::TextureView>,
}

impl SceneFrame {
    pub fn new(device: &wgpu::Device, key: SceneFrameKey) -> Self {
        let texture = |format, sample_count, sampled: bool| {
            let binding = if sampled { wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::empty() };
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("video scene"),
                    size: wgpu::Extent3d { width: key.size.0.max(1), height: key.size.1.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | binding,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        Self {
            key,
            color: texture(key.format, key.samples, key.sampled && key.samples == 1),
            depth: texture(crate::pipeline::DEPTH_FORMAT, key.samples, key.depth_sampled),
            resolved: (key.sampled && key.samples > 1).then(|| texture(key.format, 1, true)),
        }
    }
}

pub fn first_texture_mip(width: u32, height: u32, detail: i32, minimum: i32, maximum: i32) -> usize {
    let mut level = if detail < minimum {
        minimum
    } else if detail < maximum {
        detail
    } else {
        maximum
    };
    while level > 0 && (width >> (level as u32 & 31)) < 64 && (height >> (level as u32 & 31)) < 64 {
        level -= 1;
    }
    level.max(minimum).max(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_gamma_10012190_maps_all_256_entries() {
        let identity = GammaSettings { gamma: 1.0, brightness: 0.5, contrast: 0.5 }.ramp();
        for (index, value) in identity.into_iter().enumerate() {
            assert_eq!(value, index as u16 * 257);
        }
        for gamma in [1.2, 1.0, 0.8, 0.6, 0.4] {
            let ramp = GammaSettings { gamma, brightness: 0.8, contrast: 0.7 }.ramp();
            assert!(ramp.windows(2).all(|pair| pair[0] <= pair[1]));
            assert_eq!(ramp[255], 65535);
        }
        assert_eq!(GammaSettings { gamma: f32::NAN, brightness: 0.5, contrast: 0.5 }.ramp(), [0; 256]);
    }

    #[test]
    fn first_mip_106f5800_preserves_small_textures_and_minimum() {
        for width in [1, 16, 32, 64, 128, 256, 512, 1024] {
            for height in [1, 16, 32, 64, 128, 256, 512, 1024] {
                for detail in 0..=2 {
                    let mip = first_texture_mip(width, height, detail, 0, 10);
                    assert!(mip == 0 || (width >> mip) >= 64 || (height >> mip) >= 64);
                    assert!(mip <= detail as usize);
                    if mip < detail as usize {
                        assert!((width >> (mip + 1)) < 64 && (height >> (mip + 1)) < 64);
                    }
                }
            }
        }
        assert_eq!(first_texture_mip(32, 32, 0, 2, 5), 2);
        assert_eq!(first_texture_mip(1024, 1024, 9, 0, 2), 2);
        assert_eq!(first_texture_mip(256, 16, 2, 0, 8), 2);
    }

    #[test]
    fn trilinear_10010580_changes_all_three_filters() {
        for trilinear in [false, true] {
            for mipmaps in [false, true] {
                let sampler = TextureFiltering { trilinear, mipmaps, anisotropy: 1 }.sampler(wgpu::AddressMode::Repeat);
                let filter = if trilinear { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest };
                assert_eq!(sampler.mag_filter, filter);
                assert_eq!(sampler.min_filter, filter);
                assert_eq!(
                    sampler.mipmap_filter,
                    if trilinear { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest }
                );
                assert_eq!(sampler.lod_max_clamp == 0.0, !mipmaps);
                assert_eq!(sampler.anisotropy_clamp, 1);
            }
        }
    }

    #[test]
    fn anisotropy_needs_linear_filters_and_stays_in_range() {
        let clamp = |trilinear, anisotropy| {
            TextureFiltering { trilinear, mipmaps: true, anisotropy }.sampler(wgpu::AddressMode::Repeat).anisotropy_clamp
        };
        assert_eq!(clamp(true, 8), 8);
        assert_eq!(clamp(true, 0), 1);
        assert_eq!(clamp(true, 64), MAX_ANISOTROPY);
        assert_eq!(clamp(false, 16), 1);
    }

    #[test]
    fn enhancements_default_to_the_original_picture_and_clamp_bad_values() {
        let default = Enhancements::default();
        assert_eq!(default.sanitized(), default);
        assert_eq!((default.anisotropy, default.multisample, default.render_scale), (1, 0, 1.0));
        let wild = Enhancements {
            anisotropy: 99, multisample: 7, alpha_to_coverage: true, fxaa: true, render_scale: 9.0, sharpen: 3.0,
            lod_scale: 99.0, model_smoothing: 9, ..default
        };
        assert_eq!(
            wild.sanitized(),
            Enhancements {
                anisotropy: 16, multisample: 4, render_scale: 2.0, sharpen: 1.0, lod_scale: 8.0, model_smoothing: 1,
                ..wild
            }
        );
        assert_eq!((default.foliage_cutout, default.model_smoothing), (false, 0));
        assert_eq!(Enhancements { model_smoothing: 3, ..default }.sanitized().model_smoothing, 1);
        assert_eq!(Enhancements { sharpen: f32::NAN, lod_scale: 0.2, ..default }.sanitized(), default);
        assert_eq!(Enhancements { multisample: 1, render_scale: f32::NAN, ..default }.sanitized(), default);
        assert_eq!(Enhancements { multisample: 64, ..default }.sanitized().multisample, 8);
        assert_eq!(Enhancements { render_scale: 0.1, ..default }.sanitized().render_scale, 0.5);
    }

    #[test]
    fn scaled_size_rounds_and_respects_the_texture_limit() {
        assert_eq!(scaled_size((1920, 1080), 1.0, 8192), (1920, 1080));
        assert_eq!(scaled_size((1920, 1080), 1.5, 8192), (2880, 1620));
        assert_eq!(scaled_size((1921, 1081), 0.5, 8192), (961, 541));
        assert_eq!(scaled_size((3840, 2160), 2.0, 4096), (4096, 4096));
        assert_eq!(scaled_size((0, 1), 0.5, 8192), (1, 1));
    }

    #[test]
    fn highest_sample_count_falls_back_to_what_the_format_supports() {
        assert_eq!(highest_sample_count(1 | 4, 8), 4);
        assert_eq!(highest_sample_count(1 | 4, 2), 1);
        assert_eq!(highest_sample_count(1 | 2 | 4 | 8, 8), 8);
        assert_eq!(highest_sample_count(1, 4), 1);
    }
}
