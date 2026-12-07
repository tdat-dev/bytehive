//! Chat interaction handlers: 1-click clipboard copy with transient feedback,
//! Ctrl+C selection copy, clickable URL/file/@mention/#channel dispatch,
//! and the reusable smart-scrolling chat feed wrapper.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::TextSelection;
use gpui_kit::*;

use crate::fleet::now_ms;

use super::look::*;
use super::markdown::{ChatLinkAction, MarkdownContext};
use super::state::{CenterView, ComposerMode, RightPanel};
use super::workspace::channel_slug;
use super::*;

impl Inbox {
    /// Builds a decoupled `MarkdownContext` wired to this `Inbox` entity for copy & link clicks.
    pub(super) fn co_md_ctx(&self, id_prefix: String, tone: u32, on_tinted: bool, cx: &mut Context<Self>) -> MarkdownContext {
        let weak_copy = cx.entity().downgrade();
        let weak_link = cx.entity().downgrade();
        MarkdownContext {
            id_prefix,
            tone,
            on_tinted,
            copied_key: self.company.copy_feedback.active_key(now_ms()),
            on_copy_code: Some(Rc::new(move |key, code, cx| {
                let _ = weak_copy.update(cx, |this, cx| this.co_copy_text(key, code, cx));
            })),
            on_link: Some(Rc::new(move |action, cx| {
                let _ = weak_link.update(cx, |this, cx| this.co_handle_link(action, cx));
            })),
            doc_order: self.company.doc_order.clone(),
            focus_handle: self.company.chat_focus.clone(),
        }
    }

    /// Copies `payload` to the system clipboard and flashes transient "Copied ✓" feedback for `key`.
    pub(super) fn co_copy_text(&mut self, key: String, payload: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(payload));
        let stamp = now_ms();
        self.company.copy_feedback.mark(key.clone(), stamp);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1850)).await;
            let _ = this.update(cx, |this, cx| {
                if this.company.copy_feedback.clear_if(&key, stamp) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Pre-keymap interceptor registered via `cx.intercept_keystrokes` so chat shortcuts run BEFORE
    /// `Textarea`/`Input` keymap actions (`Enter`, `MoveUp`, `MoveDown`, `IndentInline`, `Paste`, `Escape`).
    /// Returns `true` when the keystroke was consumed and propagation must be stopped.
    pub(super) fn co_intercept_keystroke(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.company.open
            || self.company.page_tab != super::state::TeamTab::Workspace
            || self.dialog_up()
            || self.palette.is_some()
            || self.sessions.is_some()
        {
            return false;
        }
        let k = &event.keystroke;
        let m = k.modifiers;
        // When the Create Channel modal, an active specialist Board form, or the AI Model Picker is open,
        // keep typing/clipboard/nav shortcuts inside its inputs; only plain Escape closes the active form.
        let viewing_board = matches!(&self.company.center, CenterView::Agent(pid) if pid != crate::company::types::FOUNDER_ID && self.co_is_board_open(pid));
        let kanban_form_active = viewing_board
            && (self.company.kanban_ui.creating_for.is_some() || self.company.kanban_ui.reject_task_id.is_some());
        if self.company.channel_modal.create_open || kanban_form_active || self.company.ai_picker.is_some() {
            if k.key == "escape" && !m.control && !m.alt && !m.platform && !m.shift {
                if self.company.ai_picker.is_some() {
                    self.co_close_ai_picker();
                } else if self.company.channel_modal.create_open {
                    self.company.channel_modal.create_open = false;
                } else if self.company.kanban_ui.reject_task_id.take().is_none() {
                    self.company.kanban_ui.creating_for = None;
                }
                cx.notify();
                return true;
            }
            return false;
        }
        let primary = (m.control || m.platform) && !m.alt && !m.shift;
        if primary && k.key.eq_ignore_ascii_case("f") {
            self.co_open_search(window, cx);
            return true;
        }
        if primary && k.key.eq_ignore_ascii_case("v") {
            return self.co_try_paste_clipboard_media(window, cx);
        }
        if self.co_handle_popup_key(k, window, cx) {
            return true;
        }
        if primary && k.key.eq_ignore_ascii_case("c") {
            if TextSelection::has_selection(window, cx) {
                let selected = TextSelection::selected_text(window, cx);
                if !selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected));
                    return true;
                }
            }
            return false;
        }
        if k.key == "escape" && !m.control && !m.alt && !m.platform && !m.shift {
            if self.company.chat_search.lightbox_path.take().is_some()
                || std::mem::take(&mut self.company.channel_modal.create_open)
                || std::mem::take(&mut self.company.channel_modal.manage_open)
                || self.company.chat_menu.take().is_some()
                || std::mem::take(&mut self.company.chat_search.open)
            {
                cx.notify();
                return true;
            }
            if TextSelection::has_selection(window, cx) {
                TextSelection::clear(window, cx);
                cx.notify();
                return true;
            }
        }
        false
    }

    /// Resolves the canonical persisted room ID currently displayed in the Center Stage.
    pub(super) fn co_active_room_id(&self) -> Option<String> {
        use crate::company::chat::{HQ_ROOM, dm_room_id, mission_room_id, project_room_id};
        match &self.company.center {
            CenterView::Hq => Some(HQ_ROOM.to_string()),
            CenterView::ProjectRoom(fid) => Some(project_room_id(fid)),
            CenterView::Channel(cid) => Some(cid.clone()),
            CenterView::Mission(jid) => Some(mission_room_id(jid)),
            CenterView::Agent(pid) => Some(dm_room_id(pid)),
            CenterView::Solo(idx) => self.fleet.seats.get(*idx).map(|s| format!("solo-{}", s.spec.id)),
        }
    }

    /// Resolves every active KeyPoint in `room_id` ("Unpin all").
    pub(super) fn co_resolve_all_pins(&mut self, room_id: &str, cx: &mut Context<Self>) {
        let res = self.co_engine(cx, |e, host| e.resolve_all_room_pins(host, room_id));
        if let Some(Ok(n)) = res
            && n > 0
        {
            self.toast(format!("Cleared {n} pinned key point{}.", if n == 1 { "" } else { "s" }), cx);
        }
        cx.notify();
    }

    /// Deletes an Owner message from `room_id` and persists the updated room state.
    pub(super) fn co_delete_owner_msg(&mut self, room_id: &str, seq: u64, cx: &mut Context<Self>) {
        let res = self.co_engine(cx, |e, host| e.delete_owner_message(host, room_id, seq));
        if let Some(Ok(true)) = res {
            self.toast("Message deleted.", cx);
        }
        cx.notify();
    }

    /// Dispatches clicks on URLs, file paths, `@mentions`, and `#channels` inside chat bubbles.
    pub(super) fn co_handle_link(&mut self, action: ChatLinkAction, cx: &mut Context<Self>) {
        match action {
            ChatLinkAction::Url(url) => cx.open_url(&url),
            ChatLinkAction::FilePath(path) => {
                let title = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                self.company.right_open = true;
                self.company.right_panel = RightPanel::Artifact {
                    title,
                    author: "Chat".into(),
                    path,
                    floor_dir: self.co_active_dir(),
                    verdict: None,
                };
                cx.notify();
            }
            ChatLinkAction::Mention(name) => {
                if name.eq_ignore_ascii_case("ceo") || name.eq_ignore_ascii_case("founder") {
                    self.company.solo_mode = false;
                    self.company.composer_mode = ComposerMode::Chat;
                    self.co_set_center(CenterView::Agent(crate::company::types::FOUNDER_ID.into()), cx);
                    return;
                }
                let snap = self.company_snapshot(cx);
                if let Some(m) = &snap.model
                    && let Some(p) = m.everyone().find(|p| p.name.eq_ignore_ascii_case(&name) || p.id.eq_ignore_ascii_case(&name))
                {
                    self.company.solo_mode = false;
                    self.company.composer_mode = ComposerMode::Chat;
                    self.co_set_center(CenterView::Agent(p.id.clone()), cx);
                }
            }
            ChatLinkAction::Channel(slug) => {
                if slug.eq_ignore_ascii_case("team-hq") || slug.eq_ignore_ascii_case("hq") {
                    self.company.solo_mode = false;
                    self.co_set_center(CenterView::Hq, cx);
                    return;
                }
                if let Some(ch) = self.co_active_engine().and_then(|e| {
                    e.view().channels.into_iter().find(|c| {
                        !c.archived
                            && (c.id.eq_ignore_ascii_case(&slug)
                                || c.id.eq_ignore_ascii_case(&format!("ch-{slug}"))
                                || c.name.eq_ignore_ascii_case(&slug))
                    })
                }) {
                    self.company.solo_mode = false;
                    self.company.composer_mode = ComposerMode::Chat;
                    self.co_set_center(CenterView::Channel(ch.id), cx);
                    return;
                }
                let snap = self.company_snapshot(cx);
                if let Some(m) = &snap.model {
                    if let Some(f) = m.floors.iter().find(|f| {
                        f.name.eq_ignore_ascii_case(&slug)
                            || f.id.eq_ignore_ascii_case(&slug)
                            || format!("proj-{}", f.id).eq_ignore_ascii_case(&slug)
                    }) {
                        self.company.solo_mode = false;
                        self.co_set_center(CenterView::ProjectRoom(f.id.clone()), cx);
                        return;
                    }
                    if let Some(j) = m.jobs.iter().find(|j| channel_slug(&j.title).eq_ignore_ascii_case(&slug) || j.id.eq_ignore_ascii_case(&slug)) {
                        self.company.solo_mode = false;
                        self.co_set_center(CenterView::Mission(j.id.clone()), cx);
                    }
                }
            }
        }
    }

    /// Re-wakes the target agent(s) for a previously sent Owner message without duplicating it.
    pub(super) fn co_retry_message(&mut self, room_id: &str, seq: u64, cx: &mut Context<Self>) {
        self.company.retried_at.insert((room_id.to_string(), seq), now_ms());
        let floor = self.co_current_floor_from_engine().map(|(id, _)| id);
        let res = self.co_engine(cx, |e, host| e.retry_owner_message(host, room_id, seq, floor.as_deref()));
        if let Some(Err(why)) = res {
            self.company.box_failure = Some(why);
            self.company.failed_at = now_ms();
        }
        cx.notify();
    }

    /// Reusable smart-scrolling chat feed container with floating "↓ New messages" pill.
    /// Renders every row as a direct child of the scroll container so `scroll_to_item` jumps cleanly to any `#seq`.
    pub(super) fn co_wrap_chat_feed(
        &self,
        scroll_id: &'static str,
        room_id: &str,
        msg_count: usize,
        items: Vec<Div>,
        gap: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let (handle, unread, scrolled_up) = self.company.chat_scroll.borrow_mut().sync_room(room_id, msg_count);
        let rid_scroll = room_id.to_string();
        let rid_jump = room_id.to_string();

        let mut scroll = div()
            .id(scroll_id)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&handle)
            .on_scroll(cx.listener(move |this, _, _, cx| {
                this.company.chat_scroll.borrow_mut().on_scroll(&rid_scroll);
                cx.notify();
            }))
            .px(px(S6))
            .py(px(20.0))
            .flex()
            .flex_col()
            .gap(px(gap));
        for item in items {
            scroll = scroll.child(div().w_full().flex_none().flex().justify_center().child(div().w_full().max_w(px(CHAT_COL_W)).child(item)));
        }

        let show_pill = unread > 0 || scrolled_up;
        let pill_label = if unread == 1 {
            "1 new message".to_string()
        } else if unread > 1 {
            format!("{unread} new messages")
        } else {
            "Jump to latest".to_string()
        };

        let mut wrap = div().relative().flex_1().min_h_0().child(scroll);
        if show_pill {
            let tone = if unread > 0 { review() } else { ink() };
            wrap = wrap.child(
                div()
                    .absolute()
                    .bottom(px(12.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id(SharedString::from(format!("co-jump-btm-{scroll_id}")))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded_full()
                            .bg(c(raised()))
                            .shadow(vec![ring(if unread > 0 { c(review()).opacity(0.55) } else { line_control() }), lift()])
                            .hover(|h| h.bg(c(over())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.company.chat_scroll.borrow_mut().jump_to_bottom(&rid_jump);
                                cx.notify();
                            }))
                            .child(icon("arrow-down", 12.5, c(tone)))
                            .child(text(META, tone).font_weight(FontWeight::SEMIBOLD).child(pill_label)),
                    ),
            );
        }
        wrap
    }
}
