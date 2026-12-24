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

const MARKER: char = '\u{1e}';

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Token {
    pub kind: u32,
    pub open: bool,
    pub attributes: Vec<(usize, String)>,
    pub text: String,
    pub colors: String,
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

fn collapse(text: &mut Vec<char>, markers: bool) {
    let mut index = 0;
    let (mut seen, mut pending) = (false, false);
    while index < text.len() {
        let c = text[index];
        if is_space(c) {
            text.remove(index);
            if seen && (!markers || index == 0 || text[index - 1] != MARKER) {
                pending = true;
            }
        } else {
            seen = true;
            if pending {
                text.insert(index, ' ');
                pending = false;
            }
            index += 1;
        }
    }
}

fn replace_range(text: &mut Vec<char>, start: usize, count: usize, with: &[char]) {
    if start > text.len() {
        return;
    }
    let end = start.saturating_add(count).min(text.len());
    text.splice(start..end, with.iter().copied());
}

fn erase(text: &mut Vec<char>, start: usize, count: usize) {
    replace_range(text, start, count, &[]);
}

/// Takes the font tags out of `text`. A coloured run also goes to `colors`, behind its colour between markers.
/// Interlude reads the tag as any other, so the quotes are optional and the attributes stand in any order.
fn split_fonts(text: &[char], colors: &mut Vec<char>) -> Vec<char> {
    let font = lookup_tag("FONT").unwrap_or_default();
    let mut display = Vec::with_capacity(text.len());
    let mut open: Vec<Option<String>> = Vec::new();
    let mut run_starts = false;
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
                open.push(tag.attribute(ATTR_FONT_COLOR).map(str::to_string));
            }
            run_starts = true;
            index = end;
            continue;
        }
        if let Some(Some(color)) = open.last() {
            if std::mem::take(&mut run_starts) {
                colors.push(MARKER);
                colors.extend(color.chars());
                colors.push(MARKER);
            }
            colors.push(text[index]);
        }
        display.push(text[index]);
        index += 1;
    }
    display
}

fn text_token(text: &[char], start: usize, resolve: &dyn Fn(crate::html::Marker, i32) -> Option<String>) -> (Token, usize) {
    let mut index = start;
    if at(text, index) == '<' {
        index += 1;
    }
    let begin = index;
    let mut has_font = false;
    while at(text, index) != '\0' {
        if at(text, index) == '<' {
            if starts_with(text, index, "</font") || starts_with(text, index, "<font") {
                has_font = true;
            } else {
                break;
            }
        }
        index += 1;
    }
    let _ = begin;
    let mut display: Vec<char> = text[start..index].to_vec();
    display = drop_unpaired_fonts(&display);
    has_font = has_font && find_tag(&display, 0, "<font").is_some();
    let mut colors: Vec<char> = Vec::new();
    if has_font {
        display = split_fonts(&display, &mut colors);
    }
    collapse(&mut display, false);
    collapse(&mut colors, true);
    let display = crate::html::expand_markers(&display.iter().collect::<String>(), resolve);
    let colors = crate::html::expand_markers(&colors.iter().collect::<String>(), resolve);
    (Token { kind: KIND_TEXT, open: true, text: display, colors, ..Token::default() }, index)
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
        assert!(!text[0].colors.is_empty());
    }

    #[test]
    fn a_font_is_read_like_any_other_tag() {
        let read = |html: &str| {
            let tokens = tokenize(html, &|_, _| None);
            let text = tokens.into_iter().find(|token| token.kind == KIND_TEXT).unwrap();
            (text.text, text.colors.replace(MARKER, "|"))
        };
        let is = |text: &str, colors: &str| (text.to_string(), colors.to_string());
        assert_eq!(read("<font name=\"hs9\" color=\"CD9000\">Adena</font>"), is("Adena", "|CD9000|Adena"));
        assert_eq!(read("<font color=\"CD9000\" name=\"hs9\">Adena</font>"), is("Adena", "|CD9000|Adena"));
        assert_eq!(read("<font color=LEVEL>Gold</font>"), is("Gold", "|LEVEL|Gold"));
        assert_eq!(read("<font name=\"hs12\">Plain</font> text"), is("Plain text", ""));
        assert_eq!(read("<font color=A>a<font color=B>b</font>c</font>d"), is("abcd", "|A|a|B|b|A|c"));
        assert_eq!(read("<font color=A></font>x<font </font>"), is("x", ""));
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
