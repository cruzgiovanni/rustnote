use rustnote_core::buffer::Buffer;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const GRAPHEME_WINDOW: usize = 64;
const WORD_WINDOW: usize = 1_024;

pub fn line_start(buffer: &Buffer, at: usize) -> usize {
    buffer.line_to_char(buffer.char_to_line(at))
}

pub fn line_end(buffer: &Buffer, at: usize) -> usize {
    content_end(buffer, buffer.char_to_line(at))
}

pub fn column(buffer: &Buffer, at: usize) -> usize {
    at - line_start(buffer, at)
}

pub fn previous_boundary(buffer: &Buffer, at: usize) -> usize {
    let line = buffer.char_to_line(at);
    let start = buffer.line_to_char(line);
    let column = at - start;
    if column == 0 {
        return line
            .checked_sub(1)
            .map_or(0, |previous| content_end(buffer, previous));
    }
    let from = column.saturating_sub(GRAPHEME_WINDOW);
    let text = buffer.line_text(line, from..column).unwrap_or_default();
    let last = text.grapheme_indices(true).next_back();
    let offset = last.map_or(0, |(byte, _)| text[..byte].chars().count());
    start + from + offset
}

pub fn next_boundary(buffer: &Buffer, at: usize) -> usize {
    let line = buffer.char_to_line(at);
    let start = buffer.line_to_char(line);
    let column = at - start;
    if at == content_end(buffer, line) {
        return if line + 1 < buffer.len_lines() {
            buffer.line_to_char(line + 1)
        } else {
            at
        };
    }
    let text = buffer
        .line_text(line, column..column + GRAPHEME_WINDOW)
        .unwrap_or_default();
    let first = text.graphemes(true).next().unwrap_or_default();
    at + first.chars().count()
}

pub fn previous_word(buffer: &Buffer, at: usize) -> usize {
    let start = line_start(buffer, at);
    if at == start {
        return previous_boundary(buffer, at);
    }
    let line = buffer.char_to_line(at);
    let column = at - start;
    let text = buffer
        .line_text(line, column.saturating_sub(WORD_WINDOW)..column)
        .unwrap_or_default();
    at - skip_word(text.chars().rev())
}

pub fn next_word(buffer: &Buffer, at: usize) -> usize {
    if at == line_end(buffer, at) {
        return next_boundary(buffer, at);
    }
    let line = buffer.char_to_line(at);
    let column = column(buffer, at);
    let text = buffer
        .line_text(line, column..column + WORD_WINDOW)
        .unwrap_or_default();
    at + skip_word(text.chars())
}

pub fn word_at(buffer: &Buffer, at: usize) -> Range<usize> {
    let line = buffer.char_to_line(at);
    let start = buffer.line_to_char(line);
    let from = (at - start).saturating_sub(WORD_WINDOW);
    let text = buffer
        .line_text(line, from..at - start + WORD_WINDOW)
        .unwrap_or_default();
    let target = text
        .char_indices()
        .nth(at - start - from)
        .map_or(text.len(), |(byte, _)| byte);
    let mut chars_before = start + from;
    for (byte, segment) in text.split_word_bound_indices() {
        let chars = segment.chars().count();
        let end = byte + segment.len();
        if end > target || end == text.len() {
            return chars_before..chars_before + chars;
        }
        chars_before += chars;
    }
    at..at
}

pub fn line_at(buffer: &Buffer, at: usize) -> Range<usize> {
    line_start(buffer, at)..next_boundary(buffer, line_end(buffer, at))
}

fn content_end(buffer: &Buffer, line: usize) -> usize {
    buffer.line_to_char(line) + buffer.line_len_chars(line).unwrap_or(0)
}

fn skip_word(mut chars: impl Iterator<Item = char>) -> usize {
    let mut skipped = 0;
    let mut in_word = false;
    for character in chars.by_ref() {
        let is_word = character.is_alphanumeric() || character == '_';
        if in_word && !is_word {
            break;
        }
        in_word |= is_word;
        skipped += 1;
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_over_whole_graphemes() {
        let buffer = Buffer::from_text("a👍🏽e\u{301}b");
        assert_eq!(next_boundary(&buffer, 1), 3);
        assert_eq!(next_boundary(&buffer, 3), 5);
        assert_eq!(previous_boundary(&buffer, 5), 3);
        assert_eq!(previous_boundary(&buffer, 3), 1);
    }

    #[test]
    fn crosses_line_breaks_including_crlf() {
        let buffer = Buffer::from_text("ab\r\ncd\nef");
        assert_eq!(next_boundary(&buffer, 2), 4);
        assert_eq!(previous_boundary(&buffer, 4), 2);
        assert_eq!(previous_boundary(&buffer, 7), 6);
        assert_eq!(previous_boundary(&buffer, 0), 0);
        assert_eq!(next_boundary(&buffer, 9), 9);
    }

    #[test]
    fn line_start_and_end_ignore_the_break() {
        let buffer = Buffer::from_text("one\r\ntwo");
        assert_eq!(line_start(&buffer, 7), 5);
        assert_eq!(line_end(&buffer, 1), 3);
        assert_eq!(column(&buffer, 7), 2);
    }

    #[test]
    fn words_skip_punctuation_and_stop_at_line_edges() {
        let buffer = Buffer::from_text("ação, mundo_novo!\nfim");
        assert_eq!(next_word(&buffer, 0), 4);
        assert_eq!(next_word(&buffer, 4), 16);
        assert_eq!(next_word(&buffer, 17), 18);
        assert_eq!(previous_word(&buffer, 17), 6);
        assert_eq!(previous_word(&buffer, 6), 0);
        assert_eq!(previous_word(&buffer, 18), 17);
    }

    #[test]
    fn double_click_picks_the_word_under_the_pointer() {
        let buffer = Buffer::from_text(
            "ação, mundo

fim",
        );
        assert_eq!(word_at(&buffer, 0), 0..4);
        assert_eq!(word_at(&buffer, 2), 0..4);
        assert_eq!(word_at(&buffer, 4), 4..5);
        assert_eq!(word_at(&buffer, 8), 6..11);
        assert_eq!(word_at(&buffer, 11), 6..11);
        assert_eq!(word_at(&buffer, 12), 12..12);
    }

    #[test]
    fn triple_click_picks_the_line_with_its_break() {
        let buffer = Buffer::from_text(
            "one
two",
        );
        assert_eq!(line_at(&buffer, 1), 0..4);
        assert_eq!(line_at(&buffer, 6), 4..7);
    }
}
