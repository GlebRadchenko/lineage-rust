use crate::color::Argb;
use crate::html_tags::TAGS;

pub const KIND_TEXT: u32 = 1;
pub const KIND_UNKNOWN: u32 = 2;
pub const KIND_COMMENT: u32 = 3;
pub const KIND_EXTEND: u32 = 4;
pub const KIND_IMG: u32 = 5;
pub const KIND_A: u32 = 14;
pub const KIND_BR: u32 = 15;
pub const KIND_CENTER: u32 = 18;
pub const KIND_B: u32 = 20;
pub const KIND_TABLE: u32 = 40;
pub const KIND_TR: u32 = 41;
pub const KIND_TD: u32 = 42;
pub const KIND_HTML: u32 = 43;
pub const ATTR_HTML_TEXTANI: usize = 5;
pub const KIND_BODY: u32 = 44;
pub const KIND_TITLE: u32 = 46;
const ATTR_FONT_COLOR: usize = 1;
pub const KIND_BUTTON: u32 = 49;
pub const KIND_MULTIEDIT: u32 = 50;
pub const KIND_EDIT: u32 = 51;
pub const KIND_COMBOBOX: u32 = 52;
pub const KIND_BR1: u32 = 53;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Token {
    pub kind: u32,
    pub open: bool,
    pub attributes: Vec<(usize, String)>,
    pub text: String,
    /// Coloured runs of `text`: first and last character and the colour.
    pub segments: Vec<(usize, usize, Argb)>,
}

impl Token {
    pub fn attribute(&self, id: usize) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| *key == id).map(|(_, value)| value.as_str())
    }
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn at(text: &[char], index: usize) -> char {
    text.get(index).copied().unwrap_or('\0')
}

fn skip_space(text: &[char], mut index: usize) -> usize {
    while is_space(at(text, index)) {
        index += 1;
    }
    index
}

fn name_end(text: &[char], mut index: usize) -> usize {
    while !matches!(at(text, index), '\0' | ' ' | '\t' | '\r' | '\n' | '=' | '>' | '<') {
        index += 1;
    }
    index
}

fn token_end(text: &[char], mut index: usize) -> usize {
    while !matches!(at(text, index), '\0' | ' ' | '\t' | '\r' | '\n' | '>' | '<') {
        index += 1;
    }
    index
}

fn is_alphanumeric(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

fn upper(c: char) -> char {
    c.to_uppercase().next().unwrap_or(c)
}

fn starts_with(text: &[char], index: usize, needle: &str) -> bool {
    needle.chars().enumerate().all(|(offset, c)| at(text, index + offset) == c)
}

fn lookup_tag(name: &str) -> Option<usize> {
    TAGS.binary_search_by(|tag| tag.name.cmp(name)).ok()
}

fn lookup_attribute(tag: usize, name: &str) -> Option<usize> {
    TAGS[tag].attributes.binary_search_by(|attribute| (*attribute).cmp(name)).ok().map(|index| index + 1)
}

const UNKNOWN_TAG: i32 = -10;
const NOT_A_TAG: i32 = -100;

fn tag_name(text: &[char], start: usize, token: &mut Token) -> (i32, usize) {
    let mut index = start;
    if at(text, index) == '!' {
        if at(text, index + 1) == '-' {
            index += 2;
            if at(text, index) == '-' {
                index += 1;
            }
            return (-1, index);
        }
        index = skip_space(text, index + 1);
    }
    if at(text, index) == '/' {
        token.open = false;
        index = skip_space(text, index + 1);
    } else {
        token.open = true;
    }
    if starts_with(text, index, "font") {
        return (NOT_A_TAG, index);
    }
    if !is_alphanumeric(at(text, index)) {
        return (NOT_A_TAG, index);
    }
    let end = token_end(text, index);
    if end == index {
        return (NOT_A_TAG, index);
    }
    let name: String = text[index..end].iter().map(|c| upper(*c)).collect();
    match lookup_tag(&name) {
        Some(tag) => (tag as i32, end),
        None => (UNKNOWN_TAG, end),
    }
}

fn skip_to_close(text: &[char], start: usize) -> usize {
    let mut index = start + 1;
    loop {
        match at(text, index) {
            '\0' | '<' => return index,
            '>' => return index + 1,
            _ => index += 1,
        }
    }
}

fn parse_attributes(text: &[char], mut index: usize, tag: usize, token: &mut Token) -> usize {
    loop {
        if at(text, index) == '\0' {
            return index;
        }
        index = skip_space(text, index);
        match at(text, index) {
            '<' => return index,
            '>' => return index + 1,
            _ => {}
        }
        let mut name = String::new();
        if !matches!(at(text, index), '=' | '"') {
            let end = name_end(text, index);
            if end != index {
                name = text[index..end].iter().map(|c| upper(*c)).collect();
                index = skip_space(text, end);
            }
        }
        let mut value = String::new();
        let mut quoted = false;
        if at(text, index) == '=' || at(text, index) == '"' {
            if at(text, index) == '=' {
                index = skip_space(text, index + 1);
            }
            let end;
            if at(text, index) == '"' {
                index += 1;
                quoted = true;
                let mut scan = index;
                while !matches!(at(text, scan), '\0' | '"') {
                    scan += 1;
                }
                end = scan;
            } else {
                end = token_end(text, index);
            }
            value = text[index..end].iter().collect();
            index = end;
            if quoted && at(text, index) == '"' {
                index += 1;
            }
            index = skip_space(text, index);
        }
        if !name.is_empty() && let Some(id) = lookup_attribute(tag, &name) {
            token.attributes.push((id, value));
        }
    }
}

fn skip_extend(text: &[char], start: usize, tag: usize) -> usize {
    let mut index = start + 1;
    loop {
        match at(text, index) {
            '\0' => return index,
            '<' => {
                index = skip_space(text, index + 1);
                let mut probe = Token::default();
                let (kind, end) = tag_name(text, index, &mut probe);
                if !probe.open && kind == tag as i32 {
                    let mut scan = end;
                    while !matches!(at(text, scan), '\0' | '>') {
                        scan += 1;
                    }
                    return scan + 1;
                }
            }
            _ => index += 1,
        }
    }
}

/// A character and the colour of the font tag around it.
type Colored = (char, Option<Argb>);

fn collapse(text: &mut Vec<Colored>) {
    let mut index = 0;
    let (mut seen, mut pending) = (false, false);
    while index < text.len() {
        let (c, color) = text[index];
        if is_space(c) {
            text.remove(index);
            pending |= seen;
        } else {
            seen = true;
            if pending {
                text.insert(index, (' ', color));
                pending = false;
            }
            index += 1;
        }
    }
}

/// Takes the font tags out of `text` and gives their colour to the characters inside.
/// Interlude reads the tag as any other, so the quotes are optional and the attributes stand in any order.
fn split_fonts(text: &[char]) -> Vec<Colored> {
    let font = lookup_tag("FONT").unwrap_or_default();
    let mut display = Vec::with_capacity(text.len());
    let mut open: Vec<Option<Argb>> = Vec::new();
    let mut index = 0;
    while index < text.len() {
        let close = tag_at(text, index, "</font");
        if close || tag_at(text, index, "<font") {
            let end = tag_end(text, index);
            if close {
                open.pop();
            } else {
                let mut tag = Token::default();
                let attributes = text.get(index + "<font".len()..end - 1).unwrap_or_default();
                parse_attributes(attributes, 0, font, &mut tag);
                open.push(tag.attribute(ATTR_FONT_COLOR).map(crate::html::font_color));
            }
            index = end;
            continue;
        }
        display.push((text[index], open.last().copied().flatten()));
        index += 1;
    }
    display
}

fn text_token(text: &[char], start: usize, resolve: &dyn Fn(crate::html::Marker, i32) -> Option<String>) -> (Token, usize) {
    let mut index = start;
    if at(text, index) == '<' {
        index += 1;
    }
    while at(text, index) != '\0' {
        if at(text, index) == '<' && !starts_with(text, index, "</font") && !starts_with(text, index, "<font") {
            break;
        }
        index += 1;
    }
    let mut painted = split_fonts(&drop_unpaired_fonts(&text[start..index]));
    collapse(&mut painted);
    let mut token = Token { kind: KIND_TEXT, open: true, ..Token::default() };
    let mut length = 0;
    for run in painted.chunk_by(|a, b| a.1 == b.1) {
        let expanded = crate::html::expand_markers(&run.iter().map(|(c, _)| c).collect::<String>(), resolve);
        let end = length + expanded.chars().count();
        if let Some((_, Some(color))) = run.first()
            && end > length
        {
            token.segments.push((length, end - 1, *color));
        }
        token.text.push_str(&expanded);
        length = end;
    }
    (token, index)
}

fn tag_at(text: &[char], at: usize, tag: &str) -> bool {
    text.get(at..at + tag.len()).is_some_and(|found| found.iter().zip(tag.chars()).all(|(a, b)| a.eq_ignore_ascii_case(&b)))
}

fn find_tag(text: &[char], from: usize, tag: &str) -> Option<usize> {
    (from..text.len()).find(|&at| tag_at(text, at, tag))
}

fn tag_end(text: &[char], from: usize) -> usize {
    text[from..].iter().position(|c| *c == '>').map_or(text.len(), |at| from + at + 1)
}

fn drop_unpaired_fonts(text: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    let mut index = 0;
    let mut open = 0usize;
    while index < text.len() {
        if tag_at(text, index, "</font") {
            let end = tag_end(text, index);
            if open > 0 {
                open -= 1;
                out.extend_from_slice(&text[index..end]);
            }
            index = end;
        } else if tag_at(text, index, "<font") {
            let end = tag_end(text, index);
            if find_tag(text, end, "</font").is_some() {
                open += 1;
                out.extend_from_slice(&text[index..end]);
            }
            index = end;
        } else {
            out.push(text[index]);
            index += 1;
        }
    }
    out
}

pub fn tokenize(html: &str, resolve: &dyn Fn(crate::html::Marker, i32) -> Option<String>) -> Vec<Token> {
    let text: Vec<char> = html.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < text.len() {
        let start = index;
        let mut token = Token::default();
        if at(&text, index) == '<' {
            let after = skip_space(&text, index + 1);
            let (kind, end) = tag_name(&text, after, &mut token);
            if kind <= NOT_A_TAG {
                let (parsed, next) = text_token(&text, start, resolve);
                token = parsed;
                index = next;
            } else if kind < 0 {
                token.kind = if kind == -1 { KIND_COMMENT } else { KIND_UNKNOWN };
                index = skip_to_close(&text, start);
            } else {
                let tag = kind as usize;
                token.kind = TAGS[tag].kind;
                index = if token.kind > KIND_EXTEND {
                    parse_attributes(&text, end, tag, &mut token)
                } else if token.kind == KIND_EXTEND {
                    skip_extend(&text, start, tag)
                } else {
                    skip_to_close(&text, start)
                };
                if token.kind == KIND_BUTTON
                    && let Some(id) = lookup_attribute(tag, "VALUE")
                {
                    for (_, value) in token.attributes.iter_mut().filter(|(attribute, _)| *attribute == id) {
                        *value = crate::html::expand_markers(value, resolve);
                    }
                }
            }
            if index == start {
                let (parsed, next) = text_token(&text, start, resolve);
                token = parsed;
                index = next;
            }
        } else {
            let (parsed, next) = text_token(&text, start, resolve);
            token = parsed;
            index = next;
        }
        if token.kind == KIND_TEXT && token.text.is_empty() {
            continue;
        }
        tokens.push(token);
    }
    tokens
}

pub fn text_token2_end(text: &[char], start: usize) -> usize {
    let mut index = start + 1;
    let mut current = at(text, index);
    while current != '\0' && current != '<' {
        index += 1;
        if current == '>' {
            break;
        }
        current = at(text, index);
    }
    index
}

pub fn analyzer_on_paint() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AnalyzerState {
    pub failed: bool,
}

impl AnalyzerState {
    pub fn skip_space(&mut self) {
        self.failed = false;
    }

    pub fn next_token(&mut self) -> Option<Token> {
        self.failed = false;
        Some(Token::default())
    }
}

#[cfg(test)]
mod analyzer_tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn nhtmlanalyzer_10044950_scans_to_the_next_open_angle_or_just_past_a_close_angle() {
        let text = chars("ab<c>d");
        assert_eq!(text_token2_end(&text, 0), 2);
        let text = chars("ab>cd");
        assert_eq!(text_token2_end(&text, 0), 3);
        let text = chars("abc");
        assert_eq!(text_token2_end(&text, 0), 3);
        let text = chars("<x");
        assert_eq!(text_token2_end(&text, 0), 2);
    }

    #[test]
    fn nhtmlanalyzer_10037e60_10043b60_10046930_paint_nothing_clear_the_flag_and_make_a_blank_token() {
        assert!(analyzer_on_paint());
        let mut state = AnalyzerState { failed: true };
        state.skip_space();
        assert!(!state.failed);
        state.failed = true;
        assert_eq!(state.next_token(), Some(Token::default()));
        assert!(!state.failed);
    }
}

#[cfg(test)]
mod unpaired_font_tests {
    use super::*;

    #[test]
    fn a_font_wrapped_around_a_link_leaves_no_literal_tag() {
        let tokens = tokenize("<td><font color=\"LEVEL\"><a action=\"bypass -h admin_x\">kelf07</a></font></td>", &|_, _| None);
        let texts: Vec<&str> = tokens.iter().filter(|token| token.kind == KIND_TEXT).map(|token| token.text.as_str()).collect();
        assert!(texts.iter().all(|text| !text.to_lowercase().contains("font")), "{texts:?}");
        assert!(texts.contains(&"kelf07"), "{texts:?}");
    }

    #[test]
    fn a_font_around_plain_text_still_colours_it() {
        let tokens = tokenize("<font color=\"LEVEL\">746</font>", &|_, _| None);
        let text: Vec<_> = tokens.iter().filter(|token| token.kind == KIND_TEXT).collect();
        assert_eq!(text.len(), 1);
        assert_eq!(text[0].text, "746");
        assert_eq!(text[0].segments, [(0, 2, crate::html::LEVEL_COLOR)]);
    }

    #[test]
    fn a_font_is_read_like_any_other_tag() {
        let read = |html: &str| {
            let tokens = tokenize(html, &|_, _| None);
            let text = tokens.into_iter().find(|token| token.kind == KIND_TEXT).unwrap();
            (text.text, text.segments)
        };
        let is = |text: &str, segments: &[(usize, usize, &str)]| {
            (text.to_string(), segments.iter().map(|(from, to, color)| (*from, *to, crate::html::font_color(color))).collect())
        };
        assert_eq!(read("<font name=\"hs9\" color=\"CD9000\">Adena</font>"), is("Adena", &[(0, 4, "CD9000")]));
        assert_eq!(read("<font color=\"CD9000\" name=\"hs9\">Adena</font>"), is("Adena", &[(0, 4, "CD9000")]));
        assert_eq!(read("<font color=LEVEL>Gold</font>"), is("Gold", &[(0, 3, "LEVEL")]));
        assert_eq!(read("<font name=\"hs12\">Plain</font> text"), is("Plain text", &[]));
        assert_eq!(read("<font color=A>a<font color=B>b</font>c</font>d"), is("abcd", &[(0, 0, "A"), (1, 1, "B"), (2, 2, "A")]));
        assert_eq!(read("<font color=A></font>x<font </font>"), is("x", &[]));
    }

    #[test]
    fn a_coloured_word_that_the_text_repeats_is_coloured_where_the_tag_stands() {
        let resolve = |_, _| Some("Adena".to_string());
        let tokens = tokenize("  Adena,  1 a <font color=LEVEL> &$469;\n</font> a <font color=LEVEL>a</font>", &resolve);
        assert_eq!(tokens[0].text, "Adena, 1 a Adena a a");
        assert_eq!(tokens[0].segments, [(10, 15, crate::html::LEVEL_COLOR), (18, 19, crate::html::LEVEL_COLOR)]);
    }
}

#[cfg(test)]
mod button_value_tests {
    use super::*;

    #[test]
    fn the_value_of_a_dialogs_button_expands_string_markers_and_its_action_does_not() {
        let resolve = |marker: crate::html::Marker, id: i32| match (marker, id) {
            (crate::html::Marker::SysString, 141) => Some("Cancel".to_string()),
            _ => None,
        };
        let tokens = tokenize("<td><button value=&$141; action=\"bypass &$141;\" width=67 height=19></td>", &resolve);
        let button = tokens.iter().find(|token| token.kind == KIND_BUTTON).unwrap();
        assert_eq!((button.attribute(5), button.attribute(1)), (Some("Cancel"), Some("bypass &$141;")));
    }
}
