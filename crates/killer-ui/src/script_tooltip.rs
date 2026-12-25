//! The tooltip that a script composes of texts, pictures and gaps (`CustomTooltip`), laid out as `NWindow.dll` does it
//! (size 0x10065570, painting 0x10068be0).

use crate::color::Argb;
use crate::draw::DrawList;
use crate::font::BitmapFont;
use crate::tooltip::wrapped_rows;
use crate::window::Rect;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Blank(i32),
    Text { text: String, color: Argb, one_line: bool },
    Texture { size: (i32, i32), uv: (i32, i32), texture: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub offset: (i32, i32),
    pub line_break: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptTooltip {
    pub minimum_width: i32,
    pub items: Vec<Item>,
}

impl ScriptTooltip {
    /// Hands every item with its place to `place`, and returns the size of all. A text without `one_line` wraps at
    /// `width`; the widest line makes the tooltip wider.
    fn walk(&self, mut width: i32, font: &BitmapFont, mut place: impl FnMut(&Item, Rect, Vec<String>)) -> (i32, i32) {
        let (mut x, mut y, mut row_height) = (0, 0, 0);
        for item in &self.items {
            if item.line_break || matches!(item.kind, Kind::Blank(_)) {
                y += row_height;
                (x, row_height) = (0, 0);
            }
            let left = x + item.offset.0;
            let (size, rows) = match &item.kind {
                Kind::Blank(height) => {
                    y += height;
                    continue;
                }
                Kind::Text { text, one_line, .. } => {
                    let rows = wrapped_rows(text, if *one_line || width < 1 { i32::MAX } else { width - left }, font);
                    let widest = rows.iter().map(|row| font.measure(row) as i32).max().unwrap_or(0);
                    ((widest, rows.len() as i32 * font.line_height as i32), rows)
                }
                Kind::Texture { size, .. } => (*size, Vec::new()),
            };
            place(item, Rect::new(left, y + item.offset.1, size.0, size.1), rows);
            x = left + size.0;
            width = width.max(x);
            row_height = row_height.max(item.offset.1 + size.1);
        }
        (width, y + row_height)
    }

    pub fn size(&self, font: &BitmapFont) -> (i32, i32) {
        self.walk(self.minimum_width, font, |_, _, _| {})
    }

    pub fn paint(&self, list: &mut DrawList, x: i32, y: i32, font: &BitmapFont) {
        self.walk(self.size(font).0, font, |item, at, rows| {
            let at = at.offset(x, y);
            match &item.kind {
                Kind::Blank(_) => {}
                Kind::Text { color, .. } => {
                    for (row, text) in rows.iter().enumerate() {
                        list.draw_text(at.x, at.y + row as i32 * font.line_height as i32, *color, text, font);
                    }
                }
                Kind::Texture { uv, texture, .. } => list.draw_texture(at.x, at.y, at.w, at.h, 0, 0, uv.0, uv.1, texture, 1.0),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{Glyphs, gly};

    /// Every letter is 7 wide.
    fn font() -> BitmapFont {
        let glyphs: Vec<[i32; 4]> = (0..95).map(|i| [i * 7, 6, 0, 13]).collect();
        BitmapFont::new("L2Font-e.SmallFont-e".into(), Glyphs::parse(&gly(&[(0x20, &glyphs)], (1024, 128))).unwrap())
    }

    fn text(text: &str, one_line: bool) -> Item {
        Item { kind: Kind::Text { text: text.into(), color: Argb(0xFFB2_BECF), one_line }, offset: (0, 0), line_break: false }
    }

    #[test]
    fn texts_stand_beside_each_other_until_a_line_break_and_a_long_one_wraps_at_the_width() {
        let font = font();
        let line = font.line_height as i32;
        let letter = font.measure("a") as i32;
        let description = Item { offset: (0, 6), line_break: true, ..text("aaaa bbbb", false) };
        let mut tooltip = ScriptTooltip { minimum_width: 6 * letter, items: vec![text("ab", true), text("cd", true), description] };
        assert_eq!(tooltip.size(&font), (6 * letter, line + 6 + 2 * line), "the description has two rows");
        let places = |tooltip: &ScriptTooltip| {
            let mut places = Vec::new();
            tooltip.walk(tooltip.size(&font).0, &font, |_, at, rows| places.push((at.x, at.y, rows.len())));
            places
        };
        assert_eq!(places(&tooltip), [(0, 0, 1), (2 * letter, 0, 1), (0, line + 6, 2)]);
        tooltip.items[0] = text("a long name", true);
        assert_eq!(tooltip.size(&font), (13 * letter, line + 6 + line), "a wider line leaves room for the description");
        tooltip.items.insert(2, Item { kind: Kind::Blank(8), offset: (0, 0), line_break: false });
        assert_eq!(places(&tooltip)[2], (0, line + 8 + 6, 1));
        let mut list = DrawList::default();
        tooltip.paint(&mut list, 100, 50, &font);
        let last = list.quads.last().unwrap();
        assert_eq!(last.color, Argb(0xFFB2_BECF).rgba());
    }
}
