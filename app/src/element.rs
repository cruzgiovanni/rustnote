use crate::editor::Editor;
use crate::history::Selection;
use crate::style::{EditorStyle, FONT_FAMILY};
use crate::wrap::{Row, Rows, display_text};
use gpui::{
    AnyElement, App, AvailableSpace, BorderStyle, Bounds, ContentMask, Element, ElementId,
    ElementInputHandler, Entity, Focusable, Font, GlobalElementId, IndentAdjustment,
    InspectorElementId, LayoutId, LineFragment, PaintQuad, PathBuilder, Pixels, Point, ShapedLine,
    SharedString, Style, TextAlign, TextRun, UnderlineStyle, Window, fill, font, outline, point,
    px, relative, size, transparent_black,
};
use rustnote_core::buffer::Buffer;
use rustnote_core::commands::{self, NoteCommand};
use rustnote_core::lists::{CHECKED, RING, SQUARE};
use rustnote_core::markdown::{Kind, Span, Viewport, overlay, split_markers, visible_lines};
use rustnote_core::{math, sum};
use std::ops::Range;

pub const PADDING_X: f32 = 40.;
const PADDING_Y: f32 = 14.;
const CURSOR_WIDTH: f32 = 2.;
const CURSOR_HEIGHT_RATIO: f32 = 1.25;
const CHECKBOX_RATIO: f32 = 0.95;
const CHECKBOX_STROKE: f32 = 1.5;
const CHECKBOX_HIT_SLOP: f32 = 4.;
const BULLET_RATIO: f32 = 0.5;
const BULLET_STROKE: f32 = 1.5;
const SQUARE_BULLET_RADIUS: f32 = 1.;
const BADGE_PADDING_X: f32 = 5.;
const BADGE_HEIGHT_RATIO: f32 = 1.45;
const BADGE_RADIUS: f32 = 5.;
const BADGE_OPACITY: f32 = 0.14;
const FIND_OPACITY: f32 = 0.22;
const CURRENT_FIND_OPACITY: f32 = 0.45;
const COMMAND_MENU_GAP: f32 = 4.;
const COMMAND_LINE_GAP_RATIO: f32 = 0.5;

pub type WrapFn<'a> = Box<dyn FnMut(&str, usize) -> Vec<usize> + 'a>;

#[derive(Clone, Copy)]
pub struct Metrics {
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub char_width: Pixels,
    pub wrap_width: Pixels,
    pub command_gap: Pixels,
}

impl Metrics {
    pub fn row_height(&self, line: usize) -> Pixels {
        match line {
            0 => self.line_height + self.command_gap,
            _ => self.line_height,
        }
    }

    fn columns(&self) -> usize {
        (self.wrap_width / self.char_width).floor().max(1.) as usize
    }
}

pub fn rows<'a>(buffer: &'a Buffer, metrics: &Metrics, window: &Window) -> Rows<'a, WrapFn<'a>> {
    let mut wrapper = window
        .text_system()
        .line_wrapper(font(FONT_FAMILY), metrics.font_size);
    let width = metrics.wrap_width;
    let char_width = metrics.char_width;
    let mut breaks = move |text: &str, width: Pixels, limit: usize| -> Vec<usize> {
        wrapper
            .wrap_line(
                &[LineFragment::text(text)],
                width,
                IndentAdjustment::NoIndent,
            )
            .map(|boundary| boundary.ix)
            .take(limit)
            .collect()
    };
    let wrap: WrapFn<'a> = Box::new(move |text: &str, hanging: usize| {
        if hanging == 0 {
            return breaks(text, width, usize::MAX);
        }
        let mut starts = breaks(text, width, 1);
        if let Some(&first) = starts.first() {
            let hanging_width = width - char_width * hanging as f32;
            let rest = breaks(&text[first..], hanging_width, usize::MAX);
            starts.extend(rest.into_iter().map(|start| first + start));
        }
        starts
    });
    Rows::new(buffer, wrap, metrics.columns())
}

pub struct EditorLayout {
    pub metrics: Metrics,
    rows: Vec<LaidRow>,
    checkboxes: Vec<Checkbox>,
}

struct Checkbox {
    line: usize,
    cell: Bounds<Pixels>,
    checked: bool,
}

struct LaidRow {
    line: usize,
    start: usize,
    char_len: usize,
    is_last_in_line: bool,
    text: SharedString,
    shaped: ShapedLine,
    origin: Point<Pixels>,
}

impl LaidRow {
    fn end(&self) -> usize {
        self.start + self.char_len
    }

    fn contains(&self, at: usize) -> bool {
        self.start <= at && (at < self.end() || (self.is_last_in_line && at == self.end()))
    }

    fn x_for_char(&self, at: usize) -> Pixels {
        let byte = byte_offset(&self.text, at - self.start);
        self.origin.x + self.shaped.x_for_index(byte)
    }

    fn char_for_x(&self, x: Pixels) -> usize {
        let byte = self
            .shaped
            .closest_index_for_x((x - self.origin.x).max(px(0.)));
        let at = self.start + self.text[..byte].chars().count();
        if self.is_last_in_line || at < self.end() {
            at
        } else {
            self.end().saturating_sub(1).max(self.start)
        }
    }
}

impl EditorLayout {
    pub fn char_for_point(&self, position: Point<Pixels>) -> Option<usize> {
        let above = self
            .rows
            .partition_point(|laid| laid.origin.y <= position.y);
        let laid = self.rows.get(above.saturating_sub(1))?;
        Some(laid.char_for_x(position.x))
    }

    pub fn position_for_char(&self, at: usize) -> Option<Point<Pixels>> {
        let laid = self.rows.iter().find(|laid| laid.contains(at))?;
        Some(point(laid.x_for_char(at), laid.origin.y))
    }

    pub fn baseline_for_char(&self, at: usize) -> Option<Point<Pixels>> {
        let laid = self.rows.iter().find(|laid| laid.contains(at))?;
        Some(point(
            laid.x_for_char(at),
            laid.origin.y + self.metrics.line_height
                - (self.metrics.line_height - self.metrics.font_size) / 2.,
        ))
    }

    pub fn checkbox_at(&self, position: Point<Pixels>) -> Option<usize> {
        self.checkboxes
            .iter()
            .find(|checkbox| {
                checkbox
                    .cell
                    .dilate(px(CHECKBOX_HIT_SLOP))
                    .contains(&position)
            })
            .map(|checkbox| checkbox.line)
    }
}

pub struct EditorElement {
    editor: Entity<Editor>,
}

impl EditorElement {
    pub fn new(editor: Entity<Editor>) -> Self {
        Self { editor }
    }
}

#[derive(PartialEq)]
struct FrameKey {
    revision: u64,
    selection: Selection,
    marked: Option<Range<usize>>,
    scroll: (Row, Pixels),
    bounds: Bounds<Pixels>,
    style: EditorStyle,
    scale_factor: f32,
}

pub struct Frame {
    key: FrameKey,
    layout: EditorLayout,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    badges: Vec<PaintQuad>,
    bullets: Vec<PaintQuad>,
    found: Vec<PaintQuad>,
    results: Vec<MathResult>,
}

impl Frame {
    pub fn layout(&self) -> &EditorLayout {
        &self.layout
    }
}

struct MathResult {
    shaped: ShapedLine,
    origin: Point<Pixels>,
}

struct VisibleRow {
    row: Row,
    end: usize,
    indent: usize,
    is_last_in_line: bool,
}

pub struct Prepaint {
    frame: Option<Frame>,
    command_menu: Option<AnyElement>,
}

impl EditorElement {
    fn prepaint_command_menu(
        &self,
        frame: &Frame,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let mut menu = self
            .editor
            .update(cx, |editor, cx| editor.command_menu(cx))?;
        let caret = frame.layout.position_for_char(frame.key.selection.head)?;
        let size = menu.layout_as_root(AvailableSpace::min_size(), window, cx);
        let gap = px(COMMAND_MENU_GAP);
        let below = caret.y + frame.layout.metrics.line_height + gap;
        let top = if below + size.height > bounds.bottom() {
            caret.y - gap - size.height
        } else {
            below
        };
        menu.prepaint_at(point(bounds.left() + px(PADDING_X), top), window, cx);
        Some(menu)
    }

    fn frame(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Frame {
        let text_bounds = Bounds::new(
            point(bounds.left() + px(PADDING_X), bounds.top() + px(PADDING_Y)),
            size(
                (bounds.size.width - px(2. * PADDING_X)).max(px(0.)),
                (bounds.size.height - px(2. * PADDING_Y)).max(px(0.)),
            ),
        );
        let style = *self.editor.read(cx).style();
        let font = font(FONT_FAMILY);
        let char_width = measure_char_width(&font, &style, window);
        let metrics = Metrics {
            font_size: style.font_size,
            line_height: style.line_height(),
            char_width,
            wrap_width: text_bounds.size.width.max(char_width),
            command_gap: match self.editor.read(cx).command() {
                Some(_) => (style.line_height() * COMMAND_LINE_GAP_RATIO).round(),
                None => px(0.),
            },
        };
        let previous = self.editor.update(cx, |editor, _| {
            editor.prepare_scroll(&metrics, text_bounds.size.height, window);
            editor.take_frame()
        });

        let editor = self.editor.read(cx);
        let key = FrameKey {
            revision: editor.revision(),
            selection: editor.selection(),
            marked: editor.marked(),
            scroll: editor.scroll_position(),
            bounds,
            style,
            scale_factor: window.scale_factor(),
        };
        if let Some(previous) = previous.filter(|previous| previous.key == key) {
            return previous;
        }
        let buffer = editor.buffer();
        let (anchor, offset) = key.scroll;
        let line_height = metrics.line_height;
        let mut row_top = text_bounds.top() - offset;
        let row_count = ((text_bounds.size.height + offset) / line_height).ceil() as usize + 1;
        let visible = visible_rows(&mut rows(buffer, &metrics, window), anchor, row_count);

        let marked = key.marked.clone();
        let command = editor.command();
        let head = key.selection.head;
        let mut laid_rows: Vec<LaidRow> = Vec::with_capacity(visible.len());
        let mut checkboxes = Vec::new();
        let mut badges = Vec::new();
        let mut bullets = Vec::new();
        for group in visible.chunk_by(|left, right| left.row.line == right.row.line) {
            let line = group[0].row.line;
            let first_column = group[0].row.start;
            let last_end = group[group.len() - 1].end;
            let viewport = Viewport {
                first_line: line,
                first_column,
                max_lines: 1,
                max_chars: (last_end - first_column).max(1),
            };
            let Some(styled) = visible_lines(buffer, viewport).into_iter().next() else {
                continue;
            };
            let line_start = buffer.line_to_char(line);
            let is_whole_line = first_column == 0 && group[group.len() - 1].is_last_in_line;
            let line_spans = match command {
                Some(_) if line == 0 => commands::highlight(&styled.text),
                Some(NoteCommand::Math) => math::highlight(&styled.text, editor.math_variables()),
                Some(NoteCommand::Sum) if is_whole_line => {
                    let spans = split_markers(&styled.spans);
                    match sum::amount(&styled.text) {
                        Some(amount) => overlay(&spans, &amount.bytes, Kind::Variable),
                        None => spans,
                    }
                }
                _ => split_markers(&styled.spans),
            };
            for visible_row in group {
                let local = visible_row.row.start - first_column..visible_row.end - first_column;
                let bytes =
                    byte_offset(&styled.text, local.start)..byte_offset(&styled.text, local.end);
                let start = line_start + visible_row.row.start;
                let char_len = visible_row.end - visible_row.row.start;
                let text = &styled.text[bytes.clone()];
                let marked_bytes = marked
                    .as_ref()
                    .map(|marked| local_bytes(text, marked, start, char_len));
                let spans = slice_spans(&line_spans, &bytes);
                let runs = text_runs(&spans, marked_bytes, &style, &font);
                let text: SharedString = display_text(text).into();
                let shaped =
                    window
                        .text_system()
                        .shape_line(text.clone(), style.font_size, &runs, None);
                let indent = char_width * visible_row.indent as f32;
                laid_rows.push(LaidRow {
                    line,
                    start,
                    char_len,
                    is_last_in_line: visible_row.is_last_in_line,
                    text,
                    shaped,
                    origin: point(text_bounds.left() + indent, row_top),
                });
                row_top += metrics.row_height(line);
                let laid = &laid_rows[laid_rows.len() - 1];
                for span in &spans {
                    let first = laid.start + laid.text[..span.start].chars().count();
                    let last = first + laid.text[span.start..span.end].chars().count();
                    let cell = Bounds::from_corners(
                        point(laid.x_for_char(first), laid.origin.y),
                        point(laid.x_for_char(last), laid.origin.y + line_height),
                    );
                    match span.kind {
                        Kind::Checkbox => checkboxes.push(Checkbox {
                            line,
                            cell,
                            checked: laid.text[span.start..].starts_with(CHECKED),
                        }),
                        Kind::Bullet => {
                            bullets.push(bullet(cell, &laid.text[span.start..], &style));
                        }
                        Kind::Command => badges.push(badge(cell, &style)),
                        _ => {}
                    }
                }
            }
        }

        let results = laid_rows
            .iter()
            .filter(|laid| laid.is_last_in_line)
            .filter_map(|laid| {
                let result = editor.result(laid.line)?;
                Some(math_result(laid, result, &metrics, &style, &font, window))
            })
            .collect();

        let selection = key.selection;
        let selections = if selection.is_empty() {
            Vec::new()
        } else {
            laid_rows
                .iter()
                .filter_map(|laid| selection_quad(laid, selection.range(), &metrics, &style))
                .collect()
        };
        let found = editor
            .find_matches()
            .map(|(matches, current)| find_quads(&laid_rows, matches, current, &metrics, &style))
            .unwrap_or_default();
        let cursor = laid_rows
            .iter()
            .find(|laid| laid.contains(head))
            .map(|laid| {
                let height = (style.font_size * CURSOR_HEIGHT_RATIO).round();
                fill(
                    Bounds::new(
                        point(
                            laid.x_for_char(head),
                            laid.origin.y + ((line_height - height) / 2.).round(),
                        ),
                        size(px(CURSOR_WIDTH), height),
                    ),
                    style.palette.cursor,
                )
            });

        Frame {
            key,
            layout: EditorLayout {
                metrics,
                rows: laid_rows,
                checkboxes,
            },
            selections,
            cursor,
            badges,
            bullets,
            found,
            results,
        }
    }
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let frame = self.frame(bounds, window, cx);
        let command_menu = self.prepaint_command_menu(&frame, bounds, window, cx);
        Prepaint {
            frame: Some(frame),
            command_menu,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle(cx);
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        let Some(frame) = prepaint.frame.take() else {
            return;
        };
        let layout = &frame.layout;
        let line_height = layout.metrics.line_height;
        let style = frame.key.style;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in frame
                .found
                .iter()
                .chain(&frame.selections)
                .chain(&frame.badges)
                .chain(&frame.bullets)
            {
                window.paint_quad(quad.clone());
            }
            for laid in &layout.rows {
                if let Err(error) =
                    laid.shaped
                        .paint(laid.origin, line_height, TextAlign::Left, None, window, cx)
                {
                    panic!("could not paint line {}: {error}", laid.line);
                }
            }
            for checkbox in &layout.checkboxes {
                paint_checkbox(checkbox, &style, window);
            }
            for result in &frame.results {
                if let Err(error) = result.shaped.paint(
                    result.origin,
                    line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                ) {
                    panic!("could not paint a math result: {error}");
                }
            }
            if focus_handle.is_focused(window)
                && self.editor.read(cx).cursor_visible()
                && let Some(cursor) = &frame.cursor
            {
                window.paint_quad(cursor.clone());
            }
        });
        self.editor.update(cx, |editor, _| editor.set_frame(frame));
        if let Some(menu) = &mut prepaint.command_menu {
            menu.paint(window, cx);
        }
    }
}

fn visible_rows<W: FnMut(&str, usize) -> Vec<usize>>(
    rows: &mut Rows<'_, W>,
    anchor: Row,
    count: usize,
) -> Vec<VisibleRow> {
    let mut visible = Vec::with_capacity(count);
    let mut current = Some(anchor);
    while let Some(row) = current.filter(|_| visible.len() < count) {
        visible.push(VisibleRow {
            row,
            end: rows.end(row),
            indent: rows.indent(row),
            is_last_in_line: rows.is_last_in_line(row),
        });
        current = rows.next(row);
    }
    visible
}

fn measure_char_width(font: &Font, style: &EditorStyle, window: &Window) -> Pixels {
    let probe = TextRun {
        len: 1,
        font: font.clone(),
        color: style.palette.text,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line("m".into(), style.font_size, &[probe], None)
        .width()
}

fn badge(cell: Bounds<Pixels>, style: &EditorStyle) -> PaintQuad {
    let height = (style.font_size * BADGE_HEIGHT_RATIO).round();
    let top = cell.top() + ((cell.size.height - height) / 2.).round();
    fill(
        Bounds::from_corners(
            point(cell.left() - px(BADGE_PADDING_X), top),
            point(cell.right() + px(BADGE_PADDING_X), top + height),
        ),
        style.palette.h3.opacity(BADGE_OPACITY),
    )
    .corner_radii(px(BADGE_RADIUS))
}

fn centered_square(cell: Bounds<Pixels>, side: Pixels) -> Bounds<Pixels> {
    let center = cell.center();
    Bounds::new(
        point(
            (center.x - side / 2.).round(),
            (center.y - side / 2.).round(),
        ),
        size(side, side),
    )
}

fn bullet(cell: Bounds<Pixels>, text: &str, style: &EditorStyle) -> PaintQuad {
    let side = (style.font_size * BULLET_RATIO).round();
    let bounds = centered_square(cell, side);
    let color = style.palette.text;
    if text.starts_with(RING) {
        outline(bounds, color, BorderStyle::Solid)
            .border_widths(px(BULLET_STROKE))
            .corner_radii(side / 2.)
    } else if text.starts_with(SQUARE) {
        fill(bounds, color).corner_radii(px(SQUARE_BULLET_RADIUS))
    } else {
        fill(bounds, color).corner_radii(side / 2.)
    }
}

fn paint_checkbox(checkbox: &Checkbox, style: &EditorStyle, window: &mut Window) {
    let palette = &style.palette;
    let diameter = (style.font_size * CHECKBOX_RATIO).round();
    let bounds = centered_square(checkbox.cell, diameter);
    if !checkbox.checked {
        window.paint_quad(
            outline(bounds, palette.muted, BorderStyle::Solid)
                .border_widths(px(CHECKBOX_STROKE))
                .corner_radii(diameter / 2.),
        );
        return;
    }
    window.paint_quad(fill(bounds, palette.h1).corner_radii(diameter / 2.));
    let at = |x: f32, y: f32| point(bounds.left() + diameter * x, bounds.top() + diameter * y);
    let mut check = PathBuilder::stroke(px(CHECKBOX_STROKE));
    check.move_to(at(0.28, 0.52));
    check.line_to(at(0.44, 0.68));
    check.line_to(at(0.72, 0.36));
    let check = check.build().expect("the checkmark is a valid path");
    window.paint_path(check, palette.background);
}

fn math_result(
    laid: &LaidRow,
    result: &str,
    metrics: &Metrics,
    style: &EditorStyle,
    font: &Font,
    window: &Window,
) -> MathResult {
    let text: SharedString = result.to_owned().into();
    let run = TextRun {
        len: text.len(),
        font: font.clone(),
        color: style.palette.result,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(text, style.font_size, &[run], None);
    let gap = if laid.text.ends_with(' ') {
        px(0.)
    } else {
        metrics.char_width
    };
    MathResult {
        shaped,
        origin: point(laid.origin.x + laid.shaped.width() + gap, laid.origin.y),
    }
}

fn selection_quad(
    laid: &LaidRow,
    selection: Range<usize>,
    metrics: &Metrics,
    style: &EditorStyle,
) -> Option<PaintQuad> {
    let covers_break =
        laid.is_last_in_line && selection.start <= laid.end() && selection.end > laid.end();
    let start = selection.start.clamp(laid.start, laid.end());
    let end = selection.end.clamp(laid.start, laid.end());
    if start == end && !covers_break {
        return None;
    }
    let (break_width, height) = if covers_break {
        (metrics.char_width, metrics.row_height(laid.line))
    } else {
        (px(0.), metrics.line_height)
    };
    Some(fill(
        Bounds::from_corners(
            point(laid.x_for_char(start), laid.origin.y),
            point(laid.x_for_char(end) + break_width, laid.origin.y + height),
        ),
        style.palette.selection,
    ))
}

fn find_quads(
    laid_rows: &[LaidRow],
    matches: &[Range<usize>],
    current: Option<usize>,
    metrics: &Metrics,
    style: &EditorStyle,
) -> Vec<PaintQuad> {
    let (Some(first), Some(last)) = (laid_rows.first(), laid_rows.last()) else {
        return Vec::new();
    };
    let from = matches.partition_point(|found| found.end <= first.start);
    let to = matches.partition_point(|found| found.start <= last.end());
    let mut quads = Vec::new();
    for (index, found) in matches.iter().enumerate().take(to).skip(from) {
        let opacity = match current == Some(index) {
            true => CURRENT_FIND_OPACITY,
            false => FIND_OPACITY,
        };
        for laid in laid_rows {
            let start = found.start.clamp(laid.start, laid.end());
            let end = found.end.clamp(laid.start, laid.end());
            if start < end {
                quads.push(
                    fill(
                        Bounds::from_corners(
                            point(laid.x_for_char(start), laid.origin.y),
                            point(laid.x_for_char(end), laid.origin.y + metrics.line_height),
                        ),
                        style.palette.h1.opacity(opacity),
                    )
                    .corner_radii(px(2.)),
                );
            }
        }
    }
    quads
}

fn slice_spans(spans: &[Span], bytes: &Range<usize>) -> Vec<Span> {
    spans
        .iter()
        .filter(|span| span.start < bytes.end && span.end > bytes.start)
        .map(|span| Span {
            start: span.start.max(bytes.start) - bytes.start,
            end: span.end.min(bytes.end) - bytes.start,
            kind: span.kind,
        })
        .collect()
}

fn text_runs(
    spans: &[Span],
    marked: Option<Range<usize>>,
    style: &EditorStyle,
    font: &Font,
) -> Vec<TextRun> {
    let mut runs = Vec::with_capacity(spans.len());
    for span in spans {
        let mut cuts = vec![span.start, span.end];
        if let Some(marked) = &marked {
            cuts.extend(
                [marked.start, marked.end]
                    .into_iter()
                    .filter(|&cut| span.start < cut && cut < span.end),
            );
        }
        cuts.sort_unstable();
        for piece in cuts.windows(2) {
            let underlined = span.kind == Kind::Link
                || marked
                    .as_ref()
                    .is_some_and(|marked| marked.start <= piece[0] && piece[1] <= marked.end);
            runs.push(text_run(
                span.kind,
                piece[1] - piece[0],
                underlined,
                style,
                font,
            ));
        }
    }
    runs
}

fn text_run(kind: Kind, len: usize, underlined: bool, style: &EditorStyle, font: &Font) -> TextRun {
    let palette = &style.palette;
    let (color, font) = match kind {
        Kind::Text => (palette.text, font.clone()),
        Kind::H1 => (palette.h1, font.clone().bold()),
        Kind::H2 => (palette.h2, font.clone().bold()),
        Kind::H3 | Kind::Command => (palette.h3, font.clone().bold()),
        Kind::Link => (palette.h2, font.clone()),
        Kind::Bold => (palette.text, font.clone().bold()),
        Kind::Italic => (palette.text, font.clone().italic()),
        Kind::Marker | Kind::Done => (palette.muted, font.clone()),
        Kind::Bullet | Kind::Checkbox => (transparent_black(), font.clone()),
        Kind::Variable => (palette.h1, font.clone()),
    };
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: underlined.then_some(UnderlineStyle {
            color: Some(color),
            thickness: px(1.),
            wavy: false,
        }),
        strikethrough: None,
    }
}

fn local_bytes(text: &str, marked: &Range<usize>, start: usize, char_len: usize) -> Range<usize> {
    let local = |at: usize| byte_offset(text, at.clamp(start, start + char_len) - start);
    local(marked.start)..local(marked.end)
}

fn byte_offset(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(byte, _)| byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: usize, end: usize, kind: Kind) -> Span {
        Span { start, end, kind }
    }

    #[test]
    fn spans_are_cut_to_the_row_and_shifted() {
        let spans = [
            span(0, 3, Kind::Text),
            span(3, 14, Kind::Bold),
            span(14, 19, Kind::Text),
        ];
        assert_eq!(
            slice_spans(&spans, &(5..16)),
            [span(0, 9, Kind::Bold), span(9, 11, Kind::Text)]
        );
        assert!(slice_spans(&spans, &(19..19)).is_empty());
    }

    fn style() -> EditorStyle {
        EditorStyle {
            palette: crate::style::Palette::from(
                &rustnote_core::theme::Theme::builtin_by_name(rustnote_core::theme::DEFAULT_THEME)
                    .expect("the default theme is built in"),
            ),
            font_size: px(14.),
        }
    }

    #[test]
    fn headings_are_bold() {
        let regular = font(FONT_FAMILY);
        let font_of = |kind| text_run(kind, 1, false, &style(), &regular).font;
        for heading in [Kind::H1, Kind::H2, Kind::H3] {
            assert_eq!(font_of(heading), regular.clone().bold());
        }
        assert_eq!(font_of(Kind::Text), regular);
    }

    #[test]
    fn links_and_composing_text_are_underlined() {
        let style = style();
        let spans = [span(0, 4, Kind::Text), span(4, 9, Kind::Link)];
        let runs = text_runs(&spans, Some(1..3), &style, &font(FONT_FAMILY));
        let pieces: Vec<(usize, bool)> = runs
            .iter()
            .map(|run| (run.len, run.underline.is_some()))
            .collect();
        assert_eq!(pieces, [(1, false), (2, true), (1, false), (5, true)]);
    }

    #[test]
    fn only_the_command_line_has_a_gap_below() {
        let metrics = Metrics {
            font_size: px(14.),
            line_height: px(21.),
            char_width: px(8.),
            wrap_width: px(400.),
            command_gap: px(11.),
        };
        assert_eq!(metrics.row_height(0), px(32.));
        assert_eq!(metrics.row_height(1), px(21.));
    }

    #[test]
    fn byte_offsets_count_chars() {
        assert_eq!(byte_offset("ação", 2), 3);
        assert_eq!(byte_offset("ação", 9), 6);
        assert_eq!(local_bytes("ção", &(0..12), 10, 3), 0..4);
    }
}
