use rustnote_core::buffer::Buffer;
use std::collections::VecDeque;
use std::ops::Range;
use std::time::{Duration, Instant};

const GROUP_WINDOW: Duration = Duration::from_millis(1_000);
const UNDO_LIMIT: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }

    pub fn is_reversed(self) -> bool {
        self.head < self.anchor
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub removed: String,
    pub inserted: String,
    pub before: Selection,
    pub after: Selection,
}

impl Edit {
    pub fn apply_to(&self, buffer: &mut Buffer) {
        buffer.remove(self.start..self.start + self.removed.chars().count());
        buffer.insert(self.start, &self.inserted);
    }

    pub fn inverse(&self) -> Self {
        Self {
            start: self.start,
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
            before: self.after,
            after: self.before,
        }
    }

    fn inserted_end(&self) -> usize {
        self.start + self.inserted.chars().count()
    }

    fn absorb(&mut self, next: &Self) -> bool {
        let absorbed = if next.start == self.start && next.removed == self.inserted {
            self.inserted.clone_from(&next.inserted);
            true
        } else if next.removed.is_empty() && next.start == self.inserted_end() {
            let starts_new_word = self.inserted.ends_with(char::is_whitespace)
                && !next.inserted.starts_with(char::is_whitespace);
            let breaks = next.inserted.contains('\n') || starts_new_word;
            if !breaks {
                self.inserted.push_str(&next.inserted);
            }
            !breaks
        } else if !self.inserted.is_empty() || !next.inserted.is_empty() {
            false
        } else if next.start + next.removed.chars().count() == self.start {
            self.start = next.start;
            self.removed.insert_str(0, &next.removed);
            true
        } else if next.start == self.start {
            self.removed.push_str(&next.removed);
            true
        } else {
            false
        };
        if absorbed {
            self.after = next.after;
        }
        absorbed
    }
}

#[derive(Default)]
pub struct History {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    last_edit_at: Option<Instant>,
}

impl History {
    pub fn record(&mut self, edit: Edit, now: Instant) {
        self.redo.clear();
        let is_recent = self
            .last_edit_at
            .is_some_and(|last| now.duration_since(last) <= GROUP_WINDOW);
        let merged = is_recent && self.undo.back_mut().is_some_and(|last| last.absorb(&edit));
        if !merged {
            if self.undo.len() == UNDO_LIMIT {
                self.undo.pop_front();
            }
            self.undo.push_back(edit);
        }
        self.last_edit_at = Some(now);
    }

    pub fn seal(&mut self) {
        self.last_edit_at = None;
    }

    pub fn undo(&mut self) -> Option<Edit> {
        self.seal();
        let edit = self.undo.pop_back()?;
        let inverse = edit.inverse();
        self.redo.push(edit);
        Some(inverse)
    }

    pub fn redo(&mut self) -> Option<Edit> {
        self.seal();
        let edit = self.redo.pop()?;
        self.undo.push_back(edit.clone());
        Some(edit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Session {
        buffer: Buffer,
        history: History,
        clock: Instant,
    }

    impl Session {
        fn new(text: &str) -> Self {
            Self {
                buffer: Buffer::from_text(text),
                history: History::default(),
                clock: Instant::now(),
            }
        }

        fn replace(&mut self, range: Range<usize>, text: &str) {
            let edit = Edit {
                start: range.start,
                removed: self.buffer.slice(range.clone()),
                inserted: text.to_owned(),
                before: Selection::caret(range.end),
                after: Selection::caret(range.start + text.chars().count()),
            };
            edit.apply_to(&mut self.buffer);
            self.clock += Duration::from_millis(100);
            self.history.record(edit, self.clock);
        }

        fn type_text(&mut self, at: usize, text: &str) {
            for (offset, character) in text.chars().enumerate() {
                self.replace(at + offset..at + offset, &character.to_string());
            }
        }

        fn undo(&mut self) -> Option<Selection> {
            let edit = self.history.undo()?;
            edit.apply_to(&mut self.buffer);
            Some(edit.after)
        }

        fn redo(&mut self) -> Option<Selection> {
            let edit = self.history.redo()?;
            edit.apply_to(&mut self.buffer);
            Some(edit.after)
        }

        fn text(&self) -> String {
            self.buffer.to_string()
        }
    }

    #[test]
    fn typing_a_word_undoes_in_one_step() {
        let mut session = Session::new("");
        session.type_text(0, "hello");
        assert_eq!(session.undo(), Some(Selection::caret(0)));
        assert_eq!(session.text(), "");
        assert_eq!(session.undo(), None);
    }

    #[test]
    fn each_word_and_each_line_is_its_own_step() {
        let mut session = Session::new("");
        session.type_text(0, "one two\nthree");
        session.undo();
        assert_eq!(session.text(), "one two\n");
        session.undo();
        assert_eq!(session.text(), "one two");
        session.undo();
        assert_eq!(session.text(), "one ");
        session.undo();
        assert_eq!(session.text(), "");
    }

    #[test]
    fn only_the_latest_steps_are_kept() {
        let mut session = Session::new("");
        for at in 0..UNDO_LIMIT + 10 {
            session.replace(at..at, "\n");
        }
        let undone = std::iter::from_fn(|| session.undo()).count();
        assert_eq!(undone, UNDO_LIMIT);
        assert_eq!(session.text(), "\n".repeat(10));
    }

    #[test]
    fn a_pause_or_a_cursor_move_starts_a_new_step() {
        let mut session = Session::new("");
        session.type_text(0, "ab");
        session.clock += GROUP_WINDOW;
        session.type_text(2, "cd");
        session.history.seal();
        session.type_text(4, "ef");
        session.undo();
        assert_eq!(session.text(), "abcd");
        session.undo();
        assert_eq!(session.text(), "ab");
    }

    #[test]
    fn repeated_backspace_and_delete_group() {
        let mut session = Session::new("abcdef");
        for at in (3..6).rev() {
            session.replace(at..at + 1, "");
        }
        assert_eq!(session.text(), "abc");
        session.undo();
        assert_eq!(session.text(), "abcdef");

        session.history.seal();
        session.replace(0..1, "");
        session.replace(0..1, "");
        assert_eq!(session.text(), "cdef");
        session.undo();
        assert_eq!(session.text(), "abcdef");
    }

    #[test]
    fn composing_an_accent_is_a_single_step() {
        let mut session = Session::new("x");
        session.replace(1..1, "´");
        session.replace(1..2, "é");
        assert_eq!(session.text(), "xé");
        session.undo();
        assert_eq!(session.text(), "x");
    }

    #[test]
    fn redo_replays_and_a_new_edit_clears_it() {
        let mut session = Session::new("");
        session.type_text(0, "ação 😀");
        let after_typing = session.text();
        session.undo();
        session.undo();
        assert_eq!(session.text(), "");
        session.redo();
        assert_eq!(session.redo(), Some(Selection::caret(6)));
        assert_eq!(session.text(), after_typing);

        session.undo();
        session.replace(0..0, "z");
        assert_eq!(session.redo(), None);
    }

    #[test]
    fn replacing_a_selection_restores_it_on_undo() {
        let mut session = Session::new("keep this");
        session.replace(5..9, "that");
        assert_eq!(session.text(), "keep that");
        session.undo();
        assert_eq!(session.text(), "keep this");
    }
}
