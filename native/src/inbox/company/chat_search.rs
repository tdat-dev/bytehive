//! In-Room Search (`Ctrl+F`) with filter pills (`All`, `Decisions`, `Artifacts`, `Code`),
//! match navigation (`Enter` / `Shift+Enter`), and scroll-to-message highlight flash.

use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;

use crate::company::chat::ChatMessage;
use crate::fleet::now_ms;

use super::look::*;
use super::*;

const FLASH_MS: u64 = 1700;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::inbox) enum SearchFilter {
    #[default]
    All,
    Decisions,
    Artifacts,
    Code,
}

impl SearchFilter {
    pub(super) const ALL: [Self; 4] = [Self::All, Self::Decisions, Self::Artifacts, Self::Code];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Decisions => "Decisions",
            Self::Artifacts => "Artifacts",
            Self::Code => "Code",
        }
    }
}

#[derive(Default)]
pub(in crate::inbox) struct RoomSearchState {
    pub open: bool,
    pub input: Option<Entity<InputState>>,
    pub filter: SearchFilter,
    pub current_idx: usize,
    pub has_jumped: bool,
    pub flash_seq: Option<(String, u64, u64)>,
    pub lightbox_path: Option<String>,
}

impl RoomSearchState {
    pub(super) fn is_flashing(&self, room_id: &str, seq: u64, now: u64) -> bool {
        self.flash_seq.as_ref().is_some_and(|(r, s, until)| r == room_id && *s == seq && now < *until)
    }

    pub(super) fn reset_cursor(&mut self) {
        self.current_idx = 0;
        self.has_jumped = false;
    }

    /// Advances the active match index, landing on match `0` (`1/N`) on the first forward step.
    pub(super) fn step_index(&mut self, len: usize, forward: bool) -> Option<usize> {
        if len == 0 {
            return None;
        }
        let next = if !self.has_jumped {
            self.has_jumped = true;
            if forward { 0 } else { len - 1 }
        } else {
            let cur = self.current_idx % len;
            if forward { (cur + 1) % len } else if cur == 0 { len - 1 } else { cur - 1 }
        };
        self.current_idx = next;
        Some(next)
    }
}

/// Pure search matcher combining filter pill and Unicode case-insensitive keyword match (incl. Vietnamese).
pub(super) fn matches_search(msg: &ChatMessage, query: &str, filter: SearchFilter) -> bool {
    let filter_ok = match filter {
        SearchFilter::All => true,
        SearchFilter::Decisions => msg.pin_id.is_some() || msg.kind == "decision",
        SearchFilter::Artifacts => msg.artifact.is_some(),
        SearchFilter::Code => msg.text.contains("```") || msg.text.contains('`'),
    };
    if !filter_ok {
        return false;
    }
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    msg.text.to_lowercase().contains(&q)
        || msg.from_name.to_lowercase().contains(&q)
        || msg.artifact.as_deref().is_some_and(|a| a.to_lowercase().contains(&q))
}

impl Inbox {
    pub(super) fn co_open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.chat_search.input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search in room (Enter next, Shift+Enter prev)..."));
            let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => {
                    this.company.chat_search.reset_cursor();
                    cx.notify();
                }
                InputEvent::PressEnter { shift, .. } => this.co_step_search_active(!*shift, cx),
                _ => {}
            });
            self.company.subs.push(sub);
            self.company.chat_search.input = Some(input);
        }
        self.company.chat_search.open = true;
        self.company.chat_search.reset_cursor();
        if let Some(inp) = self.company.chat_search.input.clone() {
            inp.update(cx, |i, cx| i.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn co_close_search(&mut self, cx: &mut Context<Self>) {
        self.company.chat_search.open = false;
        cx.notify();
    }

    /// Scrolls the room feed directly to message `#seq` and flashes a highlight ring.
    pub(super) fn co_jump_to_msg(&mut self, room_id: &str, seq: u64, cx: &mut Context<Self>) {
        self.company.chat_scroll.borrow().scroll_to_seq(room_id, seq);
        let until = now_ms() + FLASH_MS;
        let rid = room_id.to_string();
        self.company.chat_search.flash_seq = Some((rid.clone(), seq, until));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(FLASH_MS + 50)).await;
            let _ = this.update(cx, |this, cx| {
                if this.company.chat_search.flash_seq.as_ref().is_some_and(|(r, s, u)| r == &rid && *s == seq && *u == until) {
                    this.company.chat_search.flash_seq = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn co_step_search_active(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(room_id) = self.co_active_room_id() else { return };
        let query = self.company.chat_search.input.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let filter = self.company.chat_search.filter;
        let matches: Vec<u64> = self
            .co_active_engine()
            .and_then(|e| e.view().rooms.get(&room_id).cloned())
            .map(|r| r.messages.iter().filter(|m| matches_search(m, &query, filter)).map(|m| m.seq).collect())
            .unwrap_or_default();
        let Some(next) = self.company.chat_search.step_index(matches.len(), forward) else {
            return;
        };
        self.co_jump_to_msg(&room_id, matches[next], cx);
    }

    /// Renders the inline `Ctrl+F` search bar with filter pills, match counter, and Prev/Next buttons.
    pub(super) fn co_search_bar(&self, room_id: &str, msgs: &[ChatMessage], cx: &mut Context<Self>) -> Option<Div> {
        if !self.company.chat_search.open {
            return None;
        }
        let input = self.company.chat_search.input.as_ref()?;
        let query = input.read(cx).value().to_string();
        let filter = self.company.chat_search.filter;
        let matched: Vec<u64> = msgs.iter().filter(|m| matches_search(m, &query, filter)).map(|m| m.seq).collect();
        let count_label = if matched.is_empty() {
            "0/0".to_string()
        } else {
            format!("{}/{}", (self.company.chat_search.current_idx % matched.len()) + 1, matched.len())
        };

        let mut pills = div().flex().items_center().gap(px(4.0));
        for f in SearchFilter::ALL {
            let active = f == filter;
            pills = pills.child(
                div()
                    .id(SharedString::from(format!("co-sf-{}", f.label())))
                    .cursor_pointer()
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(if active { c(review()).opacity(0.22) } else { white_at(0.06) })
                    .hover(|h| h.bg(white_at(0.12)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.chat_search.filter = f;
                        this.company.chat_search.reset_cursor();
                        cx.notify();
                    }))
                    .child(text(META, if active { review() } else { ink2() }).child(f.label())),
            );
        }

        let rid_prev = room_id.to_string();
        let rid_next = room_id.to_string();
        let m_prev = matched.clone();
        let m_next = matched;

        Some(
            div()
                .flex_none()
                .px(px(S6))
                .py(px(7.0))
                .border_b_1()
                .border_color(line())
                .bg(c(chrome()))
                .child(
                    div()
                        .w_full()
                        .max_w(px(CHAT_COL_W))
                        .mx_auto()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(8.0))
                                .bg(c(ground()))
                                .shadow(vec![ring(line_control())])
                                .child(Input::new(input).appearance(false).with_size(px(13.0 / 0.875))),
                        )
                        .child(pills)
                        .child(text(META, ink3()).child(count_label))
                        .child(
                            div()
                                .id("co-sf-prev")
                                .cursor_pointer()
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .bg(white_at(0.06))
                                .hover(|h| h.bg(white_at(0.13)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .tooltip(tip("Previous match (Shift+Enter)"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(prev) = this.company.chat_search.step_index(m_prev.len(), false) {
                                        this.co_jump_to_msg(&rid_prev, m_prev[prev], cx);
                                    }
                                }))
                                .child(icon("chevron-up", 13.0, c(ink2()))),
                        )
                        .child(
                            div()
                                .id("co-sf-next")
                                .cursor_pointer()
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .bg(white_at(0.06))
                                .hover(|h| h.bg(white_at(0.13)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .tooltip(tip("Next match (Enter)"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(next) = this.company.chat_search.step_index(m_next.len(), true) {
                                        this.co_jump_to_msg(&rid_next, m_next[next], cx);
                                    }
                                }))
                                .child(icon("chevron-down", 13.0, c(ink2()))),
                        )
                        .child(
                            div()
                                .id("co-sf-close")
                                .cursor_pointer()
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .hover(|h| h.bg(white_at(0.10)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .tooltip(tip("Close search (Esc)"))
                                .on_click(cx.listener(|this, _, _, cx| this.co_close_search(cx)))
                                .child(icon("x", 13.0, c(ink3()))),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{RoomSearchState, SearchFilter, matches_search};
    use crate::company::chat::ChatMessage;

    fn msg(seq: u64, text: &str, artifact: Option<&str>, pin: Option<&str>) -> ChatMessage {
        ChatMessage {
            seq, ts: 100, from_id: "p-nam".into(), from_name: "Nam".into(), role: "dev".into(),
            kind: "specialist".into(), text: text.into(), mentions: vec![],
            artifact: artifact.map(str::to_string), pin_id: pin.map(str::to_string), activity: None,
        }
    }

    #[test]
    fn search_filters_and_vietnamese_unicode_matching() {
        let m_code = msg(1, "Fixed `chat_view.rs` parser", None, None);
        let m_dec = msg(2, "Đã tổng hợp báo cáo Phase 1C", None, Some("D1"));
        let m_art = msg(3, "Deliverable ready", Some("docs/spec.md"), None);

        assert!(matches_search(&m_code, "chat_view", SearchFilter::Code));
        assert!(!matches_search(&m_dec, "", SearchFilter::Code));
        assert!(matches_search(&m_dec, "đã", SearchFilter::Decisions));
        assert!(matches_search(&m_dec, "TỔNG", SearchFilter::All));
        assert!(matches_search(&m_art, "spec", SearchFilter::Artifacts));
        assert!(!matches_search(&m_code, "", SearchFilter::Artifacts));
    }

    #[test]
    fn first_enter_jumps_to_first_match_before_advancing() {
        let mut st = RoomSearchState::default();
        assert_eq!(st.step_index(3, true), Some(0));
        assert_eq!(st.step_index(3, true), Some(1));
        assert_eq!(st.step_index(3, false), Some(0));
        st.reset_cursor();
        assert_eq!(st.step_index(3, false), Some(2));
        assert_eq!(st.step_index(0, true), None);
    }
}
