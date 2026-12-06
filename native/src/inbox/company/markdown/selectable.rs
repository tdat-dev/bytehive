//! Selectable rich text GPUI element that participates in `gpui_kit::base::TextSelection`
//! (mouse-drag selection, double-click word select, cross-block selection in reading order,
//! live window refresh on change, focus transfer, and single-click link/path/@/# activation).

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use gpui_kit::*;

use super::ast::LinkTarget;

pub(super) type LinkHandler = Rc<dyn Fn(LinkTarget, &mut App)>;

/// Rich `StyledText` run registered with window-scoped `TextSelection` + optional clickable spans.
pub(super) struct SelectableRichText {
    id: ElementId,
    text: SharedString,
    styled_text: StyledText,
    links: Vec<(Range<usize>, LinkTarget)>,
    on_link: Option<LinkHandler>,
    selection_color: Hsla,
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
        Self {
            id: id.into(),
            text: text.into(),
            styled_text,
            links,
            on_link,
            selection_color,
            document_order: 0,
            focus_handle: None,
        }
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
        let run = TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
            .with_document_order(self.document_order);
        let projection = state.handle.update_runs(&[run], cx);
        for range in projection.ranges().iter().flatten().cloned() {
            Self::paint_selection(&layout, range, self.selection_color, window);
        }
        self.styled_text.paint(global_id, inspector_id, bounds, &mut (), &mut (), window, cx);

        let hovering_link = hitbox.is_hovered(window) && self.link_at(&layout, window.mouse_position()).is_some();
        window.set_cursor_style(if hovering_link { CursorStyle::PointingHand } else { CursorStyle::IBeam }, hitbox);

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
