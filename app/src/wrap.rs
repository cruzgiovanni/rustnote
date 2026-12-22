use rustnote_core::buffer::Buffer;
use rustnote_core::lists;
use rustnote_core::markdown::LIST_PROBE_CHARS;

pub const LONG_LINE_CHARS: usize = 10_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub line: usize,
    pub start: usize,
}

struct WrappedLine {
    line: usize,
    len: usize,
    hanging: usize,
    starts: Vec<usize>,
}

impl WrappedLine {
    fn start_after(&self, start: usize) -> Option<usize> {
        let after = self.starts.partition_point(|&other| other <= start);
        self.starts.get(after).copied()
    }

    fn start_before(&self, start: usize) -> Option<usize> {
        let count = self.starts.partition_point(|&other| other < start);
        self.starts[..count].last().copied()
    }
}

pub struct Rows<'a, W: FnMut(&str, usize) -> Vec<usize>> {
    buffer: &'a Buffer,
    wrap: W,
    columns: usize,
    cached: Option<WrappedLine>,
}

impl<'a, W: FnMut(&str, usize) -> Vec<usize>> Rows<'a, W> {
    pub fn new(buffer: &'a Buffer, wrap: W, columns: usize) -> Self {
        Self {
            buffer,
            wrap,
            columns: columns.max(1),
            cached: None,
        }
    }

    pub fn containing(&mut self, line: usize, column: usize) -> Row {
        let line = line.min(self.buffer.len_lines() - 1);
        let start = self.wrapped(line).start_before(column + 1).unwrap_or(0);
        Row { line, start }
    }

    pub fn of_char(&mut self, at: usize) -> Row {
        let line = self.buffer.char_to_line(at);
        self.containing(line, at - self.buffer.line_to_char(line))
    }

    pub fn end(&mut self, row: Row) -> usize {
        let wrapped = self.wrapped(row.line);
        wrapped.start_after(row.start).unwrap_or(wrapped.len)
    }

    pub fn is_last_in_line(&mut self, row: Row) -> bool {
        self.end(row) == self.wrapped(row.line).len
    }

    pub fn indent(&mut self, row: Row) -> usize {
        match row.start {
            0 => 0,
            _ => self.wrapped(row.line).hanging,
        }
    }

    pub fn next(&mut self, row: Row) -> Option<Row> {
        if let Some(start) = self.wrapped(row.line).start_after(row.start) {
            return Some(Row { start, ..row });
        }
        (row.line + 1 < self.buffer.len_lines()).then_some(Row {
            line: row.line + 1,
            start: 0,
        })
    }

    pub fn previous(&mut self, row: Row) -> Option<Row> {
        if let Some(start) = self.wrapped(row.line).start_before(row.start) {
            return Some(Row { start, ..row });
        }
        let line = row.line.checked_sub(1)?;
        let start = *self.wrapped(line).starts.last().unwrap_or(&0);
        Some(Row { line, start })
    }

    pub fn distance(&mut self, from: Row, to: Row, limit: usize) -> Option<usize> {
        let mut row = from;
        for steps in 0..=limit {
            if row == to {
                return Some(steps);
            }
            row = self.next(row)?;
        }
        None
    }

    fn wrapped(&mut self, line: usize) -> &WrappedLine {
        let cached = self.cached.take().filter(|wrapped| wrapped.line == line);
        let wrapped = cached.unwrap_or_else(|| self.wrap_line(line));
        self.cached.insert(wrapped)
    }

    fn wrap_line(&mut self, line: usize) -> WrappedLine {
        let len = self.buffer.line_len_chars(line).unwrap_or(0);
        if len > LONG_LINE_CHARS {
            return WrappedLine {
                line,
                len,
                hanging: 0,
                starts: (0..len).step_by(self.columns).collect(),
            };
        }
        let text = display_text(&self.buffer.line_string(line).unwrap_or_default());
        let hanging = self.hanging_columns(line);
        let mut starts = vec![0];
        let mut previous_byte = 0;
        for byte in (self.wrap)(&text, hanging) {
            let chars = text[previous_byte..byte].chars().count();
            starts.push(starts[starts.len() - 1] + chars);
            previous_byte = byte;
        }
        WrappedLine {
            line,
            len,
            hanging,
            starts,
        }
    }

    fn hanging_columns(&self, line: usize) -> usize {
        self.buffer
            .line_text(line, 0..LIST_PROBE_CHARS)
            .map_or(0, |prefix| lists::content_column(&prefix))
            .min(self.columns / 2)
    }
}

pub fn display_text(text: &str) -> String {
    text.replace('\t', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap_at(width: usize) -> impl FnMut(&str, usize) -> Vec<usize> {
        move |text: &str, hanging: usize| {
            let mut width = width;
            let mut breaks = Vec::new();
            let mut row_start = 0;
            let mut row_chars = 0;
            let mut last_space: Option<(usize, usize)> = None;
            for (byte, character) in text.char_indices() {
                if row_chars == width {
                    match last_space.filter(|&(at, _)| at > row_start) {
                        Some((at, chars)) => {
                            breaks.push(at);
                            row_start = at;
                            row_chars -= chars;
                        }
                        None => {
                            breaks.push(byte);
                            row_start = byte;
                            row_chars = 0;
                        }
                    }
                    last_space = None;
                    if breaks.len() == 1 {
                        width -= hanging;
                    }
                }
                row_chars += 1;
                if character == ' ' {
                    last_space = Some((byte + 1, row_chars));
                }
            }
            breaks
        }
    }

    fn row(line: usize, start: usize) -> Row {
        Row { line, start }
    }

    #[test]
    fn wraps_words_and_walks_rows_across_lines() {
        let buffer = Buffer::from_text("one two three\nfour\n");
        let mut rows = Rows::new(&buffer, wrap_at(8), 8);
        assert_eq!(rows.containing(0, 0), row(0, 0));
        assert_eq!(rows.containing(0, 9), row(0, 8));
        assert_eq!(rows.end(row(0, 0)), 8);
        assert_eq!(rows.end(row(0, 8)), 13);
        assert!(!rows.is_last_in_line(row(0, 0)));
        assert!(rows.is_last_in_line(row(0, 8)));
        assert_eq!(rows.next(row(0, 0)), Some(row(0, 8)));
        assert_eq!(rows.next(row(0, 8)), Some(row(1, 0)));
        assert_eq!(rows.next(row(1, 0)), Some(row(2, 0)));
        assert_eq!(rows.next(row(2, 0)), None);
        assert_eq!(rows.previous(row(1, 0)), Some(row(0, 8)));
        assert_eq!(rows.previous(row(0, 0)), None);
    }

    #[test]
    fn measures_distances_between_rows() {
        let buffer = Buffer::from_text("aaaa bbbb cccc\ndddd");
        let mut rows = Rows::new(&buffer, wrap_at(5), 5);
        assert_eq!(rows.previous(row(1, 0)), Some(row(0, 10)));
        assert_eq!(rows.next(row(1, 0)), None);
        assert_eq!(rows.distance(row(0, 0), row(1, 0), 10), Some(3));
        assert_eq!(rows.distance(row(0, 0), row(1, 0), 2), None);
    }

    #[test]
    fn of_char_maps_buffer_positions_to_rows() {
        let buffer = Buffer::from_text("ação bonita\nfim");
        let mut rows = Rows::new(&buffer, wrap_at(6), 6);
        assert_eq!(rows.of_char(3), row(0, 0));
        assert_eq!(rows.of_char(6), row(0, 5));
        assert_eq!(rows.of_char(13), row(1, 0));
    }

    #[test]
    fn wrapped_list_items_hang_below_their_text() {
        let buffer = Buffer::from_text("☐ aaa bbb ccc\n12. aaa bbb\naaa bbb ccc");
        let mut rows = Rows::new(&buffer, wrap_at(8), 8);
        assert_eq!(rows.indent(row(0, 0)), 0);
        assert_eq!(rows.next(row(0, 0)), Some(row(0, 6)));
        assert_eq!(rows.next(row(0, 6)), Some(row(0, 10)));
        assert_eq!(rows.indent(row(0, 6)), 2);
        assert_eq!(rows.indent(row(0, 10)), 2);
        assert_eq!(rows.next(row(1, 0)), Some(row(1, 8)));
        assert_eq!(rows.indent(row(1, 8)), 4);
        assert_eq!(rows.next(row(2, 0)), Some(row(2, 8)));
        assert_eq!(rows.indent(row(2, 8)), 0);
    }

    #[test]
    fn deep_items_keep_half_of_the_width() {
        let buffer = Buffer::from_text(&format!("{}• aaa bbb", " ".repeat(12)));
        let mut rows = Rows::new(&buffer, wrap_at(16), 16);
        assert_eq!(rows.indent(row(0, 14)), 8);
    }

    #[test]
    fn long_lines_wrap_at_fixed_columns_without_reading_the_text() {
        let text = "x".repeat(LONG_LINE_CHARS + 50);
        let buffer = Buffer::from_text(&text);
        let never_measured =
            |_: &str, _: usize| -> Vec<usize> { panic!("long lines are not measured") };
        let mut rows = Rows::new(&buffer, never_measured, 1_000);
        assert_eq!(rows.containing(0, 2_500), row(0, 2_000));
        assert_eq!(rows.end(row(0, 10_000)), LONG_LINE_CHARS + 50);
        assert_eq!(rows.previous(row(0, 0)), None);
    }

    #[test]
    fn long_list_items_do_not_hang() {
        let buffer = Buffer::from_text(&format!("• {}", "x".repeat(LONG_LINE_CHARS)));
        let mut rows = Rows::new(&buffer, wrap_at(8), 8);
        assert_eq!(rows.indent(row(0, 8)), 0);
    }

    #[test]
    fn empty_lines_are_one_row() {
        let buffer = Buffer::from_text("\n\n");
        let mut rows = Rows::new(&buffer, wrap_at(4), 4);
        assert_eq!(rows.containing(1, 0), row(1, 0));
        assert_eq!(rows.end(row(1, 0)), 0);
        assert!(rows.is_last_in_line(row(1, 0)));
        assert_eq!(rows.containing(9, 9), row(2, 0));
    }
}
