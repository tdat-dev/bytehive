//! Right-click context menu for chat bubbles: Copy selection (when text is selected),
//! Copy message, and Quote Reply, with viewport clamping and click-outside/Esc dismissal.

use gpui_kit::base::TextSelection;
use gpui_kit::*;

use super::look::*;
use super::*;

#[derive(Clone, Debug)]
pub(in crate::inbox) struct ChatContextMenu {
    pub position: Point<Pixels>,
    pub room_id: String,
    pub seq: u64,
    pub author: String,
    pub msg_text: String,
    pub is_owner: bool,
    pub selected_text: Option<String>,
}

const MENU_W: f32 = 196.0;
const MENU_H_MAX: f32 = 160.0;

pub(super) fn clamp_menu_origin(pos: Point<Pixels>, viewport: Size<Pixels>) -> Point<Pixels> {
    let max_x = (viewport.width.as_f32() - MENU_W - 12.0).max(8.0);
    let max_y = (viewport.height.as_f32() - MENU_H_MAX - 12.0).max(8.0);
    point(px(pos.x.as_f32().clamp(8.0, max_x)), px(pos.y.as_f32().clamp(8.0, max_y)))
}

impl Inbox {
    /// Opens the bubble right-click context menu, snapshotting any active window text selection.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn co_open_chat_menu(
        &mut self,
        room_id: String,
        seq: u64,
        author: String,
        msg_text: String,
        is_owner: bool,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected_text = if TextSelection::has_selection(window, cx) {
            let s = TextSelection::selected_text(window, cx);
            (!s.is_empty()).then_some(s)
        } else {
            None
        };
        self.company.menu = None;
        self.company.chat_menu = Some(ChatContextMenu {
            position,
            room_id,
            seq,
            author,
            msg_text,
            is_owner,
            selected_text,
        });
        cx.notify();
    }

    /// Renders the floating right-click context menu with a full-screen dismiss backdrop.
    pub(super) fn co_chat_context_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let m = self.company.chat_menu.as_ref()?.clone();
        let origin = clamp_menu_origin(m.position, window.viewport_size());

        let item = |id: &'static str, label: &'static str, shortcut: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .hover(|h| h.bg(white_at(0.10)))
                .child(text(META, ink()).font_weight(FontWeight::MEDIUM).child(label))
                .when(!shortcut.is_empty(), |d| d.child(text(META, ink3()).child(shortcut)))
        };

        let mut panel = div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(px(MENU_W))
            .p(px(5.0))
            .rounded(px(11.0))
            .bg(c(raised()))
            .shadow(vec![ring(line_control()), lift()])
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .flex()
            .flex_col()
            .gap(px(2.0));

        if let Some(sel) = m.selected_text.clone() {
            let key = format!("sel:{}:{}", m.room_id, m.seq);
            panel = panel.child(item("co-ctx-copy-sel", "Copy selection", "Ctrl+C").on_click(cx.listener(
                move |this, _, _, cx| {
                    this.company.chat_menu = None;
                    this.co_copy_text(key.clone(), sel.clone(), cx);
                },
            )));
        }

        let msg_copy = m.msg_text.clone();
        let msg_key = format!("msg:{}:{}", m.room_id, m.seq);
        panel = panel.child(item("co-ctx-copy-msg", "Copy message", "").on_click(cx.listener(
            move |this, _, _, cx| {
                this.company.chat_menu = None;
                this.co_copy_text(msg_key.clone(), msg_copy.clone(), cx);
            },
        )));

        let rid = m.room_id.clone();
        let author = m.author.clone();
        let msg_rep = m.msg_text.clone();
        let seq = m.seq;
        panel = panel.child(item("co-ctx-reply", "Quote Reply", "").on_click(cx.listener(
            move |this, _, window, cx| {
                this.company.chat_menu = None;
                this.co_set_reply(&rid, seq, &author, &msg_rep, window, cx);
            },
        )));

        if m.is_owner {
            let rid_del = m.room_id.clone();
            panel = panel.child(
                div()
                    .id("co-ctx-delete")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .hover(|h| h.bg(danger_soft()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.chat_menu = None;
                        this.co_delete_owner_msg(&rid_del, seq, cx);
                    }))
                    .child(text(META, danger()).font_weight(FontWeight::MEDIUM).child("Delete message")),
            );
        }

        Some(
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.company.chat_menu = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.company.chat_menu = None;
                        cx.notify();
                    }),
                )
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px, size};

    use super::{MENU_H_MAX, MENU_W, clamp_menu_origin};

    #[test]
    fn context_menu_clamps_inside_viewport_edges() {
        let vp = size(px(800.0), px(600.0));
        let p = clamp_menu_origin(point(px(790.0), px(590.0)), vp);
        assert!(p.x.as_f32() + MENU_W <= 800.0);
        assert!(p.y.as_f32() + MENU_H_MAX <= 600.0);
        let p2 = clamp_menu_origin(point(px(-20.0), px(-10.0)), vp);
        assert_eq!(p2, point(px(8.0), px(8.0)));
    }
}
