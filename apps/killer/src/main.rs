mod app;
mod camera;
mod cursor;
mod download;
mod characters;
mod level_up;
mod item_effects;
mod stealth;
mod gpu;
mod graphics;
mod ui_graphics;
mod splash;
mod ground;
mod ignored;
mod joystick;
mod interlude_script;
mod touch_hud;
mod ui_interlude;
mod input;
mod wheel;
mod loader;
mod notifies;
mod ambient_sound;
mod world_sound;
mod skill_sound;
mod lobby_c4;
mod hud_h5;
mod hud_h5_social;
mod hud_h5_system;
mod hud_h5_windows;
mod lobby_h5;
#[cfg(not(target_arch = "wasm32"))]
mod ping_cache;
mod server_ping;
mod items;
mod fishing_host;
mod water_rings;
mod server_objects;
mod vehicles;
mod landmark;
mod abnormal_host;
mod appendix_effects;
mod pawn_effects;
mod quest_arrow;
mod lobby;
mod pace;
#[cfg(test)]
mod parity;
mod profile;
mod scene_cache;
mod tiles;
mod trace;
mod walk_world;
mod zone_music;
mod ui;
mod ui2d;
mod ui_keys;
mod ui_key_routes;
#[cfg(test)]
mod ui_port_audit;
mod ui_options;
mod ui_option_config;
mod ui_option_apply;
pub mod ui_audio;
mod ui_audio_host;
pub mod ui_video;
pub mod ui_initialize;
mod ui_initialize_run;
mod ui_status_resize;
mod ui_windows_info;
mod ui_shop;
mod ui_trade;
mod ui_hero_tower;
mod ui_olympiad;
mod ui_broadcast;
mod ui_messenger;
mod ui_petition;
mod ui_manor_setting;
mod ui_multisell;
mod ui_macros;
mod ui_henna;
mod ui_pet;
mod ui_special_maps;
mod ui_siege;
mod ui_ssq;
mod ui_minimized;
mod ui_theme;
mod ui_modern;
mod ui_modern_buffs;
mod ui_modern_windows;
mod ui_recipe;
mod ui_recipe_shop;
mod ui_tutorial;
mod ui_help;
mod ui_train;
mod touch;

use clap::Parser;
use std::path::PathBuf;
use winit::event_loop::{ControlFlow, EventLoop};

/// A portable install keeps every setting, as plain text, in its one `config.toml` beside the executable. The game
/// client's INI files (`l2.ini`, `Option.ini`, ...) and a `graphics.ini` / `hud.ini` of an earlier version found
/// beside it are taken into it the first time.
fn portable_config(dir: &std::path::Path, client: Option<&std::path::Path>) -> Box<dyn killer_platform::config::ConfigStore> {
    let mut config = match killer_platform::config::TomlConfig::open(dir.join("config.toml")) {
        Ok(config) => config,
        Err(error) => {
            log::error!("config.toml: {error}");
            return Box::new(killer_platform::config::LegacyConfig::new(Some(dir.to_path_buf())));
        }
    };
    let mut imported = false;
    for name in ["graphics.ini", "hud.ini"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            imported |= config.import_ini(name, &text);
        }
    }
    match client.map(killer_assets::client::settings_files).transpose() {
        Ok(files) => {
            for (name, text) in files.unwrap_or_default() {
                imported |= config.import_ini(&name, &text);
            }
        }
        Err(error) => log::warn!("config.toml: {error}"),
    }
    if imported && let Err(error) = config.save() {
        log::warn!("config.toml: {error}");
    }
    Box::new(config)
}

#[derive(Parser, Default)]
#[command(name = "killer", about = "Killer Client")]
struct Args {
    #[arg(long, value_parser = ["classic", "modern", "interlude"])]
    hud: Option<String>,
    #[arg(long, value_parser = ["c4", "interlude", "h5"], env = "KILLER_CHRONICLE")]
    chronicle: Option<String>,
    #[arg(long, env = "KILLER_BASE_CLIENT")]
    base_client: Option<PathBuf>,
    #[arg(long)]
    tile: Option<String>,
    #[arg(long, env = "KILLER_CLIENT_DIR")]
    client: Option<PathBuf>,
    #[arg(long, env = "KILLER_CLIENT_URL")]
    client_url: Option<String>,
    #[arg(long, env = "KILLER_CLIENT_TOKEN")]
    client_token: Option<String>,
    #[arg(long)]
    hour: Option<f32>,
    #[arg(long)]
    screenshot: Option<PathBuf>,
    #[arg(long, requires = "tile")]
    demo: bool,
    #[arg(long, requires = "demo", default_value_t = 300)]
    demo_crowd: usize,
    #[arg(long, conflicts_with = "tile")]
    lobby: Option<String>,
    /// Anisotropic texture filtering, 1 (off, as the original client) to 16. Like the other graphics flags below, it
    /// is saved to graphics.ini and stays in effect on later runs.
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..=16))]
    anisotropy: Option<u16>,
    /// Multisampling regardless of the in-game antialiasing option, also together with HDR and glow: 2, 4 or 8
    /// samples; 0 follows the in-game option again.
    #[arg(long, value_parser = ["0", "2", "4", "8"])]
    msaa: Option<String>,
    /// Smooth the edges of alpha-tested textures (foliage, fences, hair) when multisampling is on.
    #[arg(long, value_parser = ["on", "off"])]
    alpha_to_coverage: Option<String>,
    /// FXAA over the finished scene; works with HDR and glow, the interface stays sharp.
    #[arg(long, value_parser = ["on", "off"])]
    fxaa: Option<String>,
    /// Render the scene at this multiple of the window resolution, 0.5 to 2.0 (above 1.0 is supersampling); the
    /// interface stays at the window resolution.
    #[arg(long)]
    render_scale: Option<f32>,
    /// Sharpen the finished scene, 0 (off) to 1; brings back the crispness a render scale above 1 softens.
    #[arg(long)]
    sharpen: Option<f32>,
    /// Screen-space ambient occlusion: soft shading in corners and under objects.
    #[arg(long, value_parser = ["on", "off"])]
    ssao: Option<String>,
    /// Evaluate point lights on characters per pixel instead of per vertex.
    #[arg(long, value_parser = ["on", "off"])]
    pixel_lights: Option<String>,
    /// Fade particles out where they meet the scene instead of cutting into it.
    #[arg(long, value_parser = ["on", "off"])]
    soft_particles: Option<String>,
    /// Keep the detailed levels of meshes this many times farther away, 1 (as the original client) to 8.
    #[arg(long)]
    lod_scale: Option<f32>,
    /// Shadows cast by the sun.
    #[arg(long, value_parser = ["on", "off"])]
    sun_shadows: Option<String>,
    /// Shade surfaces with relief derived from their own texture: its luminance stands in for a height.
    #[arg(long, value_parser = ["on", "off"])]
    normal_maps: Option<String>,
    /// Draw tree crowns as cut-out leaves instead of the original's soft translucent cards (takes effect on load).
    #[arg(long, value_parser = ["on", "off"])]
    foliage_cutout: Option<String>,
    /// Subdivide character and monster meshes when they are loaded, rounding their silhouettes along the vertex
    /// normals: 0 keeps the original client's meshes, 1 smooths; takes effect for models loaded after the change.
    #[arg(long, value_parser = ["0", "1"])]
    model_smoothing: Option<String>,
    /// Start with the graphics window (Ctrl+Shift+G) open.
    #[arg(long)]
    graphics_window: bool,
    /// Folder of higher-resolution textures made with `killer-cli texture-pack`, used in place of the client's own
    /// textures of the same name; `off` stops using one.
    #[arg(long)]
    texture_pack: Option<String>,
    /// The largest side, in texels, the texture pack's textures are used at (1024 leaves out the largest level of
    /// a texture enlarged from 512 four times); 0 for their full size.
    #[arg(long)]
    texture_pack_max_size: Option<u32>,
}

impl Args {
    fn graphics(&self) -> graphics::Overrides {
        let switch = |value: &Option<String>| value.as_deref().map(|value| value == "on");
        graphics::Overrides {
            anisotropy: self.anisotropy,
            msaa: self.msaa.as_deref().and_then(|value| value.parse().ok()),
            alpha_to_coverage: switch(&self.alpha_to_coverage),
            fxaa: switch(&self.fxaa),
            render_scale: self.render_scale,
            sharpen: self.sharpen,
            ambient_occlusion: switch(&self.ssao),
            pixel_lights: switch(&self.pixel_lights),
            soft_particles: switch(&self.soft_particles),
            lod_scale: self.lod_scale,
            sun_shadows: switch(&self.sun_shadows),
            normal_maps: switch(&self.normal_maps),
            foliage_cutout: switch(&self.foliage_cutout),
            model_smoothing: self.model_smoothing.as_deref().and_then(|value| value.parse().ok()),
            texture_pack: self.texture_pack.clone(),
            texture_pack_max_size: self.texture_pack_max_size,
        }
    }
}

#[cfg(target_os = "ios")]
fn init_logging() {
    let mut builder = env_logger::Builder::new();
    builder.filter_level(log::LevelFilter::Info).filter_module("wgpu_hal", log::LevelFilter::Warn).filter_module("naga", log::LevelFilter::Warn);
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(file) = std::fs::File::create(PathBuf::from(home).join("Documents").join("killer.log"))
    {
        builder.target(env_logger::Target::Pipe(Box::new(file)));
    }
    builder.init();
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn init_logging() {
    // A portable install may run without a console: its log goes to `killer.log` beside the executable.
    let file = killer_assets::cache::portable_root()
        .and_then(|root| std::fs::File::create(root.join("killer.log")).ok());
    let Some(file) = file else {
        env_logger::init();
        return;
    };
    let mut builder = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"));
    builder.target(env_logger::Target::Pipe(Box::new(file))).init();
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
}

#[cfg(not(target_os = "android"))]
fn main() {
    init_logging();
    run(Args::parse(), EventLoop::new());
}

fn run(args: Args, event_loop: Result<EventLoop<()>, winit::error::EventLoopError>) {
    if let Some(base) = args.base_client.clone() {
        killer_assets::client::set_base_root(base);
    }
    // A portable install (a game client in a `client` folder beside the executable) runs from that client without
    // arguments: the chronicle is read from that client's files.
    let portable = killer_assets::cache::portable_root();
    let mut args = args;
    if args.client.is_none() {
        args.client = portable.as_ref().map(|root| root.join(killer_assets::cache::PORTABLE_CLIENT_DIR));
    }
    // The one place that decides where the settings live; everything else asks `killer_platform::config`.
    killer_platform::config::install(match &portable {
        Some(root) => portable_config(root, args.client.as_deref()),
        None => Box::new(killer_platform::config::LegacyConfig::new(killer_assets::cache::app_dir())),
    });
    if let Some(chronicle) = args.chronicle.as_deref().and_then(l2_dat::Chronicle::parse) {
        l2_dat::Chronicle::set_override(chronicle);
    } else if let (Some(_), Some(client)) = (&portable, &args.client) {
        l2_dat::Chronicle::set_override(killer_assets::client::detect_chronicle(client));
    }
    let event_loop = match event_loop {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    event_loop.set_control_flow(ControlFlow::Poll);
    let lobby_demo = match args.lobby.as_deref().map(lobby::demo::parse) {
        Some(Some(demo)) => Some(demo),
        Some(None) => {
            eprintln!("error: --lobby takes login, servers, characters or create");
            std::process::exit(2);
        }
        None => None,
    };
    let graphics = graphics::configure(&args.graphics());
    if let Some(folder) = &graphics.texture_pack {
        // A relative pack folder is taken from a portable install's folder.
        let folder = match &portable {
            Some(root) if folder.is_relative() => root.join(folder),
            _ => folder.clone(),
        };
        let folder = &folder;
        killer_assets::texture_pack::set_max_size(graphics.texture_pack_max_size);
        match killer_assets::texture_pack::set_texture_pack(folder) {
            Ok(count) => log::info!("texture pack {}: {count} textures", folder.display()),
            Err(error) => log::warn!("texture pack {}: {error}", folder.display()),
        }
    }
    let mut app =
        app::App::new(args.client, args.tile, args.hour, args.screenshot, args.demo, args.demo_crowd, lobby_demo);
    app.adopt_client_root();
    app.adopt_detected_chronicle();
    app.configure_hud(args.hud.as_deref());
    app.configure_graphics(graphics);
    if args.graphics_window {
        app.open_graphics_window();
    }
    app.configure_download(
        args.client_url.or_else(|| option_env!("KILLER_CLIENT_URL").map(str::to_owned)),
        args.client_token.or_else(|| option_env!("KILLER_CLIENT_TOKEN").map(str::to_owned)),
    );
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
