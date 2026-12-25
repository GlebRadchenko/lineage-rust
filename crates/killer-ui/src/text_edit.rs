//! What every text field shares beyond typing: words for double clicks and Ctrl+Backspace /
//! Ctrl+Delete, and the copied text. The crate does no I/O, so a copy waits here for the host.

use std::cell::{Cell, RefCell};

use crate::window::Rect;

thread_local! {
    static COPIED: RefCell<Option<String>> = const { RefCell::new(None) };
    static DOUBLE_CLICK: Cell<bool> = const { Cell::new(false) };
    static COMPOSITION: RefCell<String> = const { RefCell::new(String::new()) };
    static CARET: Cell<Option<Rect>> = const { Cell::new(None) };
}

pub fn copy(text: &str) {
    if !text.is_empty() {
        COPIED.with(|copied| *copied.borrow_mut() = Some(text.to_string()));
    }
}

pub fn take_copied() -> Option<String> {
    COPIED.with(|copied| copied.borrow_mut().take())
}

/// Above the longest field limit, the messenger line's 0x12c0 (4800). Each typed character is inserted into a
/// text that is scanned again, so a huge clipboard would freeze the interface.
const MAX_PASTE_CHARS: usize = 0x2000;

/// The characters that a paste types into a one-line field.
pub fn pasted_chars(text: &str) -> impl Iterator<Item = char> {
    let next = text.chars().skip(1).map(Some).chain([None]);
    text.chars()
        .zip(next)
        .filter(|pair| *pair != ('\r', Some('\n')))
        .map(|(c, _)| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c })
        .take(MAX_PASTE_CHARS)
}

/// The host marks the press it is about to dispatch as the second of a double click.
pub fn set_double_click(double: bool) {
    DOUBLE_CLICK.with(|flag| flag.set(double));
}

pub fn double_click() -> bool {
    DOUBLE_CLICK.with(Cell::get)
}

/// The text that the input method is still composing. The field with the focus shows it at the caret, but holds it only
/// after the commit.
pub fn set_composition(text: &str) {
    COMPOSITION.with(|composition| text.clone_into(&mut composition.borrow_mut()));
}

/// A copy of a field into which `type_char` has typed the composition, if there is one.
pub fn composed<T: Clone>(field: &T, mut type_char: impl FnMut(&mut T, char)) -> Option<T> {
    COMPOSITION.with(|composition| {
        let composition = composition.borrow();
        (!composition.is_empty()).then(|| {
            let mut field = field.clone();
            composition.chars().for_each(|c| type_char(&mut field, c));
            field
        })
    })
}

/// A painter tells where the caret of the field with the focus is, for the window of the input method.
pub fn set_caret(caret: Rect) {
    CARET.with(|place| place.set(Some(caret)));
}

pub fn take_caret() -> Option<Rect> {
    CARET.with(Cell::take)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Other
    }
}

/// Characters Ctrl+Backspace takes before `at`: the spaces, then the run before them.
pub fn word_before(chars: &[char], at: usize) -> usize {
    let at = at.min(chars.len());
    let mut start = at;
    while start > 0 && class(chars[start - 1]) == Class::Space {
        start -= 1;
    }
    if start > 0 {
        let kind = class(chars[start - 1]);
        while start > 0 && class(chars[start - 1]) == kind {
            start -= 1;
        }
    }
    at - start
}

/// Characters Ctrl+Delete takes from `at`: the run it starts in, then the spaces after.
pub fn word_after(chars: &[char], at: usize) -> usize {
    let at = at.min(chars.len());
    let mut end = at;
    if end < chars.len() {
        let kind = class(chars[end]);
        while end < chars.len() && class(chars[end]) == kind {
            end += 1;
        }
    }
    while end < chars.len() && class(chars[end]) == Class::Space {
        end += 1;
    }
    end - at
}

/// The run a double click at caret position `at` selects: the one after the caret, else the one before it.
pub fn word_at(chars: &[char], at: usize) -> (usize, usize) {
    let at = at.min(chars.len());
    let pick = |index: usize| class(chars[index]) != Class::Space;
    let anchor = if at < chars.len() && pick(at) {
        at
    } else if at > 0 && pick(at - 1) {
        at - 1
    } else if at < chars.len() {
        at
    } else if at > 0 {
        at - 1
    } else {
        return (0, 0);
    };
    let kind = class(chars[anchor]);
    let mut start = anchor;
    while start > 0 && class(chars[start - 1]) == kind {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < chars.len() && class(chars[end]) == kind {
        end += 1;
    }
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn ctrl_backspace_takes_the_spaces_and_the_word_before_the_caret() {
        let text = chars("hello big  world");
        assert_eq!(word_before(&text, text.len()), 5);
        assert_eq!(word_before(&text, 11), 5);
        assert_eq!(word_before(&text, 3), 3);
        assert_eq!(word_before(&chars("a, b"), 2), 1);
        assert_eq!(word_before(&text, 0), 0);
    }

    #[test]
    fn ctrl_delete_takes_the_word_and_the_spaces_after_the_caret() {
        let text = chars("hello big  world");
        assert_eq!(word_after(&text, 0), 6);
        assert_eq!(word_after(&text, 6), 5);
        assert_eq!(word_after(&text, 9), 2);
        assert_eq!(word_after(&text, text.len()), 0);
    }

    #[test]
    fn a_field_with_the_focus_shows_what_the_input_method_composes_but_does_not_hold_it() {
        use crate::draw::DrawList;
        use crate::edit_box::{EditBox, FontMetrics, KIND_NUMERIC, KIND_PASSWORD};
        use crate::font::{BitmapFont, Glyphs, gly};
        use crate::multi_edit::MultiEdit;
        use crate::text_input::TextField;

        // "a" to "z" and two syllables, 6 and 12 pixels wide
        let bytes = gly(&[(0x20, &[[0, 6, 0, 13]; 95]), (0xac00, &[[0, 12, 14, 13]; 2])], (1024, 128));
        let font = BitmapFont::new("f".into(), Glyphs::parse(&bytes).unwrap());
        let metrics = FontMetrics(&font);
        let place = Rect::new(0, 0, 100, 40);
        let shown = |paint: &mut dyn FnMut(&mut DrawList)| {
            let mut list = DrawList { capture_text: true, ..Default::default() };
            paint(&mut list);
            let text: String = list.text_runs.iter().map(|run| run.text.as_str()).filter(|text| *text != "|").collect();
            (text, take_caret().map(|caret| caret.x))
        };

        let mut line = crate::text_input::TextInput::new("ab");
        line.cursor = 1;
        let edit = |kind| {
            let mut edit = EditBox::html(place, kind, 0);
            edit.focus();
            for c in "12".chars() {
                edit.input_key(crate::chat::InputKey::Char(c), &metrics);
            }
            edit
        };
        let (mut text, mut password, mut number) = (edit(0), edit(KIND_PASSWORD), edit(KIND_NUMERIC));
        let mut lines = MultiEdit::new(1, place, 12);
        lines.focused = true;
        lines.set_text("ab", &metrics);

        for (composition, wide) in [("", 0), ("\u{ac00}\u{ac01}", 24), ("", 0)] {
            set_composition(composition);
            let field = |list: &mut DrawList, focused| line.paint_field(list, 0, 0, 100, focused, crate::color::TEXT, &font);
            assert_eq!(shown(&mut |list| field(list, true)), (format!("a{composition}b"), Some(6 + wide)));
            assert_eq!(shown(&mut |list| field(list, false)), ("ab".into(), None));
            assert_eq!(line.text, "ab");
            for html in [false, true] {
                let paint = |edit: &mut EditBox| {
                    shown(&mut |list| if html { edit.paint_html(list, (0, 0), place, &metrics, &font) } else { edit.paint(list, (0, 0), &metrics, &font) }).0
                };
                assert_eq!(paint(&mut text), format!("12{composition}"));
                assert_eq!(paint(&mut password), "*".repeat(2 + composition.chars().count()));
                assert_eq!(paint(&mut number), "12");
            }
            assert_eq!(text.get_text().as_deref(), Some("12"));
            assert!(shown(&mut |list| lines.paint(list, (0, 0), &metrics, &font)).0.contains(composition));
            assert_eq!(lines.get_text().as_deref(), Some("ab"));
        }
    }

    #[test]
    fn a_double_click_selects_the_word_around_the_caret() {
        let text = chars("buy Adena, now");
        assert_eq!(word_at(&text, 6), (4, 9));
        assert_eq!(word_at(&text, 4), (4, 9));
        assert_eq!(word_at(&text, 9), (9, 10));
        assert_eq!(word_at(&text, 3), (0, 3));
        assert_eq!(word_at(&text, 14), (11, 14));
        assert_eq!(word_at(&chars("\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{43c}\u{438}\u{440}"), 2), (0, 6));
        assert_eq!(word_at(&[], 0), (0, 0));
    }

    #[test]
    fn a_paste_types_at_most_the_paste_limit_and_turns_line_breaks_into_spaces() {
        const { assert!(MAX_PASTE_CHARS >= 0x12c0, "the messenger line takes 4800 characters") };
        assert_eq!(pasted_chars(&"x".repeat(MAX_PASTE_CHARS * 3)).count(), MAX_PASTE_CHARS);
        assert_eq!(pasted_chars("a\r\nb\tc").collect::<String>(), "a b c");
        assert_eq!(pasted_chars("a\rb\nc\r\r\nd").collect::<String>(), "a b c  d");
    }

    #[test]
    fn a_copy_is_kept_until_the_host_takes_it() {
        copy("");
        assert_eq!(take_copied(), None);
        copy("Adena");
        assert_eq!(take_copied().as_deref(), Some("Adena"));
        assert_eq!(take_copied(), None);
    }
}
