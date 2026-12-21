use crate::editor::Editor;
use crate::style::{EditorStyle, SYSTEM_FONT};
use gpui::{AnyElement, Context, CursorStyle, FontWeight, MouseButton, div, prelude::*, px};
use rustnote_core::commands::NoteCommand;

const PADDING: f32 = 4.;
const RADIUS: f32 = 8.;
const BORDER: f32 = 0.1;
const ROW_HEIGHT: f32 = 26.;
const ROW_PADDING_X: f32 = 8.;
const ROW_RADIUS: f32 = 5.;
const ROW_FILL: f32 = 0.08;
const FONT_SIZE: f32 = 12.;
const NUMBER_WIDTH: f32 = 8.;
const NAME_WIDTH: f32 = 44.;

#[derive(Default)]
enum Visibility {
    #[default]
    Closed,
    Dismissed,
    Open {
        commands: Vec<NoteCommand>,
        selected: usize,
    },
}

#[derive(Default)]
pub struct CommandMenu {
    visibility: Visibility,
}

impl CommandMenu {
    pub fn is_open(&self) -> bool {
        matches!(self.visibility, Visibility::Open { .. })
    }

    pub fn typed(&mut self, line: Option<&str>) {
        let commands = NoteCommand::matching(line.unwrap_or_default());
        self.visibility = match self.visibility {
            _ if commands.is_empty() => Visibility::Closed,
            Visibility::Dismissed => Visibility::Dismissed,
            _ => Visibility::Open {
                commands,
                selected: 0,
            },
        };
    }

    pub fn close(&mut self) {
        self.visibility = Visibility::Closed;
    }

    pub fn dismiss(&mut self) {
        self.visibility = Visibility::Dismissed;
    }

    pub fn selected(&self) -> Option<NoteCommand> {
        match &self.visibility {
            Visibility::Open { commands, selected } => commands.get(*selected).copied(),
            Visibility::Closed | Visibility::Dismissed => None,
        }
    }

    pub fn numbered(&self, typed: &str) -> Option<NoteCommand> {
        match &self.visibility {
            Visibility::Open { commands, .. } => commands
                .iter()
                .copied()
                .find(|command| command.number().to_string() == typed),
            Visibility::Closed | Visibility::Dismissed => None,
        }
    }

    pub fn select_next(&mut self) {
        if let Visibility::Open { commands, selected } = &mut self.visibility {
            *selected = (*selected + 1) % commands.len();
        }
    }

    pub fn select_previous(&mut self) {
        if let Visibility::Open { commands, selected } = &mut self.visibility {
            *selected = selected.checked_sub(1).unwrap_or(commands.len() - 1);
        }
    }

    pub fn render(&self, style: &EditorStyle, cx: &mut Context<Editor>) -> Option<AnyElement> {
        let Visibility::Open { commands, selected } = &self.visibility else {
            return None;
        };
        let palette = style.palette;
        let rows = commands.iter().enumerate().map(|(index, &command)| {
            div()
                .h(px(ROW_HEIGHT))
                .px(px(ROW_PADDING_X))
                .flex()
                .items_center()
                .gap(px(ROW_PADDING_X))
                .rounded(px(ROW_RADIUS))
                .cursor(CursorStyle::PointingHand)
                .when(index == *selected, |row| {
                    row.bg(palette.text.alpha(ROW_FILL))
                })
                .hover(move |row| row.bg(palette.text.alpha(ROW_FILL)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |editor, _, window, cx| {
                        cx.stop_propagation();
                        editor.apply_command(command, window, cx);
                    }),
                )
                .child(
                    div()
                        .w(px(NUMBER_WIDTH))
                        .text_color(palette.muted)
                        .child(command.number().to_string()),
                )
                .child(
                    div()
                        .w(px(NAME_WIDTH))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.h3)
                        .child(command.name()),
                )
                .child(div().text_color(palette.muted).child(command.description()))
        });
        Some(
            div()
                .occlude()
                .flex()
                .flex_col()
                .p(px(PADDING))
                .rounded(px(RADIUS))
                .border_1()
                .border_color(palette.text.alpha(BORDER))
                .shadow_sm()
                .bg(palette.background)
                .font_family(SYSTEM_FONT)
                .text_size(px(FONT_SIZE))
                .children(rows)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(line: &str) -> CommandMenu {
        let mut menu = CommandMenu::default();
        menu.typed(Some(line));
        menu
    }

    #[test]
    fn a_slash_opens_the_menu_and_letters_narrow_it() {
        assert_eq!(typed("/").selected(), Some(NoteCommand::Math));
        assert_eq!(typed("/li").selected(), Some(NoteCommand::List));
        assert!(!typed("/usr").is_open());
        assert!(!typed("hello").is_open());
    }

    #[test]
    fn arrows_wrap_around_and_numbers_pick() {
        let mut menu = typed("/");
        menu.select_previous();
        assert_eq!(menu.selected(), Some(NoteCommand::List));
        menu.select_next();
        assert_eq!(menu.selected(), Some(NoteCommand::Math));
        assert_eq!(menu.numbered("2"), Some(NoteCommand::Sum));
        assert_eq!(menu.numbered("9"), None);
        assert_eq!(typed("/m").numbered("2"), None);
        assert_eq!(CommandMenu::default().numbered("1"), None);
    }

    #[test]
    fn a_dismissed_menu_stays_closed_until_the_next_slash() {
        let mut menu = typed("/");
        menu.dismiss();
        menu.typed(Some("/m"));
        assert!(!menu.is_open());
        menu.typed(Some(""));
        menu.typed(Some("/"));
        assert!(menu.is_open());
    }
}
