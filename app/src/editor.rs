use crate::command_menu::CommandMenu;
use crate::context_menu::{self, Command, MenuContext};
use crate::element::{self, EditorElement, EditorLayout, Frame, Metrics};
use crate::history::{Edit, History, Selection};
use crate::motion;
use crate::native_window;
use crate::spelling::Spelling;
use crate::style::EditorStyle;
use crate::wrap::Row;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollEvent, Subscription, Task, UTF16Selection, Window, actions, div,
    prelude::*, px, size,
};
use rustnote_core::buffer::Buffer;
use rustnote_core::commands::NoteCommand;
use rustnote_core::find;
use rustnote_core::lists::{self, Enter, INDENT, Replacement};
use rustnote_core::markdown::{self, BOLD_MARKER, ITALIC_MARKER, toggle_emphasis};
use rustnote_core::math::{MathSheet, Outcome};
use rustnote_core::sum;
use std::collections::HashSet;
use std::ops::Range;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const CONTEXT: &str = "Editor";
const COMMANDS_CONTEXT: &str = "Editor Commands";
const COMMANDS_OPEN: &str = "Editor && Commands";
const COMMAND_MAX_CHARS: usize = 16;
const BLINK_INTERVAL: Duration = Duration::from_millis(530);
const LIST_SHORTCUT_MAX_CHARS: usize = 64;
const LIST_SHORTCUT_TRIGGERS: [&str; 2] = [" ", "]"];
const LOOK_UP_MAX_CHARS: usize = 40;
const FIND_LIMIT: usize = 10_000;

static NEVER_CANCELLED: AtomicBool = AtomicBool::new(false);

actions!(
    editor,
    [
        Backspace,
        DeleteForward,
        DeleteWordBackward,
        DeleteToLineStart,
        Newline,
        InsertTab,
        Outdent,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        DocumentStart,
        DocumentEnd,
        SelectDocumentStart,
        SelectDocumentEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        ToggleBold,
        ToggleItalic,
        PreviousCommand,
        NextCommand,
        RunCommand,
        DismissCommands,
    ]
);

pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(CONTEXT);
    vec![
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", DeleteForward, context),
        KeyBinding::new("ctrl-d", DeleteForward, context),
        KeyBinding::new("alt-backspace", DeleteWordBackward, context),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, context),
        KeyBinding::new("enter", Newline, context),
        KeyBinding::new("shift-enter", Newline, context),
        KeyBinding::new("tab", InsertTab, context),
        KeyBinding::new("shift-tab", Outdent, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("alt-left", WordLeft, context),
        KeyBinding::new("alt-right", WordRight, context),
        KeyBinding::new("alt-shift-left", SelectWordLeft, context),
        KeyBinding::new("alt-shift-right", SelectWordRight, context),
        KeyBinding::new("cmd-left", LineStart, context),
        KeyBinding::new("cmd-right", LineEnd, context),
        KeyBinding::new("home", LineStart, context),
        KeyBinding::new("end", LineEnd, context),
        KeyBinding::new("ctrl-a", LineStart, context),
        KeyBinding::new("ctrl-e", LineEnd, context),
        KeyBinding::new("cmd-shift-left", SelectLineStart, context),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, context),
        KeyBinding::new("shift-home", SelectLineStart, context),
        KeyBinding::new("shift-end", SelectLineEnd, context),
        KeyBinding::new("cmd-up", DocumentStart, context),
        KeyBinding::new("cmd-down", DocumentEnd, context),
        KeyBinding::new("cmd-shift-up", SelectDocumentStart, context),
        KeyBinding::new("cmd-shift-down", SelectDocumentEnd, context),
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-z", Undo, context),
        KeyBinding::new("cmd-shift-z", Redo, context),
        KeyBinding::new("cmd-b", ToggleBold, context),
        KeyBinding::new("cmd-i", ToggleItalic, context),
        KeyBinding::new("up", PreviousCommand, Some(COMMANDS_OPEN)),
        KeyBinding::new("down", NextCommand, Some(COMMANDS_OPEN)),
        KeyBinding::new("enter", RunCommand, Some(COMMANDS_OPEN)),
        KeyBinding::new("tab", RunCommand, Some(COMMANDS_OPEN)),
        KeyBinding::new("escape", DismissCommands, Some(COMMANDS_OPEN)),
    ]
}

pub enum EditorEvent {
    Edited,
}

#[derive(PartialEq)]
struct ScrollLimitKey {
    revision: u64,
    wrap_width: Pixels,
    font_size: Pixels,
    height: Pixels,
}

struct Search {
    query: String,
    matches: Vec<Range<usize>>,
}

pub struct Editor {
    focus_handle: FocusHandle,
    buffer: Buffer,
    selection: Selection,
    marked: Option<Range<usize>>,
    goal_column: Option<usize>,
    history: History,
    style: EditorStyle,
    scroll_anchor: Row,
    scroll_offset: Pixels,
    reveal_cursor: bool,
    is_selecting: bool,
    frame: Option<Frame>,
    revision: u64,
    command: Option<NoteCommand>,
    total: Option<String>,
    command_menu: CommandMenu,
    scroll_limit: Option<(ScrollLimitKey, Row, Pixels)>,
    math: MathSheet,
    spelling: Spelling,
    search: Option<Search>,
    cursor_visible: bool,
    blink: Option<Task<()>>,
    _focus: [Subscription; 3],
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Editor {
    pub fn new(style: EditorStyle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let focused = cx.on_focus(&focus_handle, window, |this, window, cx| {
            this.restart_blink(window, cx);
        });
        let blurred = cx.on_blur(&focus_handle, window, |this, _, cx| this.stop_blink(cx));
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.stop_blink(cx);
            } else if this.focus_handle.is_focused(window) {
                this.restart_blink(window, cx);
            }
        });
        Self {
            focus_handle,
            buffer: Buffer::new(),
            selection: Selection::caret(0),
            marked: None,
            goal_column: None,
            history: History::default(),
            style,
            scroll_anchor: Row::default(),
            scroll_offset: px(0.),
            reveal_cursor: false,
            is_selecting: false,
            frame: None,
            revision: 0,
            command: None,
            total: None,
            command_menu: CommandMenu::default(),
            scroll_limit: None,
            math: MathSheet::new(),
            spelling: Spelling::new(),
            search: None,
            cursor_visible: true,
            blink: None,
            _focus: [focused, blurred, activation],
        }
    }

    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    pub fn result(&self, line: usize) -> Option<&str> {
        match line {
            0 => self.total.as_deref(),
            _ => self.math.result(line),
        }
    }

    pub fn command(&self) -> Option<NoteCommand> {
        self.command
    }

    pub fn is_math(&self) -> bool {
        self.command == Some(NoteCommand::Math)
    }

    pub fn command_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.command_menu.render(&self.style, cx)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn layout(&self) -> Option<&EditorLayout> {
        self.frame.as_ref().map(Frame::layout)
    }

    pub fn math_variables(&self) -> &HashSet<String> {
        self.math.variables()
    }

    pub fn find_matches(&self) -> Option<(&[Range<usize>], Option<usize>)> {
        let search = self.search.as_ref()?;
        let selected = self.selection.range();
        let current = search.matches.iter().position(|found| *found == selected);
        Some((&search.matches, current))
    }

    pub fn search(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let matches = self.matches_for(query);
        let next = find::next_after(&matches, self.selection.range().start);
        self.search = Some(Search {
            query: query.to_owned(),
            matches,
        });
        self.revision += 1;
        match next {
            Some(index) => self.select_match(index, window, cx),
            None => cx.notify(),
        }
    }

    pub fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.selection.range().start;
        self.step_search(|matches| find::next_after(matches, start + 1), window, cx);
    }

    pub fn find_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.selection.range().start;
        self.step_search(|matches| find::previous_before(matches, start), window, cx);
    }

    pub fn end_search(&mut self, cx: &mut Context<Self>) {
        self.search = None;
        self.revision += 1;
        cx.notify();
    }

    fn step_search(
        &mut self,
        pick: impl Fn(&[Range<usize>]) -> Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self
            .search
            .as_ref()
            .and_then(|search| pick(&search.matches))
        {
            Some(index) => self.select_match(index, window, cx),
            None => window.play_system_bell(),
        }
    }

    fn select_match(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self
            .search
            .as_ref()
            .and_then(|search| search.matches.get(index).cloned())
        else {
            return;
        };
        self.select(
            Selection {
                anchor: found.start,
                head: found.end,
            },
            window,
            cx,
        );
    }

    fn matches_for(&self, query: &str) -> Vec<Range<usize>> {
        find::matches(self.buffer.chars(), query, FIND_LIMIT)
    }

    fn refresh_search(&mut self) {
        if let Some(query) = self.search.as_ref().map(|search| search.query.clone()) {
            let matches = self.matches_for(&query);
            self.search = Some(Search { query, matches });
        }
    }

    fn refresh_results(&mut self) {
        self.command = NoteCommand::of(&self.buffer);
        self.total = match self.command {
            Some(NoteCommand::Sum) => {
                let lines = 1..self.buffer.len_lines();
                sum::total(lines.filter_map(|line| self.buffer.line_string(line)))
            }
            _ => None,
        };
        match self.math.update(&self.buffer, &NEVER_CANCELLED) {
            Outcome::Complete => {}
            Outcome::Cancelled => unreachable!("math is never cancelled here"),
        }
    }

    fn stop_blink(&mut self, cx: &mut Context<Self>) {
        self.blink = None;
        self.cursor_visible = true;
        cx.notify();
    }

    fn restart_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.blink = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK_INTERVAL).await;
                let toggled = this.update(cx, |this, cx| {
                    this.cursor_visible = !this.cursor_visible;
                    cx.notify();
                });
                if toggled.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn buffer_mut(&mut self) -> &mut Buffer {
        &mut self.buffer
    }

    pub fn style(&self) -> &EditorStyle {
        &self.style
    }

    pub fn set_style(&mut self, style: EditorStyle, cx: &mut Context<Self>) {
        self.reveal_cursor |= self.style.font_size != style.font_size;
        self.style = style;
        self.goal_column = None;
        cx.notify();
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn scroll_position(&self) -> (Row, Pixels) {
        (self.scroll_anchor, self.scroll_offset)
    }

    pub fn set_frame(&mut self, frame: Frame) {
        self.frame = Some(frame);
    }

    pub fn take_frame(&mut self) -> Option<Frame> {
        self.frame.take()
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer = Buffer::from_text(text);
        self.selection = Selection::caret(0);
        self.marked = None;
        self.goal_column = None;
        self.history = History::default();
        self.scroll_anchor = Row::default();
        self.scroll_offset = px(0.);
        self.frame = None;
        self.command_menu.close();
        self.refresh_results();
        self.refresh_search();
        self.revision += 1;
        cx.notify();
    }

    pub fn place_cursor(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selection = Selection::caret(at.min(self.buffer.len_chars()));
        self.reveal_cursor = true;
        cx.notify();
    }

    pub fn prepare_scroll(&mut self, metrics: &Metrics, height: Pixels, window: &Window) {
        let mut rows = element::rows(&self.buffer, metrics, window);
        let mut anchor = rows.containing(self.scroll_anchor.line, self.scroll_anchor.start);
        let mut offset = self.scroll_offset;
        let line_height = metrics.line_height;
        if std::mem::take(&mut self.reveal_cursor) {
            let cursor = rows.of_char(self.selection.head);
            let full_rows = ((height / line_height).floor() as usize).max(1);
            let gap = match anchor.line == 0 && cursor.line > 0 {
                true => metrics.command_gap,
                false => px(0.),
            };
            let fits_below = rows
                .distance(anchor, cursor, full_rows)
                .is_some_and(|steps| line_height * (steps + 1) as f32 + gap - offset <= height);
            if cursor < anchor || (cursor == anchor && offset > px(0.)) {
                anchor = cursor;
                offset = px(0.);
            } else if !fits_below {
                anchor = cursor;
                let mut covered = metrics.row_height(cursor.line);
                while let Some(previous) = rows.previous(anchor) {
                    covered += metrics.row_height(previous.line);
                    if covered > height {
                        break;
                    }
                    anchor = previous;
                }
                offset = px(0.);
            }
        }
        let key = ScrollLimitKey {
            revision: self.revision,
            wrap_width: metrics.wrap_width,
            font_size: metrics.font_size,
            height,
        };
        let (max_anchor, max_offset) = match &self.scroll_limit {
            Some((cached, anchor, offset)) if *cached == key => (*anchor, *offset),
            _ => {
                let mut last = rows.of_char(self.buffer.len_chars());
                let mut content_below = metrics.row_height(last.line);
                while content_below < height {
                    match rows.previous(last) {
                        Some(previous) => {
                            last = previous;
                            content_below += metrics.row_height(previous.line);
                        }
                        None => break,
                    }
                }
                let limit = (last, (content_below - height).max(px(0.)));
                self.scroll_limit = Some((key, limit.0, limit.1));
                limit
            }
        };
        if (anchor, offset) > (max_anchor, max_offset) {
            anchor = max_anchor;
            offset = max_offset;
        }
        self.scroll_anchor = anchor;
        self.scroll_offset = offset;
    }

    fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = range.start + text.chars().count();
        self.replace_and_select(range, text, Selection::caret(caret), window, cx);
    }

    fn replace_and_select(
        &mut self,
        range: Range<usize>,
        text: &str,
        after: Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = Edit {
            start: range.start,
            removed: self.buffer.slice(range),
            inserted: text.to_owned(),
            before: self.selection,
            after,
        };
        edit.apply_to(&mut self.buffer);
        self.history.record(edit, Instant::now());
        self.selection = after;
        self.edited(window, cx);
        self.command_menu.typed(self.typed_command().as_deref());
    }

    fn typed_command(&self) -> Option<String> {
        if !self.selection.is_empty() {
            return None;
        }
        let head = self.selection.head;
        let line = self.buffer.char_to_line(head);
        let column = head - self.buffer.line_to_char(line);
        let fits = column <= COMMAND_MAX_CHARS && self.buffer.line_len_chars(line) == Some(column);
        fits.then(|| self.buffer.line_string(line)).flatten()
    }

    fn previous_command(&mut self, _: &PreviousCommand, _: &mut Window, cx: &mut Context<Self>) {
        self.command_menu.select_previous();
        cx.notify();
    }

    fn next_command(&mut self, _: &NextCommand, _: &mut Window, cx: &mut Context<Self>) {
        self.command_menu.select_next();
        cx.notify();
    }

    fn dismiss_commands(&mut self, _: &DismissCommands, _: &mut Window, cx: &mut Context<Self>) {
        self.command_menu.dismiss();
        cx.notify();
    }

    fn run_command(&mut self, _: &RunCommand, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(command) = self.command_menu.selected() {
            self.apply_command(command, window, cx);
        }
    }

    pub fn apply_command(
        &mut self,
        command: NoteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line = self.buffer.char_to_line(self.selection.head);
        let applied = command.apply(&self.buffer.to_string(), line);
        self.history.seal();
        self.replace_and_select(
            0..self.buffer.len_chars(),
            &applied.text,
            Selection::caret(applied.caret),
            window,
            cx,
        );
        self.history.seal();
    }

    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_column = None;
        self.reveal_cursor = true;
        self.refresh_results();
        self.refresh_search();
        self.revision += 1;
        self.restart_blink(window, cx);
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(EditorEvent::Edited);
        cx.notify();
    }

    fn select(&mut self, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = selection;
        self.goal_column = None;
        self.reveal_cursor = true;
        self.command_menu.close();
        self.history.seal();
        self.restart_blink(window, cx);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn move_head(&mut self, to: usize, extend: bool, window: &mut Window, cx: &mut Context<Self>) {
        let anchor = if extend { self.selection.anchor } else { to };
        self.select(Selection { anchor, head: to }, window, cx);
    }

    fn move_vertically(
        &mut self,
        up: bool,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(metrics) = self.layout().map(|layout| layout.metrics) else {
            return;
        };
        let head = if extend || self.selection.is_empty() {
            self.selection.head
        } else if up {
            self.selection.range().start
        } else {
            self.selection.range().end
        };
        let mut rows = element::rows(&self.buffer, &metrics, window);
        let row = rows.of_char(head);
        let goal = self
            .goal_column
            .unwrap_or(rows.indent(row) + head - self.buffer.line_to_char(row.line) - row.start);
        let target = if up {
            rows.previous(row)
        } else {
            rows.next(row)
        };
        let to = match target {
            Some(target) => {
                let end = rows.end(target);
                let last = if rows.is_last_in_line(target) {
                    end
                } else {
                    end - 1
                };
                let column = goal.saturating_sub(rows.indent(target));
                self.buffer.line_to_char(target.line) + (target.start + column).min(last)
            }
            None if up => 0,
            None => self.buffer.len_chars(),
        };
        drop(rows);
        self.move_head(to, extend, window, cx);
        self.goal_column = Some(goal);
    }

    fn delete_back_to(
        &mut self,
        target: impl Fn(&Buffer, usize) -> usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = if self.selection.is_empty() {
            target(&self.buffer, self.selection.head)..self.selection.head
        } else {
            self.selection.range()
        };
        if range.is_empty() {
            window.play_system_bell();
            return;
        }
        self.replace(range, "", window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_back_to(motion::previous_boundary, window, cx);
    }

    fn delete_word_backward(
        &mut self,
        _: &DeleteWordBackward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_back_to(motion::previous_word, window, cx);
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_back_to(
            |buffer, at| match motion::line_start(buffer, at) {
                start if start == at => motion::previous_boundary(buffer, at),
                start => start,
            },
            window,
            cx,
        );
    }

    fn delete_forward(&mut self, _: &DeleteForward, window: &mut Window, cx: &mut Context<Self>) {
        let range = if self.selection.is_empty() {
            self.selection.head..motion::next_boundary(&self.buffer, self.selection.head)
        } else {
            self.selection.range()
        };
        if range.is_empty() {
            window.play_system_bell();
            return;
        }
        self.replace(range, "", window, cx);
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let line = self.buffer.char_to_line(range.start);
        let column = range.start - self.buffer.line_to_char(line);
        let text = self.list_line(line);
        let starts_item = self.command == Some(NoteCommand::List)
            && column > 0
            && text
                .as_ref()
                .is_some_and(|text| !text.trim().is_empty() && lists::parse(text).is_none());
        match text.and_then(|text| lists::enter(&text, column)) {
            None if starts_item => {
                let item = format!("\n{}", lists::empty_checkbox());
                self.replace(range, &item, window, cx)
            }
            Some(Enter::Continue(prefix)) => {
                self.replace(range, &format!("\n{prefix}"), window, cx)
            }
            Some(Enter::Replace(replacement)) if self.selection.is_empty() => {
                self.replace_in_line(line, replacement, window, cx)
            }
            _ => self.replace(range, "\n", window, cx),
        }
    }

    fn insert_tab(&mut self, _: &InsertTab, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.buffer.char_to_line(self.selection.head);
        match self.list_line(line).and_then(|text| lists::indent(&text)) {
            Some(replacement) => self.replace_in_line(line, replacement, window, cx),
            None => self.replace(self.selection.range(), INDENT, window, cx),
        }
    }

    fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.buffer.char_to_line(self.selection.head);
        let outdented = self
            .buffer
            .line_string(line)
            .and_then(|text| lists::outdent(&text));
        match outdented {
            Some(replacement) => self.replace_in_line(line, replacement, window, cx),
            None => window.play_system_bell(),
        }
    }

    fn toggle_bold(&mut self, _: &ToggleBold, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_emphasis(BOLD_MARKER, window, cx);
    }

    fn toggle_italic(&mut self, _: &ToggleItalic, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_emphasis(ITALIC_MARKER, window, cx);
    }

    fn toggle_emphasis(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let width = marker.chars().count();
        let after_end = (range.end + width).min(self.buffer.len_chars());
        let edit = toggle_emphasis(
            &self
                .buffer
                .slice(range.start.saturating_sub(width)..range.start),
            &self.buffer.slice(range.clone()),
            &self.buffer.slice(range.end..after_end),
            range.start,
            marker,
        );
        let after = Selection {
            anchor: edit.selection.start,
            head: edit.selection.end,
        };
        self.replace_and_select(edit.replaced, &edit.text, after, window, cx);
    }

    fn run_menu_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selection.range();
        match command {
            Command::Replace(guess) => self.replace(selected, &guess, window, cx),
            Command::LookUp => {
                if let Some(baseline) = self
                    .layout()
                    .and_then(|layout| layout.baseline_for_char(selected.start))
                {
                    let view = native_window::retained_content_view(window);
                    context_menu::look_up(&view, &self.buffer.slice(selected), baseline);
                }
            }
            Command::Cut => self.cut(&Cut, window, cx),
            Command::Copy => self.copy(&Copy, window, cx),
            Command::Paste => self.paste(&Paste, window, cx),
            Command::Bold => self.toggle_bold(&ToggleBold, window, cx),
            Command::Italic => self.toggle_italic(&ToggleItalic, window, cx),
        }
    }

    fn toggle_checkbox(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(replacement) = self.list_line(line).and_then(|text| lists::toggle(&text)) {
            self.replace_in_line(line, replacement, window, cx);
            self.reveal_cursor = false;
        }
    }

    fn menu_context(&self) -> MenuContext {
        let selected = self.selection.range();
        let text = self.buffer.slice(selected.clone());
        let single_word = !text.trim().is_empty()
            && !text.contains('\n')
            && text.chars().count() <= LOOK_UP_MAX_CHARS;
        MenuContext {
            has_selection: !selected.is_empty(),
            look_up: single_word.then(|| text.clone()),
            guesses: single_word.then(|| self.guesses(selected)).flatten(),
        }
    }

    fn guesses(&self, word: Range<usize>) -> Option<Vec<String>> {
        let line = self.buffer.char_to_line(word.start);
        let text = self.list_line(line)?;
        let line_start = self.buffer.line_to_char(line);
        let bytes = byte_at_char(&text, word.start - line_start)
            ..byte_at_char(&text, word.end - line_start);
        self.spelling.guesses(&text, bytes)
    }

    fn link_at(&self, at: usize) -> Option<String> {
        let line = self.buffer.char_to_line(at);
        let text = self.list_line(line)?;
        markdown::link_at(
            &text,
            byte_at_char(&text, at - self.buffer.line_to_char(line)),
        )
    }

    fn list_line(&self, line: usize) -> Option<String> {
        match self.is_math() {
            true => None,
            false => self.buffer.line_string(line),
        }
    }

    fn list_shortcut(&self, range: &Range<usize>, text: &str) -> Option<Replacement> {
        if !range.is_empty() || !LIST_SHORTCUT_TRIGGERS.contains(&text) || self.is_math() {
            return None;
        }
        let line_start = self
            .buffer
            .line_to_char(self.buffer.char_to_line(range.start));
        if range.start - line_start > LIST_SHORTCUT_MAX_CHARS {
            return None;
        }
        let typed = self.buffer.slice(line_start..range.start) + text;
        lists::shortcut(&typed).map(|replacement| Replacement {
            range: line_start..range.start,
            text: replacement.text,
        })
    }

    fn replace_in_line(
        &mut self,
        line: usize,
        replacement: Replacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line_start = self.buffer.line_to_char(line);
        let range = line_start + replacement.range.start..line_start + replacement.range.end;
        let inserted = replacement.text.chars().count();
        let moved = |at: usize| {
            if at >= range.end {
                at + inserted - range.len()
            } else if at > range.start {
                range.start + inserted
            } else {
                at
            }
        };
        let after = Selection {
            anchor: moved(self.selection.anchor),
            head: moved(self.selection.head),
        };
        self.replace_and_select(range, &replacement.text, after, window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selection.is_empty() {
            motion::previous_boundary(&self.buffer, self.selection.head)
        } else {
            self.selection.range().start
        };
        self.move_head(to, false, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selection.is_empty() {
            motion::next_boundary(&self.buffer, self.selection.head)
        } else {
            self.selection.range().end
        };
        self.move_head(to, false, window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(true, false, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(false, false, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::previous_boundary(&self.buffer, self.selection.head);
        self.move_head(to, true, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::next_boundary(&self.buffer, self.selection.head);
        self.move_head(to, true, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(true, true, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(false, true, window, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::previous_word(&self.buffer, self.selection.head);
        self.move_head(to, false, window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::next_word(&self.buffer, self.selection.head);
        self.move_head(to, false, window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = motion::previous_word(&self.buffer, self.selection.head);
        self.move_head(to, true, window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = motion::next_word(&self.buffer, self.selection.head);
        self.move_head(to, true, window, cx);
    }

    fn line_start(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::line_start(&self.buffer, self.selection.head);
        self.move_head(to, false, window, cx);
    }

    fn line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::line_end(&self.buffer, self.selection.head);
        self.move_head(to, false, window, cx);
    }

    fn select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = motion::line_start(&self.buffer, self.selection.head);
        self.move_head(to, true, window, cx);
    }

    fn select_line_end(&mut self, _: &SelectLineEnd, window: &mut Window, cx: &mut Context<Self>) {
        let to = motion::line_end(&self.buffer, self.selection.head);
        self.move_head(to, true, window, cx);
    }

    fn document_start(&mut self, _: &DocumentStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_head(0, false, window, cx);
    }

    fn document_end(&mut self, _: &DocumentEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_head(self.buffer.len_chars(), false, window, cx);
    }

    fn select_document_start(
        &mut self,
        _: &SelectDocumentStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_head(0, true, window, cx);
    }

    fn select_document_end(
        &mut self,
        _: &SelectDocumentEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_head(self.buffer.len_chars(), true, window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        let all = Selection {
            anchor: 0,
            head: self.buffer.len_chars(),
        };
        self.select(all, window, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            let text = self.buffer.slice(self.selection.range());
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            let range = self.selection.range();
            cx.write_to_clipboard(ClipboardItem::new_string(self.buffer.slice(range.clone())));
            self.replace(range, "", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let range = self.selection.range();
            let becomes_items = self.command == Some(NoteCommand::List) && text.contains('\n');
            let text = match becomes_items {
                true => {
                    let starts_line = motion::column(&self.buffer, range.start) == 0;
                    lists::as_pasted_checkboxes(&text, starts_line)
                }
                false => text,
            };
            self.history.seal();
            self.replace(range, &text, window, cx);
            self.history.seal();
        }
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.history.undo();
        self.apply_from_history(edit, window, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.history.redo();
        self.apply_from_history(edit, window, cx);
    }

    fn apply_from_history(
        &mut self,
        edit: Option<Edit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = edit else {
            window.play_system_bell();
            return;
        };
        edit.apply_to(&mut self.buffer);
        self.selection = edit.after;
        self.marked = None;
        self.command_menu.close();
        self.edited(window, cx);
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(line) = self
            .layout()
            .and_then(|layout| layout.checkbox_at(event.position))
        {
            self.toggle_checkbox(line, window, cx);
            return;
        }
        let Some(at) = self.char_for_point(event.position) else {
            return;
        };
        if event.modifiers.platform
            && let Some(url) = self.link_at(at)
        {
            cx.open_url(&url);
            return;
        }
        self.is_selecting = true;
        window.focus(&self.focus_handle, cx);
        let picked = match event.click_count {
            2 => Some(motion::word_at(&self.buffer, at)),
            count if count >= 3 => Some(motion::line_at(&self.buffer, at)),
            _ => None,
        };
        match picked {
            Some(range) => self.select(
                Selection {
                    anchor: range.start,
                    head: range.end,
                },
                window,
                cx,
            ),
            None => self.move_head(at, event.modifiers.shift, window, cx),
        }
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        if let Some(at) = self.char_for_point(event.position) {
            let range = self.selection.range();
            if !(range.start..=range.end).contains(&at) || range.is_empty() {
                let word = motion::word_at(&self.buffer, at);
                let picked = if word.is_empty() { at..at } else { word };
                self.select(
                    Selection {
                        anchor: picked.start,
                        head: picked.end,
                    },
                    window,
                    cx,
                );
            }
        }
        let view = native_window::retained_content_view(window);
        let position = event.position;
        let context = self.menu_context();
        cx.spawn_in(window, async move |this, cx| {
            let Some(command) = context_menu::pop_up(&view, position, context) else {
                return;
            };
            this.update_in(cx, |editor, window, cx| {
                editor.run_menu_command(command, window, cx)
            })
            .expect("the editor lives as long as its window");
        })
        .detach();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if let Some(at) = self.char_for_point(event.position) {
            self.move_head(at, true, window, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(metrics) = self.layout().map(|layout| layout.metrics) else {
            return;
        };
        let mut rows = element::rows(&self.buffer, &metrics, window);
        let mut anchor = rows.containing(self.scroll_anchor.line, self.scroll_anchor.start);
        let mut offset = self.scroll_offset - event.delta.pixel_delta(metrics.line_height).y;
        while offset < px(0.) {
            match rows.previous(anchor) {
                Some(previous) => {
                    anchor = previous;
                    offset += metrics.row_height(previous.line);
                }
                None => offset = px(0.),
            }
        }
        while offset >= metrics.row_height(anchor.line) {
            match rows.next(anchor) {
                Some(next) => {
                    offset -= metrics.row_height(anchor.line);
                    anchor = next;
                }
                None => offset = px(0.),
            }
        }
        self.scroll_anchor = anchor;
        self.scroll_offset = offset;
        cx.notify();
    }

    fn char_for_point(&self, position: Point<Pixels>) -> Option<usize> {
        self.layout()?.char_for_point(position)
    }

    fn utf16_range(&self, range: &Range<usize>) -> Range<usize> {
        self.buffer.char_to_utf16(range.start)..self.buffer.char_to_utf16(range.end)
    }

    fn char_range(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.buffer.utf16_to_char(range_utf16.start)..self.buffer.utf16_to_char(range_utf16.end)
    }

    fn input_range(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        range_utf16
            .map(|range| self.char_range(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.range())
    }
}

fn byte_at_char(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(byte, _)| byte)
}

fn chars_within_utf16(text: &str, utf16_len: usize) -> usize {
    let mut units = 0;
    text.chars()
        .take_while(|character| {
            units += character.len_utf16();
            units <= utf16_len
        })
        .count()
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.char_range(&range_utf16);
        actual_range.replace(self.utf16_range(&range));
        Some(self.buffer.slice(range))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_range(&self.selection.range()),
            reversed: self.selection.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.utf16_range(range))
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
        if let Some(command) = self.command_menu.numbered(text) {
            self.marked = None;
            self.apply_command(command, window, cx);
            return;
        }
        let range = self.input_range(range_utf16);
        self.marked = None;
        match self.list_shortcut(&range, text) {
            Some(shortcut) => self.replace(shortcut.range, &shortcut.text, window, cx),
            None => self.replace(range, text, window, cx),
        }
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
        let inserted = text.chars().count();
        let after = match new_selected_range_utf16 {
            Some(selected) => Selection {
                anchor: range.start + chars_within_utf16(text, selected.start),
                head: range.start + chars_within_utf16(text, selected.end),
            },
            None => Selection::caret(range.start + inserted),
        };
        self.marked = (inserted > 0).then(|| range.start..range.start + inserted);
        self.replace_and_select(range, text, after, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.char_range(&range_utf16);
        let layout = self.layout()?;
        let start = layout.position_for_char(range.start)?;
        let end = layout
            .position_for_char(range.end)
            .filter(|end| end.y == start.y && end.x > start.x)
            .map_or(start.x + layout.metrics.char_width, |end| end.x);
        Some(Bounds::new(
            start,
            size(end - start.x, layout.metrics.line_height),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.char_for_point(point)?;
        Some(self.buffer.char_to_utf16(at))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.char_range(&range_utf16);
        let selection = Selection {
            anchor: range.start,
            head: range.end,
        };
        self.select(selection, window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.len_utf16())
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(match self.command_menu.is_open() {
                true => COMMANDS_CONTEXT,
                false => CONTEXT,
            })
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete_forward))
            .on_action(cx.listener(Self::delete_word_backward))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::insert_tab))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::line_start))
            .on_action(cx.listener(Self::line_end))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::document_start))
            .on_action(cx.listener(Self::document_end))
            .on_action(cx.listener(Self::select_document_start))
            .on_action(cx.listener(Self::select_document_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::toggle_bold))
            .on_action(cx.listener(Self::toggle_italic))
            .on_action(cx.listener(Self::previous_command))
            .on_action(cx.listener(Self::next_command))
            .on_action(cx.listener(Self::run_command))
            .on_action(cx.listener(Self::dismiss_commands))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(EditorElement::new(cx.entity()))
    }
}
