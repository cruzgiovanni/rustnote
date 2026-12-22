use crate::markdown::heading_text;
use std::ops::Range;

pub const INDENT: &str = "    ";

const DISC: char = '•';
pub const RING: char = '◦';
pub const SQUARE: char = '▪';
const BULLETS: [char; 3] = [DISC, RING, SQUARE];
pub const UNCHECKED: char = '☐';
pub const CHECKED: char = '☑';
const BULLET_SHORTCUTS: [&str; 2] = ["* ", "- "];
const UNCHECKED_SHORTCUTS: [&str; 2] = ["[]", "[ ]"];
const CHECKED_SHORTCUTS: [&str; 2] = ["[x]", "[X]"];
const MARKDOWN_ITEMS: [(&str, Marker); 8] = [
    ("- [ ] ", Marker::Unchecked),
    ("- [x] ", Marker::Checked),
    ("- [X] ", Marker::Checked),
    ("[ ] ", Marker::Unchecked),
    ("[x] ", Marker::Checked),
    ("[X] ", Marker::Checked),
    ("- ", Marker::Bullet),
    ("* ", Marker::Bullet),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Unchecked,
    Checked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub indent: usize,
    pub marker: Marker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Enter {
    Continue(String),
    Replace(Replacement),
}

impl Item {
    pub fn prefix_len(&self) -> usize {
        self.indent + 2
    }

    pub fn marker_bytes(&self) -> Range<usize> {
        self.indent..self.indent + self.marker_char().len_utf8()
    }

    pub fn content_byte(&self) -> usize {
        self.marker_bytes().end + 1
    }

    pub fn prefix(&self) -> String {
        format!("{}{} ", " ".repeat(self.indent), self.marker_char())
    }

    fn marker_char(&self) -> char {
        match self.marker {
            Marker::Bullet => BULLETS[(self.indent / INDENT.len()) % BULLETS.len()],
            Marker::Unchecked => UNCHECKED,
            Marker::Checked => CHECKED,
        }
    }

    fn with_indent(self, indent: usize) -> Self {
        Self { indent, ..self }
    }

    fn replaced_by(&self, item: Item) -> Replacement {
        Replacement {
            range: 0..self.prefix_len(),
            text: item.prefix(),
        }
    }
}

pub fn parse(line: &str) -> Option<Item> {
    let indent = leading_spaces(line);
    let mut rest = line[indent..].chars();
    let marker = match rest.next()? {
        bullet if BULLETS.contains(&bullet) => Marker::Bullet,
        UNCHECKED => Marker::Unchecked,
        CHECKED => Marker::Checked,
        _ => return None,
    };
    (rest.next() == Some(' ')).then_some(Item { indent, marker })
}

pub fn shortcut(typed: &str) -> Option<Replacement> {
    let indent = leading_spaces(typed);
    let rest = &typed[indent..];
    let marker = if BULLET_SHORTCUTS.contains(&rest) {
        Marker::Bullet
    } else if UNCHECKED_SHORTCUTS.contains(&rest) {
        Marker::Unchecked
    } else if CHECKED_SHORTCUTS.contains(&rest) {
        Marker::Checked
    } else {
        return None;
    };
    Some(Replacement {
        range: 0..typed.chars().count(),
        text: Item { indent, marker }.prefix(),
    })
}

pub fn enter(line: &str, column: usize) -> Option<Enter> {
    let item = parse(line)?;
    if column < item.prefix_len() {
        return None;
    }
    if !line[item.content_byte()..].trim().is_empty() {
        let next = match item.marker {
            Marker::Checked => Marker::Unchecked,
            marker => marker,
        };
        return Some(Enter::Continue(
            Item {
                marker: next,
                ..item
            }
            .prefix(),
        ));
    }
    Some(Enter::Replace(match item.indent {
        0 => Replacement {
            range: 0..item.prefix_len(),
            text: String::new(),
        },
        indent => item.replaced_by(item.with_indent(indent.saturating_sub(INDENT.len()))),
    }))
}

pub fn indent(line: &str) -> Option<Replacement> {
    let item = parse(line)?;
    Some(item.replaced_by(item.with_indent(item.indent + INDENT.len())))
}

pub fn outdent(line: &str) -> Option<Replacement> {
    let spaces = leading_spaces(line);
    if spaces == 0 {
        return None;
    }
    let removed = spaces.min(INDENT.len());
    Some(match parse(line) {
        Some(item) => item.replaced_by(item.with_indent(spaces - removed)),
        None => Replacement {
            range: 0..removed,
            text: String::new(),
        },
    })
}

pub fn toggle(line: &str) -> Option<Replacement> {
    let item = parse(line)?;
    let marker = match item.marker {
        Marker::Bullet => return None,
        Marker::Unchecked => Marker::Checked,
        Marker::Checked => Marker::Unchecked,
    };
    Some(item.replaced_by(Item { marker, ..item }))
}

pub fn empty_checkbox() -> String {
    Item {
        indent: 0,
        marker: Marker::Unchecked,
    }
    .prefix()
}

pub fn as_checkbox(line: &str) -> String {
    if line.trim().is_empty() || heading_text(line).is_some() {
        return line.to_owned();
    }
    let (marker, content) = split_marker(line);
    let marker = match marker {
        Some(Marker::Checked) => Marker::Checked,
        _ => Marker::Unchecked,
    };
    let indent = leading_spaces(line);
    format!("{}{content}", Item { indent, marker }.prefix())
}

pub fn as_pasted_checkboxes(text: &str, starts_line: bool) -> String {
    let mut pasted = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        match index {
            0 if starts_line => pasted.push_str(&as_checkbox(line)),
            0 => pasted.push_str(split_marker(line).1),
            _ => {
                pasted.push('\n');
                pasted.push_str(&as_checkbox(line));
            }
        }
    }
    pasted
}

fn split_marker(line: &str) -> (Option<Marker>, &str) {
    if let Some(item) = parse(line) {
        return (Some(item.marker), &line[item.content_byte()..]);
    }
    let rest = &line[leading_spaces(line)..];
    MARKDOWN_ITEMS
        .iter()
        .find_map(|(prefix, marker)| Some((Some(*marker), rest.strip_prefix(prefix)?)))
        .unwrap_or((None, rest))
}

pub fn content_column(line: &str) -> usize {
    let content = match split_marker(line) {
        (Some(_), content) => Some(content),
        (None, rest) => numbered_content(rest),
    };
    content.map_or(0, |content| {
        line[..line.len() - content.len()].chars().count()
    })
}

fn numbered_content(rest: &str) -> Option<&str> {
    let content = rest.trim_start_matches(|character: char| character.is_ascii_digit());
    if content.len() == rest.len() {
        return None;
    }
    content
        .strip_prefix(['.', ')'])
        .and_then(|content| content.strip_prefix(' '))
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|&byte| byte == b' ').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(line: &str, replacement: Replacement) -> String {
        let chars: Vec<char> = line.chars().collect();
        let before: String = chars[..replacement.range.start].iter().collect();
        let after: String = chars[replacement.range.end..].iter().collect();
        format!("{before}{}{after}", replacement.text)
    }

    #[test]
    fn any_line_becomes_a_checkbox() {
        for (line, expected) in [
            ("leite", "☐ leite"),
            ("• leite", "☐ leite"),
            ("- leite", "☐ leite"),
            ("- [x] leite", "☑ leite"),
            ("    ◦ leite", "    ☐ leite"),
            ("☑ leite", "☑ leite"),
            ("# Feira", "# Feira"),
            ("", ""),
        ] {
            assert_eq!(as_checkbox(line), expected);
        }
    }

    #[test]
    fn pasted_lines_become_checkboxes() {
        assert_eq!(
            as_pasted_checkboxes("- leite\n- pão\n", false),
            "leite\n☐ pão\n"
        );
        assert_eq!(as_pasted_checkboxes("leite\npão", true), "☐ leite\n☐ pão");
    }

    #[test]
    fn content_starts_after_the_marker() {
        for (line, expected) in [
            ("• leite", 2),
            ("    ◦ leite", 6),
            ("☑ pão", 2),
            ("- [ ] pão", 6),
            ("- pão", 2),
            ("1. pão", 3),
            ("  12) pão", 6),
            ("1.5 kg de pão", 0),
            ("2026 foi bom", 0),
            ("    pão", 0),
            ("", 0),
        ] {
            assert_eq!(content_column(line), expected, "{line:?}");
        }
    }

    #[test]
    fn parses_items_with_their_indent() {
        assert_eq!(
            parse("• leite"),
            Some(Item {
                indent: 0,
                marker: Marker::Bullet
            })
        );
        assert_eq!(
            parse("    ☑ pão"),
            Some(Item {
                indent: 4,
                marker: Marker::Checked
            })
        );
        assert_eq!(parse("•sem espaço"), None);
        assert_eq!(parse("texto"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn shortcuts_become_markers() {
        let typed = |text: &str| shortcut(text).map(|replacement| replace(text, replacement));
        assert_eq!(typed("* ").as_deref(), Some("• "));
        assert_eq!(typed("- ").as_deref(), Some("• "));
        assert_eq!(typed("    - ").as_deref(), Some("    ◦ "));
        assert_eq!(typed("[]").as_deref(), Some("☐ "));
        assert_eq!(typed("[ ]").as_deref(), Some("☐ "));
        assert_eq!(typed("[x]").as_deref(), Some("☑ "));
        assert_eq!(typed("a - "), None);
        assert_eq!(typed("-"), None);
    }

    #[test]
    fn enter_continues_the_list() {
        assert_eq!(enter("• leite", 7), Some(Enter::Continue("• ".into())));
        assert_eq!(
            enter("    ☑ pão", 9),
            Some(Enter::Continue("    ☐ ".into()))
        );
        assert_eq!(enter("• leite", 1), None);
        assert_eq!(enter("leite", 5), None);
    }

    #[test]
    fn enter_on_an_empty_item_leaves_the_list() {
        let Some(Enter::Replace(top)) = enter("• ", 2) else {
            panic!("an empty item should be replaced");
        };
        assert_eq!(replace("• ", top), "");
        let Some(Enter::Replace(nested)) = enter("    ◦ ", 6) else {
            panic!("an empty nested item should be replaced");
        };
        assert_eq!(replace("    ◦ ", nested), "• ");
    }

    #[test]
    fn indenting_changes_the_bullet() {
        let line = "• leite";
        let once = replace(line, indent(line).expect("items indent"));
        assert_eq!(once, "    ◦ leite");
        let twice = replace(&once, indent(&once).expect("items indent"));
        assert_eq!(twice, "        ▪ leite");
        assert_eq!(indent("leite"), None);
    }

    #[test]
    fn outdenting_reverses_indenting() {
        let line = "        ▪ leite";
        let once = replace(line, outdent(line).expect("indented items outdent"));
        assert_eq!(once, "    ◦ leite");
        assert_eq!(
            replace(
                "      texto",
                outdent("      texto").expect("indented text outdents")
            ),
            "  texto"
        );
        assert_eq!(outdent("• leite"), None);
        assert_eq!(outdent("texto"), None);
    }

    #[test]
    fn toggling_flips_checkboxes_only() {
        assert_eq!(
            replace("☐ pão", toggle("☐ pão").expect("checkboxes toggle")),
            "☑ pão"
        );
        assert_eq!(
            replace("  ☑ pão", toggle("  ☑ pão").expect("checkboxes toggle")),
            "  ☐ pão"
        );
        assert_eq!(toggle("• pão"), None);
    }
}
