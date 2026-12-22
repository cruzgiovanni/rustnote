use ropey::{Rope, RopeBuilder, RopeSlice};
use std::fmt;
use std::io;
use std::ops::Range;

const MIN_EDITS_BEFORE_COMPACTION: usize = 4_096;
const BYTES_PER_EDIT_BEFORE_COMPACTION: usize = 1_024;

#[derive(Default, Clone)]
pub struct Buffer {
    rope: Rope,
    edits_since_compaction: usize,
}

impl Buffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_text(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
            edits_since_compaction: 0,
        }
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn len_lines(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        let idx = char_idx.min(self.rope.len_chars());
        self.rope.insert(idx, text);
        self.edits_since_compaction += 1;
    }

    pub fn remove(&mut self, range: Range<usize>) {
        let len = self.rope.len_chars();
        let start = range.start.min(len);
        let end = range.end.min(len);
        if start < end {
            self.rope.remove(start..end);
            self.edits_since_compaction += 1;
        }
    }

    pub fn line_len_chars(&self, line: usize) -> Option<usize> {
        self.content_range(line).map(|content| content.len())
    }

    pub fn line_text(&self, line: usize, columns: Range<usize>) -> Option<String> {
        let content = self.content_range(line)?;
        let start = content.start + columns.start.min(content.len());
        let end = content.start + columns.end.min(content.len());
        Some(String::from(self.rope.slice(start..end.max(start))))
    }

    pub fn line_string(&self, line: usize) -> Option<String> {
        self.line_text(line, 0..usize::MAX)
    }

    pub fn line_to_char(&self, line: usize) -> usize {
        self.rope.line_to_char(line.min(self.rope.len_lines()))
    }

    pub fn char_to_line(&self, char_idx: usize) -> usize {
        self.rope.char_to_line(char_idx.min(self.rope.len_chars()))
    }

    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.rope.chunks().flat_map(str::chars)
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        let len = self.rope.len_chars();
        let start = range.start.min(len);
        let end = range.end.min(len).max(start);
        String::from(self.rope.slice(start..end))
    }

    pub fn len_utf16(&self) -> usize {
        self.rope.len_utf16_cu()
    }

    pub fn char_to_utf16(&self, char_idx: usize) -> usize {
        self.rope
            .char_to_utf16_cu(char_idx.min(self.rope.len_chars()))
    }

    pub fn utf16_to_char(&self, utf16_idx: usize) -> usize {
        self.rope
            .utf16_cu_to_char(utf16_idx.min(self.rope.len_utf16_cu()))
    }

    pub fn write_to<W: io::Write>(&self, writer: W) -> io::Result<()> {
        self.rope.write_to(writer)
    }

    pub fn needs_compaction(&self) -> bool {
        let threshold = (self.rope.len_bytes() / BYTES_PER_EDIT_BEFORE_COMPACTION)
            .max(MIN_EDITS_BEFORE_COMPACTION);
        self.edits_since_compaction >= threshold
    }

    pub fn compact(&mut self) {
        let mut builder = RopeBuilder::new();
        self.rope.chunks().for_each(|chunk| builder.append(chunk));
        self.rope = builder.finish();
        self.edits_since_compaction = 0;
    }

    fn content_range(&self, line: usize) -> Option<Range<usize>> {
        let slice = self.rope.get_line(line)?;
        let start = self.rope.line_to_char(line);
        Some(start..start + slice.len_chars() - line_break_len(slice))
    }
}

fn line_break_len(line: RopeSlice<'_>) -> usize {
    let chars = line.len_chars();
    let last = chars.checked_sub(1).and_then(|at| line.get_char(at));
    let before_last = chars.checked_sub(2).and_then(|at| line.get_char(at));
    match (before_last, last) {
        (Some('\r'), Some('\n')) => 2,
        (_, Some('\n')) => 1,
        _ => 0,
    }
}

impl fmt::Display for Buffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.rope.chunks().try_for_each(|chunk| f.write_str(chunk))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::XorShift;

    fn model_lines(text: &str) -> Vec<String> {
        let pieces: Vec<&str> = text.split('\n').collect();
        let last = pieces.len() - 1;
        pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| {
                let content = if index == last {
                    piece
                } else {
                    piece.strip_suffix('\r').unwrap_or(piece)
                };
                content.to_owned()
            })
            .collect()
    }

    fn char_to_byte(text: &str, char_idx: usize) -> usize {
        text.char_indices()
            .nth(char_idx)
            .map_or(text.len(), |(byte, _)| byte)
    }

    #[test]
    fn inserts_and_removes_in_the_middle() {
        let mut buffer = Buffer::from_text("ola mundo");
        buffer.insert(3, ",");
        assert_eq!(buffer.to_string(), "ola, mundo");
        buffer.remove(3..4);
        assert_eq!(buffer.to_string(), "ola mundo");
    }

    #[test]
    fn positions_are_chars_not_bytes() {
        let mut buffer = Buffer::from_text("açao");
        buffer.insert(2, "-");
        assert_eq!(buffer.to_string(), "aç-ao");
        assert_eq!(buffer.len_chars(), 5);
        assert_eq!(buffer.len_bytes(), 6);
    }

    #[test]
    fn out_of_range_indices_are_clamped() {
        let mut buffer = Buffer::from_text("abc");
        buffer.insert(999, "d");
        buffer.remove(2..999);
        assert_eq!(buffer.to_string(), "ab");
        let (start, end) = (5, 1);
        buffer.remove(start..end);
        assert_eq!(buffer.to_string(), "ab");
        assert_eq!(buffer.line_string(7), None);
        assert_eq!(buffer.line_to_char(99), buffer.len_chars());
        assert_eq!(buffer.char_to_line(99), 0);
    }

    #[test]
    fn lines_come_without_their_trailing_break() {
        let buffer = Buffer::from_text("um\r\ndois\ntres\n");
        assert_eq!(buffer.len_lines(), 4);
        assert_eq!(buffer.line_string(0).as_deref(), Some("um"));
        assert_eq!(buffer.line_string(1).as_deref(), Some("dois"));
        assert_eq!(buffer.line_string(2).as_deref(), Some("tres"));
        assert_eq!(buffer.line_string(3).as_deref(), Some(""));
        assert_eq!(buffer.line_len_chars(0), Some(2));
        assert_eq!(buffer.char_to_line(buffer.line_to_char(2)), 2);
    }

    #[test]
    fn only_newline_breaks_lines() {
        let line = "a\rb\u{2028}c\u{000C}d\u{0085}e";
        let buffer = Buffer::from_text(&format!("{line}\nnext"));
        assert_eq!(buffer.len_lines(), 2);
        assert_eq!(buffer.line_string(0).as_deref(), Some(line));
        assert_eq!(buffer.line_string(1).as_deref(), Some("next"));
    }

    #[test]
    fn line_text_returns_only_the_requested_columns() {
        let buffer = Buffer::from_text("ação completa\nfim");
        assert_eq!(buffer.line_text(0, 2..6).as_deref(), Some("ão c"));
        assert_eq!(buffer.line_text(0, 10..99).as_deref(), Some("eta"));
        assert_eq!(buffer.line_text(0, 50..60).as_deref(), Some(""));
        assert_eq!(buffer.line_text(1, 0..usize::MAX).as_deref(), Some("fim"));
        let (start, end) = (4, 2);
        assert_eq!(buffer.line_text(0, start..end).as_deref(), Some(""));
    }

    #[test]
    fn slice_returns_any_char_range_across_lines() {
        let buffer = Buffer::from_text("ação\nfim");
        assert_eq!(buffer.slice(2..6), "ão\nf");
        assert_eq!(buffer.slice(6..99), "im");
        let (start, end) = (5, 1);
        assert_eq!(buffer.slice(start..end), "");
    }

    #[test]
    fn utf16_offsets_round_trip_through_chars() {
        let buffer = Buffer::from_text("a😀ç\n日");
        assert_eq!(buffer.len_utf16(), 6);
        assert_eq!(buffer.char_to_utf16(2), 3);
        assert_eq!(buffer.utf16_to_char(3), 2);
        assert_eq!(buffer.char_to_utf16(99), 6);
        assert_eq!(buffer.utf16_to_char(99), 5);
        for char_idx in 0..=buffer.len_chars() {
            assert_eq!(
                buffer.utf16_to_char(buffer.char_to_utf16(char_idx)),
                char_idx
            );
        }
    }

    #[test]
    fn empty_insert_is_not_an_edit() {
        let mut buffer = Buffer::from_text("abc");
        buffer.insert(1, "");
        assert_eq!(buffer.edits_since_compaction, 0);
    }

    #[test]
    fn compaction_preserves_text_and_resets_the_edit_count() {
        let mut buffer = Buffer::from_text(&"linha\n".repeat(2_000));
        let mut rng = XorShift::new(7);
        for _ in 0..MIN_EDITS_BEFORE_COMPACTION {
            let at = rng.below(buffer.len_chars());
            buffer.insert(at, "x");
        }
        assert!(buffer.needs_compaction());
        let before = buffer.to_string();
        buffer.compact();
        assert_eq!(buffer.to_string(), before);
        assert!(!buffer.needs_compaction());
    }

    #[test]
    fn random_edits_match_a_plain_string_model() {
        let pieces = ["a", "ç", "日本", "😀", "\n", "\r\n", " ", "**", "# "];
        let mut rng = XorShift::new(0xC0FFEE);
        let mut buffer = Buffer::new();
        let mut model = String::new();
        for step in 0..3_000 {
            let len = model.chars().count();
            if rng.below(3) == 0 && len > 0 {
                let start = rng.below(len);
                let end = (start + 1 + rng.below(5)).min(len);
                buffer.remove(start..end);
                model.replace_range(char_to_byte(&model, start)..char_to_byte(&model, end), "");
            } else {
                let at = rng.below(len + 1);
                let piece = *rng.pick(&pieces);
                buffer.insert(at, piece);
                model.insert_str(char_to_byte(&model, at), piece);
            }
            if step % 250 == 0 {
                buffer.compact();
            }
            assert_eq!(buffer.len_chars(), model.chars().count());
        }
        assert_eq!(buffer.to_string(), model);
        assert!(buffer.chars().eq(model.chars()));
        let expected = model_lines(&model);
        assert_eq!(buffer.len_lines(), expected.len());
        for (index, line) in expected.iter().enumerate() {
            assert_eq!(
                buffer.line_string(index).as_ref(),
                Some(line),
                "line {index}"
            );
            assert_eq!(buffer.line_len_chars(index), Some(line.chars().count()));
        }
    }

    #[test]
    fn write_to_matches_display() {
        let buffer = Buffer::from_text("linha 1\nlinha 2\n");
        let mut written = Vec::new();
        buffer.write_to(&mut written).unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), buffer.to_string());
    }
}
