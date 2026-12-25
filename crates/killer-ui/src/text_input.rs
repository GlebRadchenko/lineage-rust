//! Single-line text input shared by the windows that are not built on `EditBox`: the text, a caret, a selection, and the
//! mouse and drawing rules every such field follows.

use crate::chat::InputKey;
use crate::color::Argb;
use crate::draw::DrawList;
use crate::font::BitmapFont;

pub const CARET: char = '|';
pub const CARET_BACK: i32 = 1;

/// What every single-line field offers its window: a caret and selection that follow the pointer (a double click takes the
/// word, a drag extends the selection) and a painter that draws the text, the selection and the caret.
pub trait TextField {
    fn field_text(&self) -> &str;
    fn field_cursor(&self) -> usize;
    fn field_selection(&self) -> Option<(usize, usize)>;
    /// The first character that a field of `width` shows, so that the caret stays in it.
    fn scroll_to_caret(&self, width: i32, font: &BitmapFont) -> usize;
    /// The caret index nearest to `x`, measured from the first character that the field shows.
    fn index_at(&self, x: i32, font: &BitmapFont) -> usize;
    fn click(&mut self, at: usize, double: bool);
    fn set_anchor(&mut self, anchor: Option<usize>);
    fn set_cursor(&mut self, cursor: usize);

    /// A press at `x` (relative to the left of the field): the caret goes there, a double click takes the word and a single
    /// press starts a drag selection.
    fn press_at(&mut self, x: i32, font: &BitmapFont, double: bool) {
        let at = self.index_at(x, font);
        self.click(at, double);
        if !double {
            let cursor = self.field_cursor();
            self.set_anchor(Some(cursor));
        }
    }

    /// Drags the selection to the pointer at `x` (relative to the left of the field).
    fn drag_to(&mut self, x: i32, font: &BitmapFont) {
        let at = self.index_at(x, font);
        self.set_cursor(at);
    }

    /// Paints the text with its selection and, when focused, the caret and what the input method is composing.
    #[allow(clippy::too_many_arguments)]
    fn paint_field(&self, list: &mut DrawList, x: i32, y: i32, width: i32, focused: bool, color: Argb, font: &BitmapFont);

    /// `paint_field` without what the input method is composing.
    #[allow(clippy::too_many_arguments)]
    fn paint_text(&self, list: &mut DrawList, x: i32, y: i32, width: i32, focused: bool, color: Argb, font: &BitmapFont) {
        let first = self.scroll_to_caret(width, font);
        let shown: String = self.field_text().chars().skip(first).collect();
        let measure = |index: usize| font.measure(&shown.chars().take(index.saturating_sub(first)).collect::<String>()) as i32;
        if let Some((start, end)) = self.field_selection().filter(|_| focused) {
            let (from, to) = (measure(start).min(width), measure(end).min(width));
            list.draw_texture(x + from, y, to - from, font.line_height as i32, 0, 0, 1, 1, crate::edit_box::SELECTION_TEXTURE, 0.5);
        }
        list.draw_text_clipped(x, y, width, color, &shown, font);
        if focused {
            crate::text_edit::set_caret(crate::window::Rect::new(x + measure(self.field_cursor()), y, 1, font.line_height as i32));
            list.draw_text(x + measure(self.field_cursor()) - CARET_BACK, y, color, &CARET.to_string(), font);
        }
    }
}

impl TextField for TextInput {
    fn field_text(&self) -> &str {
        &self.text
    }
    fn field_cursor(&self) -> usize {
        self.cursor
    }
    fn field_selection(&self) -> Option<(usize, usize)> {
        self.selection()
    }
    fn scroll_to_caret(&self, width: i32, font: &BitmapFont) -> usize {
        TextInput::scroll_to_caret(self, width, font)
    }
    fn index_at(&self, x: i32, font: &BitmapFont) -> usize {
        TextInput::index_at(self, x, font)
    }
    fn click(&mut self, at: usize, double: bool) {
        TextInput::click(self, at, double)
    }
    fn set_anchor(&mut self, anchor: Option<usize>) {
        self.anchor = anchor;
    }
    fn set_cursor(&mut self, cursor: usize) {
        self.cursor = cursor;
    }
    fn paint_field(&self, list: &mut DrawList, x: i32, y: i32, width: i32, focused: bool, color: Argb, font: &BitmapFont) {
        match self.composed().filter(|_| focused) {
            Some(composed) => {
                composed.paint_text(list, x, y, width, focused, color, font);
                self.first_shown.set(composed.first_shown.get());
            }
            None => self.paint_text(list, x, y, width, focused, color, font),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextInput {
    pub text: String,
    pub cursor: usize,
    pub anchor: Option<usize>,
    /// The first character that the field shows, moved by the painter.
    pub(crate) first_shown: std::cell::Cell<usize>,
}

impl TextInput {
    pub fn new(text: &str) -> TextInput {
        TextInput { text: text.to_string(), cursor: text.chars().count(), ..Default::default() }
    }

    /// This field with the text of the input method typed into it, if there is any.
    pub fn composed(&self) -> Option<TextInput> {
        crate::text_edit::composed(self, |field, c| {
            field.key(InputKey::Char(c));
        })
    }

    pub fn key(&mut self, key: InputKey) -> Option<String> {
        match key {
            InputKey::Char(c) if !c.is_control() => {
                self.delete_selection();
                self.text.insert(self.byte_offset(self.cursor), c);
                self.cursor += 1;
            }
            InputKey::Char(_) => {}
            InputKey::Backspace => {
                if !self.delete_selection() && self.cursor > 0 {
                    self.cursor -= 1;
                    self.text.remove(self.byte_offset(self.cursor));
                }
            }
            InputKey::WordBackspace => {
                if !self.delete_selection() {
                    let count = crate::text_edit::word_before(&self.chars(), self.cursor);
                    self.remove_chars(self.cursor - count, self.cursor);
                }
            }
            InputKey::WordDelete => {
                if !self.delete_selection() {
                    let count = crate::text_edit::word_after(&self.chars(), self.cursor);
                    self.remove_chars(self.cursor, self.cursor + count);
                }
            }
            InputKey::Copy => crate::text_edit::copy(self.selected_text().unwrap_or(&self.text)),
            InputKey::Left => {
                self.anchor = None;
                self.cursor = self.cursor.saturating_sub(1);
            }
            InputKey::Right => {
                self.anchor = None;
                self.cursor = (self.cursor + 1).min(self.text.chars().count());
            }
            InputKey::Home => {
                self.anchor = None;
                self.cursor = 0;
            }
            InputKey::End => {
                self.anchor = None;
                self.cursor = self.text.chars().count();
            }
            InputKey::Delete => {
                if !self.delete_selection() && self.cursor < self.text.chars().count() {
                    self.text.remove(self.byte_offset(self.cursor));
                }
            }
            InputKey::Up | InputKey::Down => {}
            InputKey::Enter => {
                self.anchor = None;
                if self.text.is_empty() {
                    return None;
                }
                self.cursor = 0;
                return Some(std::mem::take(&mut self.text));
            }
            InputKey::Escape => {
                self.anchor = None;
                self.text.clear();
                self.cursor = 0;
            }
        }
        None
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        let len = self.text.chars().count();
        let (anchor, cursor) = (self.anchor?.min(len), self.cursor.min(len));
        (anchor != cursor).then(|| (anchor.min(cursor), anchor.max(cursor)))
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|(start, end)| &self.text[self.byte_offset(start)..self.byte_offset(end)])
    }

    pub fn click(&mut self, at: usize, double: bool) {
        let len = self.text.chars().count();
        self.cursor = at.min(len);
        self.anchor = None;
        if double {
            let (start, end) = crate::text_edit::word_at(&self.chars(), self.cursor);
            if start < end {
                self.anchor = Some(start);
                self.cursor = end;
            }
        }
    }

    /// Moves the text by whole characters, only as far as the caret needs to stay in `width`, and back when the end of the
    /// text leaves room.
    fn scroll_to_caret(&self, width: i32, font: &BitmapFont) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let cursor = self.cursor.min(chars.len());
        let room = width - font.measure(&CARET.to_string()) as i32;
        let fits = |first: usize, end: usize| font.measure(&chars[first..end].iter().collect::<String>()) as i32 <= room;
        let mut first = self.first_shown.get().min(cursor);
        while first < cursor && !fits(first, cursor) {
            first += 1;
        }
        while first > 0 && fits(first - 1, chars.len()) {
            first -= 1;
        }
        self.first_shown.set(first);
        first
    }

    /// The caret index nearest to `x`, measured from the first character that the field shows.
    pub fn index_at(&self, x: i32, font: &BitmapFont) -> usize {
        let first = self.first_shown.get();
        if x < 0 {
            return first.saturating_sub(1);
        }
        let mut prefix = String::new();
        let mut previous = 0;
        for (index, c) in self.text.chars().enumerate().skip(first) {
            prefix.push(c);
            let width = font.measure(&prefix) as i32;
            if x < (previous + width) / 2 {
                return index;
            }
            previous = width;
        }
        self.text.chars().count()
    }

    fn chars(&self) -> Vec<char> {
        self.text.chars().collect()
    }

    fn delete_selection(&mut self) -> bool {
        let selection = self.selection();
        self.anchor = None;
        let Some((start, end)) = selection else { return false };
        self.remove_chars(start, end);
        true
    }

    fn remove_chars(&mut self, start: usize, end: usize) {
        let (from, to) = (self.byte_offset(start), self.byte_offset(end));
        self.text.replace_range(from..to, "");
        self.cursor = start;
        self.anchor = None;
    }

    pub fn insert_at_cursor(&mut self, text: &str) {
        let at = self.byte_offset(self.cursor);
        self.text.insert_str(at, text);
        self.cursor += text.chars().count();
        self.anchor = None;
    }

    pub fn insert_at_start(&mut self, text: &str) {
        self.text.insert_str(0, text);
        self.cursor += text.chars().count();
        self.anchor = None;
    }

    pub fn delete_first(&mut self) {
        if self.text.is_empty() {
            return;
        }
        self.text.remove(0);
        self.cursor = self.cursor.saturating_sub(1);
        self.anchor = None;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
    }

    pub fn before_cursor(&self) -> &str {
        &self.text[..self.byte_offset(self.cursor)]
    }

    fn byte_offset(&self, chars: usize) -> usize {
        self.text.char_indices().nth(chars).map_or(self.text.len(), |(i, _)| i)
    }
}

