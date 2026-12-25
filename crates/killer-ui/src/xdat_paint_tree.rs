//! `TreeCtrl`: the nodes that a script puts in, laid out and painted as `NCXMLTree` of `NWindow.dll` does it
//! (`DrawTreeNode` 0x1006ca90, `HitTest` 0x1006a970).

use std::collections::HashMap;

use crate::color::Argb;
use crate::draw::DrawList;
use crate::font::BitmapFont;
use crate::window::Rect;
use crate::xdat_paint_tabs::{SCROLL_BAR_WIDTH, ScrollBar, scroll_bar};

/// Space between a text or a bar and the right edge of the tree.
pub const TREE_TEXT_RIGHT_MARGIN: i32 = 5;
const BAR_MARGIN: i32 = 2;
const BACK_CAP: i32 = 8;
pub const TREE_PANEL_TOP: &str = "L2UI_CH3.QUESTWND.QUESTWNDPANEL1";
pub const TREE_PANEL_MID: &str = "L2UI_CH3.QUESTWND.QUESTWNDPANEL2";
pub const TREE_PANEL_BOTTOM: &str = "L2UI_CH3.QUESTWND.QUESTWNDPANEL3";
pub const TREE_LINE: &str = "L2UI_CH3.Etc.TextBackline";
pub const ITEM_NAME_COLOR: Argb = Argb(0xFFDCDCDC);
pub const ITEM_EXTRA_COLOR: Argb = Argb(0xFFFFD969);
pub const ITEM_GRADE_WIDTH: i32 = 14;

/// The button in front of a node.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeButton {
    pub size: (i32, i32),
    pub offset: (i32, i32),
    pub expand: String,
    pub collapse: String,
    pub expand_over: String,
    pub collapse_over: String,
}

/// The panel behind a node.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeBack {
    pub width: i32,
    pub u_width: i32,
    pub offset: (i32, i32),
    pub offset_bottom: i32,
    /// Every second strip of this height has a lighter line.
    pub line_height: Option<i32>,
}

/// The bar behind an expanded node.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeBar {
    pub left: String,
    pub right: String,
    pub offset: (i32, i32),
    pub height: i32,
    pub right_width: i32,
    pub left_uv: (i32, i32),
    pub right_uv: (i32, i32),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeLook {
    pub offset: (i32, i32),
    pub button: Option<NodeButton>,
    pub back: Option<NodeBack>,
    pub bar: Option<NodeBar>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind<'a> {
    Blank(i32),
    Text { text: &'a str, color: Argb, one_line: bool },
    Texture { size: (i32, i32), uv: (i32, i32), texture: &'a str, over: &'a str, expanded: &'a str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {
    pub kind: ItemKind<'a>,
    pub offset: (i32, i32),
    pub line_break: bool,
    /// The node answers the pointer only above this item.
    pub stop_focus: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node<'a> {
    pub name: &'a str,
    pub parent: Option<&'a str>,
    pub expanded: bool,
    pub look: &'a NodeLook,
    pub items: Vec<Item<'a>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tree<'a> {
    pub nodes: Vec<Node<'a>>,
    /// How far the tree is scrolled down, in pixels.
    pub scroll: i32,
    pub scroll_bar: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Draw<'a> {
    Texture { uv: (i32, i32), texture: &'a str, over: &'a str },
    Text { text: String, color: Argb },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece<'a> {
    node: usize,
    rect: Rect,
    draw: Draw<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TreeLayout<'a> {
    pieces: Vec<Piece<'a>>,
    /// The area of every node on show that answers the pointer, by its index, a parent before its children.
    areas: Vec<(usize, Rect)>,
    pub height: i32,
}

struct Walk<'a, 'b> {
    nodes: &'b [Node<'a>],
    children: HashMap<&'a str, Vec<usize>>,
    width: i32,
    font: &'b BitmapFont,
    out: TreeLayout<'a>,
}

/// The tree in a control of the width `width`, its scroll bar included.
pub fn layout<'a>(nodes: &[Node<'a>], width: i32, font: &BitmapFont) -> TreeLayout<'a> {
    let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            children.entry(parent).or_default().push(index);
        }
    }
    let mut walk = Walk { nodes, children, width: width - SCROLL_BAR_WIDTH, font, out: TreeLayout::default() };
    // a second root takes the place of the first
    if let Some(root) = nodes.iter().rposition(|node| node.parent.is_none()) {
        walk.out.height = walk.node(root, 0, 0);
    }
    walk.out
}

impl<'a> Walk<'a, '_> {
    /// Places a node with its children and returns its height.
    fn node(&mut self, index: usize, x: i32, y: i32) -> i32 {
        let node = &self.nodes[index];
        let look = node.look;
        let (left, top) = (x + look.offset.0, y + look.offset.1);
        let first_piece = self.out.pieces.len();
        let mut pen = left;
        let (mut row, mut row_height) = (top, 0);
        let mut right = 0;
        let mut area = None;
        if let Some(button) = &look.button {
            let (texture, over) = if node.expanded { (&button.collapse, &button.collapse_over) } else { (&button.expand, &button.expand_over) };
            let at = Rect::new(pen + button.offset.0, row + button.offset.1, button.size.0, button.size.1);
            self.texture(index, at, button.size, texture, over);
            pen = at.x + at.w;
            row_height = button.offset.1 + button.size.1;
        }
        if let Some(bar) = look.bar.as_ref().filter(|bar| node.expanded && !bar.left.is_empty()) {
            let right_width = if bar.right.is_empty() { 0 } else { bar.right_width };
            let edge = self.width - BAR_MARGIN - right_width;
            let at = Rect::new(pen + bar.offset.0, row + bar.offset.1, edge - pen - bar.offset.0, bar.height);
            self.texture(index, at, bar.left_uv, &bar.left, "");
            if !bar.right.is_empty() {
                self.texture(index, Rect { x: edge + bar.offset.0, w: right_width, ..at }, bar.right_uv, &bar.right, "");
            }
        }
        for item in &node.items {
            if item.stop_focus && area.is_none() {
                let height = if row > top { row - top } else { row_height };
                area = Some(Rect::new(left, top, (right.max(pen) - left).max(0), height));
            }
            if item.line_break || matches!(item.kind, ItemKind::Blank(_)) {
                right = right.max(pen);
                pen = left;
                row += row_height;
                row_height = 0;
            }
            let (item_x, item_y) = (pen + item.offset.0, row + item.offset.1);
            let size = match item.kind {
                ItemKind::Blank(height) => {
                    row += height;
                    continue;
                }
                ItemKind::Text { text, color, one_line } => self.text(index, item_x, item_y, text, color, one_line),
                ItemKind::Texture { size, uv, texture, over, expanded } => {
                    let texture = if node.expanded && !expanded.is_empty() { expanded } else { texture };
                    self.texture(index, Rect::new(item_x, item_y, size.0, size.1), uv, texture, over);
                    size
                }
            };
            pen = item_x + size.0;
            row_height = row_height.max(item.offset.1 + size.1);
        }
        let mut height = row + row_height - top;
        let area = area.unwrap_or(Rect::new(left, top, (right.max(pen) - left).max(0), height.max(0)));
        self.out.areas.push((index, area));
        if let Some(back) = &look.back {
            let panel = back_pieces(index, back, area);
            self.out.pieces.splice(first_piece..first_piece, panel);
        }
        if node.expanded {
            for child in self.children.get(node.name).cloned().unwrap_or_default() {
                height += self.node(child, left, top + height);
            }
        }
        look.offset.1 + height
    }

    fn texture(&mut self, node: usize, rect: Rect, uv: (i32, i32), texture: &'a str, over: &'a str) {
        self.out.pieces.push(Piece { node, rect, draw: Draw::Texture { uv, texture, over } });
    }

    fn text(&mut self, node: usize, x: i32, y: i32, text: &str, color: Argb, one_line: bool) -> (i32, i32) {
        let line_height = self.font.line_height as i32;
        let mut size = (0, 0);
        for paragraph in text.split("\\n").flat_map(|part| part.split('\n')) {
            let lines = if one_line {
                vec![(0, paragraph.to_string())]
            } else {
                crate::chat::wrap_line(paragraph, (self.width - x - TREE_TEXT_RIGHT_MARGIN).max(1), 0, self.font)
            };
            for (_, text) in lines {
                let width = self.font.measure(&text) as i32;
                self.out.pieces.push(Piece { node, rect: Rect::new(x, y + size.1, width, line_height), draw: Draw::Text { text, color } });
                size = (size.0.max(width), size.1 + line_height);
            }
        }
        size
    }
}

fn back_pieces<'a>(node: usize, back: &NodeBack, area: Rect) -> Vec<Piece<'a>> {
    let (x, y) = (area.x + back.offset.0, area.y + back.offset.1);
    let height = area.h - back.offset.1 + back.offset_bottom;
    let piece = |y: i32, h: i32, uv: (i32, i32), texture: &'a str| Piece { node, rect: Rect::new(x, y, back.width, h), draw: Draw::Texture { uv, texture, over: "" } };
    let uv = (back.u_width, BACK_CAP);
    let mut pieces = vec![
        piece(y, BACK_CAP, uv, TREE_PANEL_TOP),
        piece(y + BACK_CAP, height - 2 * BACK_CAP, uv, TREE_PANEL_MID),
        piece(y + height - BACK_CAP, BACK_CAP, uv, TREE_PANEL_BOTTOM),
    ];
    if let Some(step) = back.line_height.filter(|step| *step > 0) {
        pieces.extend((1..height / step).step_by(2).map(|line| piece(area.y + line * step - 2, 15, (8, 15), TREE_LINE)));
    }
    pieces
}

impl TreeLayout<'_> {
    /// The index of the node under a point of the tree, counted from its top and not from the top of the control.
    pub fn node_at(&self, x: i32, y: i32) -> Option<usize> {
        self.areas.iter().find(|(_, area)| area.contains(x, y)).map(|(index, _)| *index)
    }

    /// The scroll bar of a control of the size `size`; it has no thumb when the whole tree fits.
    pub fn scroll_bar(&self, size: (i32, i32), scroll: i32) -> ScrollBar {
        scroll_bar(size, self.height, size.1, scroll)
    }

    pub fn last_scroll(&self, height: i32) -> i32 {
        (self.height - height).max(0)
    }
}

/// `pointer` is relative to `rect`.
pub fn paint(
    list: &mut DrawList,
    rect: Rect,
    tree: &Tree<'_>,
    pointer: Option<(i32, i32)>,
    has_texture: &dyn Fn(&str) -> bool,
    font: &BitmapFont,
    alpha: f32,
) {
    let start = list.quads.len();
    let layout = layout(&tree.nodes, rect.w, font);
    let view = Rect::new(0, 0, rect.w - SCROLL_BAR_WIDTH, rect.h);
    // a script can close or remove nodes of a tree that is scrolled down
    let scroll = tree.scroll.clamp(0, layout.last_scroll(rect.h));
    let hovered = pointer.filter(|(x, y)| view.contains(*x, *y)).and_then(|(x, y)| layout.node_at(x, y + scroll));
    for piece in &layout.pieces {
        let at = piece.rect.offset(rect.x, rect.y - scroll);
        if at.y >= rect.y + rect.h || at.y + at.h <= rect.y {
            continue;
        }
        match &piece.draw {
            Draw::Texture { uv, texture, over } => {
                let texture = if hovered == Some(piece.node) && !over.is_empty() { over } else { texture };
                if has_texture(texture) {
                    list.draw_texture(at.x, at.y, at.w, at.h, 0, 0, uv.0, uv.1, texture, alpha);
                }
            }
            Draw::Text { text, color } => {
                list.draw_text(at.x, at.y, *color, text, font);
            }
        }
    }
    crate::xdat_view::clip(list, start, rect);
    if tree.scroll_bar {
        crate::xdat_view::paint_scroll_bar(list, has_texture, rect, layout.height, rect.h, scroll, alpha);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemName {
    pub name: String,
    pub enchant: i32,
    pub kind: i32,
    pub extra: Option<String>,
    pub grade: Option<String>,
    pub count: Option<i32>,
}

pub fn item_name_text(item: &ItemName) -> String {
    if item.enchant >= 1 && (0..=3).contains(&item.kind) {
        format!("+{} {}", item.enchant, item.name)
    } else {
        item.name.clone()
    }
}

pub fn shorten(text: &str, over: i32, font: &BitmapFont) -> (String, i32) {
    if over <= 0 {
        return (text.to_string(), 0);
    }
    let full = font.measure(text) as i32;
    let dots = font.measure("..") as i32;
    let mut kept: Vec<char> = text.chars().collect();
    let mut removed = 0;
    while kept.pop().is_some() {
        let prefix: String = kept.iter().collect();
        removed = (full - dots) - font.measure(&prefix) as i32;
        if removed > over {
            break;
        }
    }
    (kept.into_iter().chain("..".chars()).collect(), removed)
}

pub fn paint_item_name(list: &mut DrawList, font: &BitmapFont, item: &ItemName, origin: (i32, i32), width: i32) {
    let name = item_name_text(item);
    let name_width = font.measure(&name) as i32;
    let extra_width = item.extra.as_ref().map(|extra| font.measure(extra) as i32);
    let after_extra = match extra_width {
        Some(extra) => extra + 2 + name_width,
        None => name_width,
    };
    let grade = item.grade.as_ref().map(|grade| format!("`{grade}`"));
    let after_grade = if grade.is_some() { after_extra + ITEM_GRADE_WIDTH } else { after_extra };
    let count = item.count.filter(|count| *count >= 1).map(|count| format!("x{count}"));
    let count_width = count.as_ref().map(|count| font.measure(count) as i32);
    let total = match count_width {
        Some(count) => count + 2 + after_grade,
        None => after_grade,
    };
    let (name, removed) = shorten(&name, total - width, font);
    list.draw_text(origin.0, origin.1, ITEM_NAME_COLOR, &name, font);
    if let Some(extra) = &item.extra {
        list.draw_text(origin.0 + name_width - removed + 2, origin.1, ITEM_EXTRA_COLOR, extra, font);
    }
    if let Some(grade) = &grade {
        list.draw_text(origin.0 + after_extra - removed + 2, origin.1, ITEM_NAME_COLOR, grade, font);
    }
    if let Some(count) = &count {
        list.draw_text(origin.0 + after_grade - removed + 2, origin.1, ITEM_NAME_COLOR, count, font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{GlyphRect, Glyphs};

    fn font() -> BitmapFont {
        let glyphs = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+x`. "
            .chars()
            .map(|c| (c, GlyphRect { x: 0, width: if c == '.' { 3 } else { 6 }, y: 0, height: 12 }))
            .collect();
        BitmapFont::new(String::new(), Glyphs { tex_width: 64, tex_height: 16, glyphs })
    }

    fn runs(list: &DrawList) -> Vec<(String, f32, f32)> {
        list.text_runs.iter().map(|run| (run.text.clone(), run.rect[0], run.rect[1])).collect()
    }

    const WHITE: Argb = Argb(0xFFFF_FFFF);

    fn text(text: &str, one_line: bool) -> Item<'_> {
        Item { kind: ItemKind::Text { text, color: WHITE, one_line }, offset: (0, 0), line_break: false, stop_focus: false }
    }

    fn icon<'a>(texture: &'a str, expanded: &'a str) -> Item<'a> {
        let kind = ItemKind::Texture { size: (32, 32), uv: (32, 32), texture, over: "", expanded };
        Item { kind, offset: (4, 2), line_break: false, stop_focus: false }
    }

    fn places<'a>(layout: &TreeLayout<'a>) -> Vec<(i32, i32, &'a str)> {
        let texture = |piece: &Piece<'a>| match piece.draw {
            Draw::Texture { texture, .. } => Some((piece.rect.x, piece.rect.y, texture)),
            Draw::Text { .. } => None,
        };
        layout.pieces.iter().filter_map(texture).collect()
    }

    fn button() -> NodeLook {
        NodeLook {
            offset: (0, 3),
            button: Some(NodeButton { size: (15, 15), offset: (0, 1), expand: "Plus".into(), collapse: "Minus".into(), expand_over: "PlusOver".into(), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn a_node_shows_its_children_and_its_other_textures_only_when_it_is_open() {
        let (plain, look) = (NodeLook::default(), button());
        let line = font().line_height as i32;
        let nodes = |expanded| {
            vec![
                Node { name: "root", parent: None, expanded: true, look: &plain, items: vec![] },
                Node { name: "root.a", parent: Some("root"), expanded, look: &look, items: vec![icon("Icon", "IconOpen"), text("Alice", true)] },
                Node { name: "root.a.1", parent: Some("root.a"), expanded: false, look: &plain, items: vec![icon("Child", "")] },
                Node { name: "root.b", parent: Some("root"), expanded: false, look: &look, items: vec![text("Bob", true)] },
            ]
        };
        let closed = layout(&nodes(false), 200, &font());
        assert_eq!(places(&closed), [(0, 4, "Plus"), (19, 5, "Icon"), (0, 3 + 34 + 4, "Plus")]);
        assert_eq!(closed.height, 3 + 34 + 3 + line.max(16));
        let open = layout(&nodes(true), 200, &font());
        assert_eq!(places(&open), [(0, 4, "Minus"), (19, 5, "IconOpen"), (4, 3 + 34 + 2, "Child"), (0, 3 + 34 + 34 + 4, "Plus")]);
        assert_eq!((open.node_at(1, 10), open.node_at(20, 50), open.node_at(1, 78), open.node_at(150, 10)), (Some(1), Some(2), Some(3), None));
        assert_eq!((closed.last_scroll(30), closed.last_scroll(300)), (closed.height - 30, 0));
    }

    #[test]
    fn a_text_wraps_at_the_scroll_bar_and_a_line_break_goes_under_the_highest_item() {
        let plain = NodeLook::default();
        let line = font().line_height as i32;
        let below = Item { line_break: true, ..text("one two three", false) };
        let blank = Item { kind: ItemKind::Blank(7), ..text("", true) };
        let tail = Item { line_break: false, ..icon("Tail", "") };
        let nodes = [Node { name: "root", parent: None, expanded: true, look: &plain, items: vec![icon("Icon", ""), below, blank, tail] }];
        // 71 - 16 - 5 leaves room for eight letters
        let layout = layout(&nodes, 71, &font());
        let texts: Vec<_> = layout.pieces.iter().filter_map(|piece| match &piece.draw { Draw::Text { text, .. } => Some((piece.rect.y, text.as_str())), _ => None }).collect();
        assert_eq!(texts, [(34, "one two"), (34 + line, "three")]);
        assert_eq!(places(&layout)[1], (4, 34 + 2 * line + 7 + 2, "Tail"));
    }

    #[test]
    fn a_panel_covers_the_node_and_an_item_can_end_its_area() {
        let look = NodeLook {
            back: Some(NodeBack { width: 100, u_width: 90, offset: (-2, 1), offset_bottom: 5, line_height: Some(10) }),
            ..Default::default()
        };
        let stop = Item { stop_focus: true, line_break: true, ..icon("Second", "") };
        let nodes = [Node { name: "root", parent: None, expanded: true, look: &look, items: vec![icon("First", ""), stop] }];
        let layout = layout(&nodes, 200, &font());
        assert_eq!((layout.node_at(10, 10), layout.node_at(10, 40)), (Some(0), None));
        // the panel is as high as the area: 34 - 1 + 5; its lines are counted from the top of the node
        assert_eq!(places(&layout), [(-2, 1, TREE_PANEL_TOP), (-2, 9, TREE_PANEL_MID), (-2, 31, TREE_PANEL_BOTTOM), (-2, 8, TREE_LINE), (4, 2, "First"), (4, 36, "Second")]);
    }

    #[test]
    fn the_button_changes_under_the_pointer_and_only_the_lines_on_show_are_painted() {
        let look = button();
        let nodes = vec![Node { name: "root", parent: None, expanded: false, look: &look, items: vec![text("Alice", true)] }];
        let mut tree = Tree { nodes, scroll: 0, scroll_bar: false };
        let painted = |tree: &Tree, pointer| {
            let mut list = DrawList::default();
            paint(&mut list, Rect::new(50, 50, 100, 40), tree, pointer, &|_| true, &font(), 1.0);
            list.quads.first().map(|quad| quad.texture.to_string())
        };
        assert_eq!(painted(&tree, None).as_deref(), Some("Plus"));
        assert_eq!(painted(&tree, Some((3, 8))).as_deref(), Some("PlusOver"));
        tree.scroll = 60;
        assert_eq!(painted(&tree, None).as_deref(), Some("Plus"), "a tree that fits is not scrolled");
        tree.nodes[0].items = vec![Item { kind: ItemKind::Blank(100), ..text("", true) }];
        assert_eq!(painted(&tree, None), None);
    }
    #[test]
    fn the_skills_of_an_npc_make_rows_of_eight_like_the_target_window_script() {
        let look = |index: i32| {
            let y = if index % 8 > 0 { -15 } else if index > 0 { 3 } else { 0 };
            NodeLook { offset: (index % 8 * 18, y), ..Default::default() }
        };
        let (plain, looks) = (NodeLook::default(), (0..9).map(look).collect::<Vec<_>>());
        let icon = || Item { kind: ItemKind::Texture { size: (15, 15), uv: (32, 32), texture: "Icon", over: "", expanded: "" }, offset: (0, 0), line_break: false, stop_focus: false };
        let mut nodes = vec![Node { name: "root", parent: None, expanded: true, look: &plain, items: vec![] }];
        nodes.extend(looks.iter().map(|look| Node { name: "skill", parent: Some("root"), expanded: false, look, items: vec![icon()] }));
        let layout = layout(&nodes, 174, &font());
        let icons = places(&layout);
        assert_eq!([icons[0], icons[1], icons[7], icons[8]], [(0, 0, "Icon"), (18, 0, "Icon"), (126, 0, "Icon"), (0, 18, "Icon")]);
        assert_eq!(layout.height, 33);
    }

    #[test]
    fn item_names_add_enchant_grade_and_count_and_shorten_with_two_dots() {
        let font = font();
        let item = ItemName {
            name: "Sword".into(),
            enchant: 3,
            kind: 0,
            extra: None,
            grade: Some("D".into()),
            count: Some(5),
        };
        assert_eq!(item_name_text(&item), "+3 Sword");
        let mut list = DrawList { capture_text: true, ..Default::default() };
        paint_item_name(&mut list, &font, &item, (0, 0), 200);
        assert_eq!(
            runs(&list),
            vec![("+3 Sword".into(), 0.0, 0.0), ("`D`".into(), 50.0, 0.0), ("x5".into(), 64.0, 0.0)]
        );
        let weapon = ItemName { name: "Longsword".into(), enchant: 0, kind: 7, extra: None, grade: None, count: None };
        let mut list = DrawList { capture_text: true, ..Default::default() };
        paint_item_name(&mut list, &font, &weapon, (0, 0), 30);
        assert_eq!(runs(&list), vec![("Lon..".into(), 0.0, 0.0)]);
        assert_eq!(shorten("abcdef", 0, &font), ("abcdef".into(), 0));
    }
}
