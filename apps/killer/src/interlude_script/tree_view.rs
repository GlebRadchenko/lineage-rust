//! What the painter of a tree control needs (`killer_ui::xdat_paint_tree`), and the pointer and the wheel on it.

use killer_ui::color::Argb;
use killer_ui::font::BitmapFont;
use killer_ui::xdat_paint_tabs::SCROLL_BAR_WIDTH;
use killer_ui::xdat_paint_tree::{self, Item, ItemKind, Node, Tree, TreeLayout};

/// The colour of a text for which the script sets none.
pub const UNSET_COLOR: Argb = Argb(0xFFFF_FFFF);

use super::CustomTooltip;
use super::vm_host_controls::{TREE_ITEM_TEXT, TREE_ITEM_TEXTURE, TreeItemState, TreeNodeState, TreeState};

/// Pixels of one press on an arrow of the scroll bar; the wheel goes three times as far.
const SCROLL_STEP: i32 = 15;
const WHEEL_STEPS: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreePress {
    /// The script hears the name of the node as that of a button.
    Node(String),
    Thumb(TreeThumb),
}

/// The thumb of the scroll bar in the hand of the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeThumb {
    /// Where the pointer is when the thumb is at the top of its way.
    top: i32,
    travel: i32,
    last_scroll: i32,
}

impl TreeThumb {
    /// How far the tree is scrolled with the pointer at `y` of the control.
    pub fn scroll(&self, y: i32) -> i32 {
        (y - self.top).clamp(0, self.travel) * self.last_scroll / self.travel.max(1)
    }
}

impl TreeNodeState {
    fn view(&self) -> Node<'_> {
        Node { name: &self.name, parent: self.parent.as_deref(), expanded: self.expanded, look: &self.look, items: self.items.iter().map(TreeItemState::view).collect() }
    }
}

impl TreeItemState {
    fn view(&self) -> Item<'_> {
        let info = &self.info;
        let kind = match info.kind {
            TREE_ITEM_TEXT => ItemKind::Text { text: &info.text, color: self.color.unwrap_or(UNSET_COLOR), one_line: self.draw_one_line },
            TREE_ITEM_TEXTURE => ItemKind::Texture {
                size: (info.texture_width, info.texture_height),
                uv: (info.texture_u_width, info.texture_u_height),
                texture: &info.texture,
                over: &self.texture_mouse_on,
                expanded: &self.texture_expanded,
            },
            _ => ItemKind::Blank(self.height),
        };
        Item { kind, offset: (info.offset_x, info.offset_y), line_break: info.line_break, stop_focus: self.stop_mouse_focus }
    }
}

impl TreeState {
    pub fn view(&self) -> Tree<'_> {
        Tree { nodes: self.nodes.iter().map(TreeNodeState::view).collect(), scroll: self.scroll, scroll_bar: self.scroll_bar != Some(false) }
    }

    fn layout(&self, width: i32, font: &BitmapFont) -> TreeLayout<'_> {
        xdat_paint_tree::layout(&self.view().nodes, width, font)
    }

    /// A press at (`x`, `y`) of a control of the size `size`: opens or closes a node, or moves the tree.
    pub fn press(&mut self, size: (i32, i32), x: i32, y: i32, font: &BitmapFont) -> Option<TreePress> {
        self.keep_in_range(size, font);
        let layout = self.layout(size.0, font);
        if self.scroll_bar != Some(false) && x >= size.0 - SCROLL_BAR_WIDTH {
            let bar = layout.scroll_bar(size, self.scroll);
            let thumb = bar.thumb?;
            let last_scroll = layout.last_scroll(size.1);
            if thumb.contains(x, y) {
                return Some(TreePress::Thumb(TreeThumb { top: bar.track.y + y - thumb.y, travel: bar.track.h - thumb.h, last_scroll }));
            }
            let step = match (bar.up.contains(x, y), bar.down.contains(x, y)) {
                (true, _) => -SCROLL_STEP,
                (_, true) => SCROLL_STEP,
                _ if y < thumb.y => -size.1,
                _ => size.1,
            };
            self.scroll = (self.scroll + step).clamp(0, last_scroll);
            return None;
        }
        let node = &self.nodes[layout.node_at(x, y + self.scroll)?];
        let (name, expand) = (node.name.clone(), !node.expanded);
        self.set_expanded(&name, expand);
        Some(TreePress::Node(name))
    }

    /// The tooltip of the node at (`x`, `y`) of a control of the size `size`.
    pub fn tooltip_at(&self, size: (i32, i32), x: i32, y: i32, font: &BitmapFont) -> Option<&CustomTooltip> {
        if self.scroll_bar != Some(false) && x >= size.0 - SCROLL_BAR_WIDTH {
            return None;
        }
        let node = self.layout(size.0, font).node_at(x, y + self.scroll)?;
        Some(&self.nodes[node].info.tooltip)
    }

    pub fn wheel(&mut self, size: (i32, i32), ticks: i32, font: &BitmapFont) {
        self.scroll -= ticks * WHEEL_STEPS * SCROLL_STEP;
        self.keep_in_range(size, font);
    }

    fn keep_in_range(&mut self, size: (i32, i32), font: &BitmapFont) {
        let last = self.layout(size.0, font).last_scroll(size.1);
        self.scroll = self.scroll.clamp(0, last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interlude_script::TreeNodeInfo;

    fn font() -> BitmapFont {
        BitmapFont::new(String::new(), killer_ui::font::Glyphs { tex_width: 1, tex_height: 1, glyphs: Default::default() })
    }

    /// Three closed nodes of 32 pixels; the first has a child of the same height.
    fn tree() -> TreeState {
        let mut tree = TreeState::default();
        for (parent, name) in [("", "root"), ("root", "a"), ("root", "b"), ("root", "c"), ("root.a", "1")] {
            let node = tree.insert_node(parent, TreeNodeInfo { name: name.into(), ..Default::default() }, Default::default());
            if !parent.is_empty() {
                let mut item = TreeItemState::default();
                (item.info.kind, item.info.texture_width, item.info.texture_height) = (TREE_ITEM_TEXTURE, 32, 32);
                tree.insert_node_item(&node, item);
            }
        }
        tree
    }

    #[test]
    fn a_press_opens_one_branch_at_a_time_and_names_the_node() {
        let (mut tree, size, font) = (tree(), (100, 200), font());
        let mut press = |y| tree.press(size, 5, y, &font).map(|press| (press, tree.expanded_nodes("root")));
        let node = |name: &str| TreePress::Node(name.into());
        assert_eq!(press(10), Some((node("root.a"), "root.a".into())));
        assert_eq!(press(40), Some((node("root.a.1"), "root.a".into())));
        assert_eq!(press(70), Some((node("root.b"), "root.b".into())));
        assert_eq!(press(40), Some((node("root.b"), String::new())));
        assert_eq!(press(150), None);
    }

    #[test]
    fn the_wheel_the_arrows_and_the_thumb_move_a_tree_that_is_too_high() {
        let (mut tree, size, font) = (tree(), (100, 60), font());
        tree.wheel(size, -1, &font);
        assert_eq!(tree.scroll, 36, "three rows of 32 in 60 pixels");
        assert_eq!(tree.press(size, 5, 5, &font), Some(TreePress::Node("root.b".into())));
        tree.press(size, 90, 5, &font);
        assert_eq!(tree.scroll, 21);
        tree.wheel(size, 5, &font);
        let Some(TreePress::Thumb(thumb)) = tree.press(size, 90, 17, &font) else { panic!("no thumb") };
        assert_eq!((thumb.scroll(17), thumb.scroll(1000), thumb.scroll(-1000)), (0, 36, 0));
        tree.scroll = 36;
        tree.delete_node("root.a");
        assert_eq!(tree.press((100, 64), 5, 5, &font), Some(TreePress::Node("root.b".into())), "the two rows left fit");
        tree.wheel((100, 200), -5, &font);
        assert_eq!(tree.scroll, 0, "a tree that fits stays where it is");
    }
}
