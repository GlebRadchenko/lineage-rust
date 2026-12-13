//! The window for the rendering options the original client does not have (`crate::graphics`): a plain `egui::Window`
//! beside the other egui panels, shaped like the lobby's. The model part (which options exist, how a control value
//! maps to `Enhancements`, when a save happens) is separate from the drawing so it can be tested without a GPU.
//! Desktop-only: added in `apps/killer/src/main.rs` beside `graphics`, never shared with the web build.
use crate::graphics::Settings;
use crate::lobby::panels::PANEL_STROKE;
use egui::{Checkbox, ComboBox, Context, CornerRadius, Frame, Grid, Id, Margin, Slider, Stroke, Ui, Window, vec2};
use killer_render::video::{Enhancements, LOD_SCALE_RANGE, RENDER_SCALE_RANGE};
use std::time::{Duration, Instant};

/// Toggle of the window, shown in its title and documented in the README; no key of the game interface or key binding
/// uses this combination (with `Ctrl` the game interface knows only the text editing `C` and `V`).
pub const HOTKEY: &str = "Ctrl+Shift+G";

/// Whether a key event opens or closes the window: the toggle of `HOTKEY`, on a non-repeat press, read from the
/// modifiers the host keeps from the `ModifiersChanged` events.
pub fn hotkey(
    code: winit::keyboard::KeyCode,
    pressed: bool,
    repeat: bool,
    modifiers: winit::keyboard::ModifiersState,
) -> bool {
    pressed && !repeat && code == winit::keyboard::KeyCode::KeyG && modifiers.control_key() && modifiers.shift_key()
}

/// The egui identity of the window; the host asks the context whether the pointer is over the layer with this id to
/// keep the mouse events of the window from the game interface underneath.
fn id() -> Id {
    Id::new("killer graphics")
}

const TITLE: &str = "Graphics";
/// Sample counts the window offers; 0 means "follow the game's own antialiasing option".
const SAMPLE_CHOICES: [u32; 4] = [0, 2, 4, 8];
/// Anisotropy levels the window offers; 1 is off, as the original client.
const ANISOTROPY_CHOICES: [u16; 5] = [1, 2, 4, 8, 16];
/// A change is written to `graphics.ini` at the latest this long after it was made, even while the pointer is still
/// held (a slider drag), so the file never stays behind for long.
const SAVE_MAX_DELAY: Duration = Duration::from_millis(800);

/// What the choosers and sliders do to the picture and what they cost, shown on hover next to their controls.
const ANISOTROPY_TIP: &str =
    "Keeps ground and wall textures sharp when seen at a grazing angle; practically free. 1 turns it off, as in \
     the original client.";
const MULTISAMPLE_TIP: &str =
    "Smooths the polygon edges. 0 follows the in-game antialiasing option; 4x is the sensible choice, 8x costs \
     noticeably more.";
const RENDER_SCALE_TIP: &str =
    "Renders the scene at this multiple of the window resolution. Above 100% is supersampling: the cleanest \
     picture, at a cost that grows with the square (150% is 2.25x the pixels). Below 100% is faster and softer.";
const SHARPEN_TIP: &str =
    "Brings back some of the crispness lost to a render scale above 1 or to FXAA. Too much gives halos on \
     contrasty edges.";
const LOD_SCALE_TIP: &str = "Keeps detailed models this many times farther away. Costs more in crowds.";
const TEXTURE_PACK_TIP: &str =
    "Folder of higher-resolution textures drawn in place of the client's own. Detail costs video memory.";

/// One on/off option of the picture. The value and the write live here, so the window, the tests and the fields of
/// `Enhancements` stay in one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    AlphaToCoverage,
    Fxaa,
    AmbientOcclusion,
    PixelLights,
    SoftParticles,
    SunShadows,
    NormalMaps,
    FoliageCutout,
    ModelSmoothing,
}

impl Switch {
    pub const ALL: [Switch; 9] = [
        Switch::AlphaToCoverage,
        Switch::Fxaa,
        Switch::AmbientOcclusion,
        Switch::PixelLights,
        Switch::SoftParticles,
        Switch::SunShadows,
        Switch::NormalMaps,
        Switch::FoliageCutout,
        Switch::ModelSmoothing,
    ];

    /// The options the renderer does not implement yet: shown disabled with a hint, and never written to
    /// `Enhancements`. Enable one by taking it out of this list.
    pub const NOT_AVAILABLE_YET: [Switch; 0] = [];

    pub fn available(self) -> bool {
        !Self::NOT_AVAILABLE_YET.contains(&self)
    }

    fn label(self) -> &'static str {
        match self {
            Switch::AlphaToCoverage => "Alpha to coverage",
            Switch::Fxaa => "FXAA",
            Switch::AmbientOcclusion => "Ambient occlusion",
            Switch::PixelLights => "Per-pixel lights",
            Switch::SoftParticles => "Soft particles",
            Switch::SunShadows => "Sun shadows",
            Switch::NormalMaps => "Normal maps",
            Switch::FoliageCutout => "Foliage cut-out",
            Switch::ModelSmoothing => "Model smoothing",
        }
    }

    /// A short hint shown beside the control, if any.
    fn note(self) -> Option<&'static str> {
        match self {
            Switch::FoliageCutout => Some("takes effect when the area is loaded again"),
            Switch::ModelSmoothing => Some("takes effect for models loaded afterwards"),
            _ => None,
        }
    }

    /// What the option does to the picture and what it costs, shown on hover.
    fn tip(self) -> &'static str {
        match self {
            Switch::AlphaToCoverage => {
                "Smooths the edges of cut-out textures such as foliage, fences and hair by writing them as \
                 multisample coverage. Only has an effect when multisampling is on."
            }
            Switch::Fxaa => {
                "Cheap smoothing of the finished picture, at the cost of a slight softness. Not needed on top of \
                 multisampling or a render scale above 1, where it only blurs."
            }
            Switch::AmbientOcclusion => {
                "Soft contact shading in corners and under objects. Costs a moderate amount of performance."
            }
            Switch::PixelLights => {
                "Point lights on characters are computed per pixel instead of per vertex, which makes the light \
                 smoother. Costs a little performance."
            }
            Switch::SoftParticles => {
                "Effects fade out where they meet the ground and walls instead of cutting into them. Costs a little \
                 performance."
            }
            Switch::SunShadows => {
                "Real-time shadows cast by the sun. Costs noticeable performance and darkens interiors a little."
            }
            Switch::NormalMaps => {
                "Relief shading derived from the textures' own brightness, on terrain, buildings and static objects. \
                 Characters are not affected."
            }
            Switch::FoliageCutout => {
                "Draws tree crowns as cut-out leaves instead of the original's soft translucent cards, which removes \
                 the light halo around the leaves. Takes effect when the area is loaded again."
            }
            Switch::ModelSmoothing => {
                "Subdivides character and monster models and rounds them along their normals, so low-polygon \
                 silhouettes look less angular. Costs four times their triangles. Takes effect for models loaded \
                 after the change."
            }
        }
    }

    fn value_of(self, enhancements: Enhancements) -> bool {
        match self {
            Switch::AlphaToCoverage => enhancements.alpha_to_coverage,
            Switch::Fxaa => enhancements.fxaa,
            Switch::AmbientOcclusion => enhancements.ambient_occlusion,
            Switch::PixelLights => enhancements.pixel_lights,
            Switch::SoftParticles => enhancements.soft_particles,
            Switch::FoliageCutout => enhancements.foliage_cutout,
            Switch::SunShadows => enhancements.sun_shadows,
            Switch::NormalMaps => enhancements.normal_maps,
            Switch::ModelSmoothing => enhancements.model_smoothing > 0,
        }
    }

    fn write(self, enhancements: &mut Enhancements, on: bool) {
        match self {
            Switch::AlphaToCoverage => enhancements.alpha_to_coverage = on,
            Switch::Fxaa => enhancements.fxaa = on,
            Switch::AmbientOcclusion => enhancements.ambient_occlusion = on,
            Switch::PixelLights => enhancements.pixel_lights = on,
            Switch::SoftParticles => enhancements.soft_particles = on,
            Switch::FoliageCutout => enhancements.foliage_cutout = on,
            Switch::SunShadows => enhancements.sun_shadows = on,
            Switch::NormalMaps => enhancements.normal_maps = on,
            // One level of subdivision; 0 keeps the original client's meshes.
            Switch::ModelSmoothing => enhancements.model_smoothing = u32::from(on),
        }
    }
}

/// A named set of options, chosen with a row of buttons at the top of the window. A preset never touches the texture
/// pack; applying one goes through the same path as a manual change, so the apply and the save are queued as usual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Original,
    Low,
    Medium,
    High,
    Ultra,
}

impl Preset {
    pub const ALL: [Preset; 5] = [Preset::Original, Preset::Low, Preset::Medium, Preset::High, Preset::Ultra];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Original => "Original",
            Preset::Low => "Low",
            Preset::Medium => "Medium",
            Preset::High => "High",
            Preset::Ultra => "Ultra",
        }
    }

    /// The whole picture the preset stands for. Every value here is one the sanitizer keeps as written, so a preset
    /// applied through `set_enhancements` lands in the settings exactly like this.
    pub fn enhancements(self) -> Enhancements {
        match self {
            Preset::Original => Enhancements::default(),
            Preset::Low => Enhancements {
                anisotropy: 4,
                fxaa: true,
                soft_particles: true,
                ..Enhancements::default()
            },
            Preset::Medium => Enhancements {
                anisotropy: 8,
                multisample: 2,
                alpha_to_coverage: true,
                render_scale: 1.0,
                sharpen: 0.0,
                ambient_occlusion: true,
                pixel_lights: true,
                soft_particles: true,
                lod_scale: 2.0,
                foliage_cutout: true,
                ..Enhancements::default()
            },
            Preset::High => Enhancements {
                anisotropy: 16,
                multisample: 4,
                alpha_to_coverage: true,
                render_scale: 1.0,
                sharpen: 0.0,
                ambient_occlusion: true,
                pixel_lights: true,
                soft_particles: true,
                lod_scale: 4.0,
                sun_shadows: true,
                normal_maps: true,
                foliage_cutout: true,
                model_smoothing: 1,
                ..Enhancements::default()
            },
            Preset::Ultra => Enhancements {
                anisotropy: 16,
                multisample: 4,
                alpha_to_coverage: true,
                render_scale: 1.5,
                sharpen: 0.0,
                ambient_occlusion: true,
                pixel_lights: true,
                soft_particles: true,
                lod_scale: 8.0,
                sun_shadows: true,
                normal_maps: true,
                foliage_cutout: true,
                model_smoothing: 1,
                ..Enhancements::default()
            },
        }
    }

    /// One sentence on who the preset is for, shown on hover.
    pub fn tip(self) -> &'static str {
        match self {
            Preset::Original => {
                "Original: the picture of the original client, every enhancement off. For playing the game exactly \
                 as it used to look."
            }
            Preset::Low => "Low: only the cheapest improvements. For weak graphics hardware or a small screen.",
            Preset::Medium => "Medium: a clearly better picture at a small cost. For most computers.",
            Preset::High => "High: almost everything on at the window resolution. For a good graphics card.",
            Preset::Ultra => "Ultra: everything on and the scene rendered at 1.5x. For a strong graphics card.",
        }
    }
}

/// What a frame asks the host to do: hand `apply` to `Renderer::set_enhancements` right away, and write `save` (the
/// whole settings, texture pack included) to graphics.ini once the pointer settled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameActions {
    pub apply: Option<Enhancements>,
    pub save: Option<Settings>,
}

/// The state of the window and of everything it shows and changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphicsWindow {
    pub open: bool,
    /// The whole settings, so the texture pack path survives every write of graphics.ini.
    pub settings: Settings,
    /// What the renderer accepted last time an `apply` was handled: a sample count the adapter cannot do is lowered,
    /// and the window reports that.
    pub effective: Enhancements,
    apply: Option<Enhancements>,
    save: Option<(Instant, Settings)>,
}

impl GraphicsWindow {
    pub fn new(settings: Settings) -> Self {
        Self { settings, ..Default::default() }
    }

    /// The value the renderer reported after `set_enhancements`.
    pub fn set_effective(&mut self, effective: Enhancements) {
        self.effective = effective;
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    /// Whether the pointer is over the window, for the host to keep the mouse events of the window from the world and
    /// the game interface underneath.
    pub fn captures_pointer(&self, ctx: &Context) -> bool {
        self.open
            && ctx
                .input(|input| input.pointer.interact_pos())
                .and_then(|position| ctx.layer_id_at(position))
                .is_some_and(|layer| layer.id == id())
    }

    /// Hands an option to the settings; a value the option already has changes nothing and queues nothing.
    fn set_enhancements(&mut self, raw: Enhancements) -> bool {
        let next = raw.sanitized();
        if next == self.settings.enhancements {
            return false;
        }
        self.settings.enhancements = next;
        self.apply = Some(self.settings.enhancements);
        self.save = Some((Instant::now(), self.settings.clone()));
        true
    }

    pub fn set_anisotropy(&mut self, anisotropy: u16) -> bool {
        self.set_enhancements(Enhancements { anisotropy, ..self.settings.enhancements })
    }

    /// `multisample` 0 means "follow the game's own antialiasing option".
    pub fn set_multisample(&mut self, multisample: u32) -> bool {
        self.set_enhancements(Enhancements { multisample, ..self.settings.enhancements })
    }

    pub fn set_render_scale(&mut self, render_scale: f32) -> bool {
        self.set_enhancements(Enhancements { render_scale, ..self.settings.enhancements })
    }

    pub fn set_sharpen(&mut self, sharpen: f32) -> bool {
        self.set_enhancements(Enhancements { sharpen, ..self.settings.enhancements })
    }

    pub fn set_lod_scale(&mut self, lod_scale: f32) -> bool {
        self.set_enhancements(Enhancements { lod_scale, ..self.settings.enhancements })
    }

    pub fn set_switch(&mut self, switch: Switch, on: bool) -> bool {
        let mut next = self.settings.enhancements;
        switch.write(&mut next, on);
        self.set_enhancements(next)
    }

    /// Every option back to the original picture; the texture pack is a restart-level choice and stays.
    pub fn reset_defaults(&mut self) -> bool {
        self.set_enhancements(Enhancements::default())
    }

    /// Every option of a preset at once; the texture pack is not a preset choice and stays. As with a manual change,
    /// a preset the settings already match changes nothing and queues nothing.
    pub fn apply_preset(&mut self, preset: Preset) -> bool {
        self.set_enhancements(preset.enhancements())
    }

    /// The preset whose values equal the current options, for drawing its button as selected; `None` when the
    /// options were set by hand.
    pub fn active_preset(&self) -> Option<Preset> {
        let current = self.settings.enhancements.sanitized();
        Preset::ALL.into_iter().find(|preset| preset.enhancements().sanitized() == current)
    }

    /// The writes for the host: `apply` right away, `save` only once the pointer has settled, or at the latest after
    /// `SAVE_MAX_DELAY`, so a slider drag does not touch the disk every frame.
    pub fn take_actions(&mut self, pointer_busy: bool, now: Instant) -> FrameActions {
        let apply = self.apply.take();
        let overdue = self.save.as_ref().is_some_and(|(at, _)| now.duration_since(*at) >= SAVE_MAX_DELAY);
        let save = if pointer_busy && !overdue { None } else { self.save.take().map(|(_, settings)| settings) };
        FrameActions { apply, save }
    }

    /// The queued write without waiting for the pointer, used when the window closes.
    pub fn take_pending_save(&mut self) -> Option<Settings> {
        self.save.take().map(|(_, settings)| settings)
    }

    /// Draws the window when open, and returns what the host has to do after the pass.
    pub fn paint(&mut self, ctx: &Context) -> FrameActions {
        if self.open {
            // Opens beside the middle of the screen; afterwards the window remembers where it was dragged to.
            let center =
                ctx.input(|input| input.raw.screen_rect).map(|screen| screen.center()).unwrap_or(egui::Pos2::ZERO);
            Window::new(format!("{TITLE} ({HOTKEY})"))
                .id(id())
                .default_size(vec2(430.0, 0.0))
                .default_pos(center - vec2(215.0, 0.0))
                .frame(frame())
                .show(ctx, |ui| self.show(ui));
        }
        self.take_actions(ctx.egui_is_using_pointer(), Instant::now())
    }

    fn show(&mut self, ui: &mut Ui) {
        // The window lies over the game picture, so its text is bright whatever style the rest of egui is in.
        ui.visuals_mut().override_text_color = Some(WINDOW_TEXT);
        ui.horizontal(|ui| {
            for preset in Preset::ALL {
                let active = self.active_preset() == Some(preset);
                if ui.selectable_label(active, preset.label()).on_hover_text(preset.tip()).clicked() {
                    self.apply_preset(preset);
                }
            }
        });
        ui.weak("Changes apply right away and are remembered in graphics.ini.");
        ui.add_space(4.0);
        Grid::new("killer options").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
            ui.label("Anisotropy").on_hover_text(ANISOTROPY_TIP);
            let anisotropy = self.settings.enhancements.anisotropy;
            let combo = ComboBox::from_id_salt("killer anisotropy")
                .selected_text(anisotropy_text(anisotropy))
                .show_ui(ui, |ui| {
                    for choice in ANISOTROPY_CHOICES {
                        if ui.selectable_label(anisotropy == choice, anisotropy_text(choice)).clicked() {
                            self.set_anisotropy(choice);
                        }
                    }
                });
            combo.response.on_hover_text(ANISOTROPY_TIP);
            ui.end_row();

            ui.label("Multisampling").on_hover_text(MULTISAMPLE_TIP);
            let multisample = self.settings.enhancements.multisample;
            let combo =
                ComboBox::from_id_salt("killer multisample").selected_text(sample_text(multisample)).show_ui(ui, |ui| {
                    for choice in SAMPLE_CHOICES {
                        if ui.selectable_label(multisample == choice, sample_text(choice)).clicked() {
                            self.set_multisample(choice);
                        }
                    }
                });
            combo.response.on_hover_text(MULTISAMPLE_TIP);
            ui.end_row();

            for switch in Switch::ALL {
                ui.label(switch.label()).on_hover_text(switch.tip());
                let mut on = switch.value_of(self.settings.enhancements);
                let response = ui.add_enabled(switch.available(), Checkbox::new(&mut on, ""));
                let response = response.on_hover_text(switch.tip());
                if response.clicked() {
                    self.set_switch(switch, on);
                }
                if let Some(note) = switch.note() {
                    ui.weak(note);
                }
                ui.end_row();
            }

            ui.label("Render scale").on_hover_text(RENDER_SCALE_TIP);
            let mut scale = self.settings.enhancements.render_scale;
            let response = ui.add(
                Slider::new(&mut scale, RENDER_SCALE_RANGE.0..=RENDER_SCALE_RANGE.1)
                    .step_by(0.25)
                    .custom_formatter(|value, _| format!("{}%", (value * 100.0).round() as i32)),
            );
            let response = response.on_hover_text(RENDER_SCALE_TIP);
            if response.changed() {
                self.set_render_scale(scale);
            }
            ui.end_row();

            ui.label("Sharpen").on_hover_text(SHARPEN_TIP);
            let mut sharpen = self.settings.enhancements.sharpen;
            let response = ui.add(
                Slider::new(&mut sharpen, 0.0..=1.0).step_by(0.05).custom_formatter(|value, _| format!("{value:.2}")),
            );
            let response = response.on_hover_text(SHARPEN_TIP);
            if response.changed() {
                self.set_sharpen(sharpen);
            }
            ui.end_row();

            ui.label("Level-of-detail distance").on_hover_text(LOD_SCALE_TIP);
            let mut lod_scale = self.settings.enhancements.lod_scale;
            let response = ui.add(
                Slider::new(&mut lod_scale, LOD_SCALE_RANGE.0..=LOD_SCALE_RANGE.1)
                    .step_by(0.5)
                    .custom_formatter(|value, _| format!("{value:.1}×")),
            );
            let response = response.on_hover_text(LOD_SCALE_TIP);
            if response.changed() {
                self.set_lod_scale(lod_scale);
            }
            ui.end_row();

            ui.label("Texture pack").on_hover_text(TEXTURE_PACK_TIP);
            let pack = ui.horizontal(|ui| {
                match &self.settings.texture_pack {
                    Some(path) => {
                        ui.add(egui::Label::new(path.display().to_string()).truncate());
                    }
                    None => {
                        ui.weak("none");
                    }
                }
                if self.settings.texture_pack_max_size > 0 {
                    ui.weak(format!("up to {} px", self.settings.texture_pack_max_size));
                }
                ui.weak("set with --texture-pack, needs a restart");
            });
            pack.response.on_hover_text(TEXTURE_PACK_TIP);
            ui.end_row();
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("Defaults (original picture)").clicked() {
                self.reset_defaults();
            }
            if let Some(note) = self.effective_note() {
                ui.weak(note);
            }
        });
    }

    /// When the adapter does not render as many samples as asked, the window says so.
    fn effective_note(&self) -> Option<String> {
        let wanted = self.settings.enhancements.multisample;
        let effective = self.effective.multisample;
        if wanted == effective {
            return None;
        }
        Some(if effective == 0 {
            "multisampling: this adapter falls back to no multisampling".to_string()
        } else {
            format!("multisampling: this adapter lowers it to {}", sample_text(effective))
        })
    }
}

fn anisotropy_text(anisotropy: u16) -> String {
    if anisotropy <= 1 { "Off (1×)".to_string() } else { format!("{anisotropy}×") }
}

fn sample_text(samples: u32) -> String {
    if samples == 0 { "Game option".to_string() } else { format!("{samples}×") }
}

/// Nearly opaque: the scene and the game's own windows behind must not show through the text.
const WINDOW_FILL: egui::Color32 = egui::Color32::from_rgba_premultiplied(18, 18, 22, 245);
const WINDOW_TEXT: egui::Color32 = egui::Color32::from_gray(228);

fn frame() -> Frame {
    Frame::new()
        .fill(WINDOW_FILL)
        .stroke(Stroke::new(1.0, PANEL_STROKE))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin::same(14))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Enhancements {
        Enhancements {
            anisotropy: 16,
            multisample: 8,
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

    fn idle(window: &mut GraphicsWindow) -> FrameActions {
        window.take_actions(false, Instant::now())
    }

    fn pack() -> std::path::PathBuf {
        std::path::PathBuf::from("pack")
    }

    #[test]
    fn a_game_option_choice_keeps_sample_count_zero() {
        let mut window = GraphicsWindow::new(Settings::default());
        assert_eq!(window.settings.enhancements.multisample, 0);
        assert!(!window.set_multisample(0));
        assert_eq!(idle(&mut window), FrameActions::default());
        assert!(window.set_multisample(4));
        assert_eq!(idle(&mut window).apply, Some(Enhancements { multisample: 4, ..Default::default() }));
    }

    #[test]
    fn choices_map_to_the_matching_options() {
        let mut window = GraphicsWindow::new(Settings::default());
        for choice in ANISOTROPY_CHOICES {
            window.set_anisotropy(choice);
            assert_eq!(window.settings.enhancements.anisotropy, choice);
        }
        assert!(window.set_switch(Switch::Fxaa, true));
        assert!(window.settings.enhancements.fxaa);
        assert!(window.set_sharpen(0.35));
        assert_eq!(window.settings.enhancements.sharpen, 0.35);
        assert!(window.set_lod_scale(1.5));
        assert_eq!(window.settings.enhancements.lod_scale, 1.5);
        assert!(window.set_switch(Switch::ModelSmoothing, true));
        assert_eq!(window.settings.enhancements.model_smoothing, 1);
        assert!(window.set_switch(Switch::ModelSmoothing, false));
        assert_eq!(window.settings.enhancements.model_smoothing, 0);
        // Above 1.0 is offered in steps of 0.25 from the window; other values are clamped, not rejected.
        assert!(window.set_multisample(99));
        assert_eq!(window.settings.enhancements.multisample, 8);
    }

    #[test]
    fn the_unavailable_options_cannot_be_turned_on() {
        // Every switch reaches its field today; the list mechanism stays for the next option that is not ready.
        assert!(Switch::NOT_AVAILABLE_YET.is_empty());
    }

    #[test]
    fn an_available_switch_reaches_its_field() {
        let mut window = GraphicsWindow::new(Settings::default());
        assert!(window.set_switch(Switch::FoliageCutout, true));
        assert!(window.settings.enhancements.foliage_cutout);
        assert!(window.set_switch(Switch::AmbientOcclusion, true));
        assert!(window.settings.enhancements.ambient_occlusion);
        assert!(window.set_switch(Switch::SoftParticles, true));
        assert!(window.settings.enhancements.soft_particles);
        assert!(window.set_switch(Switch::SunShadows, true));
        assert!(window.settings.enhancements.sun_shadows);
        assert!(window.set_switch(Switch::NormalMaps, true));
        assert!(window.settings.enhancements.normal_maps);
    }

    #[test]
    fn changing_nothing_requests_nothing() {
        for switch in Switch::ALL {
            let mut window = GraphicsWindow::new(Settings::default());
            let on = switch.value_of(window.settings.enhancements);
            assert!(!window.set_switch(switch, on));
            assert_eq!(idle(&mut window), FrameActions::default());
        }
        let mut window = GraphicsWindow::new(Settings::default());
        assert!(!window.set_render_scale(1.0));
        assert!(!window.set_sharpen(0.0));
        assert!(!window.set_lod_scale(1.0));
        assert!(!window.set_anisotropy(1));
        assert!(!window.set_multisample(0));
        assert_eq!(idle(&mut window), FrameActions::default());
    }

    #[test]
    fn the_defaults_button_returns_to_the_original_picture() {
        let mut window = GraphicsWindow::new(Settings { enhancements: full(), ..Default::default() });
        window.set_effective(full());
        assert!(window.reset_defaults());
        let actions = idle(&mut window);
        assert_eq!(actions.apply, Some(Enhancements::default()));
        assert_eq!(actions.save.as_ref().map(|settings| settings.enhancements), Some(Enhancements::default()));
        // The texture pack is not part of the reset.
        assert_eq!(actions.save.as_ref().map(|settings| settings.texture_pack.clone()), Some(None));
        // Pressing it again while already at the defaults does nothing.
        assert!(!window.reset_defaults());
        assert_eq!(idle(&mut window), FrameActions::default());
    }

    #[test]
    fn a_save_waits_for_the_pointer_but_not_for_long() {
        let mut window = GraphicsWindow::new(Settings::default());
        let start = Instant::now();
        assert!(window.set_sharpen(0.5));
        assert!(window.take_actions(true, start).apply.is_some());
        assert!(window.take_actions(true, start).save.is_none());
        assert!(window.take_actions(true, start + SAVE_MAX_DELAY * 2).save.is_some());
        // ... and the next writes do not queue forever afterwards.
        assert_eq!(window.take_actions(false, start), FrameActions::default());

        assert!(window.set_sharpen(0.7));
        assert!(window.take_actions(false, start).save.is_some());
        assert!(window.take_pending_save().is_none());
    }

    #[test]
    fn closing_the_window_flushes_the_pending_save() {
        let mut window = GraphicsWindow::new(Settings::default());
        window.set_switch(Switch::Fxaa, true);
        window.toggle();
        assert!(window.take_pending_save().is_some());
    }

    #[test]
    fn only_ctrl_shift_g_toggles() {
        use winit::keyboard::ModifiersState;
        let both = ModifiersState::CONTROL | ModifiersState::SHIFT;
        assert!(hotkey(winit::keyboard::KeyCode::KeyG, true, false, both));
        assert!(!hotkey(winit::keyboard::KeyCode::KeyG, true, true, both), "a repeat does not toggle again");
        assert!(!hotkey(winit::keyboard::KeyCode::KeyG, false, false, both), "the release does not toggle");
        assert!(
            !hotkey(winit::keyboard::KeyCode::KeyG, true, false, ModifiersState::CONTROL),
            "Ctrl+G stays a game key"
        );
        assert!(
            !hotkey(winit::keyboard::KeyCode::KeyG, true, false, ModifiersState::SHIFT),
            "Shift+G stays a game key"
        );
        assert!(!hotkey(winit::keyboard::KeyCode::KeyH, true, false, both), "other keys stay game keys");
    }

    #[test]
    fn the_kept_settings_reach_the_file_text_with_the_texture_pack() {
        let mut window = GraphicsWindow::new(Settings {
            texture_pack: Some(std::path::PathBuf::from("pack")),
            ..Default::default()
        });
        window.set_anisotropy(4);
        let actions = idle(&mut window);
        assert_eq!(actions.save.as_ref().and_then(|settings| settings.texture_pack.clone()), Some(pack()));
        assert_eq!(
            actions.save.as_ref().map(crate::graphics::text),
            Some(
                "anisotropy=4\nmsaa=0\nalpha_to_coverage=false\nfxaa=false\nrender_scale=1\nsharpen=0\nambient_occlusion=false\n"
                    .to_string()
                    + "pixel_lights=false\nsoft_particles=false\nlod_scale=1\nsun_shadows=false\nnormal_maps=false\nfoliage_cutout=false\n"
                    + "model_smoothing=0\n"
                    + "texture_pack=pack\n"
                    + "texture_pack_max_size=0\n"
            )
        );
    }

    #[test]
    fn the_window_builds_headless_with_the_default_and_with_all_options_on() {
        let choices = [
            (false, Settings::default()),
            (true, Settings::default()),
            (true, Settings { enhancements: full(), ..Default::default() }),
        ];
        for (open, settings) in choices {
            let ctx = Context::default();
            let mut window = GraphicsWindow::new(settings);
            while window.open != open {
                window.toggle();
            }
            window.set_effective(full());
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
                ..Default::default()
            });
            window.paint(&ctx);
            ctx.end_pass().textures_delta.clear();
        }
    }

    #[test]
    fn the_window_builds_headless_with_each_preset_applied() {
        for preset in Preset::ALL {
            let ctx = Context::default();
            let mut window = GraphicsWindow::new(Settings::default());
            window.apply_preset(preset);
            window.toggle();
            window.set_effective(preset.enhancements());
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))),
                ..Default::default()
            });
            window.paint(&ctx);
            ctx.end_pass().textures_delta.clear();
        }
    }

    #[test]
    fn the_original_preset_is_the_default_picture() {
        assert_eq!(Preset::Original.enhancements(), Enhancements::default());
    }

    #[test]
    fn every_preset_survives_sanitizing_and_no_two_are_alike() {
        for preset in Preset::ALL {
            assert_eq!(preset.enhancements().sanitized(), preset.enhancements(), "sanitizer would change {:?}", preset);
        }
        for (index, one) in Preset::ALL.into_iter().enumerate() {
            for other in &Preset::ALL[index + 1..] {
                assert_ne!(one.enhancements(), other.enhancements(), "{:?} and {:?} are alike", one, other);
            }
        }
    }

    #[test]
    fn applying_a_preset_changes_the_options_like_a_manual_change() {
        for preset in Preset::ALL {
            let mut window = GraphicsWindow::new(Settings { enhancements: full(), texture_pack: Some(pack()), ..Default::default() });
            window.set_effective(full());
            assert!(window.apply_preset(preset), "{:?} differs from the full setting", preset);
            assert_eq!(window.settings.enhancements, preset.enhancements());
            // The texture pack is not part of the preset.
            assert_eq!(window.settings.texture_pack, Some(pack()));
            assert_eq!(window.active_preset(), Some(preset));
            let actions = idle(&mut window);
            assert_eq!(actions.apply, Some(preset.enhancements()));
            assert_eq!(actions.save.as_ref().map(|settings| settings.enhancements), Some(preset.enhancements()));
            assert_eq!(actions.save.as_ref().and_then(|settings| settings.texture_pack.clone()), Some(pack()));
            // Applying it again while already at the preset changes nothing.
            assert!(!window.apply_preset(preset));
            assert_eq!(idle(&mut window), FrameActions::default());
        }
    }

    #[test]
    fn a_manual_change_leaves_no_preset_selected() {
        let mut window = GraphicsWindow::new(Settings::default());
        assert_eq!(window.active_preset(), Some(Preset::Original));
        assert!(window.set_sharpen(0.33));
        assert_eq!(window.active_preset(), None);
        assert!(window.apply_preset(Preset::High));
        assert_eq!(window.active_preset(), Some(Preset::High));
        assert!(window.set_sharpen(0.33));
        assert_eq!(window.active_preset(), None);
    }

    #[test]
    fn every_tooltip_is_a_short_full_sentence() {
        let mut tips: Vec<&'static str> = Switch::ALL.into_iter().map(|switch| switch.tip()).collect();
        tips.extend(Preset::ALL.into_iter().map(|preset| preset.tip()));
        tips.extend([ANISOTROPY_TIP, MULTISAMPLE_TIP, RENDER_SCALE_TIP, SHARPEN_TIP, LOD_SCALE_TIP, TEXTURE_PACK_TIP]);
        assert_eq!(tips.len(), Switch::ALL.len() + Preset::ALL.len() + 6);
        for tip in &tips {
            assert!(!tip.is_empty(), "a tooltip is empty: {tip:?}");
            assert!(tip.ends_with('.'), "a tooltip does not end with a full stop: {tip:?}");
            assert!(tip.chars().count() <= 220, "a tooltip is too long: {tip:?}");
        }
        // The tips really differ from each other, so the hover does not repeat one text everywhere.
        assert_eq!(tips.iter().collect::<std::collections::HashSet<_>>().len(), tips.len());
    }
}
