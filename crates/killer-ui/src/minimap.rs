use crate::button::TextButton;
use crate::color::Argb;
use crate::draw::DrawList;
use crate::font::BitmapFont;
use crate::frame::{FrameCtrl, TITLE_HEIGHT};
use crate::window::Rect;

pub const MINIMAP_SIZE: (i32, i32) = (334, 383);
pub const MINIMAP_DEFAULT_Y_RISE: i32 = 252;
pub const TITLE_SYSSTRING: u32 = 447;
pub const POSITION_SYSSTRING: u32 = 471;
pub const QUEST_STATUS_SYSSTRING: u32 = 833;
pub const QUEST_PERIOD_SYSSTRINGS: [u32; 4] = [973, 974, 975, 976];
pub const MAP_BACK: &str = "L2UI_CH3.Minimap.MapBack";
pub const MINIMAP_POS: &str = "L2UI.MinimapWnd.MinimapPos";
pub const TARGET_POS: &str = "L2UI.MinimapWnd.TargetPos";
pub const MAP_ICON_MARK: &str = "L2UI_CH3.Minimap.MapIcon_Mark";
pub const PARTY_MARK: &str = "L2UI_CH3.Minimap.minimap_party";
pub const PARTY_MARK_SIZE: i32 = 0x10;
pub const PARTY_HIGHLIGHT_MS: i32 = 2000;
pub const MAP_SHADOW: &str = "L2UI_CH3.Minimap.MapShadow";
pub const MAP_MOON: &str = "L2UI_CH3.Minimap.Map_Moon";
pub const MAP_SUN: &str = "L2UI_CH3.Minimap.Map_Sun";
pub const BTN_NORMAL: &str = "L2UI_CH3.Button.Btn1_Normal";
pub const BTN_DOWN: &str = "L2UI_CH3.Button.Btn1_NormalOn";
pub const WORLD_MAP_PREFIX: &str = "L2Font-e.Minimap.ch4_worldmap";
pub const WORLD_MAP_PREFIX_INTERLUDE: &str = "L2Font-e.Minimap.int_worldmap";

pub fn world_map_prefix() -> &'static str {
    if l2_dat::Chronicle::forced() == Some(l2_dat::Chronicle::Interlude) { WORLD_MAP_PREFIX_INTERLUDE } else { WORLD_MAP_PREFIX }
}
pub const COVER_RECT: Rect = Rect::new(3, 21, 328, 328);
pub const VIEW: i32 = 0x148;
pub const TILE_TEXTURE: i32 = 0x400;
pub const MAP_COLUMNS: i32 = 2;
pub const MAP_ROWS: i32 = 3;
pub const MAP_SIZE: (i32, i32) = (TILE_TEXTURE * MAP_COLUMNS, TILE_TEXTURE * MAP_ROWS);
pub const WORLD_MAP_SCALE: f32 = 41.0 / 8192.0;
pub const WORLD_MAP_ORIGIN: (i32, i32) = (131072, 262144);
pub const GRID_UNITS: f32 = 12288.0;
pub const GRID_LABEL_BASE: i32 = 0x14;
pub const GRID_LABEL_MIN_X: i32 = 0xf;
pub const GRID_LABEL_MIN_Y: i32 = 0x14;
pub const GRID_LINE_COLOR: Argb = Argb(0x40FFFFFF);
pub const TEXT_COLOR: Argb = Argb(0xFFDCDCDC);
pub const FIXED_SPOT_X: (i32, i32) = (0x9e0b, 0xc3fc);
pub const FIXED_SPOT_Y: (i32, i32) = (0x3afad, 0x3d4e7);
pub const FIXED_SPOT_Z: (i32, i32) = (-0x1ada, -0x130a);
pub const FIXED_SPOT_MAP: (i32, i32) = (0x64, 0x536);
pub const MARKER_SIZE: i32 = 0x20;
pub const QUEST_MARK_RISE: i32 = 0x14;
pub const QUEST_MARK_HIT: i32 = 0x14;
pub const QUEST_MARK_EDGE: i32 = 5;
pub const QUEST_TIP_MARGIN: i32 = 5;
pub const QUEST_TIP_FRAME: i32 = 8;
pub const MARKER_MARGIN: i32 = 0xc;
pub const PARTY_MARK_RISE: i32 = 0x14;
pub const MAX_PARTY_MARKS: usize = 8;
pub const BOTTOM_BAR_RECT: Rect = Rect::new(0, 0x136, 0x149, 0x17);
pub const BOTTOM_TEXT_X: i32 = 0x16;
pub const POSITION_TEXT_RISE: i32 = 15;
pub const QUEST_TEXT_RISE: i32 = 31;
pub const CLOCK_ICON_RECT: Rect = Rect::new(4, 6, 0x19, 0x19);
pub const CLOCK_TEXT_POS: (i32, i32) = (0x1d, 0x13);
pub const SUN_HOURS: (i32, i32) = (6, 24);
pub const BUTTON_SIZE: (i32, i32) = (76, 23);
pub const BUTTON_Y: i32 = 355;
pub const BUTTON_XS: [i32; 3] = [89, 169, 249];
pub const BUTTON_SYSSTRINGS: [u32; 3] = [1223, 886, 887];

/// Layout of `MinimapWnd` in interface.xdat.
pub const INTERLUDE_SIZE: (i32, i32) = (334, 413);
pub const INTERLUDE_COVER: Rect = Rect::new(3, 51, 328, 328);
pub const INTERLUDE_BUTTONS: [(MinimapButton, Rect); 6] = [
    (MinimapButton::CurrentLoc, Rect::new(10, 385, 76, 23)),
    (MinimapButton::PartyMember, Rect::new(90, 385, 76, 23)),
    (MinimapButton::TargetLoc, Rect::new(170, 385, 76, 23)),
    (MinimapButton::Enlarge, Rect::new(250, 385, 76, 23)),
    (MinimapButton::Find, Rect::new(193, 25, 47, 21)),
    (MinimapButton::WorldInfo, Rect::new(254, 25, 76, 23)),
];
pub const CURSED_COMBO_RECT: Rect = Rect::new(6, 27, 180, 19);
pub const TOP_SHADOW: &str = "L2UI_CH3.FrameCtrl.Bar_Shadow";
pub const TOP_SHADOW_HEIGHT: i32 = 16;
pub const SMALL_BTN_NORMAL: &str = "L2UI_CH3.Button.SmallButton1";
pub const SMALL_BTN_DOWN: &str = "L2UI_CH3.Button.SmallButton1_down";
/// Enlarge Map, Find, World Info, the first line of the cursed weapon list and Minimize.
pub const INTERLUDE_SYSSTRINGS: [u32; 5] = [1474, 1462, 1461, 1463, 1475];

/// The cursed weapons `MinimapWnd` of interface.u marks.
pub const ZARICHE_ID: i32 = 8190;
pub const AKAMANAH_ID: i32 = 8689;
pub const CURSED_ICON_BOTH: &str = "L2UI_CH3.MiniMap.cursedmapicon00";
pub const CURSED_ICON_ZARICHE: &str = "L2UI_CH3.MiniMap.cursedmapicon01";
pub const CURSED_ICON_AKAMANAH: &str = "L2UI_CH3.MiniMap.cursedmapicon02";
/// The icon of a weapon lying on the ground is the wielded one's name with this suffix.
pub const CURSED_ICON_DROP_SUFFIX: &str = "_drop";
pub const CURSED_ICON_SIZE: i32 = 32;
/// A banner over a faint square in the top 72 rows, the rest empty.
pub const CURSED_ICON_TEXTURE: (i32, i32) = (64, 128);
/// `DrawGridIcon` in `MinimapWnd.OnEvent`: with the texture hung by the middle of its top 64x64, the middle of the
/// square (30, 43) lands on the weapon's spot.
pub const CURSED_ICON_OFFSET: (i32, i32) = (0, -12);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CursedMark {
    pub item_id: i32,
    pub world: (i32, i32, i32),
    pub dropped: bool,
}

/// `MinimapWnd_Expand`: its controls hang from the right and bottom edges.
pub const EXPAND_BACK: &str = "L2UI_CH3.Minimap.MapWnd_back_max";
pub const EXPAND_SIDE: i32 = 6;
pub const EXPAND_TOP: i32 = 51;
pub const EXPAND_BOTTOM: i32 = 37;
pub const EXPAND_SCREEN_MARGIN: i32 = 60;

pub fn expanded_size(viewport: (i32, i32)) -> (i32, i32) {
    let (map_w, map_h) = map_size(0);
    let h = (viewport.1 - EXPAND_SCREEN_MARGIN).clamp(INTERLUDE_SIZE.1, map_h + EXPAND_TOP + EXPAND_BOTTOM);
    let w = (viewport.0 - EXPAND_SCREEN_MARGIN).min(h).clamp(INTERLUDE_SIZE.0, map_w + 2 * EXPAND_SIDE);
    (w, h)
}

pub fn interlude() -> bool {
    l2_dat::Chronicle::forced() == Some(l2_dat::Chronicle::Interlude)
}

pub fn window_size(interlude: bool) -> (i32, i32) {
    if interlude { INTERLUDE_SIZE } else { MINIMAP_SIZE }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapButton {
    PartyMember,
    TargetLoc,
    CurrentLoc,
    ZoomIn(usize),
    ZoomOut,
    Enlarge,
    Find,
    WorldInfo,
}

pub const BUTTONS: [MinimapButton; 3] = [MinimapButton::PartyMember, MinimapButton::TargetLoc, MinimapButton::CurrentLoc];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapHit {
    Close,
    Minimize,
    Combo,
    ComboItem(usize),
    Title,
    Button(MinimapButton),
    Cover,
    Body,
}

impl From<MinimapButton> for MinimapHit {
    fn from(button: MinimapButton) -> MinimapHit {
        MinimapHit::Button(button)
    }
}

pub fn button_rect(index: usize) -> Rect {
    Rect::new(BUTTON_XS[index], BUTTON_Y, BUTTON_SIZE.0, BUTTON_SIZE.1)
}


pub const MAP_WIDTHS: [i32; 17] = [1804, 653, 768, 606, 950, 657, 650, 659, 633, 950, 740, 821, 983, 767, 557, 993, 763];
pub const MAP_HEIGHTS: [i32; 17] = [2624, 626, 706, 647, 740, 618, 510, 623, 675, 860, 760, 971, 839, 701, 737, 699, 663];
pub const MAP_ORIGINS: [(i32, i32); 17] = [
    (131072, 262144), (-90624, 236416), (-89344, 145792), (-19968, 117504), (768, 9344), (11840, 138432),
    (11840, 165120), (75136, 48768), (39168, 42688), (73536, 140032), (111104, 70016), (139264, 16384),
    (101504, 212608), (-52736, -120832), (110144, -187968), (29760, -55808), (140256, -64320),
];
pub const TOWN_MAP_SCALE_F32: f32 = 0.05;
pub const WORLD_MAP_SCALE_EXACT: f64 = 0.0050048828125;
pub const ZOOM_IN_SPOTS: [(i32, i32); 16] = [
    (242, 2536), (269, 2079), (592, 1932), (721, 1394), (763, 2042), (739, 2156), (1086, 1595), (907, 1568),
    (1080, 2053), (1260, 1706), (1410, 1446), (1227, 2436), (438, 743), (1253, 401), (851, 1063), (1412, 1037),
];
pub const ZOOM_BUTTON_SIZE: i32 = 0x1a;
pub const ZOOM_OUT_RECT: Rect = Rect::new(0x12d, 0x12d, 0x18, 0x18);
pub const ZOOM_IN_TEXTURES: [&str; 2] = ["L2UI_CH3.Minimap.MapButton_ZoomIn1", "L2UI_CH3.Minimap.MapButton_ZoomIn2"];
pub const ZOOM_OUT_TEXTURES: [&str; 2] = ["L2UI_CH3.Minimap.MapButton_ZoomOut1", "L2UI_CH3.Minimap.MapButton_ZoomOut2"];
pub const TOWN_MAP_PREFIX: &str = "L2Font-e.TownMap.";
pub const TOWN_MAP_NAMES: [&str; 16] = [
    "map_talkin_island_village", "map_gludin_village", "map_gludio_castle_town", "map_dark_elven_village",
    "map_dion_castle_town", "map_floran_village", "map_town_of_oren", "map_elven_village", "map_giran_castle_town",
    "map_hunters_village", "map_town_of_aden", "map_heine", "map_orc_village", "map_dwarven_village",
    "map_rune_village", "map_godard_castle_town",
];

pub fn zone_map(zone_id: i32) -> usize {
    match zone_id {
        0x23 => 1,
        0x15 => 2,
        0x14 => 3,
        0x6b => 4,
        0x30 => 5,
        0x3a => 6,
        0x65 => 7,
        0x71 => 8,
        0x2b => 9,
        0x4a => 10,
        0x4d => 11,
        0x76 | 0x7a => 12,
        0x3e => 13,
        0x40 => 14,
        0x123 => 15,
        0x10d => 16,
        _ => 0,
    }
}

/// A map of the client's `zonename` table. A zone the fixed tables above know keeps the Chronicle 4 numbers; the
/// table only adds the maps they are silent about (Schuttgart and the dungeons).
#[derive(Debug, Clone, PartialEq)]
pub struct TableMap {
    pub zone: i32,
    pub texture: String,
    pub origin: (i32, i32),
    pub size: (i32, i32),
    pub scale: f32,
    pub world_spot: (i32, i32),
}

pub fn map_size(map: usize) -> (i32, i32) {
    (MAP_WIDTHS.get(map).copied().unwrap_or(0), MAP_HEIGHTS.get(map).copied().unwrap_or(0))
}

pub fn to_map(map: usize, x: i32, y: i32) -> (i32, i32) {
    let origin = MAP_ORIGINS[map.min(16)];
    if map == 0 {
        (
            (f64::from(x.wrapping_add(origin.0)) * WORLD_MAP_SCALE_EXACT) as i32,
            (f64::from(y.wrapping_add(origin.1)) * WORLD_MAP_SCALE_EXACT) as i32,
        )
    } else {
        (
            (f64::from(x.wrapping_sub(origin.0)) * f64::from(TOWN_MAP_SCALE_F32)) as i32,
            (f64::from(y.wrapping_sub(origin.1)) * f64::from(TOWN_MAP_SCALE_F32)) as i32,
        )
    }
}

pub fn marker_pos(map: usize, x: i32, y: i32) -> (i32, i32) {
    let inside = |v: i32, (lo, hi): (i32, i32)| lo <= v && v <= hi;
    if inside(x, FIXED_SPOT_X) && inside(y, FIXED_SPOT_Y) { FIXED_SPOT_MAP } else { to_map(map, x, y) }
}

pub fn player_pos(map: usize, x: i32, y: i32, z: i32) -> (i32, i32) {
    let inside = |v: i32, (lo, hi): (i32, i32)| lo <= v && v <= hi;
    if inside(x, FIXED_SPOT_X) && inside(y, FIXED_SPOT_Y) && inside(z, FIXED_SPOT_Z) {
        return FIXED_SPOT_MAP;
    }
    to_map(map, x, y)
}

pub fn scroll_for(map: usize, pos: (i32, i32)) -> (i32, i32) {
    scroll_in(map, pos, (VIEW, VIEW))
}

pub fn scroll_in_size(size: (i32, i32), pos: (i32, i32), view: (i32, i32)) -> (i32, i32) {
    let axis = |v: i32, size: i32, view: i32| {
        let half = view / 2;
        if v < half {
            0
        } else if v > size - view + half {
            (size - view).max(0)
        } else {
            v - half
        }
    };
    (axis(pos.0, size.0, view.0), axis(pos.1, size.1, view.1))
}

pub fn scroll_in(map: usize, pos: (i32, i32), view: (i32, i32)) -> (i32, i32) {
    scroll_in_size(map_size(map), pos, view)
}

pub fn grid_step() -> i32 {
    (WORLD_MAP_SCALE * GRID_UNITS) as i32
}

pub fn world_to_map(x: i32, y: i32) -> (i32, i32) {
    to_map(0, x, y)
}

pub fn player_map_pos(x: f32, y: f32, z: f32) -> (i32, i32) {
    player_pos(0, x as i32, y as i32, z as i32)
}

pub fn scroll_centered_on(map: (i32, i32)) -> (i32, i32) {
    scroll_for(0, map)
}

pub fn tile_placement(col: i32, row: i32, scroll: (i32, i32)) -> Option<(Rect, (i32, i32))> {
    tile_placement_in(col, row, scroll, (VIEW, VIEW))
}

pub fn tile_placement_in(col: i32, row: i32, scroll: (i32, i32), view: (i32, i32)) -> Option<(Rect, (i32, i32))> {
    let axis = |index: i32, scroll: i32, view: i32| -> Option<(i32, i32, i32)> {
        let at = index * TILE_TEXTURE - scroll;
        let (from, to) = (at.max(0), (at + TILE_TEXTURE).min(view));
        (to > from).then_some((from, to - from, from - at))
    };
    let (dx, w, u) = axis(col, scroll.0, view.0)?;
    let (dy, h, v) = axis(row, scroll.1, view.1)?;
    Some((Rect::new(dx, dy, w, h), (u, v)))
}

pub fn compass_rotation(yaw: i32) -> f32 {
    (f64::from(yaw) * std::f64::consts::TAU / 65536.0 + std::f64::consts::FRAC_PI_2) as f32
}

pub fn marker_visible(px: i32, py: i32) -> bool {
    marker_visible_in(px, py, (VIEW, VIEW))
}

pub fn marker_visible_in(px: i32, py: i32, view: (i32, i32)) -> bool {
    px > MARKER_MARGIN - 1 && px <= view.0 - MARKER_MARGIN && py > MARKER_MARGIN - 1 && py < view.1 - MARKER_MARGIN
}

pub fn clock_text(hour: f32) -> (String, bool) {
    let mut h = hour as i32;
    let mut m = ((f64::from(hour) - f64::from(h)) * 60.0) as i32;
    if m > 0x3b {
        m -= 0x3c;
        h += 1;
    }
    let sun = h >= SUN_HOURS.0 && h <= SUN_HOURS.1;
    let mut period = "AM";
    if h >= 12 {
        period = "PM";
        h -= 12;
    }
    if h == 0 {
        h = 12;
    }
    let text = match (h < 10, m < 10) {
        (false, true) => format!("{period} {h} : 0{m}"),
        (false, false) => format!("{period} {h} : {m}"),
        (true, true) => format!("{period} 0{h} : 0{m}"),
        (true, false) => format!("{period} 0{h} : {m}"),
    };
    (text, sun)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct QuestMark {
    pub world: (i32, i32, i32),
    pub name: String,
    pub title: String,
    pub id: i32,
}

pub fn quest_map_pos(x: i32, y: i32) -> (i32, i32) {
    marker_pos(0, x, y)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartyMark {
    pub id: i32,
    pub world: (i32, i32, i32),
    pub in_window: bool,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MinimapView {
    pub title: String,
    pub labels: [String; 3],
    pub position_label: String,
    pub quest_status_label: String,
    pub period_labels: [String; 4],
    pub scroll: (i32, i32),
    pub map: usize,
    pub saved_scroll: (i32, i32),
    pub player: Option<(i32, i32)>,
    pub targets: Vec<(i32, i32)>,
    pub quest_target: Option<QuestMark>,
    pub quest_hover: bool,
    pub party: Vec<PartyMark>,
    pub yaw: std::cell::Cell<i32>,
    pub highlight: Option<usize>,
    pub highlight_ms: i32,
    pub pressed: Option<MinimapButton>,
    pub zone: String,
    pub zone_id: i32,
    pub period: i32,
    pub hour: Option<f32>,
    pub drag: Option<(i32, i32)>,
    pub player_hover: bool,
    pub party_hover: Option<usize>,
    pub player_name: String,
    pub interlude: bool,
    pub interlude_labels: [String; 5],
    pub expanded: Option<(i32, i32)>,
    pub cursed: Vec<(i32, String)>,
    pub cursed_selected: usize,
    pub cursed_open: bool,
    pub cursed_hover: Option<usize>,
    pub cursed_marks: Vec<CursedMark>,
    pub table: Vec<TableMap>,
}

impl MinimapView {
    pub fn with_sysstrings(lookup: impl Fn(u32) -> Option<String>) -> MinimapView {
        let text = |id: u32| lookup(id).unwrap_or_else(|| format!("sysstring {id}"));
        MinimapView {
            title: text(TITLE_SYSSTRING),
            labels: [text(BUTTON_SYSSTRINGS[0]), text(BUTTON_SYSSTRINGS[1]), text(BUTTON_SYSSTRINGS[2])],
            position_label: text(POSITION_SYSSTRING),
            quest_status_label: text(QUEST_STATUS_SYSSTRING),
            period_labels: QUEST_PERIOD_SYSSTRINGS.map(text),
            interlude: interlude(),
            interlude_labels: INTERLUDE_SYSSTRINGS.map(text),
            ..Default::default()
        }
    }

    pub fn size(&self) -> (i32, i32) {
        self.expanded.unwrap_or(window_size(self.interlude))
    }

    pub fn cover(&self) -> Rect {
        if let Some((w, h)) = self.expanded {
            let full = Rect::new(EXPAND_SIDE, EXPAND_TOP, w - 2 * EXPAND_SIDE, h - EXPAND_TOP - EXPAND_BOTTOM);
            let (map_w, map_h) = self.map_size();
            if self.map == 0 || map_w <= 0 || map_h <= 0 {
                return full;
            }
            let (vw, vh) = (full.w.min(map_w), full.h.min(map_h));
            Rect::new(full.x + (full.w - vw) / 2, full.y + (full.h - vh) / 2, vw, vh)
        } else if self.interlude {
            INTERLUDE_COVER
        } else {
            COVER_RECT
        }
    }

    pub fn view(&self) -> (i32, i32) {
        let cover = self.cover();
        (cover.w, cover.h)
    }

    pub fn close_rect(&self) -> Rect {
        Rect::new(self.size().0 - crate::frame::CLOSE_INSET, crate::frame::BUTTON_Y, crate::frame::BUTTON_SIZE, crate::frame::BUTTON_SIZE)
    }

    pub fn minimize_rect(&self) -> Option<Rect> {
        (self.interlude && self.expanded.is_none())
            .then(|| Rect::new(self.size().0 - crate::frame::MINI_INSET, crate::frame::BUTTON_Y, crate::frame::BUTTON_SIZE, crate::frame::BUTTON_SIZE))
    }

    pub fn grip_rect(&self) -> Rect {
        Rect::new(0, 0, self.size().0, TITLE_HEIGHT)
    }

    pub fn zoom_out_rect(&self) -> Rect {
        let (vw, vh) = self.view();
        Rect::new(vw - (VIEW - ZOOM_OUT_RECT.x), vh - (VIEW - ZOOM_OUT_RECT.y), ZOOM_OUT_RECT.w, ZOOM_OUT_RECT.h)
    }

    pub fn cursed_lines(&self) -> Vec<&str> {
        std::iter::once(self.interlude_labels[3].as_str()).chain(self.cursed.iter().map(|(_, name)| name.as_str())).collect()
    }

    pub fn cursed_choice(&self) -> Option<i32> {
        self.cursed_selected.checked_sub(1).and_then(|index| self.cursed.get(index)).map(|(id, _)| *id)
    }

    pub fn cursed_line_rect(&self, line: usize) -> Rect {
        let combo = self.cursed_combo_rect();
        Rect::new(combo.x, combo.y + combo.h + crate::combo::ROW_HEIGHT * line as i32, combo.w, crate::combo::ROW_HEIGHT)
    }

    fn cursed_line_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.cursed_open {
            return None;
        }
        (0..self.cursed_lines().len()).find(|line| self.cursed_line_rect(*line).contains(x, y))
    }

    pub fn toggle_cursed_list(&mut self) {
        self.cursed_open = !self.cursed_open;
        self.cursed_hover = None;
    }

    pub fn choose_cursed(&mut self, line: usize) {
        if line < self.cursed_lines().len() {
            self.cursed_selected = line;
        }
        self.cursed_open = false;
        self.cursed_hover = None;
    }

    pub fn set_cursed(&mut self, weapons: Vec<(i32, String)>) {
        if self.cursed != weapons {
            self.cursed = weapons;
            self.cursed_selected = 0;
        }
    }

    pub fn cursed_target(&self) -> Option<(i32, i32, i32)> {
        let choice = self.cursed_choice();
        self.cursed_marks.iter().find(|mark| choice.is_none_or(|id| id == mark.item_id)).map(|mark| mark.world)
    }

    fn paint_cursed_marks(&self, list: &mut DrawList, cx: i32, cy: i32) {
        let start = list.quads.len();
        let half = CURSED_ICON_SIZE / 2;
        let spots: Vec<((i32, bool), (i32, i32))> = self
            .cursed_marks
            .iter()
            .map(|mark| {
                let (mx, my) = self.marker_pos(mark.world.0, mark.world.1);
                ((mark.item_id, mark.dropped), (mx - self.scroll.0, my - self.scroll.1))
            })
            .collect();
        let (width, height) = CURSED_ICON_TEXTURE;
        for (index, ((item_id, dropped), (px, py))) in spots.iter().enumerate() {
            let shared = spots.iter().enumerate().any(|(other, (_, (ox, oy)))| other != index && (ox - px).abs() < half && (oy - py).abs() < half);
            if shared && index > 0 {
                continue;
            }
            let texture = match (shared, *item_id) {
                (true, _) => CURSED_ICON_BOTH,
                (false, AKAMANAH_ID) => CURSED_ICON_AKAMANAH,
                _ => CURSED_ICON_ZARICHE,
            };
            let texture = if *dropped && !shared { format!("{texture}{CURSED_ICON_DROP_SUFFIX}") } else { texture.to_string() };
            let x = cx + px - width / 2 + CURSED_ICON_OFFSET.0;
            let y = cy + py - width / 2 + CURSED_ICON_OFFSET.1;
            list.draw_texture(x, y, width, height, 0, 0, width, height, &texture, 1.0);
        }
        list.clip_from(start, Rect::new(cx, cy, self.view().0, self.view().1));
    }

    fn paint_cursed_list(&self, list: &mut DrawList, x: i32, y: i32, font: &BitmapFont) {
        if !self.cursed_open {
            return;
        }
        let text_height = font.line_height as i32;
        for (line, text) in self.cursed_lines().into_iter().enumerate() {
            let row = self.cursed_line_rect(line);
            let (rx, ry) = (x + row.x, y + row.y);
            // the row art is see-through, so the list needs a solid back over the map
            list.draw_fill(rx, ry, row.w, row.h, Argb(0xFF000000));
            for (dx, width, texture) in [(0, 8, crate::combo::NORMAL[0]), (8, row.w - 16, crate::combo::NORMAL[1]), (row.w - 8, 8, crate::combo::NORMAL[2])] {
                list.draw_texture(rx + dx, ry, width, row.h, 0, 0, 8, crate::combo::ROW_HEIGHT, texture, 1.0);
            }
            if self.cursed_hover == Some(line) {
                list.draw_texture(rx + 1, ry, row.w - 32, 16, 0, 0, 16, 13, crate::combo::SELECT, 1.0);
                list.draw_texture(rx + row.w - 31, ry, 32, 16, 0, 0, 32, 13, crate::combo::SELECT_END, 1.0);
            }
            list.draw_text(rx + crate::combo::INDENT, ry + row.h / 2 - text_height / 2, TEXT_COLOR, text, font);
        }
    }

    pub fn cursed_combo_rect(&self) -> Rect {
        match self.expanded {
            Some((w, _)) => Rect::new(w - 61 - CURSED_COMBO_RECT.w, 26, CURSED_COMBO_RECT.w, CURSED_COMBO_RECT.h),
            None => CURSED_COMBO_RECT,
        }
    }

    pub fn set_expanded(&mut self, size: Option<(i32, i32)>) {
        let (vw, vh) = self.view();
        let centre = (self.scroll.0 + vw / 2, self.scroll.1 + vh / 2);
        self.expanded = size;
        self.drag = None;
        self.scroll = self.scroll_in(centre, self.view());
    }

    pub fn buttons(&self) -> Vec<(MinimapButton, Rect)> {
        if let Some((w, h)) = self.expanded {
            let y = h - 7 - 23;
            vec![
                (MinimapButton::CurrentLoc, Rect::new(w - 246 - 76, y, 76, 23)),
                (MinimapButton::PartyMember, Rect::new(w - 166 - 76, y, 76, 23)),
                (MinimapButton::TargetLoc, Rect::new(w - 86 - 76, y, 76, 23)),
                (MinimapButton::Enlarge, Rect::new(w - 6 - 76, y, 76, 23)),
                (MinimapButton::Find, Rect::new(w - 8 - 47, 25, 47, 21)),
            ]
        } else if self.interlude {
            INTERLUDE_BUTTONS.to_vec()
        } else {
            BUTTONS.iter().enumerate().map(|(i, button)| (*button, button_rect(i))).collect()
        }
    }

    fn label(&self, button: MinimapButton) -> &str {
        match button {
            MinimapButton::PartyMember => &self.labels[0],
            MinimapButton::TargetLoc => &self.labels[1],
            MinimapButton::CurrentLoc => &self.labels[2],
            MinimapButton::Enlarge => &self.interlude_labels[if self.expanded.is_some() { 4 } else { 0 }],
            MinimapButton::Find => &self.interlude_labels[1],
            MinimapButton::WorldInfo => &self.interlude_labels[2],
            MinimapButton::ZoomIn(_) | MinimapButton::ZoomOut => "",
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<MinimapHit> {
        let (w, h) = self.size();
        if !Rect::new(0, 0, w, h).contains(x, y) {
            return None;
        }
        if self.close_rect().contains(x, y) {
            return Some(MinimapHit::Close);
        }
        if self.minimize_rect().is_some_and(|rect| rect.contains(x, y)) {
            return Some(MinimapHit::Minimize);
        }
        if self.interlude {
            if let Some(line) = self.cursed_line_at(x, y) {
                return Some(MinimapHit::ComboItem(line));
            }
            if self.cursed_combo_rect().contains(x, y) {
                return Some(MinimapHit::Combo);
            }
        }
        if y < TITLE_HEIGHT {
            return Some(MinimapHit::Title);
        }
        for (button, rect) in self.buttons() {
            if rect.contains(x, y) {
                return Some(MinimapHit::Button(button));
            }
        }
        if self.cover().contains(x, y) {
            let (lx, ly) = (x - self.cover().x, y - self.cover().y);
            if self.map == 0 {
                let rects: Vec<Rect> = self
                    .zoom_spots()
                    .iter()
                    .map(|(sx, sy)| Rect::new(sx - self.scroll.0, sy - self.scroll.1, ZOOM_BUTTON_SIZE, ZOOM_BUTTON_SIZE))
                    .collect();
                if let Some(index) = rects.iter().position(|rect| rect.contains(lx, ly)) {
                    return Some(MinimapHit::Button(MinimapButton::ZoomIn(index)));
                }
            } else if self.zoom_out_rect().contains(lx, ly) {
                return Some(MinimapHit::Button(MinimapButton::ZoomOut));
            }
            return Some(MinimapHit::Cover);
        }
        Some(MinimapHit::Body)
    }

    pub fn quest_point(&self) -> Option<(i32, i32)> {
        self.quest_target.as_ref().map(|mark| self.marker_pos(mark.world.0, mark.world.1))
    }

    pub fn press_map(&mut self, x: i32, y: i32) -> bool {
        let (mx, my) = (x - self.cover().x, y - self.cover().y);
        if (1..=self.view().0).contains(&mx) && (1..=self.view().1).contains(&my) {
            self.drag = Some((mx, my));
            return true;
        }
        false
    }

    pub fn release_map(&mut self) {
        self.drag = None;
    }

    pub fn party_positions(&self) -> Vec<(usize, (i32, i32))> {
        let mut shown = 0;
        let mut positions = Vec::new();
        for (index, mark) in self.party.iter().enumerate() {
            if (mark.world.0 == -1 && mark.world.1 == -1) || !mark.in_window {
                continue;
            }
            let (mx, my) = self.marker_pos(mark.world.0, mark.world.1);
            let (px, py) = (mx - self.scroll.0, my - self.scroll.1);
            if shown <= MAX_PARTY_MARKS && marker_visible_in(px, py, self.view()) {
                positions.push((index, (px, py)));
                shown += 1;
            }
        }
        positions
    }

    pub fn party_tooltip(&self) -> Option<(String, (i32, i32))> {
        let positions = self.party_positions();
        let index = self.party_hover.or(self.highlight)?;
        let (_, (px, py)) = positions.into_iter().find(|(i, _)| *i == index)?;
        let name = self.party.get(index)?.name.clone();
        (!name.is_empty()).then_some((name, (self.cover().x + px, self.cover().y + py)))
    }

    fn player_view_pos(&self) -> Option<(i32, i32)> {
        self.player.map(|(px, py)| (px - self.scroll.0, py - self.scroll.1))
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        let (mx, my) = (x - self.cover().x, y - self.cover().y);
        if let Some((click_x, click_y)) = self.drag
            && mx > 0
            && mx <= self.view().0
            && my > 0
            && my <= self.view().1
        {
            let (width, height) = self.map_size();
            let (dx, dy) = (click_x - mx, click_y - my);
            self.scroll.0 = if dx > 0 { (self.scroll.0 + dx).min((width - self.view().0).max(0)) } else { (self.scroll.0 - dx.abs()).max(0) };
            self.scroll.1 = if dy > 0 { (self.scroll.1 + dy).min((height - self.view().1).max(0)) } else { (self.scroll.1 - dy.abs()).max(0) };
        }
        self.player_hover = self.player_view_pos().is_some_and(|(px, py)| {
            (MARKER_MARGIN..=self.view().0 - MARKER_MARGIN).contains(&px)
                && (MARKER_MARGIN..self.view().1 - MARKER_MARGIN).contains(&py)
                && (px - 10..=px + 10).contains(&mx)
                && (py - 10..=py + 10).contains(&my)
        });
        if self.drag.is_some() {
            self.drag = Some((mx, my));
        }
        self.cursed_hover = self.cursed_line_at(x, y);
        self.party_hover = self
            .party_positions()
            .into_iter()
            .find(|(_, (px, py))| (*px..*px + PARTY_MARK_SIZE).contains(&mx) && (*py..*py + PARTY_MARK_SIZE).contains(&my))
            .map(|(index, _)| index);
        self.quest_hover = self.quest_point().is_some_and(|point| {
            let (dx, dy) = (point.0 - self.scroll.0, point.1 - self.scroll.1);
            (QUEST_MARK_EDGE..=self.view().0 - QUEST_MARK_EDGE).contains(&dx)
                && (QUEST_MARK_EDGE..self.view().1 - QUEST_MARK_EDGE).contains(&dy)
                && (dx..=dx + QUEST_MARK_HIT).contains(&mx)
                && (dy - QUEST_MARK_HIT..=dy).contains(&my)
        });
    }

    pub fn paint_player_tooltip(&self, list: &mut DrawList, x: i32, y: i32, font: &BitmapFont) {
        let (Some((px, py)), true) = (self.player_view_pos(), self.player_hover) else { return };
        let (cx, cy) = (x + self.cover().x, y + self.cover().y);
        let width = font.measure(&self.player_name) as i32;
        let height = font.line_height as i32;
        let mut tx = px;
        let mut ty = py + 10;
        if width + tx + 16 > self.view().0 - QUEST_TIP_MARGIN {
            tx = self.view().0 - QUEST_TIP_MARGIN - 16 - width;
        }
        if height + ty + 16 > self.view().1 - QUEST_TIP_MARGIN {
            ty = self.view().1 - QUEST_TIP_MARGIN - 16 - height;
        }
        let start = list.quads.len();
        crate::tooltip::paint_frame(list, cx + tx, cy + ty, width + 2 * QUEST_TIP_FRAME, height + 2 * QUEST_TIP_FRAME);
        list.draw_text(cx + tx + QUEST_TIP_FRAME, cy + ty + QUEST_TIP_FRAME, TEXT_COLOR, &self.player_name, font);
        list.clip_from(start, Rect::new(cx, cy, self.view().0, self.view().1));
    }

    pub fn paint_quest_tooltip(&self, list: &mut DrawList, x: i32, y: i32, font: &BitmapFont) {
        let (Some(mark), Some(point), true) = (self.quest_target.as_ref(), self.quest_point(), self.quest_hover) else { return };
        let (cx, cy) = (x + self.cover().x, y + self.cover().y);
        let (bx, by) = (point.0 - self.scroll.0, point.1 - self.scroll.1);
        let line = font.line_height as i32;
        let first = font.measure(&mark.name) as i32;
        let second = if mark.id > 0 { font.measure(&mark.title) as i32 } else { 0 };
        let width = first.max(second);
        let height = if mark.id > 0 { line * 2 + 2 } else { line + 2 };
        let mut tx = (bx - QUEST_TIP_MARGIN).max(QUEST_TIP_MARGIN);
        let mut ty = if by - QUEST_TIP_MARGIN < QUEST_TIP_MARGIN { QUEST_TIP_MARGIN } else { by + QUEST_TIP_MARGIN };
        if tx + width + 0x10 > self.view().0 - QUEST_TIP_MARGIN {
            tx = self.view().0 - width - 0x15;
        }
        if ty + height + 0x10 > self.view().1 - QUEST_TIP_MARGIN {
            ty = self.view().1 - height - 0x15;
        }
        let start = list.quads.len();
        crate::tooltip::paint_frame(list, cx + tx, cy + ty, width + 2 * QUEST_TIP_FRAME, height + 2 * QUEST_TIP_FRAME);
        list.draw_text(cx + tx + QUEST_TIP_FRAME, cy + ty + QUEST_TIP_FRAME, TEXT_COLOR, &mark.name, font);
        if mark.id > 0 {
            list.draw_text(cx + tx + QUEST_TIP_FRAME, cy + ty + 10 + line, TEXT_COLOR, &mark.title, font);
        }
        list.clip_from(start, Rect::new(cx, cy, self.view().0, self.view().1));
    }

    pub fn tick(&mut self, delta_ms: i32) {
        if self.highlight.is_some() {
            self.highlight_ms -= delta_ms;
            if self.highlight_ms <= 0 {
                self.highlight = None;
            }
        }
    }

    pub fn set_table(&mut self, table: Vec<TableMap>) {
        self.table = table;
    }

    pub fn map_of_zone(&self, zone_id: i32) -> usize {
        match zone_map(zone_id) {
            0 => self
                .table
                .iter()
                .position(|map| map.zone == zone_id)
                .map_or(0, |index| TOWN_MAP_NAMES.len() + index + 1),
            map => map,
        }
    }

    fn table_map(&self, map: usize) -> Option<&TableMap> {
        self.table.get(map.checked_sub(TOWN_MAP_NAMES.len() + 1)?)
    }

    pub fn map_size(&self) -> (i32, i32) {
        match self.table_map(self.map) {
            Some(map) => map.size,
            None => map_size(self.map),
        }
    }

    pub fn to_map(&self, x: i32, y: i32) -> (i32, i32) {
        let Some(map) = self.table_map(self.map) else { return to_map(self.map, x, y) };
        (
            (f64::from(x.wrapping_sub(map.origin.0)) * f64::from(map.scale)) as i32,
            (f64::from(y.wrapping_sub(map.origin.1)) * f64::from(map.scale)) as i32,
        )
    }

    pub fn marker_pos(&self, x: i32, y: i32) -> (i32, i32) {
        if self.table_map(self.map).is_some() {
            return self.to_map(x, y);
        }
        marker_pos(self.map, x, y)
    }

    pub fn player_pos(&self, x: i32, y: i32, z: i32) -> (i32, i32) {
        if self.table_map(self.map).is_some() {
            return self.to_map(x, y);
        }
        player_pos(self.map, x, y, z)
    }

    fn scroll_in(&self, pos: (i32, i32), view: (i32, i32)) -> (i32, i32) {
        scroll_in_size(self.map_size(), pos, view)
    }

    pub fn town_texture(&self) -> Option<(String, (i32, i32))> {
        if self.map == 0 {
            return None;
        }
        match self.table_map(self.map) {
            Some(map) => Some((format!("{TOWN_MAP_PREFIX}{}", map.texture), map.size)),
            None => TOWN_MAP_NAMES.get(self.map - 1).map(|name| (format!("{TOWN_MAP_PREFIX}{name}"), map_size(self.map))),
        }
    }

    pub fn zoom_spots(&self) -> Vec<(i32, i32)> {
        let mut spots: Vec<(i32, i32)> = ZOOM_IN_SPOTS.to_vec();
        spots.extend(self.table.iter().filter(|map| zone_map(map.zone) == 0).map(|map| map.world_spot));
        spots
    }

    fn zoom_map(&self, index: usize) -> usize {
        match index.checked_sub(ZOOM_IN_SPOTS.len()) {
            None => index + 1,
            Some(extra) => self
                .table
                .iter()
                .enumerate()
                .filter(|(_, map)| zone_map(map.zone) == 0)
                .nth(extra)
                .map_or(0, |(position, _)| TOWN_MAP_NAMES.len() + position + 1),
        }
    }

    pub fn center_on(&mut self, map: (i32, i32)) {
        self.scroll = self.scroll_in(map, self.view());
    }

    pub fn show(&mut self, zone_id: i32, player: (i32, i32, i32)) {
        self.map = self.map_of_zone(zone_id);
        self.saved_scroll = (0, 0);
        let (width, height) = self.map_size();
        if width > 0 && height > 0 {
            self.center_on(self.player_pos(player.0, player.1, player.2));
        }
    }

    pub fn center_world(&mut self, world: (i32, i32, i32), zone_map_at: usize, keep_town: bool) {
        if keep_town {
            if self.map != zone_map_at {
                self.map = 0;
            }
        } else {
            if self.map == 0 {
                self.saved_scroll = self.scroll;
            }
            self.map = zone_map_at;
        }
        let (width, height) = self.map_size();
        if width > 0 && height > 0 {
            self.center_on(self.player_pos(world.0, world.1, world.2));
        }
    }

    pub fn zoom_in(&mut self, index: usize, player: (i32, i32)) {
        self.map = self.zoom_map(index);
        self.saved_scroll = self.scroll;
        let (width, height) = self.map_size();
        let (tx, ty) = self.to_map(player.0, player.1);
        self.scroll = if (0..=width).contains(&tx) && (0..=height).contains(&ty) { self.scroll_in((tx, ty), self.view()) } else { (0, 0) };
    }

    pub fn zoom_out(&mut self, player: (i32, i32, i32)) {
        if self.map == 0 {
            return;
        }
        self.scroll = self.saved_scroll;
        self.map = 0;
        self.center_on(player_pos(0, player.0, player.1, player.2));
    }

    pub fn paint(&self, list: &mut DrawList, x: i32, y: i32, font: &BitmapFont, alpha: f32) {
        let (w, h) = self.size();
        let (cx, cy) = (x + self.cover().x, y + self.cover().y);
        if self.interlude {
            let enlarged = self.expanded.is_some();
            FrameCtrl { minimize_button: !enlarged, ..FrameCtrl::titled(&self.title, true) }.paint(list, x, y, w, h, font, alpha);
            let back = if enlarged { EXPAND_BACK } else { MAP_BACK };
            list.draw_texture(x, y + TITLE_HEIGHT, w, h - TITLE_HEIGHT, 0, 0, w, h - TITLE_HEIGHT, back, alpha);
            let lines: Vec<String> = self.cursed_lines().into_iter().map(str::to_string).collect();
            let mut combo = crate::combo::ComboBox::new(self.cursed_combo_rect(), lines, font.line_height as i32);
            combo.selected = self.cursed_selected as i32;
            combo.paint(list, (x, y), font, false, self.cursed_open);
        } else {
            FrameCtrl::titled(&self.title, true).paint(list, x, y, w, h, font, alpha);
            list.draw_texture(cx, cy, VIEW, VIEW, 0, 0, VIEW, VIEW, MAP_BACK, alpha);
        }
        if self.map == 0 {
            for row in 0..MAP_ROWS {
                for col in 0..MAP_COLUMNS {
                    if let Some((rect, (u, v))) = tile_placement_in(col, row, self.scroll, self.view()) {
                        let texture = format!("{}{}", world_map_prefix(), 1 + col + row * MAP_COLUMNS);
                        list.draw_texture(cx + rect.x, cy + rect.y, rect.w, rect.h, u, v, rect.w, rect.h, &texture, 1.0);
                    }
                }
            }
        } else if let Some((texture, (map_w, map_h))) = self.town_texture() {
            let (tw, th) = (self.view().0.min(map_w), self.view().1.min(map_h));
            list.draw_texture(cx, cy, tw, th, self.scroll.0, self.scroll.1, tw, th, &texture, 1.0);
        }
        if self.map == 0 {
            self.paint_grid(list, cx, cy, font);
        }
        for (_, (px, py)) in self.party_positions() {
            list.draw_texture(cx + px, cy + py, PARTY_MARK_SIZE, PARTY_MARK_SIZE, 0, 0, PARTY_MARK_SIZE, PARTY_MARK_SIZE, PARTY_MARK, 1.0);
        }
        if let Some((mx, my)) = self.player {
            let (px, py) = (mx - self.scroll.0, my - self.scroll.1);
            if marker_visible_in(px, py, self.view()) {
                let (ox, oy) = (cx + px - MARKER_SIZE / 2, cy + py - MARKER_SIZE / 2);
                list.draw_texture_rotated(ox, oy, MARKER_SIZE, MARKER_SIZE, MARKER_SIZE, MARKER_SIZE, MINIMAP_POS, compass_rotation(self.yaw.get()), 1.0);
            }
        }
        for &(wx, wy) in &self.targets {
            let (mx, my) = self.marker_pos(wx, wy);
            let (px, py) = (mx - self.scroll.0, my - self.scroll.1);
            if marker_visible_in(px, py, self.view()) {
                list.draw_texture(cx + px, cy + py, MARKER_SIZE, MARKER_SIZE, 0, 0, MARKER_SIZE, MARKER_SIZE, TARGET_POS, 1.0);
            }
        }
        if let Some(point) = self.quest_point() {
            let (px, py) = (point.0 - self.scroll.0, point.1 - self.scroll.1);
            list.draw_texture(cx + px, cy + py - QUEST_MARK_RISE, MARKER_SIZE, MARKER_SIZE, 0, 0, MARKER_SIZE, MARKER_SIZE, MAP_ICON_MARK, 1.0);
        }
        self.paint_zoom_buttons(list, cx, cy);
        self.paint_cursed_marks(list, cx, cy);
        let (vw, vh) = self.view();
        if self.interlude && self.expanded.is_none() {
            list.draw_texture(cx, cy, vw, TOP_SHADOW_HEIGHT, 0, 0, vw, TOP_SHADOW_HEIGHT, TOP_SHADOW, 1.0);
        }
        let bar = Rect::new(BOTTOM_BAR_RECT.x, vh - (VIEW - BOTTOM_BAR_RECT.y), vw + (BOTTOM_BAR_RECT.w - VIEW), BOTTOM_BAR_RECT.h);
        let mut drawn = 0;
        while drawn < bar.w {
            let piece = (bar.w - drawn).min(BOTTOM_BAR_RECT.w);
            list.draw_texture(cx + bar.x + drawn, cy + bar.y, piece, bar.h, 0, 0, piece, bar.h, MAP_SHADOW, 1.0);
            drawn += piece;
        }
        let position = format!("{} : {}", self.position_label, self.zone);
        list.draw_text(cx + BOTTOM_TEXT_X, cy + vh - POSITION_TEXT_RISE, TEXT_COLOR, &position, font);
        if let Some(label) = usize::try_from(self.period).ok().and_then(|i| self.period_labels.get(i)) {
            let status = format!("{} : {}", self.quest_status_label, label);
            list.draw_text(cx + BOTTOM_TEXT_X, cy + vh - QUEST_TEXT_RISE, TEXT_COLOR, &status, font);
        }
        if let Some(hour) = self.hour {
            let (text, sun) = clock_text(hour);
            let icon = CLOCK_ICON_RECT;
            let texture = if sun { MAP_SUN } else { MAP_MOON };
            list.draw_texture(cx + icon.x, cy + icon.y, icon.w, icon.h, 0, 0, icon.w, icon.h, texture, 1.0);
            list.draw_text(cx + CLOCK_TEXT_POS.0, cy + CLOCK_TEXT_POS.1, TEXT_COLOR, &text, font);
        }
        for (button, rect) in self.buttons() {
            let (normal, down) = if button == MinimapButton::Find { (SMALL_BTN_NORMAL, SMALL_BTN_DOWN) } else { (BTN_NORMAL, BTN_DOWN) };
            TextButton::new(rect, normal, down, self.label(button)).paint(list, x, y, self.pressed == Some(button), font);
        }
        if self.interlude {
            self.paint_cursed_list(list, x, y, font);
        }
    }

    pub fn zoom_in_rect(&self, index: usize) -> Rect {
        let Some((x, y)) = self.zoom_spots().get(index).copied() else { return Rect::new(0, 0, 0, 0) };
        Rect::new(x - self.scroll.0, y - self.scroll.1, ZOOM_BUTTON_SIZE, ZOOM_BUTTON_SIZE)
    }

    fn paint_zoom_buttons(&self, list: &mut DrawList, cx: i32, cy: i32) {
        let start = list.quads.len();
        if self.map == 0 {
            for (index, (x, y)) in self.zoom_spots().into_iter().enumerate() {
                let rect = Rect::new(x - self.scroll.0, y - self.scroll.1, ZOOM_BUTTON_SIZE, ZOOM_BUTTON_SIZE);
                let texture = ZOOM_IN_TEXTURES[usize::from(self.pressed == Some(MinimapButton::ZoomIn(index)))];
                list.draw_texture(cx + rect.x, cy + rect.y, rect.w, rect.h, 0, 0, rect.w, rect.h, texture, 1.0);
            }
        } else {
            let rect = self.zoom_out_rect();
            let texture = ZOOM_OUT_TEXTURES[usize::from(self.pressed == Some(MinimapButton::ZoomOut))];
            list.draw_texture(cx + rect.x, cy + rect.y, rect.w, rect.h, 0, 0, rect.w, rect.h, texture, 1.0);
        }
        list.clip_from(start, Rect::new(cx, cy, self.view().0, self.view().1));
    }

    fn paint_grid(&self, list: &mut DrawList, cx: i32, cy: i32, font: &BitmapFont) {
        let step = grid_step();
        let (vw, vh) = self.view();
        let line_height = font.line_height as i32;
        let first_x = step - self.scroll.0 % step;
        let first_col = self.scroll.0 / step + GRID_LABEL_BASE;
        for i in 0..=vw / step {
            let (gx, col) = (first_x + i * step, first_col + i);
            // the original leaves the last line to the window's clipping; nothing clips here
            if gx >= vw {
                break;
            }
            if col >= 0 && gx > GRID_LABEL_MIN_X {
                let label = col.to_string();
                let lw = font.measure(&label) as i32;
                list.draw_text(cx + gx - lw / 2, cy + 2, TEXT_COLOR, &label, font);
            }
            list.draw_vline(cx + gx, cy + line_height, vh - line_height, GRID_LINE_COLOR);
        }
        let first_y = step - self.scroll.1 % step;
        let first_row = self.scroll.1 / step + GRID_LABEL_BASE;
        for i in 0..=vh / step {
            let (gy, row) = (first_y + i * step, first_row + i);
            if gy >= vh {
                break;
            }
            let mut lw = 0;
            if row >= 0 {
                let label = (row + 1).to_string();
                lw = font.measure(&label) as i32;
                if gy > GRID_LABEL_MIN_Y {
                    list.draw_text(cx, cy + gy - line_height / 2, TEXT_COLOR, &label, font);
                }
            }
            list.draw_hline(cx + lw, cy + gy, vw - lw, GRID_LINE_COLOR);
        }
    }
}

pub fn close_button() -> Rect {
    Rect::new(MINIMAP_SIZE.0 - crate::frame::CLOSE_INSET, crate::frame::BUTTON_Y, crate::frame::BUTTON_SIZE, crate::frame::BUTTON_SIZE)
}

pub fn grip() -> Rect {
    Rect::new(0, 0, MINIMAP_SIZE.0, TITLE_HEIGHT)
}

pub fn default_position(viewport: (i32, i32)) -> (i32, i32) {
    crate::mainwnd::default_position(viewport)
}

pub fn initial_position(viewport: (i32, i32)) -> crate::initial_position::InitialPosition {
    crate::mainwnd::initial_position(viewport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{Glyphs, gly};

    fn font() -> BitmapFont {
        let glyphs: Vec<[i32; 4]> = (0..95).map(|i| [i * 7, 6, 0, 13]).collect();
        let bytes = gly(&[(0x20, &glyphs)], (1024, 128));
        BitmapFont::new("L2Font-e.SmallFont-e".into(), Glyphs::parse(&bytes).unwrap())
    }

    #[test]
    fn tile_placement_follows_fun_100b9490() {
        assert_eq!(tile_placement(0, 0, (0, 0)), Some((Rect::new(0, 0, 328, 328), (0, 0))));
        assert_eq!(tile_placement(0, 0, (900, 0)), Some((Rect::new(0, 0, 124, 328), (900, 0))));
        assert_eq!(tile_placement(1, 0, (900, 0)), Some((Rect::new(124, 0, 204, 328), (0, 0))));
        assert_eq!(tile_placement(1, 0, (0, 0)), None);
        assert_eq!(tile_placement(0, 0, (0, 1000)), Some((Rect::new(0, 0, 328, 24), (0, 1000))));
        assert_eq!(tile_placement(0, 1, (0, 1000)), Some((Rect::new(0, 24, 328, 304), (0, 0))));
        assert_eq!(tile_placement(0, 2, (0, 1000)), None);
        assert_eq!(tile_placement(0, 1, (0, 1024)), Some((Rect::new(0, 0, 328, 328), (0, 0))));
    }

    #[test]
    fn the_world_maps_through_the_loadmaps_tables_and_the_fixed_spot() {
        assert_eq!(world_to_map(-131072, -262144), (0, 0));
        assert_eq!(world_to_map(83400, 148000), (1073, 2052));
        assert_eq!(player_map_pos(83400.7, 148000.2, -3500.0), (1073, 2052));
        assert_eq!(player_map_pos(45000.0, 245000.0, -6000.0), FIXED_SPOT_MAP);
        assert_eq!(player_map_pos(45000.0, 245000.0, -3000.0), world_to_map(45000, 245000));
        assert_eq!(grid_step(), 61);
    }

    #[test]
    fn the_interlude_window_has_its_top_row_a_lower_map_and_four_buttons_below() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.interlude = true;
        assert_eq!(view.size(), (334, 413));
        assert_eq!(view.hit(100, 30), Some(MinimapHit::Combo));
        assert_eq!(view.hit(190, 30), Some(MinimapHit::Body));
        assert_eq!(view.hit(200, 30), Some(MinimapButton::Find.into()));
        assert_eq!(view.hit(260, 30), Some(MinimapButton::WorldInfo.into()));
        assert_eq!(view.hit(100, 100), Some(MinimapHit::Cover));
        assert_eq!(view.hit(20, 390), Some(MinimapButton::CurrentLoc.into()));
        assert_eq!(view.hit(100, 390), Some(MinimapButton::PartyMember.into()));
        assert_eq!(view.hit(180, 390), Some(MinimapButton::TargetLoc.into()));
        assert_eq!(view.hit(260, 390), Some(MinimapButton::Enlarge.into()));
        assert_eq!(view.hit(100, 412), Some(MinimapHit::Body));
        assert_eq!(view.hit(100, 413), None);
        assert_eq!(view.hit(334 - 35, 8), Some(MinimapHit::Minimize));
        assert_eq!(view.hit(334 - 15, 8), Some(MinimapHit::Close));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        let back = list.quads.iter().find(|q| q.texture == MAP_BACK).unwrap();
        assert_eq!((back.y, back.h), (20.0, 393.0));
        assert!(list.quads.iter().any(|q| q.texture == TOP_SHADOW && q.y == 51.0));
        assert!(list.quads.iter().any(|q| q.texture == SMALL_BTN_NORMAL && (q.x, q.y) == (193.0, 25.0)));
        assert_eq!(list.quads.iter().filter(|q| q.texture == BTN_NORMAL).count(), 5);
    }

    #[test]
    fn the_enlarged_map_grows_with_the_screen_and_hangs_its_controls_from_the_edges() {
        assert_eq!(expanded_size((1920, 1080)), (1020, 1020));
        assert_eq!(expanded_size((800, 600)), (540, 540));
        assert_eq!(expanded_size((5000, 5000)), (1804 + 12, 2624 + 88));
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.interlude = true;
        view.scroll = (836, 1836);
        view.set_expanded(Some((1020, 1020)));
        assert_eq!(view.view(), (1008, 932));
        assert_eq!(view.scroll, (836 + 164 - 504, 1836 + 164 - 466));
        assert_eq!(view.hit(1020 - 40, 1020 - 20), Some(MinimapButton::Enlarge.into()));
        assert_eq!(view.hit(1020 - 30, 30), Some(MinimapButton::Find.into()));
        assert_eq!(view.hit(500, 500), Some(MinimapHit::Cover));
        assert_eq!(view.hit(1020 - 15, 8), Some(MinimapHit::Close));
        assert_eq!(view.hit(1020 - 35, 8), Some(MinimapHit::Title));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        let tiles: Vec<_> = list.quads.iter().filter(|q| q.texture.contains("worldmap")).collect();
        let area: f32 = tiles.iter().map(|q| q.w * q.h).sum();
        assert_eq!(area, 1008.0 * 932.0);
        assert!(list.quads.iter().any(|q| q.texture == EXPAND_BACK));
        view.set_expanded(None);
        assert_eq!(view.view(), (328, 328));
        assert_eq!(view.scroll, (836, 1836));
        assert_eq!(tile_placement_in(1, 1, (500, 500), (1008, 932)), Some((Rect::new(524, 524, 484, 408), (0, 0))));
        view.set_expanded(Some((1020, 1020)));
        view.zoom_in(7, (45_000, 49_000));
        assert_eq!(view.cover(), Rect::new(6 + (1008 - 633) / 2, 51 + (932 - 675) / 2, 633, 675));
        assert_eq!(view.scroll, (0, 0));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        let shadows: Vec<_> = list.quads.iter().filter(|q| q.texture == MAP_SHADOW).collect();
        assert_eq!(shadows.iter().map(|q| q.w as i32).collect::<Vec<_>>(), [329, 305]);
    }

    #[test]
    fn the_cursed_weapon_combo_lists_the_weapons_and_find_follows_the_choice() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.interlude = true;
        assert_eq!(view.cursed_lines(), ["s1463"]);
        view.set_cursed(vec![(AKAMANAH_ID, "Blood Sword Akamanah".into()), (ZARICHE_ID, "Demonic Sword Zariche".into())]);
        assert_eq!(view.cursed_lines(), ["s1463", "Blood Sword Akamanah", "Demonic Sword Zariche"]);
        assert_eq!(view.hit(100, 30), Some(MinimapHit::Combo));
        assert_eq!(view.hit(100, 60), Some(MinimapHit::Cover));
        view.toggle_cursed_list();
        assert_eq!(view.hit(100, 27 + 19 + 2), Some(MinimapHit::ComboItem(0)));
        assert_eq!(view.hit(100, 27 + 19 + 17 * 2 + 2), Some(MinimapHit::ComboItem(2)));
        assert_eq!(view.hit(100, 27 + 19 + 17 * 3 + 2), Some(MinimapHit::Cover));
        view.mouse_move(100, 27 + 19 + 17 + 2);
        assert_eq!(view.cursed_hover, Some(1));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        assert!(list.quads.iter().any(|q| q.texture == crate::combo::SELECT));
        view.cursed_marks = vec![
            CursedMark { item_id: ZARICHE_ID, world: (83_400, 148_000, -3_400), dropped: false },
            CursedMark { item_id: AKAMANAH_ID, world: (-80_000, 150_000, -3_000), dropped: true },
        ];
        assert_eq!(view.cursed_target(), Some((83_400, 148_000, -3_400)));
        view.choose_cursed(1);
        assert!(!view.cursed_open);
        assert_eq!(view.cursed_choice(), Some(AKAMANAH_ID));
        assert_eq!(view.cursed_target(), Some((-80_000, 150_000, -3_000)));
        view.cursed_marks.truncate(1);
        assert_eq!(view.cursed_target(), None);
        view.scroll = scroll_for(0, marker_pos(0, 83_400, 148_000));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        let icons: Vec<_> = list.quads.iter().filter(|q| q.texture == CURSED_ICON_ZARICHE).collect();
        assert_eq!(icons.len(), 1);
        assert_eq!((icons[0].w, icons[0].h), (64.0, 128.0));
        view.cursed_marks[0].dropped = true;
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        assert_eq!(list.quads.iter().filter(|q| q.texture == "L2UI_CH3.MiniMap.cursedmapicon01_drop").count(), 1);
    }

    #[test]
    fn the_scroll_centers_on_the_player_within_the_map_and_the_view_hits_its_parts() {
        assert_eq!(scroll_centered_on((100, 100)), (0, 0));
        assert_eq!(scroll_centered_on((1000, 2000)), (836, 1836));
        assert_eq!(scroll_centered_on((3000, 4000)), (1804 - 328, 2624 - 328));
        let view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        assert_eq!(view.hit(100, 100), Some(MinimapHit::Cover));
        assert_eq!(view.hit(100, 10), Some(MinimapHit::Title));
        assert_eq!(view.hit(100, 360), Some(MinimapButton::PartyMember.into()));
        assert_eq!(view.hit(260, 360), Some(MinimapHit::Button(MinimapButton::CurrentLoc)));
        assert_eq!(view.hit(400, 10), None);
        assert_eq!(default_position((1558, 933)), (0, 933 / 2 - 252));
        assert!(marker_visible(12, 12));
        assert!(!marker_visible(11, 12));
        assert!(marker_visible(316, 315));
        assert!(!marker_visible(317, 315));
        assert!(!marker_visible(316, 316));
    }

    #[test]
    fn a_party_marker_names_its_member_on_hover_and_while_it_is_the_picked_one() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.party = vec![PartyMark { id: 7, world: (71_000, 140_000, 0), in_window: true, name: "Ana".into() }];
        view.scroll = scroll_for(0, marker_pos(0, 71_000, 140_000));
        let (index, (px, py)) = view.party_positions()[0];
        assert_eq!(index, 0);
        assert_eq!(view.party_tooltip(), None);
        view.mouse_move(COVER_RECT.x + px + 3, COVER_RECT.y + py + 3);
        assert_eq!(view.party_tooltip(), Some(("Ana".to_string(), (COVER_RECT.x + px, COVER_RECT.y + py))));
        view.mouse_move(COVER_RECT.x + px + PARTY_MARK_SIZE, COVER_RECT.y + py);
        assert_eq!(view.party_hover, None);
        view.highlight = Some(0);
        assert_eq!(view.party_tooltip().map(|tip| tip.0), Some("Ana".to_string()));
    }

    #[test]
    fn the_quest_tooltip_has_one_line_when_there_is_no_tracked_quest() {
        let font = BitmapFont::new("f".into(), crate::font::Glyphs::parse(&crate::font::gly(&[(0x20, &(0..95).map(|i| [i * 7, 6, 0, 13]).collect::<Vec<_>>())], (1024, 128))).unwrap());
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.quest_target = Some(QuestMark { world: (71_000, 140_000, 0), name: "Mark".into(), title: "Quest".into(), id: 0 });
        view.scroll = scroll_for(0, marker_pos(0, 71_000, 140_000));
        view.quest_hover = true;
        let mut one = DrawList::default();
        view.paint_quest_tooltip(&mut one, 0, 0, &font);
        view.quest_target.as_mut().unwrap().id = 5;
        let mut two = DrawList::default();
        view.paint_quest_tooltip(&mut two, 0, 0, &font);
        let extent = |list: &DrawList| list.quads.iter().map(|q| (q.y + q.h) as i32).max().unwrap_or(0);
        assert!(extent(&two) > extent(&one));
    }

    #[test]
    fn the_clock_text_pads_and_switches_sun_and_moon_like_onpaint() {
        assert_eq!(clock_text(7.083), ("AM 07 : 04".to_string(), true));
        assert_eq!(clock_text(13.5), ("PM 01 : 30".to_string(), true));
        assert_eq!(clock_text(0.25), ("AM 12 : 15".to_string(), false));
        assert_eq!(clock_text(23.999), ("PM 11 : 59".to_string(), true));
        assert_eq!(clock_text(5.9999), ("AM 05 : 59".to_string(), false));
        assert_eq!(clock_text(4.0), ("AM 04 : 00".to_string(), false));
    }

    #[test]
    fn paint_draws_the_tiles_grid_markers_bar_and_buttons() {
        let font = font();
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.player = Some((1000, 2000));
        view.targets = vec![(70_730, 139_465)];
        view.party = vec![PartyMark { id: 7, world: (71_000, 140_000, 0), in_window: true, name: "Ana".into() }, PartyMark { id: 8, world: (-1, -1, 0), in_window: true, name: String::new() }, PartyMark { id: 9, world: (70_900, 139_900, 0), in_window: false, name: String::new() }];
        view.zone = "Giran".into();
        view.period = 1;
        view.hour = Some(13.5);
        view.center_on((1000, 2000));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font, 1.0);
        let tiles: Vec<_> = list.quads.iter().filter(|q| q.texture.starts_with(WORLD_MAP_PREFIX)).collect();
        assert_eq!(tiles.len(), 4);
        let marker = list.quads.iter().find(|q| q.texture == MINIMAP_POS).unwrap();
        assert_eq!((marker.x, marker.y), ((3 + 164 - 16) as f32, (21 + 164 - 16) as f32));
        assert_eq!(marker.rotation, compass_rotation(0));
        view.yaw.set(16384);
        let mut turned = DrawList::default();
        view.paint(&mut turned, 0, 0, &font, 1.0);
        let turned = turned.quads.iter().find(|q| q.texture == MINIMAP_POS).unwrap().rotation;
        assert!((turned - std::f32::consts::PI).abs() < 1e-5);
        assert_eq!(list.quads.iter().filter(|q| q.texture == PARTY_MARK).count(), 1);
        assert!(list.quads.iter().all(|q| q.texture != MAP_ICON_MARK));
        let target = list.quads.iter().find(|q| q.texture == TARGET_POS).unwrap();
        let target_map = world_to_map(70_730, 139_465);
        assert_eq!((target.x, target.y), ((3 + target_map.0 - view.scroll.0) as f32, (21 + target_map.1 - view.scroll.1) as f32));
        let party_map = world_to_map(71_000, 140_000);
        let party = list.quads.iter().find(|q| q.texture == PARTY_MARK).unwrap();
        assert_eq!((party.x, party.y, party.w), ((3 + party_map.0 - view.scroll.0) as f32, (21 + party_map.1 - view.scroll.1) as f32, 16.0));
        assert_eq!(list.quads.iter().filter(|q| q.texture == BTN_NORMAL).count(), 3);
        assert!(list.quads.iter().any(|q| q.texture == MAP_SHADOW && q.y == (21 + 0x136) as f32));
        let sun = list.quads.iter().find(|q| q.texture == MAP_SUN).unwrap();
        assert_eq!((sun.x, sun.y, sun.w), (7.0, 27.0, 25.0));
        let lines: Vec<_> = list.quads.iter().filter(|q| q.texture == crate::draw::LINE_TEXTURE).collect();
        let vertical = lines.iter().filter(|q| q.w == 1.0).count();
        let horizontal = lines.iter().filter(|q| q.h == 1.0).count();
        // the sixth horizontal line of this scroll falls past the 328-pixel view
        assert_eq!((vertical, horizontal), (6, 5));
        let first_vertical = lines.iter().find(|q| q.w == 1.0).unwrap();
        assert_eq!(first_vertical.x, (3 + 61 - 836 % 61) as f32);
        let text: Vec<_> = list.quads.iter().filter(|q| q.texture == font.atlas).collect();
        assert!(text.iter().any(|q| q.x == (3 + 0x16) as f32 && q.y == (21 + 328 - 15) as f32));
        assert!(text.iter().any(|q| q.x == (3 + 0x16) as f32 && q.y == (21 + 328 - 31) as f32));
        assert!(text.iter().any(|q| q.x == (3 + 0x1d) as f32 && q.y == (21 + 0x13) as f32));
    }

    #[test]
    fn the_quest_mark_is_drawn_twenty_pixels_up_without_a_visibility_test_and_has_a_hover_tooltip() {
        let font = font();
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.quest_target = Some(QuestMark { world: (-131072 + 4000, -262144 + 4000, 0), name: "Gatekeeper".into(), title: "A Quest".into(), id: 5 });
        view.center_on((0, 0));
        let point = view.quest_point().unwrap();
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font, 1.0);
        let mark = list.quads.iter().find(|q| q.texture == MAP_ICON_MARK).unwrap();
        assert_eq!((mark.x, mark.y), ((3 + point.0 - view.scroll.0) as f32, (21 + point.1 - view.scroll.1 - 20) as f32));
        view.scroll = (point.0 + 400, point.1 + 400);
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font, 1.0);
        assert!(list.quads.iter().any(|q| q.texture == MAP_ICON_MARK));
        view.scroll = (point.0 - 100, point.1 - 100);
        view.mouse_move(3 + 105, 21 + 90);
        assert!(view.quest_hover);
        view.mouse_move(3 + 140, 21 + 90);
        assert!(!view.quest_hover);
        assert_eq!(quest_map_pos(0xa000, 0x3c000), FIXED_SPOT_MAP);
    }

    #[test]
    fn zone_ids_select_the_town_maps_like_100b9670() {
        let pairs = [(0x23, 1), (0x15, 2), (0x14, 3), (0x6b, 4), (0x30, 5), (0x3a, 6), (0x65, 7), (0x71, 8), (0x2b, 9), (0x4a, 10), (0x4d, 11), (0x76, 12), (0x7a, 12), (0x3e, 13), (0x40, 14), (0x123, 15), (0x10d, 16)];
        for (zone, map) in pairs {
            assert_eq!(zone_map(zone), map, "{zone:#x}");
        }
        assert_eq!((zone_map(-1), zone_map(1), zone_map(0x4b)), (0, 0, 0));
    }

    #[test]
    fn town_map_coordinates_subtract_the_origin_and_scale_by_a_twentieth() {
        assert_eq!(to_map(9, 83400, 148000), (493, 398));
        assert_eq!(to_map(0, 0, 0), (656, 1312));
        assert_eq!(marker_pos(9, 0xa000, 0x3c000), FIXED_SPOT_MAP);
        assert_eq!(player_pos(9, 0xa000, 0x3c000, 0), to_map(9, 0xa000, 0x3c000));
        assert_eq!(scroll_for(9, (493, 398)), (493 - 0xa4, 398 - 0xa4));
        assert_eq!(scroll_for(9, (940, 850)), (950 - 328, 860 - 328));
    }

    #[test]
    fn zoom_in_and_out_switch_between_the_world_map_and_a_town_map_like_100b9b30_and_100bb290() {
        let font = font();
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.scroll = (1000, 1900);
        let rect = view.zoom_in_rect(8);
        assert_eq!(rect, Rect::new(1080 - 1000, 2053 - 1900, 26, 26));
        assert_eq!(view.hit(COVER_RECT.x + rect.x + 2, COVER_RECT.y + rect.y + 2), Some(MinimapHit::Button(MinimapButton::ZoomIn(8))));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font, 1.0);
        let visible = (0..16).filter(|index| {
            let r = view.zoom_in_rect(*index);
            r.x + r.w > 0 && r.x < VIEW && r.y + r.h > 0 && r.y < VIEW
        }).count();
        assert_eq!(list.quads.iter().filter(|q| q.texture == ZOOM_IN_TEXTURES[0]).count(), visible);
        view.zoom_in(8, (83400, 148000));
        assert_eq!((view.map, view.saved_scroll, view.scroll), (9, (1000, 1900), (493 - 0xa4, 398 - 0xa4)));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font, 1.0);
        let town = list.quads.iter().find(|q| q.texture == "L2Font-e.TownMap.map_giran_castle_town").unwrap();
        assert_eq!((town.u, town.v, town.w, town.uw), ((493 - 0xa4) as f32, (398 - 0xa4) as f32, 328.0, 328.0));
        assert!(list.quads.iter().all(|q| !q.texture.starts_with(WORLD_MAP_PREFIX) && q.texture != ZOOM_IN_TEXTURES[0]));
        assert_eq!(list.quads.iter().filter(|q| q.texture == ZOOM_OUT_TEXTURES[0]).count(), 1);
        let out = ZOOM_OUT_RECT;
        assert_eq!(view.hit(COVER_RECT.x + out.x + 1, COVER_RECT.y + out.y + 1), Some(MinimapHit::Button(MinimapButton::ZoomOut)));
        view.zoom_out((83400, 148000, -3400));
        assert_eq!((view.map, view.scroll), (0, scroll_for(0, player_pos(0, 83400, 148000, -3400))));
        view.zoom_in(8, (-200_000, 0));
        assert_eq!((view.map, view.scroll), (9, (0, 0)));
    }

    fn table_maps() -> Vec<TableMap> {
        vec![
            TableMap {
                zone: 32,
                texture: "dungeon_map_elven_ruin".into(),
                origin: (34830, 235950),
                size: (1024, 1024),
                scale: 0.05,
                world_spot: (106, 2485),
            },
            TableMap {
                zone: 60,
                texture: "dungeon_map_dungeon_of_trial".into(),
                origin: (7400, -124192),
                size: (1024, 1024),
                scale: 0.05,
                world_spot: (745, 765),
            },
            TableMap {
                zone: 66,
                texture: "dungeon_map_abaodoned_mime".into(),
                origin: (134800, -182650),
                size: (1024, 1024),
                scale: 0.05,
                world_spot: (1388, 453),
            },
            TableMap {
                zone: 110,
                texture: "dungeon_map_black_magic_laboratory".into(),
                origin: (-57500, 39808),
                size: (1024, 1024),
                scale: 0.05,
                world_spot: (444, 1572),
            },
            TableMap {
                zone: 114,
                texture: "dungeon_map_elven_underground_fortress".into(),
                origin: (8320, 68086),
                size: (1024, 1024),
                scale: 0.05,
                world_spot: (794, 1687),
            },
            TableMap {
                zone: 326,
                texture: "map_town_of_schuttgart".into(),
                origin: (77344, -147392),
                size: (1024, 1024),
                scale: 0.05,
                world_spot: (1104, 605),
            },
        ]
    }

    #[test]
    fn the_table_gives_schuttgart_and_the_dungeons_maps_of_their_own() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.table = table_maps();
        for (index, zone) in [32, 60, 66, 110, 114, 326].into_iter().enumerate() {
            assert_eq!(view.map_of_zone(zone), TOWN_MAP_NAMES.len() + index + 1, "zone {zone}");
        }
        assert_eq!(view.map_of_zone(6), 0);
        view.show(326, (80_000, -140_000, -3_000));
        assert_eq!(view.map, TOWN_MAP_NAMES.len() + 6);
        assert_eq!(view.town_texture().as_ref().map(|(texture, _)| texture.as_str()), Some("L2Font-e.TownMap.map_town_of_schuttgart"));
        assert_eq!(view.map_size(), (1024, 1024));
        assert_eq!(view.to_map(80_000, -140_000), (132, 369));
        assert_eq!(view.scroll, (0, 369 - 0xa4));
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font(), 1.0);
        assert!(list.quads.iter().any(|q| q.texture == "L2Font-e.TownMap.map_town_of_schuttgart"));
        assert!(list.quads.iter().any(|q| q.texture == ZOOM_OUT_TEXTURES[0]));
        view.zoom_out((80_000, -140_000, -3_000));
        assert_eq!(view.map, 0);
        assert_eq!(view.zoom_spots().len(), ZOOM_IN_SPOTS.len() + 6);
        assert_eq!(view.zoom_spots().last().copied(), Some((1104, 605)));
        view.zoom_in(view.zoom_spots().len() - 1, (80_000, -140_000));
        assert_eq!(view.map, TOWN_MAP_NAMES.len() + 6);
        assert_eq!(view.scroll, (0, 369 - 0xa4));
    }

    #[test]
    fn the_scroll_never_passes_the_last_pixel_of_the_map_for_odd_views_either() {
        for view in [325, 328, 1008] {
            let last = 1024 - view;
            let scrolls: Vec<i32> = (0..=1024).map(|v| scroll_in_size((1024, 1024), (v, 0), (view, view)).0).collect();
            assert!(scrolls.iter().all(|scroll| (0..=last).contains(scroll)), "view {view}");
        }
        assert_eq!(scroll_in_size((1024, 1024), (862, 0), (325, 325)).0, 699);
        assert_eq!(scroll_in_size((1024, 1024), (861, 0), (325, 325)).0, 699);
        assert_eq!(scroll_in_size((1024, 1024), (860, 0), (325, 325)).0, 698);
        assert_eq!(scroll_in_size((1024, 1024), (900, 0), (328, 328)).0, 1024 - 328);
        assert_eq!(scroll_in_size((1024, 1024), (860, 0), (328, 328)).0, 860 - 164);
    }

    #[test]
    fn enlarging_and_shrinking_a_table_map_keeps_the_place_on_it() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.interlude = true;
        view.table = table_maps();
        view.show(326, (80_000, -140_000, -3_000));
        view.set_expanded(Some((1020, 1020)));
        assert_eq!(view.view(), (1008, 932));
        view.scroll = (16, 92);
        view.set_expanded(None);
        assert_eq!(view.scroll, (16 + 504 - 164, 92 + 466 - 164));
    }

    #[test]
    fn the_fixed_spot_of_the_chronicle_4_map_does_not_apply_to_a_table_map() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.table = table_maps();
        view.show(32, (45_000, 246_000, -5_000));
        assert_eq!(view.town_texture().unwrap().0, "L2Font-e.TownMap.dungeon_map_elven_ruin");
        assert_eq!(view.player_pos(45_000, 246_000, -5_000), (508, 502));
        assert_eq!(view.marker_pos(45_000, 246_000), (508, 502));
        let (width, height) = view.map_size();
        assert!((0..=width).contains(&508) && (0..=height).contains(&502));
        view.map = 0;
        assert_eq!(view.player_pos(45_000, 246_000, -5_000), FIXED_SPOT_MAP);
        assert_eq!(view.marker_pos(45_000, 246_000), FIXED_SPOT_MAP);
    }

    #[test]
    fn the_table_places_the_coded_towns_where_the_fixed_tables_do() {
        for (zone, map, spot) in [(0x14, 3usize, (-12_000, 110_000)), (0x2b, 9, (83_400, 148_000)), (0x4d, 11, (147_000, 24_600))] {
            assert_eq!(zone_map(zone), map);
            let mut view = MinimapView::default();
            view.table = vec![TableMap {
                zone: 10_000 + map as i32,
                texture: TOWN_MAP_NAMES[map - 1].to_string(),
                origin: MAP_ORIGINS[map],
                size: (1024, 1024),
                scale: TOWN_MAP_SCALE_F32,
                world_spot: ZOOM_IN_SPOTS[map - 1],
            }];
            view.map = view.map_of_zone(10_000 + map as i32);
            assert_eq!(view.to_map(spot.0, spot.1), to_map(map, spot.0, spot.1), "town {map}");
            assert_eq!(view.marker_pos(spot.0, spot.1), to_map(map, spot.0, spot.1));
            assert_eq!(
                view.town_texture().as_ref().map(|(texture, _)| texture.as_str()),
                Some(&*format!("{TOWN_MAP_PREFIX}{}", TOWN_MAP_NAMES[map - 1]))
            );
        }
    }

    #[test]
    fn showing_the_map_selects_the_town_of_the_current_zone_and_centres_on_the_player() {
        let mut view = MinimapView::with_sysstrings(|id| Some(format!("s{id}")));
        view.show(0x2b, (83400, 148000, -3400));
        assert_eq!((view.map, view.scroll), (9, (493 - 0xa4, 398 - 0xa4)));
        view.show(-1, (83400, 148000, -3400));
        assert_eq!((view.map, view.scroll), (0, scroll_for(0, to_map(0, 83400, 148000))));
        view.center_world((83400, 148000, -3400), 9, true);
        assert_eq!(view.map, 0);
        view.map = 9;
        view.center_world((83400, 148000, -3400), 9, true);
        assert_eq!((view.map, view.scroll), (9, (493 - 0xa4, 398 - 0xa4)));
    }

    #[test]
    fn dragging_the_map_moves_the_scroll_by_the_travel_and_stops_at_the_map_edges() {
        let mut view = MinimapView { map: 1, scroll: (100, 100), ..Default::default() };
        let at = |x: i32, y: i32| (COVER_RECT.x + x, COVER_RECT.y + y);
        let (px, py) = at(50, 50);
        assert!(view.press_map(px, py));
        let (mx, my) = at(30, 60);
        view.mouse_move(mx, my);
        assert_eq!(view.scroll, (120, 90));
        let (mx, my) = at(1, 1);
        view.mouse_move(mx, my);
        assert_eq!(view.scroll, (149, 149));
        let (mx, my) = at(VIEW, VIEW);
        view.mouse_move(mx, my);
        assert_eq!(view.scroll, (0, 0));
        view.scroll = (600, 600);
        let (mx, my) = at(1, 1);
        view.mouse_move(mx, my);
        assert_eq!(view.scroll, (map_size(1).0 - VIEW, map_size(1).1 - VIEW));
        view.release_map();
        let before = view.scroll;
        let (mx, my) = at(200, 200);
        view.mouse_move(mx, my);
        assert_eq!(view.scroll, before);
        assert!(!view.press_map(COVER_RECT.x, COVER_RECT.y));
        assert!(!view.press_map(COVER_RECT.x + VIEW + 1, COVER_RECT.y + 5));
    }

    #[test]
    fn hovering_ten_pixels_around_the_players_mark_shows_the_name_tooltip_kept_inside_the_view() {
        let font = font();
        let mut view = MinimapView { map: 1, scroll: (100, 100), player: Some((200, 200)), player_name: "Wender".into(), ..Default::default() };
        let at = |x: i32, y: i32| (COVER_RECT.x + x, COVER_RECT.y + y);
        let (x, y) = at(110, 90);
        view.mouse_move(x, y);
        assert!(view.player_hover);
        let (x, y) = at(111, 100);
        view.mouse_move(x, y);
        assert!(!view.player_hover);
        let (x, y) = at(100, 100);
        view.mouse_move(x, y);
        let mut list = DrawList::default();
        view.paint_player_tooltip(&mut list, 0, 0, &font);
        assert!(!list.quads.is_empty());
        view.player = Some((100 + VIEW - 5, 150));
        let (x, y) = at(VIEW - 5, 50);
        view.mouse_move(x, y);
        assert!(!view.player_hover);
        view.player = Some((100 + 8, 150));
        let (x, y) = at(8, 50);
        view.mouse_move(x, y);
        assert!(!view.player_hover, "a mark not within 12 px of the border has no tooltip");
    }
}
