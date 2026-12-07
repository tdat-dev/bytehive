//! Selectable rich text GPUI element that participates in `gpui_kit::base::TextSelection`
//! (mouse-drag selection, double-click word select, cross-block selection in reading order,
//! vertically-inset rounded inline pills, hover underlines, and single-click link activation).

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use gpui_kit::*;

use super::ast::LinkTarget;

pub(super) type LinkHandler = Rc<dyn Fn(LinkTarget, &mut App)>;

/// Vertically-inset rounded pill painted behind inline code, mentions, channels, or tags
/// so consecutive lines never collide into blocky full-line-height slabs.
#[derive(Clone)]
pub(super) struct InlinePill {
    pub range: Range<usize>,
    pub bg: Hsla,
    pub border: Option<Hsla>,
    pub radius: f32,
}

/// Rich `StyledText` run registered with window-scoped `TextSelection`, rounded inline pills,
/// and clickable spans with crisp hover underline feedback.
pub(super) struct SelectableRichText {
    id: ElementId,
    text: SharedString,
    styled_text: StyledText,
    pills: Vec<InlinePill>,
    links: Vec<(Range<usize>, LinkTarget)>,
    on_link: Option<LinkHandler>,
    selection_color: Hsla,
    hover_underline_color: Hsla,
    document_order: u64,
    focus_handle: Option<FocusHandle>,
}

impl SelectableRichText {
    pub(super) fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        styled_text: StyledText,
        links: Vec<(Range<usize>, LinkTarget)>,
        on_link: Option<LinkHandler>,
        on_tinted: bool,
    ) -> Self {
        let selection_color = if on_tinted {
            hsla(0.0, 0.0, 1.0, 0.30)
        } else {
            hsla(212.0 / 360.0, 0.90, 0.56, 0.34)
        };
        let hover_underline_color = if on_tinted {
            hsla(0.0, 0.0, 1.0, 0.78)
        } else {
            hsla(212.0 / 360.0, 0.75, 0.66, 0.78)
        };
        Self {
            id: id.into(),
            text: text.into(),
            styled_text,
            pills: Vec::new(),
            links,
            on_link,
            selection_color,
            hover_underline_color,
            document_order: 0,
            focus_handle: None,
        }
    }

    pub(super) fn with_pills(mut self, pills: Vec<InlinePill>) -> Self {
        self.pills = pills;
        self
    }

    pub(super) fn with_hover_underline_color(mut self, color: Hsla) -> Self {
        self.hover_underline_color = color;
        self
    }

    pub(super) fn with_document_order(mut self, order: u64) -> Self {
        self.document_order = order;
        self
    }

    pub(super) fn with_focus_handle(mut self, focus: Option<FocusHandle>) -> Self {
        self.focus_handle = focus;
        self
    }

    fn link_at(&self, layout: &TextLayout, pos: Point<Pixels>) -> Option<usize> {
        if self.links.is_empty() {
            return None;
        }
        let idx = layout.index_for_position(pos).ok()?;
        self.links.iter().position(|(r, _)| r.contains(&idx))
    }

    fn paint_pill(&self, layout: &TextLayout, pill: &InlinePill, window: &mut Window) {
        let lh = layout.line_height();
        let v_inset = px((lh.as_f32() * 0.11).clamp(2.2, 3.0));
        let h_pad = px(2.5);
        let (border_widths, border_color) = match pill.border {
            Some(bc) => (Edges::all(px(1.0)), bc),
            None => (Edges::default(), transparent_black()),
        };
        let pairs = char_position_pairs(&self.text, pill.range.clone(), layout);
        for quad in pill_quads_from_char_positions(&pairs, layout.bounds(), lh, v_inset, h_pad) {
            window.paint_quad(PaintQuad {
                bounds: quad,
                background: pill.bg.into(),
                corner_radii: Corners::all(px(pill.radius)),
                border_widths,
                border_color,
                border_style: BorderStyle::default(),
            });
        }
    }

    fn paint_hover_underline(&self, layout: &TextLayout, range: Range<usize>, color: Hsla, window: &mut Window) {
        let lh = layout.line_height();
        let pairs = char_position_pairs(&self.text, range, layout);
        for seg in pill_quads_from_char_positions(&pairs, layout.bounds(), lh, px(0.0), px(0.0)) {
            let y = seg.bottom() - px((lh.as_f32() * 0.18).clamp(3.0, 4.5));
            let line = Bounds::from_corners(Point::new(seg.left(), y), Point::new(seg.right(), y + px(1.0)));
            window.paint_quad(PaintQuad {
                bounds: line,
                background: color.into(),
                corner_radii: Corners::default(),
                border_widths: Edges::default(),
                border_color: transparent_black(),
                border_style: BorderStyle::default(),
            });
        }
    }

    fn paint_selection(layout: &TextLayout, range: Range<usize>, color: Hsla, window: &mut Window) {
        let (Some(start), Some(end)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else {
            return;
        };
        for bounds in selection_quad_bounds(start, end, layout.bounds(), layout.line_height()) {
            window.paint_quad(PaintQuad {
                bounds,
                background: color.into(),
                corner_radii: Corners::default(),
                border_widths: Edges::default(),
                border_color: transparent_black(),
                border_style: BorderStyle::default(),
            });
        }
    }
}

fn char_position_pairs(text: &str, range: Range<usize>, layout: &TextLayout) -> Vec<(Point<Pixels>, Point<Pixels>)> {
    let Some(slice) = text.get(range.clone()) else {
        return Vec::new();
    };
    let mut pairs = Vec::with_capacity(slice.chars().count());
    for (rel, ch) in slice.char_indices() {
        let b0 = range.start + rel;
        let b1 = b0 + ch.len_utf8();
        if let (Some(p0), Some(p1)) = (layout.position_for_index(b0), layout.position_for_index(b1)) {
            pairs.push((p0, p1));
        }
    }
    pairs
}

/// Computes per-line vertically-inset pill quads from per-character `(start, end)` layout positions.
/// Walking real glyph positions prevents phantom tail boxes when a wrapped inline-code word begins
/// on the next line and ensures each wrapped line tightly hugs its actual text width.
pub(super) fn pill_quads_from_char_positions(
    pairs: &[(Point<Pixels>, Point<Pixels>)],
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    v_inset: Pixels,
    h_pad: Pixels,
) -> Vec<Bounds<Pixels>> {
    if line_height <= px(0.0) || pairs.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<(Pixels, Pixels, Pixels)> = Vec::new();
    let mut last_adv = px(7.0);
    let mut record = |y: Pixels, x0: Pixels, x1: Pixels| {
        if x1 <= x0 + px(0.5) {
            return;
        }
        if let Some(entry) = lines.iter_mut().find(|(ly, _, _)| (*ly - y).abs() < px(0.5)) {
            entry.1 = entry.1.min(x0);
            entry.2 = entry.2.max(x1);
        } else {
            lines.push((y, x0, x1));
        }
    };

    for &(p0, p1) in pairs {
        if (p1.y - p0.y).abs() < px(0.5) {
            if p1.x > p0.x {
                last_adv = (p1.x - p0.x).clamp(px(3.0), px(20.0));
                record(p0.y, p0.x, p1.x);
            }
        } else if p1.y > p0.y {
            if p1.x > bounds.left() + px(0.5) {
                last_adv = (p1.x - bounds.left()).clamp(px(3.0), px(20.0));
                record(p1.y, bounds.left(), p1.x);
            } else {
                record(p0.y, p0.x, (p0.x + last_adv).min(bounds.right()));
            }
        }
    }

    let inset = v_inset.min(line_height * 0.28);
    let mut quads = Vec::with_capacity(lines.len());
    for (y, x0, x1) in lines {
        let left = (x0 - h_pad).max(bounds.left());
        let right = (x1 + h_pad).min(bounds.right());
        let top = y + inset;
        let bottom = y + line_height - inset;
        if right > left + px(1.0) && bottom > top + px(1.0) {
            quads.push(Bounds::from_corners(Point::new(left, top), Point::new(right, bottom)));
        }
    }
    quads
}

fn selection_quad_bounds(start: Point<Pixels>, end: Point<Pixels>, bounds: Bounds<Pixels>, line_height: Pixels) -> Vec<Bounds<Pixels>> {
    if start.y == end.y {
        return vec![Bounds::from_corners(start, Point::new(end.x, end.y + line_height))];
    }
    let mut quads = vec![Bounds::from_corners(start, Point::new(bounds.right(), start.y + line_height))];
    if end.y > start.y + line_height {
        quads.push(Bounds::from_corners(Point::new(bounds.left(), start.y + line_height), Point::new(bounds.right(), end.y)));
    }
    quads.push(Bounds::from_corners(Point::new(bounds.left(), end.y), Point::new(end.x, end.y + line_height)));
    quads
}

#[derive(Clone)]
pub(super) struct RetainedState {
    handle: TextSelectionHandle,
    _refresh_sub: Rc<Subscription>,
    down_link: Rc<Cell<Option<(Point<Pixels>, usize)>>>,
    hover_link: Rc<Cell<Option<usize>>>,
}

impl IntoElement for SelectableRichText {
    type Element = Self;
    fn into_element(self) -> Self::Element { self }
}

impl Element for SelectableRichText {
    type RequestLayoutState = RetainedState;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> { Some(self.id.clone()) }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let focus = self.focus_handle.clone();
        let state = window.with_element_state(
            global_id.expect("SelectableRichText requires a stable element id"),
            |retained: Option<RetainedState>, window| {
                let s = retained.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new(self.text.clone(), cx);
                    let refresh_sub = Rc::new(handle.refresh_window_on_change(window, cx));
                    if let Some(f) = focus.clone() {
                        handle.focus_with(move |window, cx| f.focus(window, cx), cx);
                    }
                    RetainedState {
                        handle,
                        _refresh_sub: refresh_sub,
                        down_link: Rc::new(Cell::new(None)),
                        hover_link: Rc::new(Cell::new(None)),
                    }
                });
                (s.clone(), s)
            },
        );
        let (layout_id, ()) = self.styled_text.request_layout(global_id, inspector_id, window, cx);
        (layout_id, state)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled_text.prepaint(global_id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.document_order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(&state.handle, window, cx);
        state.handle.register(registration, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled_text.layout().clone();
        for pill in &self.pills {
            self.paint_pill(&layout, pill, window);
        }

        let run = TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
            .with_document_order(self.document_order);
        let projection = state.handle.update_runs(&[run], cx);
        for range in projection.ranges().iter().flatten().cloned() {
            Self::paint_selection(&layout, range, self.selection_color, window);
        }
        self.styled_text.paint(global_id, inspector_id, bounds, &mut (), &mut (), window, cx);

        let hovered_idx = hitbox.is_hovered(window).then(|| self.link_at(&layout, window.mouse_position())).flatten();
        state.hover_link.set(hovered_idx);
        if let Some(idx) = hovered_idx
            && let Some((range, target)) = self.links.get(idx)
            && matches!(target, LinkTarget::FilePath(_) | LinkTarget::Url(_))
        {
            self.paint_hover_underline(&layout, range.clone(), self.hover_underline_color, window);
        }
        window.set_cursor_style(if hovered_idx.is_some() { CursorStyle::PointingHand } else { CursorStyle::IBeam }, hitbox);

        if !self.links.is_empty() {
            let links_move = self.links.clone();
            let layout_move = layout.clone();
            let hitbox_move = hitbox.clone();
            let hover_cell = state.hover_link.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble {
                    let next = hitbox_move
                        .is_hovered(window)
                        .then(|| {
                            layout_move
                                .index_for_position(ev.position)
                                .ok()
                                .and_then(|i| links_move.iter().position(|(r, _)| r.contains(&i)))
                        })
                        .flatten();
                    if next != hover_cell.get() {
                        hover_cell.set(next);
                        window.refresh();
                    }
                }
            });
        }

        if let Some(on_link) = self.on_link.clone()
            && !self.links.is_empty()
        {
            let links = self.links.clone();
            let layout_down = layout.clone();
            let hitbox_down = hitbox.clone();
            let down_cell = state.down_link.clone();
            window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left && ev.click_count == 1 && hitbox_down.is_hovered(window) {
                    let hit = layout_down.index_for_position(ev.position).ok().and_then(|idx| links.iter().position(|(r, _)| r.contains(&idx)));
                    down_cell.set(hit.map(|h| (ev.position, h)));
                }
            });

            let links_up = self.links.clone();
            let down_cell_up = state.down_link.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    if let Some((start_pos, link_idx)) = down_cell_up.take() {
                        let dx = (ev.position.x - start_pos.x).as_f32().abs();
                        let dy = (ev.position.y - start_pos.y).as_f32().abs();
                        if dx < 5.0 && dy < 5.0 && let Some((_, target)) = links_up.get(link_idx) {
                            on_link(target.clone(), cx);
                        }
                    }
                }
            });
        }
    }
}
