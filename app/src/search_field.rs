use crate::style::{Palette, SYSTEM_FONT};
use gpui::{
    App, Bounds, Context, ElementInputHandler, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, KeyBinding, PathBuilder, Pixels, Point, UTF16Selection, Window, actions, canvas,
    div, point, prelude::*, px,
};
use std::ops::Range;

const CONTEXT: &str = "SearchField";
const PLACEHOLDER: &str = "Search";
const HEIGHT: f32 = 40.;
const RADIUS: f32 = 10.;
const FONT_SIZE: f32 = 14.;
const ICON_SIZE: f32 = 14.;
const CARET_WIDTH: f32 = 1.5;
const CARET_HEIGHT: f32 = 17.;

actions!(
    search_field,
    [Backspace, DeleteToStart, Left, Right, Start, End, Paste]
);

pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(CONTEXT);
    vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("cmd-backspace", DeleteToStart, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("cmd-left", Start, context),
        KeyBinding::new("cmd-right", End, context),
        KeyBinding::new("cmd-v", Paste, context),
    ]
}

pub enum SearchEvent {
    Changed,
}

pub struct SearchField {
    focus_handle: FocusHandle,
    text: String,
    caret: usize,
    marked: Option<Range<usize>>,
    palette: Palette,
}

impl EventEmitter<SearchEvent> for SearchField {}

impl Focusable for SearchField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SearchField {
    pub fn new(palette: Palette, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            text: String::new(),
            caret: 0,
            marked: None,
            palette,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replace(0..self.text.len(), "", window, cx);
    }

    fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text.replace_range(range.clone(), text);
        self.caret = range.start + text.len();
        self.marked = None;
        self.changed(window, cx);
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(SearchEvent::Changed);
        cx.notify();
    }

    fn move_caret(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.caret = to;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn previous_char(&self) -> usize {
        self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_char(&self) -> usize {
        self.text[self.caret..]
            .chars()
            .next()
            .map_or(self.caret, |next| self.caret + next.len_utf8())
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret == 0 {
            window.play_system_bell();
            return;
        }
        self.replace(self.previous_char()..self.caret, "", window, cx);
    }

    fn delete_to_start(&mut self, _: &DeleteToStart, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.is_empty() {
            cx.propagate();
            return;
        }
        self.replace(0..self.caret, "", window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.is_empty() {
            cx.propagate();
            return;
        }
        self.move_caret(self.previous_char(), window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.is_empty() {
            cx.propagate();
            return;
        }
        self.move_caret(self.next_char(), window, cx);
    }

    fn start(&mut self, _: &Start, window: &mut Window, cx: &mut Context<Self>) {
        self.move_caret(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_caret(self.text.len(), window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            window.play_system_bell();
            return;
        };
        let single_line = pasted.replace(['\r', '\n'], " ");
        self.replace(self.caret..self.caret, &single_line, window, cx);
    }

    fn utf16(&self, byte: usize) -> usize {
        self.text[..byte].encode_utf16().count()
    }

    fn byte(&self, utf16: usize) -> usize {
        byte_within_utf16(&self.text, utf16)
    }

    fn bytes(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.byte(range_utf16.start)..self.byte(range_utf16.end)
    }

    fn input_range(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|range| self.bytes(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or(self.caret..self.caret)
    }

    fn pieces(&self) -> Vec<(Range<usize>, bool)> {
        let marked = self.marked.clone().unwrap_or(0..0);
        let mut cuts = vec![0, marked.start, marked.end, self.caret, self.text.len()];
        cuts.sort_unstable();
        cuts.dedup();
        cuts.windows(2)
            .map(|cut| {
                let range = cut[0]..cut[1];
                let underlined = marked.start <= range.start && range.end <= marked.end;
                (range, underlined)
            })
            .collect()
    }
}

impl EntityInputHandler for SearchField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.bytes(&range_utf16);
        actual_range.replace(self.utf16(range.start)..self.utf16(range.end));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let caret = self.utf16(self.caret);
        Some(UTF16Selection {
            range: caret..caret,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|range| self.utf16(range.start)..self.utf16(range.end))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.input_range(range_utf16);
        self.replace(range, text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.input_range(range_utf16);
        self.text.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        self.caret = match new_selected_range_utf16 {
            Some(selected) => {
                let inserted = &self.text[range.start..range.start + text.len()];
                range.start + byte_within_utf16(inserted, selected.end)
            }
            None => range.start + text.len(),
        };
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(element_bounds)
    }

    fn selection_bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        vec![element_bounds]
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.byte(range_utf16.end);
        self.move_caret(caret, window, cx);
    }
}

impl Render for SearchField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let is_focused = self.focus_handle.is_focused(window);
        let caret = div()
            .flex_none()
            .w(px(CARET_WIDTH))
            .h(px(CARET_HEIGHT))
            .when(is_focused, |caret| caret.bg(palette.cursor));
        let mut content = Vec::new();
        if self.text.is_empty() {
            content.push(caret.into_any_element());
            content.push(
                div()
                    .text_color(palette.muted)
                    .child(PLACEHOLDER)
                    .into_any_element(),
            );
        } else {
            let mut caret = Some(caret);
            for (range, underlined) in self.pieces() {
                if range.start == self.caret
                    && let Some(caret) = caret.take()
                {
                    content.push(caret.into_any_element());
                }
                content.push(
                    div()
                        .when(underlined, |piece| piece.underline())
                        .child(self.text[range].to_owned())
                        .into_any_element(),
                );
            }
            content.extend(caret.map(IntoElement::into_any_element));
        }
        let focus_handle = self.focus_handle.clone();
        let entity = cx.entity();
        let input = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity), cx);
            },
        )
        .absolute()
        .size_full();

        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete_to_start))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::start))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .h(px(HEIGHT))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(RADIUS))
            .bg(palette.text.alpha(0.045))
            .font_family(SYSTEM_FONT)
            .text_size(px(FONT_SIZE))
            .text_color(palette.text)
            .child(magnifier(palette))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .children(content)
                    .child(input),
            )
            .child(div().flex_none().text_color(palette.muted).child("esc"))
    }
}

fn magnifier(palette: Palette) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let origin = bounds.origin;
            let radius = px(ICON_SIZE * 0.34);
            let center = point(origin.x + radius + px(1.), origin.y + radius + px(1.));
            let mut path = PathBuilder::stroke(px(1.4));
            let radii = point(radius, radius);
            path.move_to(point(center.x + radius, center.y));
            path.arc_to(
                radii,
                px(0.),
                false,
                true,
                point(center.x - radius, center.y),
            );
            path.arc_to(
                radii,
                px(0.),
                false,
                true,
                point(center.x + radius, center.y),
            );
            let handle_start = radius * 0.72;
            path.move_to(point(center.x + handle_start, center.y + handle_start));
            path.line_to(point(
                origin.x + px(ICON_SIZE - 1.),
                origin.y + px(ICON_SIZE - 1.),
            ));
            let path = path.build().expect("the search icon is a valid path");
            window.paint_path(path, palette.muted);
        },
    )
    .flex_none()
    .size(px(ICON_SIZE))
}

fn byte_within_utf16(text: &str, utf16: usize) -> usize {
    let mut seen = 0;
    for (index, char) in text.char_indices() {
        if seen >= utf16 {
            return index;
        }
        seen += char.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_map_to_char_boundaries() {
        assert_eq!(byte_within_utf16("ação", 2), 3);
        assert_eq!(byte_within_utf16("a😀b", 3), 5);
        assert_eq!(byte_within_utf16("ab", 9), 2);
    }
}
