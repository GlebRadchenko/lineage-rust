use std::collections::{HashMap, HashSet};

use killer_ui::color::Argb;

use super::{NameCtrlType, Rect, TextAlign};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlay {
    pub shown: HashMap<String, bool>,
    pub texts: HashMap<String, String>,
    pub text_colors: HashMap<String, Argb>,
    pub textures: HashMap<String, String>,
    pub alphas: HashMap<String, i32>,
    /// Alphas on their way to the value that a script gave with a time.
    pub fades: HashMap<String, Glide>,
    /// How far `Move` took a control from its place.
    pub offsets: HashMap<String, (i32, i32)>,
    pub slides: HashMap<String, (Glide, Glide)>,
    pub names: HashMap<String, (String, NameCtrlType, TextAlign, Option<Argb>)>,
    pub points: HashMap<String, (i32, i32)>,
    pub checks: HashMap<String, bool>,
    pub disabled: HashMap<String, bool>,
    pub tabs: HashMap<String, i32>,
    /// The tabs that a script switched off: they take no press.
    pub disabled_tabs: HashSet<(String, i32)>,
    pub moves: HashMap<String, (i32, i32)>,
    pub sizes: HashMap<String, (i32, i32)>,
    pub anchors: HashMap<String, (String, String, String, i32, i32)>,
    pub cleared_anchors: Vec<String>,
    pub timers: Vec<(String, i32, i32)>,
    pub rects: HashMap<String, Rect>,
    /// The red, green and blue that `SetRadarColor` gave to the back of the radar, black before the first call.
    pub radar_tint: [i32; 3],
    pub radar_fade: Option<[Glide; 3]>,
}

/// A number that goes evenly from one value to another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glide {
    from: i32,
    to: i32,
    seconds: f32,
    passed: f32,
}

impl Glide {
    pub fn new(from: i32, to: i32, seconds: f32) -> Self {
        Self { from, to, seconds, passed: 0.0 }
    }

    fn advance(&mut self, seconds: f32) -> i32 {
        self.passed = (self.passed + seconds).min(self.seconds);
        self.from + ((self.to - self.from) as f32 * self.passed / self.seconds).round() as i32
    }

    fn done(&self) -> bool {
        self.passed >= self.seconds
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventRegistry {
    pub listeners: HashMap<i32, Vec<String>>,
}

impl EventRegistry {
    pub fn register(&mut self, window: &str, event_id: i32) {
        let listeners = self.listeners.entry(event_id).or_default();
        if !listeners.iter().any(|known| known == window) {
            listeners.push(window.to_string());
        }
    }

    pub fn listeners(&self, event_id: i32) -> &[String] {
        self.listeners.get(&event_id).map_or(&[], Vec::as_slice)
    }
}

pub fn leaf(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

impl Overlay {
    pub fn advance(&mut self, seconds: f32) {
        for (name, fade) in &mut self.fades {
            self.alphas.insert(name.clone(), fade.advance(seconds));
        }
        self.fades.retain(|_, fade| !fade.done());
        for (name, (x, y)) in &mut self.slides {
            self.offsets.insert(name.clone(), (x.advance(seconds), y.advance(seconds)));
        }
        self.slides.retain(|_, (x, _)| !x.done());
        if let Some(mut fade) = self.radar_fade.take() {
            self.radar_tint = fade.each_mut().map(|channel| channel.advance(seconds));
            self.radar_fade = Some(fade).filter(|fade| !fade[0].done());
        }
    }

    pub fn lookup<'a, T>(map: &'a HashMap<String, T>, key: &str) -> Option<&'a T> {
        map.get(key).or_else(|| map.get(leaf(key)))
    }

    pub fn hidden(&self, key: &str) -> Option<bool> {
        Self::lookup(&self.shown, key).map(|shown| !shown)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        Self::lookup(&self.texts, key).map(String::as_str)
    }

    pub fn texture(&self, key: &str) -> Option<&str> {
        Self::lookup(&self.textures, key).map(String::as_str)
    }

    pub fn alpha(&self, key: &str) -> Option<i32> {
        Self::lookup(&self.alphas, key).copied()
    }

    pub fn point(&self, key: &str) -> Option<(i32, i32)> {
        Self::lookup(&self.points, key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_ends_at_its_value_with_any_frame_length() {
        for step in [1.0 / 144.0, 0.1, 5.0] {
            let mut overlay = Overlay::default();
            overlay.fades.insert("Wnd.Text".into(), Glide::new(255, 0, 0.8));
            overlay.slides.insert("Wnd.Text".into(), (Glide::new(0, 0, 1.0), Glide::new(2, -18, 1.0)));
            let mut passed = 0.0;
            while !overlay.slides.is_empty() {
                overlay.advance(step);
                passed += step;
                assert!(passed <= 1.0 + 2.0 * step, "{step}");
            }
            assert_eq!((overlay.alphas["Wnd.Text"], overlay.offsets["Wnd.Text"]), (0, (0, -18)));
            assert!(overlay.fades.is_empty() && passed > 0.99);
        }
    }

    #[test]
    fn overlays_resolve_by_full_path_then_by_leaf_and_events_keep_registration_order() {
        let mut overlay = Overlay::default();
        overlay.texts.insert("StatusWnd.LevelTextBox".into(), "52".into());
        overlay.shown.insert("SystemMsgWnd".into(), false);
        assert_eq!(overlay.text("StatusWnd.LevelTextBox"), Some("52"));
        assert_eq!(overlay.text("LevelTextBox"), None);
        overlay.texts.insert("LevelTextBox".into(), "53".into());
        assert_eq!(overlay.text("Other.LevelTextBox"), Some("53"));
        assert_eq!(overlay.hidden("SystemMsgWnd"), Some(true));
        assert_eq!(overlay.hidden("ChatWnd"), None);
        let mut events = EventRegistry::default();
        events.register("StatusWnd", 70);
        events.register("DetailStatusWnd", 70);
        events.register("StatusWnd", 70);
        assert_eq!(events.listeners(70), ["StatusWnd", "DetailStatusWnd"]);
        assert!(events.listeners(71).is_empty());
    }
}
