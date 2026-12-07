//! Edge-to-edge room header primitives and crisp SVG trigger controls for the Team Workspace.
//!
//! Spans the full center stage width so room/DM identity anchors cleanly beside the sidebar
//! divider and overflow/presence controls anchor flush to the right edge, while the message
//! stream and composer below remain centered at `CHAT_COL_W` (`800px`).

use gpui_kit::*;

use super::look::*;
use super::*;

pub(super) const HEADER_H: f32 = 52.0;

/// Returns how many overlapping presence avatars fit cleanly in the room header
/// without crowding the room identity or clipping at narrow widths (`880px`..`1440px`).
/// Returns `0` when both `compact` and `right_visible` are active so the room title stays readable.
pub(super) fn max_presence_avatars(compact: bool, right_visible: bool) -> usize {
    match (compact, right_visible) {
        (true, true) => 0,
        (true, false) | (false, true) => 3,
        (false, false) => 5,
    }
}

/// Full-width edge-to-edge room header bar (`52px` tall, `px(S4)` horizontal inset) shared by
/// every DM, `#team-hq`, `#project`, custom channel, mission, solo, and Kanban board view.
pub(super) fn co_room_header(
    left: impl IntoElement,
    right: impl IntoElement,
) -> Div {
    let inner = div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S3))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .ml(px(-8.0))
                .pl(px(8.0))
                .overflow_hidden()
                .flex()
                .items_center()
                .child(left),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(right),
        );

    div()
        .flex_none()
        .w_full()
        .h(px(HEADER_H))
        .px(px(S4))
        .border_b_1()
        .border_color(line())
        .bg(c(ground()))
        .flex()
        .items_center()
        .child(inner)
}

/// Tactile micro-badge holding a crisp `11px` Lucide `chevron-right` SVG that brightens
/// with its parent interactive group (replacing stray floating text glyphs).
pub(super) fn header_chevron_badge(group: &'static str) -> Div {
    div()
        .flex_none()
        .size(px(16.0))
        .rounded_full()
        .bg(white_at(0.05))
        .group_hover(group, |h| h.bg(white_at(0.11)))
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path("icons/chevron-right.svg")
                .size(px(11.0))
                .flex_none()
                .text_color(c(ink3()))
                .group_hover(group, |s| s.text_color(c(ink()))),
        )
}

/// Interactive left-anchored room or DM identity trigger with `-8px` optical bleed so the
/// avatar/title text aligns cleanly at the `px(S4)` edge while the hover pill blooms unclipped.
#[allow(clippy::too_many_arguments)]
pub(super) fn header_identity_trigger(
    id: &'static str,
    group: &'static str,
    tip_text: impl Into<SharedString>,
    leading: Option<AnyElement>,
    title: String,
    status_dot: Option<u32>,
    subtitle: Option<String>,
    show_chevron: bool,
) -> Stateful<Div> {
    let title_row = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .min_w_0()
        .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(title))
        .when_some(status_dot, |row, tone| {
            row.child(div().flex_none().size(px(6.5)).rounded_full().bg(c(tone)))
        })
        .when(show_chevron, |row| row.child(header_chevron_badge(group)));

    let text_col = div()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(title_row)
        .when_some(subtitle, |col, sub| col.child(text(META, ink3()).truncate().child(sub)));

    div()
        .id(id)
        .group(group)
        .cursor_pointer()
        .min_w_0()
        .max_w_full()
        .ml(px(-8.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(10.0))
        .hover(|h| h.bg(white_at(0.06)))
        .tooltip(tip(tip_text))
        .flex()
        .items_center()
        .gap(px(9.0))
        .children(leading)
        .child(text_col)
}

/// Crisp `28x28` circular overflow menu trigger using embedded `ellipsis.svg`.
pub(super) fn header_more_button(id: &'static str, open: bool, tip_text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex_none()
        .size(px(28.0))
        .rounded_full()
        .bg(if open { white_at(0.13) } else { white_at(0.06) })
        .when(open, |d| d.shadow(vec![ring(line_control())]))
        .hover(|h| h.bg(white_at(0.12)))
        .tooltip(tip(tip_text))
        .flex()
        .items_center()
        .justify_center()
        .child(icon("ellipsis", 14.0, c(if open { ink() } else { ink2() })))
}

#[cfg(test)]
mod tests {
    use super::max_presence_avatars;

    #[test]
    fn presence_avatar_cap_scales_down_for_compact_and_open_right_pane() {
        assert_eq!(max_presence_avatars(false, false), 5);
        assert_eq!(max_presence_avatars(true, false), 3);
        assert_eq!(max_presence_avatars(false, true), 3);
        assert_eq!(max_presence_avatars(true, true), 0);
    }
}
