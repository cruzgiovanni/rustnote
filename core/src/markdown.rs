use crate::buffer::Buffer;
use crate::lists::{self, Item, Marker};
use std::ops::Range;

const MAX_HEADING_INDENT: usize = 3;
const MAX_HEADING_LEVEL: usize = 6;
const HEADING_PROBE_CHARS: usize = MAX_HEADING_INDENT + MAX_HEADING_LEVEL + 1;
pub const LIST_PROBE_CHARS: usize = 64;
const BOLD_MARKER_LEN: usize = 2;
const ITALIC_MARKER_LEN: usize = 1;
const EMPHASIS_MARKERS: [u8; 2] = *b"*_";

pub const BOLD_MARKER: &str = "**";
pub const ITALIC_MARKER: &str = "_";

const LINK_PREFIXES: [&str; 3] = ["https://", "http://", "www."];
const LINK_TRAILING_PUNCTUATION: &[u8] = b".,;:!?)]}'\"";
const LINK_STOPS: &[u8] = b"<>\"";
const WEB_PREFIX: &str = "www.";
const DEFAULT_SCHEME: &str = "https://";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    H1,
    H2,
    H3,
    Bold,
    Italic,
    Marker,
    Bullet,
    Checkbox,
    Done,
    Command,
    Variable,
    Link,
}

impl Kind {
    pub fn marker_len(self) -> usize {
        match self {
            Self::Bold => BOLD_MARKER_LEN,
            Self::Italic => ITALIC_MARKER_LEN,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

impl Span {
    pub fn content<'a>(&self, text: &'a str) -> &'a str {
        let marker = self.kind.marker_len();
        &text[self.start + marker..self.end - marker]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmphasisEdit {
    pub replaced: Range<usize>,
    pub text: String,
    pub selection: Range<usize>,
}

pub fn toggle_emphasis(
    before: &str,
    selected: &str,
    after: &str,
    start: usize,
    marker: &str,
) -> EmphasisEdit {
    let width = marker.chars().count();
    let end = start + selected.chars().count();
    if before.ends_with(marker) && after.starts_with(marker) {
        return EmphasisEdit {
            replaced: start - width..end + width,
            text: selected.to_owned(),
            selection: start - width..end - width,
        };
    }
    let is_wrapped = selected.len() >= 2 * marker.len()
        && selected.starts_with(marker)
        && selected.ends_with(marker);
    if is_wrapped {
        return EmphasisEdit {
            replaced: start..end,
            text: selected[marker.len()..selected.len() - marker.len()].to_owned(),
            selection: start..end - 2 * width,
        };
    }
    EmphasisEdit {
        replaced: start..end,
        text: format!("{marker}{selected}{marker}"),
        selection: start + width..end + width,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub first_line: usize,
    pub first_column: usize,
    pub max_lines: usize,
    pub max_chars: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledLine {
    pub index: usize,
    pub column: usize,
    pub text: String,
    pub spans: Vec<Span>,
}

pub fn visible_lines(buffer: &Buffer, viewport: Viewport) -> Vec<StyledLine> {
    let mut lines = Vec::with_capacity(viewport.max_lines.min(buffer.len_lines()));
    let mut budget = viewport.max_chars;
    let mut column = viewport.first_column;
    let mut index = viewport.first_line;
    while lines.len() < viewport.max_lines && budget > 0 {
        let Some(line_chars) = buffer.line_len_chars(index) else {
            break;
        };
        let start = column.min(line_chars);
        let end = line_chars.min(start.saturating_add(budget));
        let Some(text) = buffer.line_text(index, start..end) else {
            break;
        };
        let is_whole_line = start == 0 && end == line_chars;
        let heading = if is_whole_line {
            heading_level(&text)
        } else {
            buffer
                .line_text(index, 0..HEADING_PROBE_CHARS)
                .and_then(|prefix| heading_level(&prefix))
        };
        let item = if is_whole_line {
            lists::parse(&text)
        } else {
            buffer
                .line_text(index, 0..LIST_PROBE_CHARS)
                .and_then(|prefix| lists::parse(&prefix))
        };
        let mut spans = Vec::new();
        style(&text, heading, item, start, &mut spans);
        lines.push(StyledLine {
            index,
            column: start,
            text,
            spans,
        });
        budget -= end - start;
        column = 0;
        index += 1;
    }
    lines
}

pub fn highlight_line(line: &str, out: &mut Vec<Span>) {
    style(line, heading_level(line), lists::parse(line), 0, out);
}

pub fn inline_spans(text: &str, out: &mut Vec<Span>) {
    style(text, None, None, 0, out);
}

pub fn link_at(line: &str, byte: usize) -> Option<String> {
    let mut spans = Vec::new();
    highlight_line(line, &mut spans);
    let span = spans
        .iter()
        .find(|span| span.kind == Kind::Link && span.start <= byte && byte < span.end)?;
    let link = &line[span.start..span.end];
    Some(match link.starts_with(WEB_PREFIX) {
        true => format!("{DEFAULT_SCHEME}{link}"),
        false => link.to_owned(),
    })
}

pub fn split_markers(spans: &[Span]) -> Vec<Span> {
    let mut split = Vec::with_capacity(spans.len());
    for span in spans {
        let marker = span.kind.marker_len();
        if marker == 0 {
            split.push(*span);
            continue;
        }
        let inner = span.start + marker..span.end - marker;
        split.extend([
            Span {
                start: span.start,
                end: inner.start,
                kind: Kind::Marker,
            },
            Span {
                start: inner.start,
                end: inner.end,
                kind: span.kind,
            },
            Span {
                start: inner.end,
                end: span.end,
                kind: Kind::Marker,
            },
        ]);
    }
    split
}

pub fn overlay(spans: &[Span], range: &Range<usize>, kind: Kind) -> Vec<Span> {
    let mut covered = Vec::with_capacity(spans.len() + 2);
    for span in spans {
        let start = range.start.clamp(span.start, span.end);
        let end = range.end.clamp(span.start, span.end);
        covered.extend(
            [
                (span.start, start, span.kind),
                (start, end, kind),
                (end, span.end, span.kind),
            ]
            .into_iter()
            .filter(|(start, end, _)| start < end)
            .map(|(start, end, kind)| Span { start, end, kind }),
        );
    }
    covered
}

pub fn heading_text(line: &str) -> Option<&str> {
    let level = heading_level(line)?;
    let indent = line.bytes().take_while(|&byte| byte == b' ').count();
    Some(line[indent + level..].trim_start_matches([' ', '\t']))
}

fn style(
    text: &str,
    heading: Option<usize>,
    item: Option<Item>,
    column: usize,
    out: &mut Vec<Span>,
) {
    out.clear();
    if text.is_empty() {
        return;
    }
    match (heading, item) {
        (Some(level), _) => out.push(Span {
            start: 0,
            end: text.len(),
            kind: heading_kind(level),
        }),
        (None, Some(item)) => style_item(text, item, column, out),
        (None, None) => highlight_inline(text.as_bytes(), out),
    }
}

fn style_item(text: &str, item: Item, column: usize, out: &mut Vec<Span>) {
    let shows_marker = column == 0 && text.len() >= item.content_byte();
    let content = if shows_marker {
        let marker = item.marker_bytes();
        push_text(out, 0, marker.start);
        let kind = match item.marker {
            Marker::Bullet => Kind::Bullet,
            Marker::Unchecked | Marker::Checked => Kind::Checkbox,
        };
        out.push(Span {
            start: marker.start,
            end: marker.end,
            kind,
        });
        marker.end
    } else {
        0
    };
    match item.marker {
        Marker::Checked if content < text.len() => out.push(Span {
            start: content,
            end: text.len(),
            kind: Kind::Done,
        }),
        Marker::Checked => {}
        Marker::Bullet | Marker::Unchecked => {
            let first = out.len();
            highlight_inline(&text.as_bytes()[content..], out);
            for span in &mut out[first..] {
                span.start += content;
                span.end += content;
            }
        }
    }
}

fn heading_kind(level: usize) -> Kind {
    match level {
        1 => Kind::H1,
        2 => Kind::H2,
        _ => Kind::H3,
    }
}

fn heading_level(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let indent = bytes
        .iter()
        .take(MAX_HEADING_INDENT)
        .take_while(|&&byte| byte == b' ')
        .count();
    let level = bytes[indent..]
        .iter()
        .take_while(|&&byte| byte == b'#')
        .count();
    let follows = bytes.get(indent + level).copied();
    let level_is_valid = (1..=MAX_HEADING_LEVEL).contains(&level);
    let ends_marker = matches!(follows, None | Some(b' ' | b'\t'));
    (level_is_valid && ends_marker).then_some(level)
}

fn highlight_inline(bytes: &[u8], out: &mut Vec<Span>) {
    let mut bold = EMPHASIS_MARKERS.map(|marker| Closers::new(bytes, marker, BOLD_MARKER_LEN));
    let mut italic = EMPHASIS_MARKERS.map(|marker| Closers::new(bytes, marker, ITALIC_MARKER_LEN));
    let mut cursor = 0;
    let mut text_start = 0;
    while cursor + 1 < bytes.len() {
        let found = link_end(bytes, cursor)
            .map(|end| (end, Kind::Link))
            .or_else(|| emphasis_end(bytes, cursor, &mut bold, Kind::Bold))
            .or_else(|| emphasis_end(bytes, cursor, &mut italic, Kind::Italic));
        match found {
            Some((end, kind)) => {
                push_text(out, text_start, cursor);
                out.push(Span {
                    start: cursor,
                    end,
                    kind,
                });
                cursor = end;
                text_start = end;
            }
            None => cursor += 1,
        }
    }
    push_text(out, text_start, bytes.len());
}

fn link_end(bytes: &[u8], at: usize) -> Option<usize> {
    let starts_word = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
    let prefix = LINK_PREFIXES
        .iter()
        .find(|prefix| bytes[at..].starts_with(prefix.as_bytes()))?;
    if !starts_word {
        return None;
    }
    let body_start = at + prefix.len();
    let mut end = body_start
        + bytes[body_start..]
            .iter()
            .take_while(|&&byte| !byte.is_ascii_whitespace() && !LINK_STOPS.contains(&byte))
            .count();
    while end > body_start && LINK_TRAILING_PUNCTUATION.contains(&bytes[end - 1]) {
        end -= 1;
    }
    (end > body_start).then_some(end)
}

fn push_text(out: &mut Vec<Span>, start: usize, end: usize) {
    if start < end {
        out.push(Span {
            start,
            end,
            kind: Kind::Text,
        });
    }
}

fn emphasis_end(
    bytes: &[u8],
    at: usize,
    closers: &mut [Closers<'_>],
    kind: Kind,
) -> Option<(usize, Kind)> {
    let closers = closers
        .iter_mut()
        .find(|closers| closers.marker == bytes[at])?;
    let width = kind.marker_len();
    if !opens(bytes, at, width) {
        return None;
    }
    let content_start = at + width;
    if bytes.get(content_start).is_none_or(|&byte| is_blank(byte)) {
        return None;
    }
    closers
        .first_from(content_start + 1)
        .map(|close| (close + width, kind))
}

fn opens(bytes: &[u8], at: usize, width: usize) -> bool {
    let marker = bytes[at];
    let run = bytes[at..]
        .iter()
        .take_while(|&&byte| byte == marker)
        .count();
    let after_marker = at > 0 && bytes[at - 1] == marker;
    let is_intraword_underscore = marker == b'_' && at > 0 && bytes[at - 1].is_ascii_alphanumeric();
    let has_width = match width {
        BOLD_MARKER_LEN => run >= BOLD_MARKER_LEN,
        _ => run == ITALIC_MARKER_LEN && !after_marker,
    };
    has_width && !is_intraword_underscore
}

fn closes(bytes: &[u8], at: usize, marker: u8, width: usize) -> bool {
    let Some(end) = at.checked_add(width).filter(|&end| end <= bytes.len()) else {
        return false;
    };
    let is_marker_run = bytes[at..end].iter().all(|&byte| byte == marker);
    let follows_text = at > 0 && !is_blank(bytes[at - 1]);
    let single_is_alone =
        width != ITALIC_MARKER_LEN || (bytes[at - 1] != marker && bytes.get(end) != Some(&marker));
    let next_is_word = bytes
        .get(end)
        .is_some_and(|byte| byte.is_ascii_alphanumeric());
    let is_intraword_underscore = marker == b'_' && width == ITALIC_MARKER_LEN && next_is_word;
    is_marker_run && follows_text && single_is_alone && !is_intraword_underscore
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

struct Closers<'a> {
    bytes: &'a [u8],
    marker: u8,
    width: usize,
    found: Option<usize>,
    scanned: usize,
}

impl<'a> Closers<'a> {
    fn new(bytes: &'a [u8], marker: u8, width: usize) -> Self {
        Self {
            bytes,
            marker,
            width,
            found: None,
            scanned: 0,
        }
    }

    fn first_from(&mut self, from: usize) -> Option<usize> {
        if let Some(found) = self.found.filter(|&found| found >= from) {
            return Some(found);
        }
        let start = from.max(self.scanned);
        let end = self.bytes.len();
        self.found = (start..end).find(|&at| closes(self.bytes, at, self.marker, self.width));
        self.scanned = self.found.map_or(end.max(start), |found| found + 1);
        self.found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::XorShift;
    use std::time::{Duration, Instant};

    fn spans(line: &str) -> Vec<Span> {
        let mut spans = Vec::new();
        highlight_line(line, &mut spans);
        spans
    }

    #[test]
    fn an_overlay_replaces_only_its_range() {
        let covered = overlay(&spans("uva **7,50**"), &(6..10), Kind::Variable);
        let pieces: Vec<(usize, usize, Kind)> = covered
            .iter()
            .map(|span| (span.start, span.end, span.kind))
            .collect();
        assert_eq!(
            pieces,
            [
                (0, 4, Kind::Text),
                (4, 6, Kind::Bold),
                (6, 10, Kind::Variable),
                (10, 12, Kind::Bold),
            ]
        );
    }

    fn whole(kind: Kind, len: usize) -> Vec<Span> {
        vec![Span {
            start: 0,
            end: len,
            kind,
        }]
    }

    fn viewport(
        first_line: usize,
        first_column: usize,
        max_lines: usize,
        max_chars: usize,
    ) -> Viewport {
        Viewport {
            first_line,
            first_column,
            max_lines,
            max_chars,
        }
    }

    fn reference_close(bytes: &[u8], at: usize, kind: Kind) -> Option<usize> {
        let marker = bytes[at];
        let width = kind.marker_len();
        if !EMPHASIS_MARKERS.contains(&marker) || !opens(bytes, at, width) {
            return None;
        }
        let content_start = at + width;
        bytes.get(content_start).filter(|&&byte| !is_blank(byte))?;
        (content_start + 1..bytes.len())
            .find(|&close| closes(bytes, close, marker, width))
            .map(|close| close + width)
    }

    fn reference_inline(bytes: &[u8]) -> Vec<Span> {
        let mut out = Vec::new();
        let mut cursor = 0;
        let mut text_start = 0;
        while cursor + 1 < bytes.len() {
            let found = link_end(bytes, cursor)
                .map(|end| (end, Kind::Link))
                .or_else(|| reference_close(bytes, cursor, Kind::Bold).map(|end| (end, Kind::Bold)))
                .or_else(|| {
                    reference_close(bytes, cursor, Kind::Italic).map(|end| (end, Kind::Italic))
                });
            match found {
                Some((end, kind)) => {
                    push_text(&mut out, text_start, cursor);
                    out.push(Span {
                        start: cursor,
                        end,
                        kind,
                    });
                    cursor = end;
                    text_start = cursor;
                }
                None => cursor += 1,
            }
        }
        push_text(&mut out, text_start, bytes.len());
        out
    }

    #[test]
    fn headings_by_level() {
        assert_eq!(spans("# Titulo"), whole(Kind::H1, 8));
        assert_eq!(spans("## Titulo"), whole(Kind::H2, 9));
        assert_eq!(spans("### Titulo"), whole(Kind::H3, 10));
        assert_eq!(spans("###### Titulo"), whole(Kind::H3, 13));
        assert_eq!(spans("#"), whole(Kind::H1, 1));
        assert_eq!(spans("  # indented"), whole(Kind::H1, 12));
    }

    #[test]
    fn non_headings() {
        assert_eq!(spans("#tag"), whole(Kind::Text, 4));
        assert_eq!(spans("####### seven"), whole(Kind::Text, 13));
        assert_eq!(spans("    # code block"), whole(Kind::Text, 16));
    }

    #[test]
    fn bold_in_the_middle_of_a_line() {
        assert_eq!(
            spans("um **negrito** aqui"),
            vec![
                Span {
                    start: 0,
                    end: 3,
                    kind: Kind::Text
                },
                Span {
                    start: 3,
                    end: 14,
                    kind: Kind::Bold
                },
                Span {
                    start: 14,
                    end: 19,
                    kind: Kind::Text
                },
            ]
        );
    }

    #[test]
    fn bold_with_double_underscore() {
        assert_eq!(
            spans("__forte__ ok")[0],
            Span {
                start: 0,
                end: 9,
                kind: Kind::Bold
            }
        );
    }

    #[test]
    fn italic_with_single_markers() {
        fn kinds(line: &str) -> Vec<(Kind, &str)> {
            spans(line)
                .iter()
                .map(|span| (span.kind, &line[span.start..span.end]))
                .collect()
        }
        assert_eq!(
            kinds("um *leve* e _fino_"),
            [
                (Kind::Text, "um "),
                (Kind::Italic, "*leve*"),
                (Kind::Text, " e "),
                (Kind::Italic, "_fino_"),
            ]
        );
        assert_eq!(kinds("**forte** *leve*")[0], (Kind::Bold, "**forte**"));
        assert_eq!(kinds("**forte** *leve*")[2], (Kind::Italic, "*leve*"));
        assert_eq!(kinds("2 * 3 * 4"), [(Kind::Text, "2 * 3 * 4")]);
        assert_eq!(kinds("snake_case_name"), [(Kind::Text, "snake_case_name")]);
        assert_eq!(kinds("* item"), [(Kind::Text, "* item")]);
    }

    #[test]
    fn span_content_strips_italic_markers() {
        let line = "a *b* c";
        let contents: Vec<&str> = spans(line).iter().map(|span| span.content(line)).collect();
        assert_eq!(contents, ["a ", "b", " c"]);
    }

    #[test]
    fn unclosed_or_padded_markers_stay_text() {
        assert_eq!(spans("**abc"), whole(Kind::Text, 5));
        assert_eq!(spans("** a**"), whole(Kind::Text, 6));
        assert_eq!(spans("**a **"), whole(Kind::Text, 6));
        assert_eq!(spans("foo__bar__baz"), whole(Kind::Text, 13));
        assert_eq!(spans("***"), whole(Kind::Text, 3));
    }

    #[test]
    fn list_items_mark_their_checkbox_and_keep_inline_styles() {
        let line = "  ☐ comprar **pão**";
        let kinds: Vec<(Kind, &str)> = spans(line)
            .iter()
            .map(|span| (span.kind, &line[span.start..span.end]))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::Text, "  "),
                (Kind::Checkbox, "☐"),
                (Kind::Text, " comprar "),
                (Kind::Bold, "**pão**"),
            ]
        );
    }

    #[test]
    fn bullets_have_their_own_span() {
        let line = "    ◦ pão";
        let kinds: Vec<(Kind, &str)> = spans(line)
            .iter()
            .map(|span| (span.kind, &line[span.start..span.end]))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::Text, "    "),
                (Kind::Bullet, "◦"),
                (Kind::Text, " pão"),
            ]
        );
    }

    #[test]
    fn checked_items_are_done() {
        let line = "☑ pão";
        let kinds: Vec<(Kind, &str)> = spans(line)
            .iter()
            .map(|span| (span.kind, &line[span.start..span.end]))
            .collect();
        assert_eq!(kinds, [(Kind::Checkbox, "☑"), (Kind::Done, " pão")]);
    }

    #[test]
    fn markers_split_from_emphasis() {
        let line = "a **b** *c*";
        let kinds: Vec<(Kind, &str)> = split_markers(&spans(line))
            .iter()
            .map(|span| (span.kind, &line[span.start..span.end]))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::Text, "a "),
                (Kind::Marker, "**"),
                (Kind::Bold, "b"),
                (Kind::Marker, "**"),
                (Kind::Text, " "),
                (Kind::Marker, "*"),
                (Kind::Italic, "c"),
                (Kind::Marker, "*"),
            ]
        );
    }

    #[test]
    fn links_are_found_and_keep_their_underscores() {
        let line = "veja https://exemplo.com/a_b_c. e www.rust-lang.org!";
        let links: Vec<&str> = spans(line)
            .iter()
            .filter(|span| span.kind == Kind::Link)
            .map(|span| &line[span.start..span.end])
            .collect();
        assert_eq!(links, ["https://exemplo.com/a_b_c", "www.rust-lang.org"]);
        assert_eq!(
            link_at(line, 40).as_deref(),
            Some("https://www.rust-lang.org")
        );
        assert_eq!(link_at(line, 0), None);
        assert!(
            spans("xhttps://nope.com")
                .iter()
                .all(|span| span.kind != Kind::Link)
        );
        assert!(
            spans("https:// solto")
                .iter()
                .all(|span| span.kind != Kind::Link)
        );
    }

    fn toggled(text: &str, selection: Range<usize>, marker: &str) -> (String, String) {
        let chars: Vec<char> = text.chars().collect();
        let slice = |range: Range<usize>| -> String { chars[range].iter().collect() };
        let width = marker.chars().count();
        let edit = toggle_emphasis(
            &slice(selection.start.saturating_sub(width)..selection.start),
            &slice(selection.clone()),
            &slice(selection.end..(selection.end + width).min(chars.len())),
            selection.start,
            marker,
        );
        let result = format!(
            "{}{}{}",
            slice(0..edit.replaced.start),
            edit.text,
            slice(edit.replaced.end..chars.len())
        );
        let selected: String = result
            .chars()
            .skip(edit.selection.start)
            .take(edit.selection.len())
            .collect();
        (result, selected)
    }

    #[test]
    fn toggling_emphasis_wraps_the_selection() {
        assert_eq!(
            toggled("um pão quente", 3..6, BOLD_MARKER),
            ("um **pão** quente".to_owned(), "pão".to_owned())
        );
        assert_eq!(
            toggled("um pão", 3..6, ITALIC_MARKER),
            ("um _pão_".to_owned(), "pão".to_owned())
        );
        assert_eq!(
            toggled("ab", 1..1, BOLD_MARKER),
            ("a****b".to_owned(), String::new())
        );
    }

    #[test]
    fn toggling_emphasis_twice_unwraps() {
        assert_eq!(
            toggled("um **pão** quente", 5..8, BOLD_MARKER),
            ("um pão quente".to_owned(), "pão".to_owned())
        );
        assert_eq!(
            toggled("um **pão** quente", 3..10, BOLD_MARKER),
            ("um pão quente".to_owned(), "pão".to_owned())
        );
    }

    #[test]
    fn heading_text_drops_the_markers() {
        assert_eq!(heading_text("## Title"), Some("Title"));
        assert_eq!(heading_text("  #\tTabbed"), Some("Tabbed"));
        assert_eq!(heading_text("#"), Some(""));
        assert_eq!(heading_text("#tag"), None);
        assert_eq!(heading_text("plain"), None);
    }

    #[test]
    fn span_content_strips_bold_markers() {
        let line = "a **b** c";
        let contents: Vec<&str> = spans(line).iter().map(|span| span.content(line)).collect();
        assert_eq!(contents, ["a ", "b", " c"]);
    }

    #[test]
    fn inline_spans_ignore_heading_syntax() {
        let mut out = Vec::new();
        inline_spans("# not a heading **here**", &mut out);
        assert_eq!(
            out.iter().map(|span| span.kind).collect::<Vec<_>>(),
            [Kind::Text, Kind::Bold]
        );
    }

    #[test]
    fn empty_line_has_no_spans() {
        assert!(spans("").is_empty());
    }

    #[test]
    fn spans_tile_the_line_on_char_boundaries() {
        let lines = [
            "ação **é** isso",
            "**a** **b** **c**",
            "texto sem nada",
            "**ç**ã**o**",
            "***a***",
            "a ** b ** c",
            "日本語 **太字** です",
            "## título com **negrito**",
        ];
        for line in lines {
            let mut expected_start = 0;
            for span in spans(line) {
                assert_eq!(span.start, expected_start, "gap in {line:?}");
                assert!(span.end > span.start, "empty span in {line:?}");
                assert!(line.is_char_boundary(span.start), "{line:?}");
                assert!(line.is_char_boundary(span.end), "{line:?}");
                expected_start = span.end;
            }
            assert_eq!(expected_start, line.len(), "uncovered tail in {line:?}");
        }
    }

    #[test]
    fn inline_matches_the_naive_reference_on_random_lines() {
        let alphabet = ["*", "_", " ", "\t", "a", "Z", "9", "ç", "日", "#"];
        let mut rng = XorShift::new(42);
        for _ in 0..20_000 {
            let length = rng.below(40);
            let line: String = (0..length).map(|_| *rng.pick(&alphabet)).collect();
            let mut fast = Vec::new();
            highlight_inline(line.as_bytes(), &mut fast);
            assert_eq!(fast, reference_inline(line.as_bytes()), "{line:?}");
        }
    }

    #[test]
    fn unclosed_markers_stay_linear() {
        for unit in ["**a ", "*a ", "_a "] {
            let line = unit.repeat(200_000);
            let started = Instant::now();
            assert_eq!(spans(&line), whole(Kind::Text, line.len()));
            assert!(started.elapsed() < Duration::from_secs(10));
        }
    }

    #[test]
    fn viewport_caps_lines_and_chars() {
        let buffer = Buffer::from_text("# um\ndois\n## tres\nquatro\n");
        let lines = visible_lines(&buffer, viewport(1, 0, 2, 100));
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0].index, lines[0].text.as_str()), (1, "dois"));
        assert_eq!(lines[1].spans, whole(Kind::H2, 7));

        let capped = visible_lines(&buffer, viewport(0, 0, 10, 6));
        let texts: Vec<&str> = capped.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["# um", "do"]);

        assert!(visible_lines(&buffer, viewport(99, 0, 10, 100)).is_empty());
        assert!(visible_lines(&buffer, viewport(0, 0, 10, 0)).is_empty());
    }

    #[test]
    fn viewport_can_start_inside_a_long_line() {
        let buffer = Buffer::from_text("## heading that keeps going\nnext");
        let lines = visible_lines(&buffer, viewport(0, 11, 2, 9));
        assert_eq!(lines[0].column, 11);
        assert_eq!(lines[0].text, "that keep");
        assert_eq!(lines[0].spans, whole(Kind::H2, 9));
        assert_eq!(lines.len(), 1);

        let past_end = visible_lines(&buffer, viewport(1, 50, 1, 10));
        assert_eq!((past_end[0].column, past_end[0].text.as_str()), (4, ""));
    }

    #[test]
    fn repainting_a_giant_line_costs_only_the_window() {
        let buffer = Buffer::from_text(&"plain text without breaks ".repeat(400_000));
        let quickest = (0..5)
            .map(|_| {
                let started = Instant::now();
                let lines = visible_lines(&buffer, viewport(0, 5_000_000, 80, 16_000));
                assert_eq!(lines[0].text.chars().count(), 16_000);
                started.elapsed()
            })
            .min();
        assert!(quickest < Some(Duration::from_millis(200)));
    }
}
