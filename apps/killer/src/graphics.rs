//! Rendering options the original client does not have: `killer_render::video::Enhancements` and the texture pack
//! (`killer_assets::texture_pack`). They live in `graphics.ini` beside the other preferences; a command-line flag
//! overrides its key and is saved back, like `--hud`.
use killer_render::video::Enhancements;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub enhancements: Enhancements,
    /// Folder of replacement textures.
    pub texture_pack: Option<PathBuf>,
    /// The largest side a pack texture is used at (`texture_pack::set_max_size`), 0 for its full size.
    pub texture_pack_max_size: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overrides {
    pub anisotropy: Option<u16>,
    pub msaa: Option<u32>,
    pub alpha_to_coverage: Option<bool>,
    pub fxaa: Option<bool>,
    pub render_scale: Option<f32>,
    pub sharpen: Option<f32>,
    pub ambient_occlusion: Option<bool>,
    pub pixel_lights: Option<bool>,
    pub soft_particles: Option<bool>,
    pub lod_scale: Option<f32>,
    pub sun_shadows: Option<bool>,
    pub normal_maps: Option<bool>,
    pub foliage_cutout: Option<bool>,
    pub model_smoothing: Option<u32>,
    /// A folder, or `off` to stop using a pack.
    pub texture_pack: Option<String>,
    pub texture_pack_max_size: Option<u32>,
}

/// What a texture pack value names: nothing for an empty value or `off`.
fn pack_folder(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    (!value.is_empty() && !value.eq_ignore_ascii_case("off")).then(|| PathBuf::from(value))
}

impl Overrides {
    fn apply(&self, saved: &Settings) -> Settings {
        let old = saved.enhancements;
        let enhancements = Enhancements {
            anisotropy: self.anisotropy.unwrap_or(old.anisotropy),
            multisample: self.msaa.unwrap_or(old.multisample),
            alpha_to_coverage: self.alpha_to_coverage.unwrap_or(old.alpha_to_coverage),
            fxaa: self.fxaa.unwrap_or(old.fxaa),
            render_scale: self.render_scale.unwrap_or(old.render_scale),
            sharpen: self.sharpen.unwrap_or(old.sharpen),
            ambient_occlusion: self.ambient_occlusion.unwrap_or(old.ambient_occlusion),
            pixel_lights: self.pixel_lights.unwrap_or(old.pixel_lights),
            soft_particles: self.soft_particles.unwrap_or(old.soft_particles),
            lod_scale: self.lod_scale.unwrap_or(old.lod_scale),
            sun_shadows: self.sun_shadows.unwrap_or(old.sun_shadows),
            normal_maps: self.normal_maps.unwrap_or(old.normal_maps),
            foliage_cutout: self.foliage_cutout.unwrap_or(old.foliage_cutout),
            model_smoothing: self.model_smoothing.unwrap_or(old.model_smoothing),
        };
        Settings {
            enhancements: enhancements.sanitized(),
            texture_pack: match &self.texture_pack {
                Some(value) => pack_folder(value),
                None => saved.texture_pack.clone(),
            },
            texture_pack_max_size: self.texture_pack_max_size.unwrap_or(saved.texture_pack_max_size),
        }
    }
}

pub fn parse(text: &str) -> Settings {
    let mut value = Enhancements::default();
    let mut texture_pack = None;
    let mut texture_pack_max_size = 0;
    for line in text.lines() {
        let Some((key, raw)) = line.split_once('=') else { continue };
        let raw = raw.trim();
        let on = raw == "true";
        match key.trim() {
            "anisotropy" => value.anisotropy = raw.parse().unwrap_or(value.anisotropy),
            "msaa" => value.multisample = raw.parse().unwrap_or(value.multisample),
            "alpha_to_coverage" => value.alpha_to_coverage = on,
            "fxaa" => value.fxaa = on,
            "render_scale" => value.render_scale = raw.parse().unwrap_or(value.render_scale),
            "sharpen" => value.sharpen = raw.parse().unwrap_or(value.sharpen),
            "ambient_occlusion" => value.ambient_occlusion = on,
            "pixel_lights" => value.pixel_lights = on,
            "soft_particles" => value.soft_particles = on,
            "lod_scale" => value.lod_scale = raw.parse().unwrap_or(value.lod_scale),
            "sun_shadows" => value.sun_shadows = on,
            "normal_maps" => value.normal_maps = on,
            "foliage_cutout" => value.foliage_cutout = on,
            "model_smoothing" => value.model_smoothing = raw.parse().unwrap_or(value.model_smoothing),
            "texture_pack" => texture_pack = pack_folder(raw),
            "texture_pack_max_size" => texture_pack_max_size = raw.parse().unwrap_or(texture_pack_max_size),
            _ => {}
        }
    }
    Settings { enhancements: value.sanitized(), texture_pack, texture_pack_max_size }
}

pub fn text(settings: &Settings) -> String {
    let value = settings.enhancements;
    let pack = settings.texture_pack.as_deref().map(|path| path.display().to_string()).unwrap_or_default();
    [
        format!("anisotropy={}", value.anisotropy),
        format!("msaa={}", value.multisample),
        format!("alpha_to_coverage={}", value.alpha_to_coverage),
        format!("fxaa={}", value.fxaa),
        format!("render_scale={}", value.render_scale),
        format!("sharpen={}", value.sharpen),
        format!("ambient_occlusion={}", value.ambient_occlusion),
        format!("pixel_lights={}", value.pixel_lights),
        format!("soft_particles={}", value.soft_particles),
        format!("lod_scale={}", value.lod_scale),
        format!("sun_shadows={}", value.sun_shadows),
        format!("normal_maps={}", value.normal_maps),
        format!("foliage_cutout={}", value.foliage_cutout),
        format!("model_smoothing={}", value.model_smoothing),
        format!("texture_pack={pack}"),
        format!("texture_pack_max_size={}", settings.texture_pack_max_size),
    ]
    .join("\n")
        + "\n"
}

const FILE_NAME: &str = "graphics.ini";

pub fn save(settings: &Settings) -> std::io::Result<()> {
    killer_platform::config::set_ini_text(FILE_NAME, &text(settings))
}

pub fn load() -> Settings {
    killer_platform::config::ini_text(FILE_NAME).as_deref().map(parse).unwrap_or_default()
}

/// The saved options with the command line's on top; what the command line changed is saved.
pub fn configure(overrides: &Overrides) -> Settings {
    let saved = load();
    let settings = overrides.apply(&saved);
    if settings != saved
        && let Err(error) = save(&settings)
    {
        log::warn!("graphics.ini: {error}");
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Enhancements {
        Enhancements {
            anisotropy: 16,
            multisample: 4,
            alpha_to_coverage: true,
            fxaa: true,
            render_scale: 1.5,
            sharpen: 0.5,
            ambient_occlusion: true,
            pixel_lights: true,
            soft_particles: true,
            lod_scale: 4.0,
            sun_shadows: true,
            normal_maps: true,
            foliage_cutout: true,
            model_smoothing: 1,
        }
    }

    #[test]
    fn a_missing_or_empty_file_is_the_original_picture() {
        assert_eq!(parse(""), Settings::default());
        assert_eq!(parse("unknown=1\nnonsense\nanisotropy=abc\ntexture_pack=\n"), Settings::default());
        assert_eq!(parse("texture_pack=off"), Settings::default());
    }

    #[test]
    fn the_file_round_trips_and_bad_values_are_clamped() {
        let settings = Settings { enhancements: full(), texture_pack: Some(PathBuf::from(r"D:\packs\elven x4")), texture_pack_max_size: 1024 };
        assert_eq!(parse(&text(&settings)), settings);
        assert_eq!(parse(&text(&Settings::default())), Settings::default());
        let wild = parse("anisotropy = 400\nmsaa = 3\nrender_scale = 12\nfxaa = yes\nsharpen = 7\nlod_scale = 0\nmodel_smoothing = 9\n");
        assert_eq!(wild.enhancements, Enhancements { anisotropy: 16, multisample: 2, render_scale: 2.0, sharpen: 1.0, model_smoothing: 1, ..Default::default() });
    }

    #[test]
    fn a_file_from_before_an_option_existed_leaves_that_option_off() {
        let old = parse("anisotropy=16\nmsaa=4\nalpha_to_coverage=true\nfxaa=false\nrender_scale=1.5\n");
        let expected = Enhancements { anisotropy: 16, multisample: 4, alpha_to_coverage: true, render_scale: 1.5, ..Default::default() };
        assert_eq!(old, Settings { enhancements: expected, ..Default::default() });
    }

    #[test]
    fn the_command_line_overrides_only_the_keys_it_names() {
        let saved = Settings { enhancements: full(), texture_pack: Some(PathBuf::from("pack")), texture_pack_max_size: 1024 };
        assert_eq!(Overrides::default().apply(&saved), saved);
        let overrides = Overrides { msaa: Some(0), fxaa: Some(false), render_scale: Some(0.1), ambient_occlusion: Some(false), lod_scale: Some(2.0), model_smoothing: Some(1), ..Default::default() };
        let expected = Enhancements { multisample: 0, fxaa: false, render_scale: 0.5, ambient_occlusion: false, lod_scale: 2.0, model_smoothing: 1, ..full() };
        assert_eq!(overrides.apply(&saved), Settings { enhancements: expected, ..saved.clone() });
        let off = Overrides { texture_pack: Some("off".into()), ..Default::default() };
        assert_eq!(off.apply(&saved).texture_pack, None);
        let other = Overrides { texture_pack: Some("other".into()), ..Default::default() };
        assert_eq!(other.apply(&saved).texture_pack, Some(PathBuf::from("other")));
        let full_size = Overrides { texture_pack_max_size: Some(0), ..Default::default() };
        assert_eq!(full_size.apply(&saved), Settings { texture_pack_max_size: 0, ..saved.clone() });
    }
}
