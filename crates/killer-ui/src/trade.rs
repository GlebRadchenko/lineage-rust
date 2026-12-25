#[path = "trade_layout_generated.rs"]
mod layout;

use crate::button::TextButton;
use crate::color::TEXT;
use crate::draw::DrawList;
use crate::font::BitmapFont;
use crate::frame::{BUTTON_SIZE, BUTTON_Y, CLOSE_INSET, FrameCtrl, TITLE_HEIGHT};
use crate::item_grid::{GridEntry, GridHit, ICON_BOX, ItemGrid};
use crate::shop::{is_stackable, trade_default_position};
use crate::window::Rect;

pub const TRADE_SIZE: (i32, i32) = layout::SIZE;
pub const TRADE_BACK: &str = "L2UI_ch3.TradeWnd.Trade_Back";
/// The cover of a list that its owner has confirmed.
pub const SLOT_LOCK: &str = "L2UI_ch3.TradeWnd.trade_slotlock";
pub const ADD_BUTTON: &str = "l2ui_ch3.button.downbutton";
pub const BTN_NORMAL: &str = "L2UI_ch3.button.btn1_normal";
pub const BTN_DOWN: &str = "L2UI_ch3.button.btn1_normalon";
pub const BACK_RECT: Rect = Rect::new(0, 20, 256, 381);
pub const MINE_RECT: Rect = layout::RECT_E8;
pub const OFFERED_RECT: Rect = layout::RECT_EC;
pub const THEIRS_RECT: Rect = layout::RECT_F0;
pub const GRID_COLS: usize = 6;
pub const MINE_ROWS: usize = 4;
pub const OFFER_ROWS: usize = 2;
pub const ADD_RECT: Rect = layout::RECT_F8;
pub const OK_RECT: Rect = layout::RECT_FC;
pub const CANCEL_RECT: Rect = layout::RECT_100;
pub const MY_NAME_POS: (i32, i32) = (11, 184);
pub const PARTNER_NAME_POS: (i32, i32) = (11, 278);
/// "My Exchange List": the Interlude `TradeNameTextConst` caption, where C4 writes the player's name.
pub const MY_LIST_SYSSTRING: u32 = 1435;
pub const TITLE_SYSSTRING: u32 = 445;
pub const OK_SYSSTRING: u32 = 140;
pub const CANCEL_SYSSTRING: u32 = 141;
pub const MOVE_COUNT_SYSMSG: u32 = 72;
pub const TOO_MANY_INPUT_SYSMSG: u32 = 1036;
pub const TRADE_ID: i32 = 1;
pub const DIALOG_TYPE_TRADE_COUNT: i32 = 8;
pub const UPDATE_ADD: i16 = 1;
pub const UPDATE_REMOVE: i16 = 2;
pub const UPDATE_COUNT: i16 = 3;
pub const GRID_CAPACITY: usize = 160;

/// Where the window's parts sit. The C4 window is 256x401 with two-row offer lists; the Interlude `TradeWnd` is
/// 256x471 with three-row lists, a fixed caption over the player's list and a weight bar (`interface.xdat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub size: (i32, i32),
    pub back: Rect,
    pub mine: Rect,
    pub offered: Rect,
    pub theirs: Rect,
    pub offer_rows: usize,
    pub add: Rect,
    pub ok: Rect,
    pub cancel: Rect,
    pub partner_name: (i32, i32),
    /// Interlude: the `InvenWeight` control; C4 has none.
    pub weight: Option<Rect>,
    /// Interlude writes the "My Exchange List" caption where C4 writes the player's name.
    pub interlude: bool,
}

pub const C4_GEOMETRY: Geometry = Geometry {
    size: TRADE_SIZE,
    back: BACK_RECT,
    mine: MINE_RECT,
    offered: OFFERED_RECT,
    theirs: THEIRS_RECT,
    offer_rows: OFFER_ROWS,
    add: ADD_RECT,
    ok: OK_RECT,
    cancel: CANCEL_RECT,
    partner_name: PARTNER_NAME_POS,
    weight: None,
    interlude: false,
};

pub const INTERLUDE_GEOMETRY: Geometry = Geometry {
    size: (256, 471),
    back: Rect::new(0, 20, 256, 451),
    mine: Rect::new(9, 35, 239, 139),
    offered: Rect::new(9, 202, 239, 108),
    theirs: Rect::new(9, 329, 239, 108),
    offer_rows: 3,
    add: Rect::new(140, 181, 15, 15),
    ok: Rect::new(51, 442, 76, 23),
    cancel: Rect::new(131, 442, 76, 23),
    partner_name: (11, 313),
    weight: Some(Rect::new(180, 182, 70, 12)),
    interlude: true,
};

impl Default for Geometry {
    fn default() -> Self {
        C4_GEOMETRY
    }
}

/// The layout of the chronicle being played.
pub fn geometry() -> Geometry {
    if l2_dat::Chronicle::forced() == Some(l2_dat::Chronicle::Interlude) { INTERLUDE_GEOMETRY } else { C4_GEOMETRY }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TradeEntry {
    pub grid: GridEntry,
    pub quantity: i64,
    pub consume_type: u32,
    pub tip: Option<crate::item_tip::ItemTipData>,
}

impl TradeEntry {
    pub fn stackable(&self) -> bool {
        is_stackable(self.consume_type)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeGrid {
    Mine,
    Offered,
    Theirs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeHit {
    Close,
    Slot(TradeGrid, usize),
    Scroll(TradeGrid, crate::scroll::ScrollHit),
    Add,
    Ok,
    Cancel,
    Title,
    Body,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeAction {
    None,
    AddItem { object_id: i32, count: i32 },
    AskCount { index: usize, item_name: String, max: i64, consume_type: u32 },
    TooMany,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TradeView {
    pub title: String,
    pub my_name: String,
    pub partner_name: String,
    pub mine: Vec<TradeEntry>,
    pub offered: Vec<TradeEntry>,
    pub theirs: Vec<TradeEntry>,
    pub mine_grid: ItemGrid,
    pub offered_grid: ItemGrid,
    pub theirs_grid: ItemGrid,
    pub add_pressed: bool,
    pub ok_pressed: bool,
    pub cancel_pressed: bool,
    pub offered_locked: bool,
    pub theirs_locked: bool,
    pub ok_label: String,
    pub cancel_label: String,
    pub my_list_label: String,
    pub geometry: Geometry,
    /// The player's weight for the Interlude bar.
    pub load: i32,
    pub max_load: i32,
}

pub fn close_button() -> Rect {
    Rect::new(TRADE_SIZE.0 - CLOSE_INSET, BUTTON_Y, BUTTON_SIZE, BUTTON_SIZE)
}

pub fn grip() -> Rect {
    Rect::new(0, 0, TRADE_SIZE.0, TITLE_HEIGHT)
}

pub fn default_position(viewport: (i32, i32)) -> (i32, i32) {
    trade_default_position(viewport)
}

pub fn initial_position(viewport: (i32, i32)) -> crate::initial_position::InitialPosition {
    crate::inventory::initial_position(viewport)
}

fn boxed_grid(rect: Rect, rows: usize) -> ItemGrid {
    let mut grid = ItemGrid::new(rect, GRID_COLS, rows);
    grid.outline = Some(ICON_BOX);
    grid
}

impl TradeView {
    pub fn grid_mut(&mut self, grid: TradeGrid) -> &mut ItemGrid {
        match grid {
            TradeGrid::Mine => &mut self.mine_grid,
            TradeGrid::Offered => &mut self.offered_grid,
            TradeGrid::Theirs => &mut self.theirs_grid,
        }
    }

    pub fn receive_add(&mut self, grid: TradeGrid, entry: TradeEntry) {
        let entries = match grid {
            TradeGrid::Mine => &mut self.mine,
            TradeGrid::Offered => &mut self.offered,
            TradeGrid::Theirs => &mut self.theirs,
        };
        if entries.len() >= GRID_CAPACITY {
            return;
        }
        if let Some(existing) = entries.iter_mut().find(|e| e.grid.object_id == entry.grid.object_id && e.stackable()) {
            existing.quantity = existing.quantity.saturating_add(entry.quantity);
            existing.grid.count = i32::try_from(existing.quantity).unwrap_or(i32::MAX);
        } else {
            entries.push(entry);
        }
        let count = entries.len();
        self.grid_mut(grid).update_rows(count);
    }

    pub fn receive_update(&mut self, update_type: i16, entry: TradeEntry) {
        let index = self.mine.iter().position(|e| e.grid.object_id == entry.grid.object_id);
        match (update_type, index) {
            (UPDATE_ADD, _) => self.receive_add(TradeGrid::Mine, entry),
            (UPDATE_REMOVE, Some(index)) => {
                self.mine.remove(index);
                let selected = self.mine_grid.selected.filter(|selected| *selected != index);
                self.mine_grid.selected = selected.map(|selected| if selected > index { selected - 1 } else { selected });
            }
            (UPDATE_COUNT, Some(index)) => self.mine[index] = entry,
            _ => {}
        }
        self.mine_grid.update_rows(self.mine.len());
    }

    pub fn with_sysstrings(lookup: impl Fn(u32) -> Option<String>) -> TradeView {
        Self::with_geometry(geometry(), lookup)
    }

    pub fn with_geometry(geometry: Geometry, lookup: impl Fn(u32) -> Option<String>) -> TradeView {
        let text = |id: u32| lookup(id).unwrap_or_else(|| format!("sysstring {id}"));
        TradeView {
            title: text(TITLE_SYSSTRING),
            ok_label: text(OK_SYSSTRING),
            cancel_label: text(CANCEL_SYSSTRING),
            my_list_label: text(MY_LIST_SYSSTRING),
            mine_grid: boxed_grid(geometry.mine, MINE_ROWS),
            offered_grid: boxed_grid(geometry.offered, geometry.offer_rows),
            theirs_grid: boxed_grid(geometry.theirs, geometry.offer_rows),
            geometry,
            ..Default::default()
        }
    }

    /// Moves the lists to `geometry` (the chronicle can be settled after the window was made). Empties the grids.
    pub fn apply_geometry(&mut self, geometry: Geometry) {
        if self.geometry == geometry {
            return;
        }
        self.geometry = geometry;
        self.mine_grid = boxed_grid(geometry.mine, MINE_ROWS);
        self.offered_grid = boxed_grid(geometry.offered, geometry.offer_rows);
        self.theirs_grid = boxed_grid(geometry.theirs, geometry.offer_rows);
        self.mine_grid.update_rows(self.mine.len());
        self.offered_grid.update_rows(self.offered.len());
        self.theirs_grid.update_rows(self.theirs.len());
    }

    /// What the Interlude `TradeWnd` script feeds its weight bar: `AddWeight` for each item the partner puts in,
    /// `ReduceWeight` for each item the player offers (count times unit weight).
    pub fn weight_change(&self) -> i32 {
        let sum = |entries: &[TradeEntry]| {
            entries.iter().fold(0i32, |total, entry| total.wrapping_add(entry.grid.weight.wrapping_mul(entry.quantity as i32)))
        };
        sum(&self.theirs).wrapping_sub(sum(&self.offered))
    }

    pub fn clear(&mut self) {
        self.mine.clear();
        self.offered.clear();
        self.theirs.clear();
        self.mine_grid.clear();
        self.offered_grid.clear();
        self.theirs_grid.clear();
        self.offered_locked = false;
        self.theirs_locked = false;
    }

    pub fn set_lists(&mut self, mine: Vec<TradeEntry>, offered: Vec<TradeEntry>, theirs: Vec<TradeEntry>) {
        self.mine = mine;
        self.offered = offered;
        self.theirs = theirs;
        self.mine_grid.update_rows(self.mine.len());
        self.offered_grid.update_rows(self.offered.len());
        self.theirs_grid.update_rows(self.theirs.len());
        if self.mine_grid.selected.is_some_and(|i| i >= self.mine.len()) {
            self.mine_grid.selected = None;
        }
    }

    pub fn entries(&self, grid: TradeGrid) -> &[TradeEntry] {
        match grid {
            TradeGrid::Mine => &self.mine,
            TradeGrid::Offered => &self.offered,
            TradeGrid::Theirs => &self.theirs,
        }
    }

    fn grid_entries(&self, grid: TradeGrid) -> Vec<GridEntry> {
        self.entries(grid).iter().map(|e| e.grid.clone()).collect()
    }

    pub fn select(&mut self, grid: TradeGrid, index: usize) {
        self.mine_grid.selected = (grid == TradeGrid::Mine).then_some(index);
        self.offered_grid.selected = None;
        self.theirs_grid.selected = None;
    }

    pub fn press_add(&mut self) -> TradeAction {
        let Some(index) = self.mine_grid.selected.filter(|i| *i < self.mine.len()) else { return TradeAction::None };
        let selected = self.mine_grid.selected;
        let action = self.add_entry(index);
        if matches!(action, TradeAction::AddItem { .. }) {
            self.mine_grid.selected = selected;
        }
        action
    }

    pub fn add_entry(&mut self, index: usize) -> TradeAction {
        let Some(entry) = self.mine.get(index) else { return TradeAction::None };
        if entry.stackable() && entry.quantity > 1 {
            return TradeAction::AskCount {
                index,
                item_name: entry.grid.name.clone(),
                max: i64::from(entry.grid.count),
                consume_type: entry.consume_type,
            };
        }
        self.mine_grid.selected = None;
        TradeAction::AddItem { object_id: entry.grid.object_id, count: 1 }
    }

    pub fn answer_count(&mut self, index: usize, count: i64) -> TradeAction {
        let Some(entry) = self.mine.get(index) else { return TradeAction::None };
        if count <= 0 {
            return TradeAction::None;
        }
        if count > entry.quantity {
            return TradeAction::TooMany;
        }
        self.mine_grid.selected = None;
        TradeAction::AddItem { object_id: entry.grid.object_id, count: count as i32 }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<TradeHit> {
        let g = &self.geometry;
        if !Rect::new(0, 0, g.size.0, g.size.1).contains(x, y) {
            return None;
        }
        if close_button().contains(x, y) {
            return Some(TradeHit::Close);
        }
        if y < TITLE_HEIGHT {
            return Some(TradeHit::Title);
        }
        if g.add.contains(x, y) {
            return Some(TradeHit::Add);
        }
        if g.ok.contains(x, y) {
            return Some(TradeHit::Ok);
        }
        if g.cancel.contains(x, y) {
            return Some(TradeHit::Cancel);
        }
        let grids = [(TradeGrid::Mine, &self.mine_grid), (TradeGrid::Offered, &self.offered_grid), (TradeGrid::Theirs, &self.theirs_grid)];
        for (which, grid) in grids {
            match grid.hit(x, y) {
                Some(GridHit::Slot(i)) => return Some(TradeHit::Slot(which, i)),
                Some(GridHit::Scroll(hit)) => return Some(TradeHit::Scroll(which, hit)),
                None => {}
            }
        }
        Some(TradeHit::Body)
    }

    pub fn paint(&self, list: &mut DrawList, x: i32, y: i32, font: &BitmapFont, alpha: f32) {
        let g = &self.geometry;
        let (w, h) = g.size;
        FrameCtrl::titled(&self.title, true).paint(list, x, y, w, h, font, alpha);
        let back = g.back;
        list.draw_texture(x + back.x, y + back.y, back.w, back.h, 0, 0, back.w, back.h, TRADE_BACK, alpha);
        let my_caption = if g.interlude { &self.my_list_label } else { &self.my_name };
        if !my_caption.is_empty() {
            list.draw_text(x + MY_NAME_POS.0, y + MY_NAME_POS.1, TEXT, my_caption, font);
        }
        if !self.partner_name.is_empty() {
            list.draw_text(x + g.partner_name.0, y + g.partner_name.1, TEXT, &self.partner_name, font);
        }
        self.mine_grid.paint(list, x, y, &self.grid_entries(TradeGrid::Mine), font);
        self.offered_grid.paint(list, x, y, &self.grid_entries(TradeGrid::Offered), font);
        self.theirs_grid.paint(list, x, y, &self.grid_entries(TradeGrid::Theirs), font);
        // The Interlude `TradeWnd` script calls `SetFaded` on the list; the control then draws this cover (NWindow.dll
        // 0x1003142c).
        if g.interlude {
            for (_, rect) in [(self.offered_locked, g.offered), (self.theirs_locked, g.theirs)].into_iter().filter(|(locked, _)| *locked) {
                list.draw_texture(x + rect.x, y + rect.y, rect.w, rect.h, 0, 0, rect.w, rect.h, SLOT_LOCK, 1.0);
            }
        }
        let add = g.add;
        list.draw_texture(x + add.x, y + add.y, add.w, add.h, 0, 0, add.w, add.h, ADD_BUTTON, 1.0);
        if let Some(weight) = g.weight {
            let change = self.weight_change();
            crate::xdat_paint_items::paint_inven_weight(list, weight.offset(x, y), self.load, self.max_load, change, &|_| true, font, alpha);
        }
        TextButton::new(g.ok, BTN_NORMAL, BTN_DOWN, &self.ok_label).paint(list, x, y, self.ok_pressed, font);
        TextButton::new(g.cancel, BTN_NORMAL, BTN_DOWN, &self.cancel_label).paint(list, x, y, self.cancel_pressed, font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{Glyphs, gly};

    fn font() -> BitmapFont {
        let glyphs: Vec<[i32; 4]> = (0..95).map(|i| [i * 7, 6, 0, 13]).collect();
        BitmapFont::new("f".into(), Glyphs::parse(&gly(&[(0x20, &glyphs)], (1024, 128))).unwrap())
    }

    fn entry(object_id: i32, count: i32, consume_type: u32, icon: &str) -> TradeEntry {
        TradeEntry {
            grid: GridEntry { object_id, item_id: object_id, count, icon: icon.into(), name: format!("i{object_id}"), ..Default::default() },
            quantity: i64::from(count),
            consume_type,
            tip: None,
        }
    }

    fn view() -> TradeView {
        let mut view = TradeView::with_sysstrings(|id| Some(format!("s{id}")));
        view.my_name = "Alice".into();
        view.partner_name = "Kerchief".into();
        view.set_lists(vec![entry(1, 1, 0, "a"), entry(2, 30, 1, "b")], vec![entry(3, 1, 0, "c")], vec![entry(4, 2, 1, "d")]);
        view
    }

    #[test]
    fn adding_sends_one_of_a_plain_item_and_asks_the_count_of_a_stack() {
        let mut view = view();
        assert_eq!(view.press_add(), TradeAction::None);
        view.select(TradeGrid::Mine, 0);
        assert_eq!(view.press_add(), TradeAction::AddItem { object_id: 1, count: 1 });
        assert_eq!(view.mine_grid.selected, Some(0));
        assert_eq!(view.add_entry(0), TradeAction::AddItem { object_id: 1, count: 1 });
        assert_eq!(view.mine_grid.selected, None);
        view.select(TradeGrid::Mine, 1);
        assert_eq!(view.press_add(), TradeAction::AskCount { index: 1, item_name: "i2".into(), max: 30, consume_type: 1 });
        assert_eq!(view.answer_count(1, 31), TradeAction::TooMany);
        assert_eq!(view.answer_count(1, 0), TradeAction::None);
        assert_eq!(view.answer_count(1, 12), TradeAction::AddItem { object_id: 2, count: 12 });
        assert_eq!(view.add_entry(9), TradeAction::None);
    }

    #[test]
    fn receive_1011ad30_merges_by_object_and_checks_capacity_before_merging() {
        let mut view = TradeView::with_sysstrings(|_| None);
        for grid in [TradeGrid::Mine, TradeGrid::Offered, TradeGrid::Theirs] {
            view.receive_add(grid, entry(7, 10, 1, "a"));
            view.receive_add(grid, entry(7, 5, 1, "a"));
            assert_eq!(view.entries(grid).len(), 1);
            assert_eq!((view.entries(grid)[0].quantity, view.grid_entries(grid)[0].count), (15, 15));
            for id in 0..159 {
                view.receive_add(grid, entry(id + 100, 1, 0, "b"));
            }
            view.receive_add(grid, entry(7, 5, 1, "a"));
            assert_eq!(view.entries(grid).len(), 160);
            assert_eq!(view.entries(grid)[0].quantity, 15);
        }
    }

    #[test]
    fn update_1011af40_replaces_only_existing_and_removes_first_object() {
        let mut view = TradeView::with_sysstrings(|_| None);
        view.receive_update(3, entry(7, 3, 0, "a"));
        assert!(view.mine.is_empty());
        view.receive_update(1, entry(7, 1, 0, "a"));
        view.receive_update(1, entry(7, 1, 0, "a"));
        view.receive_update(3, entry(7, 10, 1, "b"));
        assert_eq!(view.mine[0].quantity, 10);
        assert_eq!(view.mine[1].quantity, 1);
        view.receive_update(2, entry(7, 0, 0, ""));
        assert_eq!(view.mine.len(), 1);
        assert_eq!(view.mine[0].quantity, 1);
        view.receive_update(4, entry(9, 2, 0, ""));
        assert_eq!(view.mine.len(), 1);
    }

    #[test]
    fn the_selection_stays_on_its_item_when_another_one_leaves_the_list() {
        let mut view = TradeView::with_sysstrings(|_| None);
        view.set_lists((1..=3).map(|id| entry(id, 1, 0, "a")).collect(), Vec::new(), Vec::new());
        view.select(TradeGrid::Mine, 2);
        view.receive_update(UPDATE_REMOVE, entry(1, 0, 0, ""));
        assert_eq!(view.mine_grid.selected, Some(1));
        view.receive_update(UPDATE_REMOVE, entry(3, 0, 0, ""));
        assert_eq!(view.mine_grid.selected, None);
    }

    #[test]
    fn the_hit_test_follows_the_oncreate_rectangles() {
        let view = view();
        assert_eq!(view.hit(240, 10), Some(TradeHit::Close));
        assert_eq!(view.hit(10, 36), Some(TradeHit::Slot(TradeGrid::Mine, 0)));
        assert_eq!(view.hit(10, 201), Some(TradeHit::Slot(TradeGrid::Offered, 0)));
        assert_eq!(view.hit(10, 296), Some(TradeHit::Slot(TradeGrid::Theirs, 0)));
        assert_eq!(view.hit(145, 185), Some(TradeHit::Add));
        assert_eq!(view.hit(60, 380), Some(TradeHit::Ok));
        assert_eq!(view.hit(140, 380), Some(TradeHit::Cancel));
        assert_eq!(view.hit(128, 285), Some(TradeHit::Body));
        assert_eq!(default_position((1558, 933)), (1256, 214));
    }

    #[test]
    fn interlude_uses_the_taller_tradewnd_of_interface_xdat_with_its_caption_and_weight_bar() {
        let font = font();
        let mut view = TradeView::with_geometry(INTERLUDE_GEOMETRY, |id| Some(format!("s{id}")));
        view.partner_name = "Kerchief - Clan".into();
        view.set_lists(vec![entry(1, 1, 0, "a")], vec![entry(3, 2, 1, "c")], vec![entry(4, 2, 1, "d")]);
        view.offered[0].grid.weight = 10;
        view.theirs[0].grid.weight = 30;
        assert_eq!(view.weight_change(), 2 * 30 - 2 * 10);
        view.load = 100;
        view.max_load = 1000;
        assert_eq!(view.hit(10, 203), Some(TradeHit::Slot(TradeGrid::Offered, 0)));
        assert_eq!(view.hit(10, 330), Some(TradeHit::Slot(TradeGrid::Theirs, 0)));
        assert_eq!(view.hit(60, 450), Some(TradeHit::Ok));
        assert_eq!(view.hit(140, 450), Some(TradeHit::Cancel));
        assert_eq!(view.hit(10, 470), Some(TradeHit::Body));
        assert_eq!(view.hit(10, 471), None);
        let mut list = DrawList::default();
        view.paint(&mut list, 0, 0, &font, 1.0);
        let back = list.quads.iter().find(|q| q.texture == TRADE_BACK).unwrap();
        assert_eq!((back.x, back.y, back.w, back.h), (0.0, 20.0, 256.0, 451.0));
        let d = list.quads.iter().find(|q| q.texture == "d").unwrap();
        assert_eq!((d.x, d.y), (10.0, 330.0));
        let text: Vec<_> = list.quads.iter().filter(|q| q.texture == "f").collect();
        assert!(text.iter().any(|q| q.x == 11.0 && q.y == 184.0));
        assert!(text.iter().any(|q| q.x == 11.0 && q.y == 313.0));
        assert!(list.quads.iter().any(|q| q.texture.contains("PS_weightbar") && q.x == 180.0 && q.y == 182.0));
        assert!(list.quads.iter().any(|q| q.texture == BTN_NORMAL && q.x == 51.0 && q.y == 442.0));
    }

    #[test]
    fn a_confirmed_list_is_covered_until_the_trade_ends() {
        let font = font();
        let covers = |view: &TradeView| {
            let mut list = DrawList::default();
            view.paint(&mut list, 0, 0, &font, 1.0);
            list.quads.iter().filter(|quad| quad.texture == SLOT_LOCK).map(|quad| (quad.x, quad.y)).collect::<Vec<_>>()
        };
        let mut view = TradeView::with_geometry(INTERLUDE_GEOMETRY, |_| None);
        assert!(covers(&view).is_empty());
        view.theirs_locked = true;
        assert_eq!(covers(&view), [(9.0, 329.0)]);
        view.offered_locked = true;
        assert_eq!(covers(&view), [(9.0, 202.0), (9.0, 329.0)]);
        view.clear();
        assert!(covers(&view).is_empty());
    }

    #[test]
    fn applying_a_geometry_moves_the_grids_and_keeps_the_entries() {
        let mut view = view();
        view.apply_geometry(INTERLUDE_GEOMETRY);
        assert_eq!(view.offered_grid.rect, INTERLUDE_GEOMETRY.offered);
        assert_eq!(view.theirs_grid.rect, INTERLUDE_GEOMETRY.theirs);
        assert_eq!(view.mine.len(), 2);
        assert_eq!(view.hit(10, 330), Some(TradeHit::Slot(TradeGrid::Theirs, 0)));
    }

    #[test]
    fn the_paint_draws_the_back_names_three_boxed_grids_and_the_buttons() {
        let font = font();
        let mut list = DrawList::default();
        view().paint(&mut list, 0, 0, &font, 1.0);
        let back = list.quads.iter().find(|q| q.texture == TRADE_BACK).unwrap();
        assert_eq!((back.x, back.y, back.w, back.h), (0.0, 20.0, 256.0, 381.0));
        let text: Vec<_> = list.quads.iter().filter(|q| q.texture == "f").collect();
        assert!(text.iter().any(|q| q.x == 11.0 && q.y == 184.0));
        assert!(text.iter().any(|q| q.x == 11.0 && q.y == 278.0));
        assert_eq!(list.quads.iter().filter(|q| q.texture == ICON_BOX).count(), 4);
        let d = list.quads.iter().find(|q| q.texture == "d").unwrap();
        assert_eq!((d.x, d.y), (10.0, 296.0));
        assert!(list.quads.iter().any(|q| q.texture == ADD_BUTTON && q.x == 140.0 && q.y == 181.0));
        assert!(list.quads.iter().any(|q| q.texture == BTN_NORMAL && q.x == 51.0 && q.y == 372.0));
    }
}
