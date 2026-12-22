use crate::dates;
use crate::search_field::{SearchEvent, SearchField};
use crate::style::{FONT_FAMILY, Palette, SYSTEM_FONT};
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, KeyBinding,
    PathBuilder, Pixels, Point, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, Window, actions, canvas, div, point, prelude::*, px, uniform_list,
};
use rustnote_core::store::Store;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

const CONTEXT: &str = "NoteList";

type Preview = Result<Rc<[SharedString]>, SharedString>;
const EMPTY_NOTE: &str = "Empty";
const LIST_PADDING: f32 = 16.;
const CARD_WIDTH: f32 = 176.;
const CARD_HEIGHT: f32 = 168.;
const PREVIEW_OPACITY: f32 = 0.55;
const SELECTED_PREVIEW_OPACITY: f32 = 0.85;
const CARD_FILL: f32 = 0.025;
const HOVERED_CARD_FILL: f32 = 0.045;
const SELECTED_CARD_FILL: f32 = 0.06;
const CARD_BORDER: f32 = 0.06;
const SELECTED_CARD_BORDER: f32 = 0.3;
const CARD_RADIUS: f32 = 10.;
const CARD_PADDING: f32 = 14.;
const GAP: f32 = 12.;
const PREVIEW_BYTES: u64 = 600;
const PREVIEW_LINES: usize = 10;
const PREVIEW_FONT_SIZE: f32 = 12.;
const PREVIEW_LINE_HEIGHT: f32 = 18.;
const SMALL_FONT_SIZE: f32 = 11.;
const CARD_GROUP: &str = "card";
const NEW_NOTE_BUTTON_SIZE: f32 = 40.;
const NEW_NOTE_ICON_SIZE: f32 = 14.;
const CARD_BUTTON_SIZE: f32 = 22.;
const CARD_ICON_SIZE: f32 = 13.;
const ICON_STROKE: f32 = 1.4;
const BUTTON_RADIUS: f32 = 8.;
const BUTTON_HOVER_FILL: f32 = 0.08;
const FOOTER_BUTTON_HEIGHT: f32 = 26.;
const FOOTER_FONT_SIZE: f32 = 12.;
const FOOTER_PADDING_Y: f32 = 12.;

actions!(
    note_list,
    [
        SelectLeft,
        SelectRight,
        SelectAbove,
        SelectBelow,
        OpenSelected,
        DeleteSelected,
        PutBack,
        DeleteImmediately,
        Close
    ]
);

pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(CONTEXT);
    vec![
        KeyBinding::new("left", SelectLeft, context),
        KeyBinding::new("right", SelectRight, context),
        KeyBinding::new("up", SelectAbove, context),
        KeyBinding::new("down", SelectBelow, context),
        KeyBinding::new("enter", OpenSelected, context),
        KeyBinding::new("cmd-backspace", DeleteSelected, context),
        KeyBinding::new("escape", Close, context),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Notes,
    Trash,
}

pub struct Card {
    pub id: String,
    pub time_ms: u128,
    pub pinned: bool,
}

pub enum NoteListEvent {
    Open(String),
    NewNote,
    Delete(String),
    TogglePin(String),
    PutBack(String),
    DeleteImmediately(String),
    EmptyTrash,
    Close,
}

#[derive(Clone, Copy)]
enum CardButton {
    Pin,
    Delete,
}

type IconPath = fn(&mut PathBuilder, &dyn Fn(f32, f32) -> Point<Pixels>);

#[derive(Clone, Copy)]
enum Direction {
    Left,
    Right,
    Above,
    Below,
}

pub struct NoteList {
    kind: ListKind,
    store: Arc<Store>,
    cards: Vec<Card>,
    visible: Vec<usize>,
    previews: HashMap<String, Preview>,
    searchable: HashMap<String, Result<String, String>>,
    selected: usize,
    columns: usize,
    now_ms: u128,
    palette: Palette,
    search: Entity<SearchField>,
    scroll: UniformListScrollHandle,
    _search_events: Subscription,
}

impl EventEmitter<NoteListEvent> for NoteList {}

impl Focusable for NoteList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

pub struct ListContent {
    pub kind: ListKind,
    pub cards: Vec<Card>,
    pub selected_id: Option<String>,
    pub now_ms: u128,
}

impl NoteList {
    pub fn new(
        content: ListContent,
        store: Arc<Store>,
        palette: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ListContent {
            kind,
            cards,
            selected_id,
            now_ms,
        } = content;
        let columns = columns_for(window.viewport_size().width);
        let selected = selected_id
            .and_then(|id| cards.iter().position(|card| card.id == id))
            .unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(selected / columns, ScrollStrategy::Nearest);
        let search = cx.new(|cx| SearchField::new(palette, cx));
        let search_events = cx.subscribe(&search, |this, _, event, cx| match event {
            SearchEvent::Changed => this.filter(cx),
        });
        Self {
            kind,
            store,
            visible: (0..cards.len()).collect(),
            cards,
            previews: HashMap::new(),
            searchable: HashMap::new(),
            selected,
            columns,
            now_ms,
            palette,
            search,
            scroll,
            _search_events: search_events,
        }
    }

    pub fn kind(&self) -> ListKind {
        self.kind
    }

    pub fn selected_id(&self) -> Option<&str> {
        let index = *self.visible.get(self.selected)?;
        Some(&self.cards[index].id)
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        self.palette = palette;
        self.search
            .update(cx, |search, cx| search.set_palette(palette, cx));
        cx.notify();
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let kept = self
            .selected_id()
            .filter(|selected| *selected != id)
            .map(str::to_owned);
        self.cards.retain(|card| card.id != id);
        self.previews.remove(id);
        self.searchable.remove(id);
        self.rebuild(kept, self.selected, cx);
    }

    pub fn set_cards(&mut self, cards: Vec<Card>, cx: &mut Context<Self>) {
        let kept = self.selected_id().map(str::to_owned);
        self.cards = cards;
        self.rebuild(kept, self.selected, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.cards.clear();
        self.previews.clear();
        self.searchable.clear();
        self.rebuild(None, 0, cx);
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let kept = self.selected_id().map(str::to_owned);
        self.rebuild(kept, 0, cx);
    }

    fn rebuild(&mut self, kept: Option<String>, fallback: usize, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().trim().to_lowercase();
        self.visible = (0..self.cards.len())
            .filter(|&index| query.is_empty() || self.matches(index, &query))
            .collect();
        let position = kept.and_then(|id| {
            self.visible
                .iter()
                .position(|&index| self.cards[index].id == id)
        });
        self.selected = reselected(position, fallback, self.visible.len());
        self.scroll
            .scroll_to_item(self.selected / self.columns, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn matches(&mut self, index: usize, query: &str) -> bool {
        let card = &self.cards[index];
        let (store, kind) = (&self.store, self.kind);
        let text = self
            .searchable
            .entry(card.id.clone())
            .or_insert_with(|| read(store, kind, card, u64::MAX).map(|text| text.to_lowercase()));
        match text {
            Ok(text) => text.contains(query),
            Err(_) => true,
        }
    }

    fn preview(&mut self, index: usize) -> Preview {
        let card = &self.cards[index];
        let (store, kind) = (&self.store, self.kind);
        self.previews
            .entry(card.id.clone())
            .or_insert_with(|| {
                read(store, kind, card, PREVIEW_BYTES)
                    .map(|text| {
                        preview_lines(&text)
                            .into_iter()
                            .map(SharedString::from)
                            .collect()
                    })
                    .map_err(SharedString::from)
            })
            .clone()
    }

    fn step(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        match moved(self.selected, self.visible.len(), self.columns, direction) {
            Some(index) => {
                self.selected = index;
                self.scroll
                    .scroll_to_item(index / self.columns, ScrollStrategy::Nearest);
                cx.notify();
            }
            None => window.play_system_bell(),
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.step(Direction::Left, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.step(Direction::Right, window, cx);
    }

    fn select_above(&mut self, _: &SelectAbove, window: &mut Window, cx: &mut Context<Self>) {
        self.step(Direction::Above, window, cx);
    }

    fn select_below(&mut self, _: &SelectBelow, window: &mut Window, cx: &mut Context<Self>) {
        self.step(Direction::Below, window, cx);
    }

    fn open_selected(&mut self, _: &OpenSelected, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_id().map(str::to_owned) else {
            window.play_system_bell();
            return;
        };
        cx.emit(match self.kind {
            ListKind::Notes => NoteListEvent::Open(id),
            ListKind::Trash => NoteListEvent::PutBack(id),
        });
    }

    fn put_back(&mut self, _: &PutBack, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected_id().map(str::to_owned) {
            Some(id) => cx.emit(NoteListEvent::PutBack(id)),
            None => window.play_system_bell(),
        }
    }

    fn delete_immediately(
        &mut self,
        _: &DeleteImmediately,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.selected_id().map(str::to_owned) {
            Some(id) => cx.emit(NoteListEvent::DeleteImmediately(id)),
            None => window.play_system_bell(),
        }
    }

    fn delete_selected(&mut self, _: &DeleteSelected, window: &mut Window, cx: &mut Context<Self>) {
        match (self.kind, self.selected_id().map(str::to_owned)) {
            (ListKind::Trash, Some(id)) => cx.emit(NoteListEvent::DeleteImmediately(id)),
            _ => window.play_system_bell(),
        }
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).text().is_empty() {
            cx.emit(NoteListEvent::Close);
        } else {
            self.search
                .update(cx, |search, cx| search.clear(window, cx));
        }
    }

    fn row(&mut self, row: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let start = row * self.columns;
        let end = (start + self.columns).min(self.visible.len());
        div().w_full().flex().justify_center().child(
            div()
                .flex_none()
                .w(px(grid_width(self.columns)))
                .h(px(CARD_HEIGHT + GAP))
                .pb(px(GAP))
                .flex()
                .gap(px(GAP))
                .children((start..end).map(|position| self.card(position, cx))),
        )
    }

    fn card(&mut self, position: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let palette = self.palette;
        let index = self.visible[position];
        let is_selected = position == self.selected;
        let verb = match self.kind {
            ListKind::Notes => "Edited",
            ListKind::Trash => "Deleted",
        };
        let date = dates::label(verb, self.cards[index].time_ms, self.now_ms);
        let body = match self.preview(index) {
            Ok(lines) if lines.is_empty() => div()
                .italic()
                .text_color(palette.muted)
                .child(EMPTY_NOTE)
                .into_any_element(),
            Ok(lines) => div()
                .flex()
                .flex_col()
                .text_color(palette.text.opacity(if is_selected {
                    SELECTED_PREVIEW_OPACITY
                } else {
                    PREVIEW_OPACITY
                }))
                .children(lines.iter().map(|line| {
                    let line = if line.is_empty() {
                        SharedString::new_static(" ")
                    } else {
                        line.clone()
                    };
                    div().truncate().child(line)
                }))
                .into_any_element(),
            Err(message) => div()
                .text_color(palette.h1)
                .child(message)
                .into_any_element(),
        };
        let (border, fill) = if is_selected {
            (SELECTED_CARD_BORDER, SELECTED_CARD_FILL)
        } else {
            (CARD_BORDER, CARD_FILL)
        };
        let id = self.cards[index].id.clone();
        let kind = self.kind;
        div()
            .id(position)
            .group(CARD_GROUP)
            .flex_none()
            .w(px(CARD_WIDTH))
            .h(px(CARD_HEIGHT))
            .flex()
            .flex_col()
            .p(px(CARD_PADDING))
            .rounded(px(CARD_RADIUS))
            .border_1()
            .border_color(palette.text.alpha(border))
            .bg(palette.text.alpha(fill))
            .when(!is_selected, |card| {
                card.hover(move |card| card.bg(palette.text.alpha(HOVERED_CARD_FILL)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = position;
                if kind == ListKind::Notes {
                    cx.emit(NoteListEvent::Open(id.clone()));
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .font_family(FONT_FAMILY)
                    .text_size(px(PREVIEW_FONT_SIZE))
                    .line_height(px(PREVIEW_LINE_HEIGHT))
                    .child(body),
            )
            .child(
                div()
                    .flex_none()
                    .pt(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(SMALL_FONT_SIZE))
                            .text_color(palette.muted)
                            .child(date),
                    )
                    .when(kind == ListKind::Notes, |footer| {
                        let pinned = self.cards[index].pinned;
                        let pin_color = if pinned { palette.h1 } else { palette.muted };
                        footer.child(
                            div()
                                .flex_none()
                                .flex()
                                .gap(px(2.))
                                .child(self.card_button(
                                    CardButton::Pin,
                                    position,
                                    pinned,
                                    pin_color,
                                    cx,
                                ))
                                .child(self.card_button(
                                    CardButton::Delete,
                                    position,
                                    false,
                                    palette.muted,
                                    cx,
                                )),
                        )
                    }),
            )
    }

    fn card_button(
        &self,
        button: CardButton,
        position: usize,
        always_visible: bool,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = self.palette;
        let id = self.cards[self.visible[position]].id.clone();
        let (name, draw): (&'static str, IconPath) = match button {
            CardButton::Pin => ("pin", pin_icon),
            CardButton::Delete => ("delete", trash_icon),
        };
        div()
            .id((name, position))
            .flex_none()
            .size(px(CARD_BUTTON_SIZE))
            .my(px(-(CARD_BUTTON_SIZE - SMALL_FONT_SIZE) / 2.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(BUTTON_RADIUS / 2.))
            .when(!always_visible, |button| {
                button
                    .opacity(0.)
                    .group_hover(CARD_GROUP, |button| button.opacity(1.))
            })
            .hover(move |button| button.bg(palette.text.alpha(BUTTON_HOVER_FILL)))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(match button {
                    CardButton::Pin => NoteListEvent::TogglePin(id.clone()),
                    CardButton::Delete => NoteListEvent::Delete(id.clone()),
                });
            }))
            .child(icon(CARD_ICON_SIZE, color, draw))
    }

    fn new_note_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let palette = self.palette;
        div()
            .id("new-note")
            .flex_none()
            .size(px(NEW_NOTE_BUTTON_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(BUTTON_RADIUS))
            .hover(move |button| button.bg(palette.text.alpha(BUTTON_HOVER_FILL)))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(NoteListEvent::NewNote)))
            .child(icon(NEW_NOTE_ICON_SIZE, palette.muted, plus_icon))
    }

    fn empty_state(&self) -> impl IntoElement + use<> {
        let message = match (self.kind, self.cards.is_empty()) {
            (ListKind::Trash, true) => "Trash Is Empty",
            _ => "No Results",
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(self.palette.muted)
            .child(message)
    }

    fn trash_footer(&self, grid_width: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let palette = self.palette;
        let has_selection = self.selected_id().is_some();
        let has_cards = !self.cards.is_empty();
        let button = move |id: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .flex_none()
                .h(px(FOOTER_BUTTON_HEIGHT))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(BUTTON_RADIUS))
                .bg(palette.text.alpha(BUTTON_HOVER_FILL / 2.))
                .text_color(if enabled {
                    palette.text
                } else {
                    palette.muted.opacity(0.6)
                })
                .when(enabled, |button| {
                    button.hover(move |button| button.bg(palette.text.alpha(BUTTON_HOVER_FILL)))
                })
                .child(label)
        };
        let actions = div()
            .w(grid_width)
            .mx_auto()
            .flex()
            .items_center()
            .gap(px(GAP / 2.))
            .child(button("put-back", "Put Back", has_selection).on_click(
                cx.listener(|this, _, window, cx| this.open_selected(&OpenSelected, window, cx)),
            ))
            .child(
                button("delete-immediately", "Delete Immediately", has_selection).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.delete_selected(&DeleteSelected, window, cx)
                    }),
                ),
            )
            .child(div().flex_1())
            .child(
                button("empty-trash", "Empty Trash", has_cards).on_click(cx.listener(
                    |this, _, window, cx| {
                        if this.cards.is_empty() {
                            window.play_system_bell();
                        } else {
                            cx.emit(NoteListEvent::EmptyTrash);
                        }
                    },
                )),
            );
        div()
            .flex_none()
            .py(px(FOOTER_PADDING_Y))
            .text_size(px(FOOTER_FONT_SIZE))
            .border_t_1()
            .border_color(palette.text.alpha(CARD_BORDER))
            .child(actions)
    }
}

impl Render for NoteList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.columns = columns_for(window.viewport_size().width);
        let grid_width = px(grid_width(self.columns));
        let rows = self.visible.len().div_ceil(self.columns);
        let grid = if self.visible.is_empty() {
            self.empty_state().into_any_element()
        } else {
            uniform_list(
                "cards",
                rows,
                cx.processor(|this, visible: Range<usize>, _, cx| {
                    visible.map(|row| this.row(row, cx)).collect::<Vec<_>>()
                }),
            )
            .size_full()
            .track_scroll(&self.scroll)
            .into_any_element()
        };
        let footer = (self.kind == ListKind::Trash).then(|| self.trash_footer(grid_width, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family(SYSTEM_FONT)
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_above))
            .on_action(cx.listener(Self::select_below))
            .on_action(cx.listener(Self::open_selected))
            .on_action(cx.listener(Self::delete_selected))
            .on_action(cx.listener(Self::close))
            .when(self.kind == ListKind::Trash, |list| {
                list.on_action(cx.listener(Self::put_back))
                    .on_action(cx.listener(Self::delete_immediately))
            })
            .child(
                div()
                    .flex_none()
                    .w(grid_width)
                    .mx_auto()
                    .pb(px(GAP))
                    .flex()
                    .items_center()
                    .gap(px(GAP / 2.))
                    .child(div().flex_1().min_w(px(0.)).child(self.search.clone()))
                    .when(self.kind == ListKind::Notes, |header| {
                        header.child(self.new_note_button(cx))
                    }),
            )
            .child(div().flex_1().min_h(px(0.)).child(grid))
            .children(footer)
    }
}

fn read(store: &Store, kind: ListKind, card: &Card, max_bytes: u64) -> Result<String, String> {
    let read = match kind {
        ListKind::Notes => store.read_head(&card.id, max_bytes),
        ListKind::Trash => store.read_trashed_head(&card.id, card.time_ms, max_bytes),
    };
    read.map_err(|error| format!("Could not read this note: {error}"))
}

fn icon(size: f32, color: Hsla, draw: IconPath) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let origin = bounds.origin;
            let at = |x: f32, y: f32| point(origin.x + px(x * size), origin.y + px(y * size));
            let mut path = PathBuilder::stroke(px(ICON_STROKE));
            draw(&mut path, &at);
            let path = path.build().expect("list icons are valid paths");
            window.paint_path(path, color);
        },
    )
    .size(px(size))
}

fn plus_icon(path: &mut PathBuilder, at: &dyn Fn(f32, f32) -> Point<Pixels>) {
    path.move_to(at(0.5, 0.05));
    path.line_to(at(0.5, 0.95));
    path.move_to(at(0.05, 0.5));
    path.line_to(at(0.95, 0.5));
}

fn pin_icon(path: &mut PathBuilder, at: &dyn Fn(f32, f32) -> Point<Pixels>) {
    path.move_to(at(0.34, 0.06));
    path.line_to(at(0.66, 0.06));
    path.move_to(at(0.38, 0.06));
    path.line_to(at(0.36, 0.42));
    path.line_to(at(0.2, 0.58));
    path.line_to(at(0.8, 0.58));
    path.line_to(at(0.64, 0.42));
    path.line_to(at(0.62, 0.06));
    path.move_to(at(0.5, 0.58));
    path.line_to(at(0.5, 0.96));
}

fn trash_icon(path: &mut PathBuilder, at: &dyn Fn(f32, f32) -> Point<Pixels>) {
    path.move_to(at(0.06, 0.22));
    path.line_to(at(0.94, 0.22));
    path.move_to(at(0.36, 0.22));
    path.line_to(at(0.36, 0.08));
    path.line_to(at(0.64, 0.08));
    path.line_to(at(0.64, 0.22));
    path.move_to(at(0.17, 0.22));
    path.line_to(at(0.24, 0.94));
    path.line_to(at(0.76, 0.94));
    path.line_to(at(0.83, 0.22));
    path.move_to(at(0.41, 0.4));
    path.line_to(at(0.42, 0.76));
    path.move_to(at(0.59, 0.4));
    path.line_to(at(0.58, 0.76));
}

fn columns_for(width: Pixels) -> usize {
    let available = f32::from(width) - 2. * LIST_PADDING + GAP;
    ((available / (CARD_WIDTH + GAP)).floor() as usize).max(1)
}

fn grid_width(columns: usize) -> f32 {
    columns as f32 * (CARD_WIDTH + GAP) - GAP
}

fn moved(selected: usize, count: usize, columns: usize, direction: Direction) -> Option<usize> {
    let next_row_start = (selected / columns + 1) * columns;
    match direction {
        Direction::Left => selected.checked_sub(1),
        Direction::Right => Some(selected + 1).filter(|&index| index < count),
        Direction::Above => selected.checked_sub(columns),
        Direction::Below if selected + columns < count => Some(selected + columns),
        Direction::Below => (next_row_start < count).then(|| count - 1),
    }
}

fn reselected(kept: Option<usize>, fallback: usize, count: usize) -> usize {
    kept.unwrap_or(fallback).min(count.saturating_sub(1))
}

fn preview_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .take(PREVIEW_LINES)
        .map(|line| line.replace('\t', "    "))
        .collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fit_the_width_and_never_drop_below_one() {
        assert_eq!(columns_for(px(100.)), 1);
        let four = 2. * LIST_PADDING + grid_width(4);
        assert_eq!(columns_for(px(four)), 4);
        assert_eq!(columns_for(px(four - 1.)), 3);
    }

    #[test]
    fn the_grid_is_as_wide_as_its_cards() {
        assert_eq!(grid_width(1), CARD_WIDTH);
        assert_eq!(grid_width(3), 3. * CARD_WIDTH + 2. * GAP);
    }

    #[test]
    fn arrows_move_through_the_grid() {
        assert_eq!(moved(0, 5, 2, Direction::Left), None);
        assert_eq!(moved(1, 5, 2, Direction::Left), Some(0));
        assert_eq!(moved(4, 5, 2, Direction::Right), None);
        assert_eq!(moved(1, 5, 2, Direction::Above), None);
        assert_eq!(moved(3, 5, 2, Direction::Above), Some(1));
        assert_eq!(moved(1, 5, 2, Direction::Below), Some(3));
        assert_eq!(moved(3, 5, 2, Direction::Below), Some(4));
        assert_eq!(moved(4, 5, 2, Direction::Below), None);
        assert_eq!(moved(0, 0, 2, Direction::Right), None);
    }

    #[test]
    fn selection_survives_removals_and_an_emptied_list() {
        assert_eq!(reselected(Some(2), 0, 5), 2);
        assert_eq!(reselected(None, 4, 4), 3);
        assert_eq!(reselected(None, 1, 4), 1);
        assert_eq!(reselected(None, 3, 0), 0);
    }

    #[test]
    fn previews_keep_the_first_lines_without_blank_edges() {
        assert_eq!(
            preview_lines("\n\nTitle\n\nbody\n\n"),
            ["Title", "", "body"]
        );
        assert_eq!(preview_lines("a\tb"), ["a    b"]);
        assert!(preview_lines("\n \n").is_empty());
        assert_eq!(
            preview_lines(&"x\n".repeat(PREVIEW_LINES + 5)).len(),
            PREVIEW_LINES
        );
    }
}
