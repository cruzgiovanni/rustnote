use crate::editor::{Editor, EditorEvent};
use crate::element::PADDING_X;
use crate::native_window;
use crate::note_list::{Card, ListContent, ListKind, NoteList, NoteListEvent};
use crate::preferences::{self, Preferences};
use crate::search_field::{SearchEvent, SearchField};
use crate::style::{Palette, SYSTEM_FONT};
use gpui::{
    App, Context, Entity, Focusable, FontWeight, InvalidKeystrokeError, KeyBinding, MouseButton,
    MouseDownEvent, PromptButton, PromptLevel, Subscription, Task, Window, actions, div,
    prelude::*, px,
};
use rustnote_core::buffer::Buffer;
use rustnote_core::commands::NoteCommand;
use rustnote_core::export::{ExportFormat, export};
use rustnote_core::keymap::{Action, Keymap};
use rustnote_core::settings::FontSize;
use rustnote_core::state::State;
use rustnote_core::store::{NoteMeta, Store};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const TITLEBAR_HEIGHT: f32 = 28.;

const SAVE_DELAY: Duration = Duration::from_millis(400);
const EXPORT_NAME_MAX_CHARS: usize = 60;
const UNTITLED: &str = "Untitled";
const DELETED_MESSAGE: &str = "Note deleted";
const UNDO_TITLE: &str = "Undo";
const TOAST_DURATION: Duration = Duration::from_secs(3);
const TOAST_MARGIN: f32 = 16.;
const TOAST_RADIUS: f32 = 8.;
const TOAST_FONT_SIZE: f32 = 12.;
const TOAST_BORDER: f32 = 0.1;
const TOAST_TEXT_OPACITY: f32 = 0.7;
const FIND_CONTEXT: &str = "FindBar";
const FIND_BAR_PADDING_X: f32 = 16.;
const FIND_BAR_PADDING_BOTTOM: f32 = 6.;

actions!(
    rustnote,
    [
        NewNote,
        DeleteNote,
        PreviousNote,
        NextNote,
        ShowNotes,
        ShowTrash,
        ExportNote,
        EmptyTrash,
        TogglePin,
        Find,
        FindNext,
        FindPrevious,
        CloseFind,
        MakeTextBigger,
        MakeTextSmaller
    ]
);

pub fn key_bindings(keymap: &Keymap, cx: &App) -> Result<Vec<KeyBinding>, InvalidKeystrokeError> {
    let mut bindings = [
        (Action::NewNote, Box::new(NewNote) as Box<dyn gpui::Action>),
        (Action::DeleteNote, Box::new(DeleteNote)),
        (Action::PreviousNote, Box::new(PreviousNote)),
        (Action::NextNote, Box::new(NextNote)),
        (Action::ShowNotes, Box::new(ShowNotes)),
        (Action::ShowTrash, Box::new(ShowTrash)),
        (Action::ExportNote, Box::new(ExportNote)),
    ]
    .into_iter()
    .map(|(action, handler)| {
        let chord = keymap.chord(action).to_string();
        KeyBinding::load(&chord, handler, None, false, None, cx)
    })
    .collect::<Result<Vec<_>, _>>()?;
    bindings.extend([
        KeyBinding::new("cmd-=", MakeTextBigger, None),
        KeyBinding::new("cmd-+", MakeTextBigger, None),
        KeyBinding::new("cmd--", MakeTextSmaller, None),
        KeyBinding::new("cmd-f", Find, None),
        KeyBinding::new("cmd-g", FindNext, None),
        KeyBinding::new("shift-cmd-g", FindPrevious, None),
        KeyBinding::new("enter", FindNext, Some(FIND_CONTEXT)),
        KeyBinding::new("shift-enter", FindPrevious, Some(FIND_CONTEXT)),
        KeyBinding::new("escape", CloseFind, Some(FIND_CONTEXT)),
    ]);
    Ok(bindings)
}

pub struct Library {
    store: Store,
    notes: Vec<String>,
    current: usize,
    first_text: String,
    state: State,
    problems: Vec<String>,
}

impl Library {
    pub fn open(store: Store) -> io::Result<Self> {
        let mut problems = Vec::new();
        let state = State::load(&State::path_in(store.root())).unwrap_or_else(|error| {
            problems.push(format!("could not read the saved window state: {error}"));
            State::default()
        });
        let mut notes = ordered_ids(store.list()?, &state);
        if notes.is_empty() {
            notes.push(store.create()?);
        }
        let last = state
            .last_note
            .as_ref()
            .and_then(|last| notes.iter().position(|note| note == last))
            .unwrap_or(0);
        let (readable, unreadable) = store.first_readable(&notes, last);
        problems.extend(unreadable);
        let (current, first_text) = match readable {
            Some(found) => found,
            None => {
                notes.insert(0, store.create()?);
                (0, String::new())
            }
        };
        Ok(Self {
            store,
            notes,
            current,
            first_text,
            state,
            problems,
        })
    }
}

fn ordered_ids(mut entries: Vec<NoteMeta>, state: &State) -> Vec<String> {
    state.pinned_first(&mut entries, |note| &note.id);
    entries.into_iter().map(|note| note.id).collect()
}

fn keeping_open_note(mut listed: Vec<String>, open: &str) -> (Vec<String>, usize) {
    match listed.iter().position(|note| note == open) {
        Some(index) => (listed, index),
        None => {
            listed.insert(0, open.to_owned());
            (listed, 0)
        }
    }
}

struct Panel {
    list: Entity<NoteList>,
    _events: Subscription,
}

struct FindBar {
    field: Entity<SearchField>,
    _events: Subscription,
}

struct Deleted {
    id: String,
    pinned: bool,
}

struct Toast {
    restorable: Option<Deleted>,
    _dismiss: Task<()>,
}

pub struct Workspace {
    store: Arc<Store>,
    notes: Vec<String>,
    current: usize,
    editor: Entity<Editor>,
    panel: Option<Panel>,
    find_bar: Option<FindBar>,
    toast: Option<Toast>,
    state: State,
    state_revision: u64,
    pending_state: Option<Task<()>>,
    palette: Palette,
    problems: Vec<String>,
    error: Option<String>,
    revision: u64,
    saved_revision: u64,
    pending_save: Option<Task<()>>,
    _subscriptions: [Subscription; 5],
}

impl Workspace {
    pub fn new(library: Library, window: &mut Window, cx: &mut Context<Self>) -> Self {
        preferences::set_appearance(window.appearance(), cx);
        let preferences = cx.global::<Preferences>();
        let (style, problems) = (preferences.style(), preferences.problems());
        native_window::show_shadow(window, preferences.settings().window_shadow);
        let editor = cx.new(|cx| Editor::new(style, window, cx));
        let cursor = library.state.cursor;
        editor.update(cx, |editor, cx| {
            editor.set_text(&library.first_text, cx);
            editor.place_cursor(cursor, cx);
        });
        window.focus(&editor.focus_handle(cx), cx);
        let edited = cx.subscribe(&editor, |this, _, event: &EditorEvent, cx| match event {
            EditorEvent::Edited => this.schedule_save(cx),
        });
        let quitting = cx.on_app_quit(|this, cx| {
            if let Err(error) = this.save(cx) {
                eprintln!("rustnote: could not save the note before quitting: {error}");
            }
            if let Err(error) = this.remember(cx) {
                eprintln!("rustnote: could not remember the open note: {error}");
            }
            async {}
        });
        native_window::paint_background(window, style.palette.background);
        let restyle = cx.observe_global_in::<Preferences>(window, Self::apply_preferences);
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            preferences::set_appearance(window.appearance(), cx);
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && this.panel.is_none() {
                this.purge_or_report(cx);
            }
        });
        Self {
            store: Arc::new(library.store),
            notes: library.notes,
            current: library.current,
            editor,
            panel: None,
            find_bar: None,
            toast: None,
            state: library.state,
            state_revision: 0,
            pending_state: None,
            palette: style.palette,
            problems,
            error: (!library.problems.is_empty()).then(|| library.problems.join("\n")),
            revision: 0,
            saved_revision: 0,
            pending_save: None,
            _subscriptions: [edited, quitting, restyle, appearance, activation],
        }
    }

    fn apply_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let preferences = cx.global::<Preferences>();
        let style = preferences.style();
        self.problems = preferences.problems();
        if self.palette.background != style.palette.background {
            native_window::paint_background(window, style.palette.background);
        }
        native_window::show_shadow(window, preferences.settings().window_shadow);
        self.palette = style.palette;
        self.editor
            .update(cx, |editor, cx| editor.set_style(style, cx));
        if let Some(panel) = &self.panel {
            panel
                .list
                .update(cx, |list, cx| list.set_palette(style.palette, cx));
        }
        if let Some(bar) = &self.find_bar {
            bar.field
                .update(cx, |field, cx| field.set_palette(style.palette, cx));
        }
        cx.notify();
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.pending_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            if let Some(this) = this.upgrade() {
                let writing = this.update(cx, |this, cx| this.write_in_background(cx));
                let written = writing.await;
                this.update(cx, |this, cx| this.finish_save(written, cx));
            }
        }));
    }

    fn write_in_background(&self, cx: &mut Context<Self>) -> Task<io::Result<u64>> {
        let (store, revision) = (Arc::clone(&self.store), self.revision);
        let id = self.notes[self.current].clone();
        let buffer = self.editor.read(cx).buffer().clone();
        cx.background_spawn(async move {
            store.write_revision(&id, revision, |writer| buffer.write_to(writer))?;
            Ok(revision)
        })
    }

    fn finish_save(&mut self, written: io::Result<u64>, cx: &mut Context<Self>) {
        self.error = match written {
            Ok(revision) => {
                self.mark_saved(revision, cx);
                None
            }
            Err(error) => Some(format!("could not save this note: {error}")),
        };
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        if self.revision == self.saved_revision {
            return Ok(());
        }
        let buffer = self.editor.read(cx).buffer();
        let id = &self.notes[self.current];
        self.store
            .write_revision(id, self.revision, |writer| buffer.write_to(writer))?;
        self.mark_saved(self.revision, cx);
        Ok(())
    }

    fn mark_saved(&mut self, revision: u64, cx: &mut Context<Self>) {
        self.saved_revision = revision;
        self.editor.update(cx, |editor, _| {
            if editor.buffer().needs_compaction() {
                editor.buffer_mut().compact();
            }
        });
    }

    fn leave_current_note(&mut self, cx: &mut Context<Self>) -> bool {
        self.pending_save = None;
        match self.save(cx) {
            Ok(()) => true,
            Err(error) => {
                self.report(
                    format!("could not save this note, staying on it: {error}"),
                    cx,
                );
                false
            }
        }
    }

    fn report(&mut self, message: String, cx: &mut Context<Self>) {
        self.error = Some(message);
        cx.notify();
    }

    fn purge_expired(&self, cx: &App) -> io::Result<()> {
        let retention = cx.global::<Preferences>().settings().trash_retention;
        if let Some(duration) = retention.duration() {
            self.store.delete_expired(duration, SystemTime::now())?;
        }
        Ok(())
    }

    fn purge_or_report(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.purge_expired(cx) {
            self.report(format!("could not clean up the trash: {error}"), cx);
        }
    }

    fn reload_notes(&mut self) -> io::Result<()> {
        let listed = ordered_ids(self.store.list()?, &self.state);
        (self.notes, self.current) = keeping_open_note(listed, &self.notes[self.current]);
        Ok(())
    }

    fn remember(&mut self, cx: &App) -> io::Result<()> {
        self.update_state(cx);
        self.save_state()
    }

    fn remember_soon(&mut self, cx: &mut Context<Self>) {
        self.update_state(cx);
        self.state_revision += 1;
        let (store, revision) = (Arc::clone(&self.store), self.state_revision);
        let state = self.state.clone();
        self.pending_state = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let writing = cx.background_spawn(async move { store.write_state(&state, revision) });
            if let (Err(error), Some(this)) = (writing.await, this.upgrade()) {
                this.update(cx, |this, cx| {
                    this.report(format!("could not remember the open note: {error}"), cx);
                });
            }
        }));
    }

    fn update_state(&mut self, cx: &App) {
        self.state.last_note = Some(self.notes[self.current].clone());
        self.state.cursor = self.editor.read(cx).selection().head;
    }

    fn save_state(&mut self) -> io::Result<()> {
        self.state_revision += 1;
        self.store.write_state(&self.state, self.state_revision)
    }

    fn toggle_pin(&mut self, _: &TogglePin, window: &mut Window, cx: &mut Context<Self>) {
        let id = match &self.panel {
            None => Some(self.notes[self.current].clone()),
            Some(panel) => {
                let list = panel.list.read(cx);
                match list.kind() {
                    ListKind::Notes => list.selected_id().map(str::to_owned),
                    ListKind::Trash => None,
                }
            }
        };
        match id {
            Some(id) => self.set_pinned(&id, !self.state.is_pinned(&id), cx),
            None => window.play_system_bell(),
        }
    }

    fn set_pinned(&mut self, id: &str, pinned: bool, cx: &mut Context<Self>) {
        self.state.set_pinned(id, pinned);
        let saved = self.save_state().and_then(|()| self.reload_notes());
        if let Err(error) = saved {
            self.report(format!("could not pin that note: {error}"), cx);
            return;
        }
        let notes_list = self
            .panel
            .as_ref()
            .map(|panel| panel.list.clone())
            .filter(|list| list.read(cx).kind() == ListKind::Notes);
        if let Some(list) = notes_list {
            match self.notes_content() {
                Ok(content) => list.update(cx, |list, cx| list.set_cards(content.cards, cx)),
                Err(error) => self.report(format!("could not list the notes: {error}"), cx),
            }
        }
        cx.notify();
    }

    fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.leave_current_note(cx) {
            return;
        }
        let Some(index) = self.notes.iter().position(|note| note == id) else {
            self.report("that note no longer exists".to_owned(), cx);
            return;
        };
        match self.store.read(id) {
            Ok(text) => {
                self.current = index;
                self.error = None;
                self.editor
                    .update(cx, |editor, cx| editor.set_text(&text, cx));
                self.remember_soon(cx);
            }
            Err(error) => self.error = Some(format!("could not open that note: {error}")),
        }
        self.close_panel(window, cx);
    }

    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel.is_some() {
            window.play_system_bell();
            return;
        }
        let field = match &self.find_bar {
            Some(bar) => bar.field.clone(),
            None => {
                let palette = self.palette;
                let field = cx.new(|cx| SearchField::new(palette, cx));
                let events = cx.subscribe_in(
                    &field,
                    window,
                    |this, field, event: &SearchEvent, window, cx| match event {
                        SearchEvent::Changed => {
                            let query = field.read(cx).text().to_owned();
                            this.editor
                                .update(cx, |editor, cx| editor.search(&query, window, cx));
                        }
                    },
                );
                self.find_bar = Some(FindBar {
                    field: field.clone(),
                    _events: events,
                });
                field
            }
        };
        window.focus(&field.focus_handle(cx), cx);
        cx.notify();
    }

    fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        match self.find_bar.is_some() && self.panel.is_none() {
            true => self
                .editor
                .update(cx, |editor, cx| editor.find_next(window, cx)),
            false => self.find(&Find, window, cx),
        }
    }

    fn find_previous(&mut self, _: &FindPrevious, window: &mut Window, cx: &mut Context<Self>) {
        match self.find_bar.is_some() && self.panel.is_none() {
            true => self
                .editor
                .update(cx, |editor, cx| editor.find_previous(window, cx)),
            false => self.find(&Find, window, cx),
        }
    }

    fn close_find(&mut self, _: &CloseFind, window: &mut Window, cx: &mut Context<Self>) {
        self.find_bar = None;
        self.editor.update(cx, |editor, cx| editor.end_search(cx));
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = None;
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    fn new_note(&mut self, _: &NewNote, window: &mut Window, cx: &mut Context<Self>) {
        if !self.leave_current_note(cx) {
            return;
        }
        match self.store.create() {
            Ok(id) => {
                let first_unpinned = self
                    .notes
                    .iter()
                    .take_while(|note| self.state.is_pinned(note))
                    .count();
                self.notes.insert(first_unpinned, id);
                self.current = first_unpinned;
                self.error = None;
                self.editor.update(cx, |editor, cx| editor.set_text("", cx));
                self.remember_soon(cx);
            }
            Err(error) => self.error = Some(format!("could not create a note: {error}")),
        }
        self.close_panel(window, cx);
    }

    fn previous_note(&mut self, _: &PreviousNote, window: &mut Window, cx: &mut Context<Self>) {
        match self.current.checked_sub(1) {
            Some(index) => self.open(&self.notes[index].clone(), window, cx),
            None => window.play_system_bell(),
        }
    }

    fn next_note(&mut self, _: &NextNote, window: &mut Window, cx: &mut Context<Self>) {
        match self.notes.get(self.current + 1) {
            Some(id) => self.open(&id.clone(), window, cx),
            None => window.play_system_bell(),
        }
    }

    fn delete_note(&mut self, _: &DeleteNote, window: &mut Window, cx: &mut Context<Self>) {
        let id = match &self.panel {
            None => Some(self.notes[self.current].clone()),
            Some(panel) => {
                let list = panel.list.read(cx);
                match list.kind() {
                    ListKind::Notes => list.selected_id().map(str::to_owned),
                    ListKind::Trash => None,
                }
            }
        };
        match id {
            Some(id) => self.delete(&id, cx),
            None => window.play_system_bell(),
        }
    }

    fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(message) = self.discard(id, cx) {
            self.report(message, cx);
            return;
        }
        self.error = None;
        if let Some(panel) = &self.panel {
            panel.list.update(cx, |list, cx| list.remove(id, cx));
        }
        let deleted = Deleted {
            id: id.to_owned(),
            pinned: self.state.is_pinned(id),
        };
        self.state.set_pinned(id, false);
        self.remember_soon(cx);
        let went_to_trash = !cx.global::<Preferences>().settings().delete_immediately;
        self.show_toast(went_to_trash.then_some(deleted), cx);
        cx.notify();
    }

    fn show_toast(&mut self, restorable: Option<Deleted>, cx: &mut Context<Self>) {
        let dismiss = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_DURATION).await;
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| {
                    this.toast = None;
                    cx.notify();
                });
            }
        });
        self.toast = Some(Toast {
            restorable,
            _dismiss: dismiss,
        });
    }

    fn undo_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Deleted { id, pinned }) = self.toast.take().and_then(|toast| toast.restorable)
        else {
            return;
        };
        let restored = self.store.restore(&id).and_then(|()| {
            self.state.set_pinned(&id, pinned);
            self.reload_notes()
        });
        match restored {
            Ok(()) => self.open(&id, window, cx),
            Err(error) => self.report(format!("could not bring that note back: {error}"), cx),
        }
    }

    fn empty_trash(&mut self, _: &EmptyTrash, window: &mut Window, cx: &mut Context<Self>) {
        let has_notes = match self.store.trashed_notes() {
            Ok(notes) => !notes.is_empty(),
            Err(error) => {
                self.report(format!("could not read the trash: {error}"), cx);
                return;
            }
        };
        if !has_notes {
            window.play_system_bell();
            return;
        }
        let list = self
            .panel
            .as_ref()
            .map(|panel| panel.list.clone())
            .filter(|list| list.read(cx).kind() == ListKind::Trash);
        self.confirm(
            "Are you sure you want to permanently erase the notes in the Trash?",
            "Empty Trash",
            window,
            cx,
            move |this, cx| match this.store.empty_trash() {
                Ok(_) => {
                    if let Some(list) = list {
                        list.update(cx, |list, cx| list.clear(cx));
                    }
                }
                Err(error) => this.report(format!("could not empty the trash: {error}"), cx),
            },
        );
    }

    fn toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let toast = self.toast.as_ref()?;
        let palette = self.palette;
        let undo = toast.restorable.is_some().then(|| {
            div()
                .id("undo-delete")
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.h1)
                .cursor_pointer()
                .hover(|undo| undo.opacity(0.7))
                .on_click(cx.listener(|this, _, window, cx| this.undo_delete(window, cx)))
                .child(UNDO_TITLE)
        });
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(TOAST_MARGIN))
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(TOAST_RADIUS))
                        .border_1()
                        .border_color(palette.text.alpha(TOAST_BORDER))
                        .shadow_sm()
                        .bg(palette.background)
                        .text_color(palette.text.opacity(TOAST_TEXT_OPACITY))
                        .text_size(px(TOAST_FONT_SIZE))
                        .child(DELETED_MESSAGE)
                        .children(undo),
                ),
        )
    }

    fn discard(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let position = self
            .notes
            .iter()
            .position(|note| note == id)
            .ok_or("that note no longer exists")?;
        let is_current = position == self.current;
        let replacement = if !is_current {
            None
        } else if self.notes.len() == 1 {
            let created = self.store.create().map_err(|error| {
                format!("could not make a new note, so this one was kept: {error}")
            })?;
            Some((created, String::new()))
        } else {
            let next = if position + 1 < self.notes.len() {
                position + 1
            } else {
                position - 1
            };
            let next_id = self.notes[next].clone();
            let text = self.store.read(&next_id).map_err(|error| {
                format!("could not open the next note, so this one was kept: {error}")
            })?;
            Some((next_id, text))
        };
        let immediately = cx.global::<Preferences>().settings().delete_immediately;
        if is_current && !immediately {
            self.save(cx).map_err(|error| {
                format!("could not save this note before deleting it, so it was kept: {error}")
            })?;
        }
        let deleted = match (immediately, is_current) {
            (false, _) => self.store.move_to_trash(id),
            (true, false) => self.store.delete(id),
            (true, true) => self.store.delete_revision(id, self.revision),
        };
        deleted.map_err(|error| format!("could not delete this note: {error}"))?;
        self.notes.remove(position);
        match replacement {
            Some((next_id, text)) => {
                self.pending_save = None;
                self.saved_revision = self.revision;
                if !self.notes.contains(&next_id) {
                    self.notes.insert(0, next_id.clone());
                }
                self.current = self
                    .notes
                    .iter()
                    .position(|note| *note == next_id)
                    .expect("the replacement is in the list");
                self.editor
                    .update(cx, |editor, cx| editor.set_text(&text, cx));
            }
            None if position < self.current => self.current -= 1,
            None => {}
        }
        Ok(())
    }

    fn show_notes(&mut self, _: &ShowNotes, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(ListKind::Notes, window, cx);
    }

    fn show_trash(&mut self, _: &ShowTrash, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(ListKind::Trash, window, cx);
    }

    fn toggle_panel(&mut self, kind: ListKind, window: &mut Window, cx: &mut Context<Self>) {
        let open_kind = self.panel.as_ref().map(|panel| panel.list.read(cx).kind());
        if open_kind == Some(kind) {
            self.close_panel(window, cx);
            return;
        }
        if !self.leave_current_note(cx) {
            return;
        }
        let content = match kind {
            ListKind::Notes => self.notes_content(),
            ListKind::Trash => self.trash_content(cx),
        };
        let content = match content {
            Ok(content) => content,
            Err(error) => {
                self.report(format!("could not list the notes: {error}"), cx);
                return;
            }
        };
        let (store, palette) = (Arc::clone(&self.store), self.palette);
        let list = cx.new(|cx| NoteList::new(content, store, palette, window, cx));
        let events = cx.subscribe_in(&list, window, |this, list, event, window, cx| {
            this.handle_list_event(list.clone(), event, window, cx);
        });
        window.focus(&list.focus_handle(cx), cx);
        if kind == ListKind::Trash {
            self.toast = None;
        }
        self.panel = Some(Panel {
            list,
            _events: events,
        });
        cx.notify();
    }

    fn notes_content(&mut self) -> io::Result<ListContent> {
        let mut entries = self.store.list()?;
        self.state.pinned_first(&mut entries, |note| &note.id);
        let listed = entries.iter().map(|note| note.id.clone()).collect();
        (self.notes, self.current) = keeping_open_note(listed, &self.notes[self.current]);
        Ok(ListContent {
            kind: ListKind::Notes,
            selected_id: Some(self.notes[self.current].clone()),
            cards: entries
                .into_iter()
                .map(|note| Card {
                    pinned: self.state.is_pinned(&note.id),
                    id: note.id,
                    time_ms: note.modified_ms,
                })
                .collect(),
            now_ms: now_ms(),
        })
    }

    fn trash_content(&self, cx: &App) -> io::Result<ListContent> {
        self.purge_expired(cx)?;
        Ok(ListContent {
            kind: ListKind::Trash,
            selected_id: None,
            cards: self
                .store
                .trashed_notes()?
                .into_iter()
                .map(|note| Card {
                    id: note.id,
                    time_ms: note.trashed_ms,
                    pinned: false,
                })
                .collect(),
            now_ms: now_ms(),
        })
    }

    fn handle_list_event(
        &mut self,
        list: Entity<NoteList>,
        event: &NoteListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NoteListEvent::Open(id) => self.open(id, window, cx),
            NoteListEvent::NewNote => self.new_note(&NewNote, window, cx),
            NoteListEvent::Delete(id) => self.delete(id, cx),
            NoteListEvent::TogglePin(id) => self.set_pinned(id, !self.state.is_pinned(id), cx),
            NoteListEvent::Close => self.close_panel(window, cx),
            NoteListEvent::PutBack(id) => {
                let restored = self.store.restore(id).and_then(|()| self.reload_notes());
                match restored {
                    Ok(()) => {
                        self.error = None;
                        list.update(cx, |list, cx| list.remove(id, cx));
                    }
                    Err(error) => {
                        self.error = Some(format!("could not put that note back: {error}"))
                    }
                }
                cx.notify();
            }
            NoteListEvent::DeleteImmediately(id) => {
                let id = id.clone();
                self.confirm(
                    "Are you sure you want to delete this note immediately?",
                    "Delete",
                    window,
                    cx,
                    move |this, cx| match this.store.delete_forever(&id) {
                        Ok(()) => list.update(cx, |list, cx| list.remove(&id, cx)),
                        Err(error) => {
                            this.report(format!("could not delete that note: {error}"), cx)
                        }
                    },
                );
            }
            NoteListEvent::EmptyTrash => self.empty_trash(&EmptyTrash, window, cx),
        }
    }

    fn confirm(
        &mut self,
        message: &str,
        button: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            message,
            Some("You can't undo this action."),
            &[
                PromptButton::Other(button.into()),
                PromptButton::Cancel("Cancel".into()),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0)
                && let Some(this) = this.upgrade()
            {
                this.update(cx, then);
            }
        })
        .detach();
    }

    fn export_note(&mut self, _: &ExportNote, _: &mut Window, cx: &mut Context<Self>) {
        let name = format!(
            "{}.{}",
            export_name(self.editor.read(cx).buffer()),
            ExportFormat::Markdown.extension()
        );
        let directory = self
            .store
            .root()
            .ancestors()
            .find(|path| path.ends_with("Library"))
            .and_then(|library| library.parent())
            .map_or_else(
                || self.store.root().to_path_buf(),
                |home| home.join("Documents"),
            );
        let answer = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(path)) => Ok(path),
                Ok(Err(error)) => Err(format!("could not show the save panel: {error:#}")),
                Err(_) => Err("the save panel closed unexpectedly".to_owned()),
            };
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.finish_export(chosen, cx));
            }
        })
        .detach();
    }

    fn finish_export(&mut self, chosen: Result<Option<PathBuf>, String>, cx: &mut Context<Self>) {
        let path = match chosen {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(message) => {
                self.report(message, cx);
                return;
            }
        };
        let format = match path.extension().and_then(|extension| extension.to_str()) {
            Some(extension) if extension.eq_ignore_ascii_case("txt") => ExportFormat::PlainText,
            _ => ExportFormat::Markdown,
        };
        let exported = export(self.editor.read(cx).buffer(), format, &path);
        self.error = exported
            .err()
            .map(|error| format!("could not export to {}: {error}", path.display()));
        cx.notify();
    }

    fn make_text_bigger(
        &mut self,
        _: &MakeTextBigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_font_size(1, window, cx);
    }

    fn make_text_smaller(
        &mut self,
        _: &MakeTextSmaller,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_font_size(-1, window, cx);
    }

    fn change_font_size(&mut self, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        let points = i32::from(cx.global::<Preferences>().settings().font_size.points()) + step;
        let Some(size) = u16::try_from(points).ok().and_then(FontSize::new) else {
            window.play_system_bell();
            return;
        };
        if let Err(message) = preferences::change(cx, |settings| settings.font_size = size) {
            self.report(message, cx);
        }
    }

    fn banner(&self, message: &str) -> impl IntoElement {
        div()
            .px(px(PADDING_X))
            .py_1()
            .text_sm()
            .bg(self.palette.selection)
            .text_color(self.palette.h1)
            .child(message.to_owned())
    }

    fn titlebar(&self) -> impl IntoElement {
        div().flex_none().h(px(TITLEBAR_HEIGHT)).on_mouse_down(
            MouseButton::Left,
            |event: &MouseDownEvent, window, _| {
                if event.click_count >= 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            },
        )
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.panel {
            Some(panel) => panel.list.clone().into_any_element(),
            None => self.editor.clone().into_any_element(),
        };
        let toast = self.toast(cx);
        let find_bar = self
            .find_bar
            .as_ref()
            .filter(|_| self.panel.is_none())
            .map(|bar| {
                div()
                    .key_context(FIND_CONTEXT)
                    .flex_none()
                    .px(px(FIND_BAR_PADDING_X))
                    .pb(px(FIND_BAR_PADDING_BOTTOM))
                    .child(bar.field.clone())
            });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(SYSTEM_FONT)
            .bg(self.palette.background)
            .text_color(self.palette.text)
            .on_action(cx.listener(Self::new_note))
            .on_action(cx.listener(Self::delete_note))
            .on_action(cx.listener(Self::previous_note))
            .on_action(cx.listener(Self::next_note))
            .on_action(cx.listener(Self::show_notes))
            .on_action(cx.listener(Self::show_trash))
            .on_action(cx.listener(Self::export_note))
            .on_action(cx.listener(Self::empty_trash))
            .on_action(cx.listener(Self::toggle_pin))
            .on_action(cx.listener(Self::find))
            .on_action(cx.listener(Self::find_next))
            .on_action(cx.listener(Self::find_previous))
            .on_action(cx.listener(Self::close_find))
            .on_action(cx.listener(Self::make_text_bigger))
            .on_action(cx.listener(Self::make_text_smaller))
            .child(self.titlebar())
            .children(find_bar)
            .children(self.problems.iter().map(|problem| self.banner(problem)))
            .children(self.error.as_deref().map(|error| self.banner(error)))
            .child(div().flex_1().overflow_hidden().child(content))
            .children(toast)
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

fn export_name(buffer: &Buffer) -> String {
    let first_line = (0..buffer.len_lines())
        .filter_map(|index| buffer.line_string(index))
        .filter(|line| NoteCommand::parse(line).is_none())
        .map(|line| line.trim().trim_start_matches('#').trim().to_owned())
        .find(|line| !line.is_empty());
    let name: String = first_line
        .unwrap_or_default()
        .chars()
        .map(|char| {
            if matches!(char, '/' | ':' | '\\') {
                '-'
            } else {
                char
            }
        })
        .take(EXPORT_NAME_MAX_CHARS)
        .collect();
    match name.trim() {
        "" => UNTITLED.to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_whose_file_vanished_stays_the_open_note() {
        let listed = || vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(keeping_open_note(listed(), "b"), (listed(), 1));
        let (notes, current) = keeping_open_note(listed(), "gone");
        assert_eq!(notes[current], "gone");
        assert_eq!(notes.len(), 3);
        assert_eq!(keeping_open_note(Vec::new(), "gone").0, ["gone"]);
    }

    #[test]
    fn export_names_come_from_the_first_line_with_text() {
        assert_eq!(
            export_name(&Buffer::from_text("\n# Groceries\nmilk")),
            "Groceries"
        );
        assert_eq!(
            export_name(&Buffer::from_text("/math\n# Rent\n1 + 1 =")),
            "Rent"
        );
        assert_eq!(export_name(&Buffer::from_text("a/b: c")), "a-b- c");
        assert_eq!(export_name(&Buffer::from_text("  \n#\n")), UNTITLED);
        let long = "x".repeat(EXPORT_NAME_MAX_CHARS + 10);
        assert_eq!(
            export_name(&Buffer::from_text(&long)).chars().count(),
            EXPORT_NAME_MAX_CHARS
        );
    }
}
