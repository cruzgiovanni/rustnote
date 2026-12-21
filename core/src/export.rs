use crate::buffer::Buffer;
use crate::files::write_atomically;
use crate::markdown::{Span, heading_text, inline_spans};
use std::io::{self, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    PlainText,
    Markdown,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::PlainText => "txt",
            Self::Markdown => "md",
        }
    }
}

pub fn export(buffer: &Buffer, format: ExportFormat, destination: &Path) -> io::Result<()> {
    write_atomically(destination, |writer| match format {
        ExportFormat::Markdown => buffer.write_to(writer),
        ExportFormat::PlainText => write_plain_text(buffer, writer),
    })
}

fn write_plain_text(buffer: &Buffer, writer: &mut dyn Write) -> io::Result<()> {
    let mut spans = Vec::new();
    for index in 0..buffer.len_lines() {
        if index > 0 {
            writer.write_all(b"\n")?;
        }
        let line = buffer.line_string(index).unwrap_or_default();
        write_plain_line(&line, &mut spans, writer)?;
    }
    Ok(())
}

fn write_plain_line(line: &str, spans: &mut Vec<Span>, writer: &mut dyn Write) -> io::Result<()> {
    let body = heading_text(line).unwrap_or(line);
    inline_spans(body, spans);
    spans
        .iter()
        .try_for_each(|span| writer.write_all(span.content(body).as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const NOTE: &str =
        "# Groceries\r\nbuy **milk** and __eggs__\n## Later **today**\n/math\n2 * 3\n";

    fn exported(format: ExportFormat) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join(format!("note.{}", format.extension()));
        export(&Buffer::from_text(NOTE), format, &destination).unwrap();
        let text = fs::read_to_string(&destination).unwrap();
        (dir, text)
    }

    #[test]
    fn markdown_is_exported_byte_for_byte() {
        let (_dir, text) = exported(ExportFormat::Markdown);
        assert_eq!(text, NOTE);
    }

    #[test]
    fn plain_text_drops_markdown_syntax() {
        let (_dir, text) = exported(ExportFormat::PlainText);
        assert_eq!(
            text,
            "Groceries\nbuy milk and eggs\nLater today\n/math\n2 * 3\n"
        );
    }

    #[test]
    fn export_leaves_only_the_destination_file() {
        let (dir, _) = exported(ExportFormat::PlainText);
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["note.txt"]);
    }

    #[test]
    fn export_overwrites_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("note.md");
        fs::write(&destination, "old").unwrap();
        export(
            &Buffer::from_text("new"),
            ExportFormat::Markdown,
            &destination,
        )
        .unwrap();
        assert_eq!(fs::read_to_string(destination).unwrap(), "new");
    }
}
