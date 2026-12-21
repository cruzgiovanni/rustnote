use crate::buffer::Buffer;
use crate::lists;
use crate::markdown::{Kind, Span};

const PREFIX: char = '/';
const MAX_LINE_CHARS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteCommand {
    Math,
    Sum,
    List,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub text: String,
    pub caret: usize,
}

impl NoteCommand {
    pub const ALL: [Self; 3] = [Self::Math, Self::Sum, Self::List];

    pub fn name(self) -> &'static str {
        match self {
            Self::Math => "/math",
            Self::Sum => "/sum",
            Self::List => "/list",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Math => "Calculate lines that end with =",
            Self::Sum => "Add up the numbers",
            Self::List => "Make every line a checkbox",
        }
    }

    pub fn number(self) -> usize {
        self as usize + 1
    }

    pub fn of(buffer: &Buffer) -> Option<Self> {
        if buffer.line_len_chars(0)? > MAX_LINE_CHARS {
            return None;
        }
        Self::parse(&buffer.line_string(0)?)
    }

    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim();
        Self::ALL.into_iter().find(|command| command.name() == line)
    }

    pub fn matching(typed: &str) -> Vec<Self> {
        if !typed.starts_with(PREFIX) {
            return Vec::new();
        }
        let typed = typed.to_lowercase();
        Self::ALL
            .into_iter()
            .filter(|command| command.name().starts_with(&typed))
            .collect()
    }

    pub fn apply(self, text: &str, typed_line: usize) -> Applied {
        let mut lines: Vec<&str> = text.split('\n').collect();
        lines[typed_line] = "";
        let replaces_first = typed_line == 0 || Self::parse(lines[0]).is_some();
        if replaces_first {
            lines.remove(0);
        }
        if lines.is_empty() {
            lines.push("");
        }
        let caret_line = typed_line - usize::from(replaces_first && typed_line > 0);
        let starts_item = typed_line > 0 || lines.iter().all(|line| line.trim().is_empty());
        let mut text = self.name().to_owned();
        let mut caret = 0;
        for (index, line) in lines.into_iter().enumerate() {
            text.push('\n');
            match self {
                Self::List if index == caret_line && starts_item => {
                    text.push_str(&lists::empty_checkbox());
                }
                Self::List => text.push_str(&lists::as_checkbox(line)),
                Self::Math | Self::Sum => text.push_str(line),
            }
            if index == caret_line {
                caret = text.trim_end_matches('\r').chars().count();
            }
        }
        Applied { text, caret }
    }
}

pub fn highlight(line: &str) -> Vec<Span> {
    let start = line.len() - line.trim_start().len();
    let end = line.trim_end().len().max(start);
    [
        (0, start, Kind::Text),
        (start, end, Kind::Command),
        (end, line.len(), Kind::Text),
    ]
    .into_iter()
    .filter(|(start, end, _)| start < end)
    .map(|(start, end, kind)| Span { start, end, kind })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(command: NoteCommand, text: &str, line: usize) -> (String, String) {
        let Applied { text, caret } = command.apply(text, line);
        let before: String = text.chars().take(caret).collect();
        (text, before)
    }

    #[test]
    fn a_command_counts_only_alone_on_the_first_line() {
        let of = |text: &str| NoteCommand::of(&Buffer::from_text(text));
        assert_eq!(of("/math\n1 + 1"), Some(NoteCommand::Math));
        assert_eq!(of("  /sum  \nbananas 5"), Some(NoteCommand::Sum));
        assert_eq!(of("/list"), Some(NoteCommand::List));
        assert_eq!(of("1 + 1\n/math"), None);
        assert_eq!(of("/mathematica"), None);
        assert_eq!(of(""), None);
        assert_eq!(of(&format!("/math{}", " ".repeat(MAX_LINE_CHARS))), None);
    }

    #[test]
    fn typing_narrows_the_commands() {
        assert_eq!(NoteCommand::matching("/"), NoteCommand::ALL);
        assert_eq!(NoteCommand::matching("/S"), [NoteCommand::Sum]);
        assert_eq!(NoteCommand::matching("/list"), [NoteCommand::List]);
        assert!(NoteCommand::matching("/usr").is_empty());
        assert!(NoteCommand::matching("").is_empty());
        assert_eq!(NoteCommand::ALL.map(NoteCommand::number), [1, 2, 3]);
    }

    #[test]
    fn an_empty_note_gets_a_line_to_write_on() {
        let expected = ("/math\n".to_owned(), "/math\n".to_owned());
        assert_eq!(applied(NoteCommand::Math, "/ma", 0), expected);
        let expected = ("/list\n☐ ".to_owned(), "/list\n☐ ".to_owned());
        assert_eq!(applied(NoteCommand::List, "/", 0), expected);
    }

    #[test]
    fn a_command_typed_below_moves_to_the_top() {
        assert_eq!(
            applied(NoteCommand::Sum, "Jaime 43\nJohan 28\n/su", 2),
            (
                "/sum\nJaime 43\nJohan 28\n".to_owned(),
                "/sum\nJaime 43\nJohan 28\n".to_owned()
            )
        );
        assert_eq!(
            applied(NoteCommand::Sum, "/list\n☐ leite 2\n/\nfim", 2),
            (
                "/sum\n☐ leite 2\n\nfim".to_owned(),
                "/sum\n☐ leite 2\n".to_owned()
            )
        );
    }

    #[test]
    fn list_turns_the_lines_already_written_into_checkboxes() {
        assert_eq!(
            applied(NoteCommand::List, "/list\n# Feira\nbanana\n\n• uva", 0),
            (
                "/list\n# Feira\n☐ banana\n\n☐ uva".to_owned(),
                "/list\n# Feira".to_owned()
            )
        );
        assert_eq!(
            applied(NoteCommand::List, "banana\r\nuva\r\n/", 2),
            (
                "/list\n☐ banana\r\n☐ uva\r\n☐ ".to_owned(),
                "/list\n☐ banana\r\n☐ uva\r\n☐ ".to_owned()
            )
        );
    }

    #[test]
    fn the_badge_covers_only_the_command() {
        let kinds: Vec<(usize, usize, Kind)> = highlight(" /sum ")
            .iter()
            .map(|span| (span.start, span.end, span.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                (0, 1, Kind::Text),
                (1, 5, Kind::Command),
                (5, 6, Kind::Text)
            ]
        );
    }
}
