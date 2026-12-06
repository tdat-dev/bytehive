//! Center Live Group & Direct Chat panel for the Team Workspace.
//!
//! Displays:
//! - Room header (#team-hq, #<project>, #mission-<slug>, or @Specialist DM) with active project badge,
//!   member avatars, Pinned Key Points counter, and AI Engine selector.
//! - Collapsible Lossless Key Points Bar (Decisions, Constraints, Artifacts, Open Questions)
//!   so key ideas never vanish as chat scrolls or compacts.
//! - Full persisted chat message stream (Owner, CEO, Specialists, Handoff cards, QA Verdicts,
//!   job_finish summaries) + live terminal reply preview while an agent is actively responding.
//! - Smart low-token composer with @mention chips, Pin toggle, and Chat / Mission / 1 Agent modes.

use std::collections::BTreeMap;

use chrono::{Local, TimeZone};

use crate::company::chat::{ChatMessage, ChatRoom, KeyPoint, KeyPointKind, mission_room_id, normalize_pin_text, project_room_id};
use crate::company::mission::MissionState;
use crate::company::types::FOUNDER_ID;

use super::look::*;
use super::model::{OfficeModel, OfficePerson};
use super::state::{CenterView, ComposerMode, RightPanel};
use super::workspace::{ai_label, channel_slug};
use super::*;

fn format_msg_time(ts_ms: u64) -> String {
    if ts_ms == 0 {
        return String::new();
    }
    let secs = (ts_ms / 1000) as i64;
    match Local.timestamp_opt(secs, 0).single() {
        Some(dt) => dt.format("%H:%M").to_string(),
        None => String::new(),
    }
}

fn format_msg_day(ts_ms: u64) -> Option<String> {
    if ts_ms == 0 {
        return None;
    }
    let secs = (ts_ms / 1000) as i64;
    let dt = Local.timestamp_opt(secs, 0).single()?;
    let today = Local::now().date_naive();
    let d = dt.date_naive();
    if d == today {
        Some("Today".into())
    } else if Some(d) == today.pred_opt() {
        Some("Yesterday".into())
    } else {
        Some(dt.format("%d %b %Y").to_string())
    }
}

/// Pure smooth raised-cosine ripple wave (`0.0..=1.0`) for dot `index` (`0..3`) at cycle phase `delta` (`0.0..=1.0`).
/// Each dot rises and settles smoothly across a 54% active window with a 16% stagger, matching iMessage / Grok Bot.
pub(super) fn typing_dot_wave(delta: f32, index: u8) -> f32 {
    let offset = index as f32 * 0.16;
    let local = (delta - offset).rem_euclid(1.0);
    let window = 0.54;
    if local >= window {
        0.0
    } else {
        0.5 - 0.5 * ((local / window) * std::f32::consts::TAU).cos()
    }
}

/// Smooth 60fps GPUI-animated 3-dot bouncing typing indicator (iMessage / Grok Bot wave).
/// Uses GPUI's native `Animation::repeat_synced()` so dots glide smoothly at 60fps
/// independent of the 700ms state-polling tick, with zero CPU cost when unmounted.
pub(super) fn co_typing_dots(id: impl Into<ElementId>, tone: u32, size: f32) -> AnyElement {
    let max_lift = (size * 0.52).clamp(2.2, 3.8);
    let slot = size + 1.0;
    let anim = Animation::new(std::time::Duration::from_millis(1150)).repeat_synced().with_max_fps(60.0);
    div()
        .flex()
        .items_center()
        .gap(px((size * 0.45).clamp(2.2, 3.5)))
        .h(px(slot + max_lift))
        .with_animation(id, anim, move |row, delta| {
            let mut out = row;
            for i in 0..3u8 {
                let wave = typing_dot_wave(delta, i);
                let op = 0.28 + 0.72 * wave;
                let lift = max_lift * wave;
                let dot_sz = size * (0.86 + 0.18 * wave);
                out = out.child(
                    div()
                        .size(px(slot))
                        .mt(px(max_lift - lift))
                        .mb(px(lift))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(dot_sz)).rounded_full().bg(c(tone).opacity(op))),
                );
            }
            out
        })
        .into_any_element()
}

fn pin_tone(kind: KeyPointKind) -> u32 {
    match kind {
        KeyPointKind::Decision => work(),
        KeyPointKind::Constraint => honey(),
        KeyPointKind::Artifact => review(),
        KeyPointKind::Question => danger(),
    }
}

fn msg_badge(kind: &str) -> (u32, &'static str) {
    match kind {
        "owner" => (ink2(), "Owner"),
        "ceo" => (honey(), "Team Lead"),
        "handoff" => (work(), "Handoff"),
        "verdict" => (review(), "QA"),
        "decision" => (work(), "Pinned"),
        "system" => (ink3(), "System"),
        _ => (review(), "Team"),
    }
}

impl Inbox {
    /// Renders the collapsible lossless Key Points bar right below the room header.
    pub(super) fn co_key_points_strip(&self, room_id: &str, room: Option<&ChatRoom>, cx: &mut Context<Self>) -> Option<Div> {
        let r = room?;
        let active: Vec<&KeyPoint> = r.active_key_points();
        if active.is_empty() || self.company.pins_hidden {
            return None;
        }
        let cap = r.max_active_pins();
        let mut items = div().flex().flex_col().gap(px(3.0)).max_h(px(150.0)).overflow_hidden();
        for kp in &active {
            let tone = pin_tone(kp.kind);
            let rid = room_id.to_string();
            let kpid = kp.id.clone();
            let single_line = normalize_pin_text(&kp.text);
            items = items.child(
                div()
                    .h(px(26.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .px(px(7.0))
                    .rounded(px(7.0))
                    .bg(c(panel()))
                    .shadow(vec![ring(c(tone).opacity(0.32))])
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded_full()
                                    .bg(c(tone).opacity(0.18))
                                    .child(text(META, tone).font_weight(FontWeight::SEMIBOLD).child(kp.id.clone())),
                            )
                            .child(text(META, ink()).flex_1().min_w_0().whitespace_nowrap().truncate().child(single_line))
                            .child(text(META, ink3()).flex_none().whitespace_nowrap().child(format!("by {}", kp.author))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("co-kp-res-{rid}-{kpid}")))
                            .flex_none()
                            .cursor_pointer()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(5.0))
                            .bg(white_at(0.06))
                            .hover(|h| h.bg(white_at(0.12)))
                            .tooltip(tip("Mark resolved (removes from active digest)"))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_resolve_pin(&rid, &kpid, cx)))
                            .child(text(META, ink2()).child("Done")),
                    ),
            );
        }
        let rid_all = room_id.to_string();
        Some(
            div()
                .flex_none()
                .px(px(S4))
                .py(px(6.0))
                .border_b_1()
                .border_color(line())
                .bg(c(chrome()))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(text(META, honey()).font_weight(FontWeight::SEMIBOLD).child(format!("PINNED KEY POINTS ({}/{cap})", active.len())))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("co-kp-unpin-all")
                                        .cursor_pointer()
                                        .px(px(7.0))
                                        .py(px(1.5))
                                        .rounded(px(6.0))
                                        .bg(white_at(0.06))
                                        .hover(|h| h.bg(danger_soft()))
                                        .tooltip(tip("Resolve and clear all active pins in this room"))
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_resolve_all_pins(&rid_all, cx)))
                                        .child(text(META, ink2()).child("Unpin all")),
                                )
                                .child(
                                    div()
                                        .id("co-kp-hide")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.company.pins_hidden = true;
                                            cx.notify();
                                        }))
                                        .child(text(META, ink3()).child("Hide")),
                                ),
                        ),
                )
                .child(items),
        )
    }

    /// Appends persisted chat timeline rows into `items` and records `(seq -> child_idx)` for jump-to-message scroll.
    pub(super) fn co_push_timeline(&self, room_id: &str, msgs: &[ChatMessage], m: &OfficeModel, items: &mut Vec<Div>, cx: &mut Context<Self>) {
        let days: Vec<Option<String>> = msgs.iter().map(|msg| format_msg_day(msg.ts)).collect();
        let last_owner_seq = msgs.iter().rev().find(|msg| msg.from_id == "owner").map(|msg| msg.seq);
        let last_ceo_seq = msgs.iter().rev().find(|msg| msg.from_id == FOUNDER_ID || msg.kind == "ceo").map(|msg| msg.seq);
        let ch_members: Option<Vec<String>> = room_id.starts_with("ch-").then(|| {
            self.co_active_engine()
                .and_then(|e| e.view().channels.into_iter().find(|c| c.id == room_id).map(|c| c.members))
        }).flatten();
        let mut seq_map = std::collections::HashMap::with_capacity(msgs.len());
        let mut last_day: Option<String> = None;
        for (idx, msg) in msgs.iter().enumerate() {
            let day = &days[idx];
            if day.is_some() && *day != last_day {
                if let Some(label) = day {
                    items.push(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .pt(px(8.0))
                            .pb(px(4.0))
                            .child(
                                div()
                                    .px(px(11.0))
                                    .py(px(3.0))
                                    .rounded_full()
                                    .bg(white_at(0.06))
                                    .child(text(META, ink3()).child(label.clone())),
                            ),
                    );
                }
                last_day = day.clone();
            }
            let grp = super::chat_scroll::group_position(msgs, &days, idx);
            let delivery_state = (Some(msg.seq) == last_owner_seq).then(|| {
                let targets = delivery::resolve_room_targets(room_id, msg, m, &self.fleet, ch_members.as_deref(), cx);
                let retried = self.company.retried_at.get(&(room_id.to_string(), msg.seq)).copied();
                delivery::resolve_delivery_state(msg, msgs, &targets, retried, now_ms())
            });
            seq_map.insert(msg.seq, items.len());
            items.push(self.co_chat_msg_row(room_id, msg, grp, delivery_state, Some(msg.seq) == last_ceo_seq, m, cx));
        }
        self.company.chat_scroll.borrow_mut().set_seq_indices(room_id, seq_map);
    }

    /// Renders one persisted chat message in Grok Bot (`--sand-*`) iMessage/Messenger style
    /// with 3-minute sender grouping, selectable Markdown, quote cards, inline images, rich cards, and 1-click Copy/Delete.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn co_chat_msg_row(
        &self,
        room_id: &str,
        msg: &ChatMessage,
        grp: super::chat_scroll::GroupPosition,
        delivery_state: Option<delivery::DeliveryState>,
        is_latest_ceo: bool,
        m: &OfficeModel,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_owner = msg.from_id == "owner";
        let is_system = msg.from_id == "system";
        let is_ceo = msg.from_id == FOUNDER_ID || msg.kind == "ceo";
        let is_dm = room_id.starts_with("dm-");
        let dm_partner = room_id.strip_prefix("dm-").and_then(|pid| m.person(pid));
        let person = m.person(&msg.from_id);
        let shirt = person.map(|p| p.shirt.as_str()).unwrap_or(if is_ceo { "#1c1c1c" } else { "#1680f3" });
        let cli = person.map(|p| p.cli.as_str()).unwrap_or("claude");
        let (badge_tone, badge_word) = msg_badge(&msg.kind);
        let time_str = format_msg_time(msg.ts);

        if is_system {
            let md_ctx = self.co_md_ctx(format!("md-sys-{room_id}-{}", msg.seq), ink3(), false, cx);
            return div()
                .w_full()
                .flex()
                .justify_center()
                .pt(px(8.0))
                .pb(px(2.0))
                .child(
                    div()
                        .max_w(px(560.0))
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(white_at(0.06))
                        .child(markdown::render_inline_line(&msg.text, META, &md_ctx)),
                );
        }

        let rid_pin = room_id.to_string();
        let seq = msg.seq;
        let already_pinned = msg.pin_id.is_some();
        let copy_key = format!("msg:{room_id}:{seq}");
        let now = now_ms();
        let is_copied = self.company.copy_feedback.is_copied(&copy_key, now);
        let flashing = self.company.chat_search.is_flashing(room_id, seq, now);
        let (parsed_quote, body_text) = chat_media::extract_quote_reply(&msg.text);
        let media = chat_media::extract_media_attachments(body_text);
        let top_gap = if grp.grouped_with_prev { 0.0 } else { 12.0 };

        // Owner bubble: right-aligned Grok Bot bubble
        if is_owner {
            let bubble_fill = dm_partner.map(|p| bot_tint_for(&p.name)).unwrap_or_else(user_bubble);
            let rid_rep = room_id.to_string();
            let rid_del = room_id.to_string();
            let rep_text = msg.text.clone();
            let copy_text = msg.text.clone();
            let ck = copy_key.clone();
            let mut footer = div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .pr(px(4.0))
                .child(
                    div()
                        .id(SharedString::from(format!("co-cp-o-{rid_rep}-{seq}")))
                        .cursor_pointer()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .hover(|h| h.bg(white_at(0.06)))
                        .tooltip(tip("Copy message"))
                        .on_click(cx.listener(move |this, _, _, cx| this.co_copy_text(ck.clone(), copy_text.clone(), cx)))
                        .child(text(META, if is_copied { work() } else { ink3() }).child(if is_copied { "Copied ✓" } else { "Copy" })),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("co-rep-o-{rid_rep}-{seq}")))
                        .cursor_pointer()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .hover(|h| h.bg(white_at(0.06)))
                        .tooltip(tip("Quote & reply to this message"))
                        .on_click(cx.listener(move |this, _, window, cx| this.co_set_reply(&rid_rep, seq, "You", &rep_text, window, cx)))
                        .child(text(META, ink3()).child("Reply")),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("co-del-o-{rid_del}-{seq}")))
                        .cursor_pointer()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .hover(|h| h.bg(danger_soft()))
                        .tooltip(tip("Delete this message"))
                        .on_click(cx.listener(move |this, _, _, cx| this.co_delete_owner_msg(&rid_del, seq, cx)))
                        .child(text(META, ink3()).child("Delete")),
                );
            if let Some(pid) = &msg.pin_id {
                footer = footer.child(text(META, work()).child(format!("Pinned {pid}")));
            } else {
                footer = footer.child(
                    div()
                        .id(SharedString::from(format!("co-pin-m-{rid_pin}-{seq}")))
                        .cursor_pointer()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .hover(|h| h.bg(white_at(0.06)))
                        .tooltip(tip("Pin as key decision (never lost on compaction)"))
                        .on_click(cx.listener(move |this, _, _, cx| this.co_pin_msg(&rid_pin, seq, KeyPointKind::Decision, cx)))
                        .child(text(META, ink3()).child("Pin")),
                );
            }
            if let Some(ds) = delivery_state {
                footer = footer.child(delivery::render_delivery_badge(room_id, seq, ds, cx));
            }
            if !time_str.is_empty() && !grp.grouped_with_next {
                footer = footer.child(text(META, ink3()).child(time_str));
            }

            let md_ctx = self.co_md_ctx(format!("md-{room_id}-{seq}"), 0xf5f5f5, true, cx);
            let ctx_rid = room_id.to_string();
            let ctx_txt = msg.text.clone();
            let mut ob = div()
                .max_w(px(580.0))
                .min_w_0()
                .overflow_hidden()
                .px(px(14.0))
                .py(px(8.0))
                .rounded_tl(px(R_BUBBLE))
                .rounded_tr(px(if grp.grouped_with_prev { 6.0 } else { R_BUBBLE }))
                .rounded_bl(px(R_BUBBLE))
                .rounded_br(px(if grp.grouped_with_next { 6.0 } else { 5.0 }))
                .bg(c(bubble_fill))
                .when(flashing, |b| b.shadow(vec![ring(c(honey()).opacity(0.95))]))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        this.co_open_chat_menu(ctx_rid.clone(), seq, "You".into(), ctx_txt.clone(), true, ev.position, window, cx);
                    }),
                )
                .flex()
                .flex_col()
                .gap(px(5.0));
            if let Some(q) = &parsed_quote {
                ob = ob.child(self.co_quote_card(room_id, seq, q, true, cx));
            }
            if !media.body.trim().is_empty() {
                ob = ob.child(markdown::render_markdown(&media.body, &md_ctx));
            }
            if let Some(strip) = self.co_image_strip(&format!("o-{room_id}-{seq}"), &media.images, cx) {
                ob = ob.child(strip);
            }
            if let Some(chips) = self.co_file_chips(&media.files, &media.images, true) {
                ob = ob.child(chips);
            }
            return div()
                .w_full()
                .min_w_0()
                .pt(px(top_gap))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(2.0))
                .pl(px(64.0))
                .child(ob)
                .child(footer);
        }

        // Agent / CEO bubble: left-aligned soft bubble + bottom-left aligned 30px avatar
        let display_name = if is_ceo { "CEO".to_string() } else { msg.from_name.clone() };
        let sender_id_avatar = msg.from_id.clone();
        let can_dm = !is_dm && !is_ceo && m.person(&msg.from_id).is_some();
        let avatar_el = div()
            .id(SharedString::from(format!("co-av-{rid_pin}-{seq}")))
            .flex_none()
            .when(can_dm, |d| {
                d.cursor_pointer()
                    .tooltip(tip(format!("Open private DM with {display_name} to assign work")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(sender_id_avatar.clone()), cx);
                    }))
            })
            .child(self.co_avatar(&display_name, shirt, cli, is_ceo, 30.0));

        let mut head = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.0))
            .pl(px(4.0))
            .child(text(META, ink2()).font_weight(FontWeight::MEDIUM).child(display_name.clone()))
            .child(text(META, ink3()).child(ai_label(cli)));

        if matches!(msg.kind.as_str(), "handoff" | "verdict" | "decision") {
            head = head.child(div().px(px(6.0)).py(px(1.0)).rounded_full().bg(c(badge_tone).opacity(0.16)).child(text(META, badge_tone).child(badge_word)));
        }
        if !time_str.is_empty() {
            head = head.child(text(META, ink3()).child(time_str));
        }
        if let Some(pid) = &msg.pin_id {
            head = head.child(div().px(px(6.0)).py(px(1.0)).rounded_full().bg(c(work()).opacity(0.16)).child(text(META, work()).child(format!("Pinned {pid}"))));
        }

        let md_ctx = self.co_md_ctx(format!("md-{room_id}-{seq}"), ink(), false, cx);
        let ctx_rid = room_id.to_string();
        let ctx_author = display_name.clone();
        let ctx_txt = msg.text.clone();
        let rich = chat_cards::detect_rich_cards(msg);
        let mut bubble = div()
            .max_w(px(640.0))
            .min_w_0()
            .overflow_hidden()
            .px(px(14.0))
            .py(px(8.0))
            .rounded_tl(px(if grp.grouped_with_prev { 6.0 } else { R_BUBBLE }))
            .rounded_tr(px(R_BUBBLE))
            .rounded_br(px(R_BUBBLE))
            .rounded_bl(px(if grp.grouped_with_next { 6.0 } else { 5.0 }))
            .bg(c(agent_bubble()))
            .when(flashing, |b| b.shadow(vec![ring(c(review()).opacity(0.95))]))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    this.co_open_chat_menu(ctx_rid.clone(), seq, ctx_author.clone(), ctx_txt.clone(), false, ev.position, window, cx);
                }),
            )
            .flex()
            .flex_col()
            .gap(px(6.0));
        if let Some(rh) = chat_cards::render_rich_header(&rich) {
            bubble = bubble.child(rh);
        }
        if let Some(act) = &msg.activity {
            bubble = bubble.child(activity::render_persisted_accordion(self, format!("act:{room_id}:{seq}"), act, cx));
        }
        if let Some(q) = &parsed_quote {
            bubble = bubble.child(self.co_quote_card(room_id, seq, q, false, cx));
        }
        if !media.body.trim().is_empty() {
            bubble = bubble.child(markdown::render_markdown(&media.body, &md_ctx));
        }
        if let Some(strip) = self.co_image_strip(&format!("a-{room_id}-{seq}"), &media.images, cx) {
            bubble = bubble.child(strip);
        }
        if let Some(chips) = self.co_file_chips(&media.files, &media.images, false) {
            bubble = bubble.child(chips);
        }

        if let Some(art) = &msg.artifact {
            let art_path = art.clone();
            let author = display_name.clone();
            let floor_dir = self.co_active_floor(m).map(|f| f.dir.clone());
            bubble = bubble.child(
                card()
                    .p(px(S2))
                    .bg(c(raised()))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(text(META, review()).truncate().child(art.clone()))
                    .child(button(SharedString::from(format!("co-art-{seq}")), "Inspect", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        this.company.right_open = true;
                        this.company.right_panel = RightPanel::Artifact {
                            title: art_path.clone(),
                            author: author.clone(),
                            path: art_path.clone(),
                            floor_dir: floor_dir.clone(),
                            verdict: None,
                        };
                        cx.notify();
                    }))),
            );
        }
        if let Some(bar) = chat_cards::render_plan_approval_bar(room_id, msg, m, is_latest_ceo, cx) {
            bubble = bubble.child(bar);
        }

        let rid_rep = room_id.to_string();
        let rep_author = display_name.clone();
        let rep_text = msg.text.clone();
        let copy_text = msg.text.clone();
        let ck = copy_key;
        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(4.0))
            .child(
                div()
                    .id(SharedString::from(format!("co-cp-a-{rid_rep}-{seq}")))
                    .cursor_pointer()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.08)))
                    .tooltip(tip("Copy message"))
                    .on_click(cx.listener(move |this, _, _, cx| this.co_copy_text(ck.clone(), copy_text.clone(), cx)))
                    .child(text(META, if is_copied { work() } else { ink3() }).child(if is_copied { "Copied ✓" } else { "Copy" })),
            )
            .child(
                div()
                    .id(SharedString::from(format!("co-rep-a-{rid_rep}-{seq}")))
                    .cursor_pointer()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.08)))
                    .tooltip(tip(format!("Quote & reply to {rep_author}")))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_set_reply(&rid_rep, seq, &rep_author, &rep_text, window, cx)))
                    .child(text(META, ink3()).child("Reply")),
            );
        if can_dm {
            let dm_target = msg.from_id.clone();
            let dm_name = display_name.clone();
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("co-dm-btn-{rid_pin}-{seq}")))
                    .cursor_pointer()
                    .px(px(7.0))
                    .py(px(1.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.08)))
                    .tooltip(tip(format!("Open private DM with {dm_name} to assign work")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(dm_target.clone()), cx);
                    }))
                    .child(text(META, review()).child(format!("DM {dm_name}"))),
            );
        }
        if !already_pinned {
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("co-pin-m-{rid_pin}-{seq}")))
                    .cursor_pointer()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.08)))
                    .tooltip(tip("Pin as key decision (never lost on compaction)"))
                    .on_click(cx.listener(move |this, _, _, cx| this.co_pin_msg(&rid_pin, seq, KeyPointKind::Decision, cx)))
                    .child(text(META, ink3()).child("Pin")),
            );
        }

        let avatar_slot = if grp.grouped_with_next {
            div().w(px(30.0)).flex_none().into_any_element()
        } else {
            avatar_el.into_any_element()
        };

        div()
            .w_full()
            .min_w_0()
            .pt(px(top_gap))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.0))
            .pr(px(48.0))
            .when(!is_dm && !grp.grouped_with_prev, |d| d.child(div().pl(px(38.0)).child(head)))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_end()
                    .gap(px(8.0))
                    .child(avatar_slot)
                    .child(bubble),
            )
            .child(div().pl(px(38.0)).child(actions))
    }

    /// Live Agent Thinking & Execution Steps Activity Card inside the chat stream, strictly room-scoped.
    pub(super) fn co_live_agent_bubble(&self, person: &OfficePerson, room_id: &str, cx: &mut Context<Self>) -> Option<Div> {
        if !person.is_working_in_room(room_id) {
            return None;
        }
        activity::render_live_activity_card(self, person, cx)
    }

    /// Project Team Group Chat room (`#<project>`): dedicated shared discussion room for one project.
    pub(super) fn co_project_group_room(
        &self,
        floor_id: &str,
        m: &OfficeModel,
        rooms: &BTreeMap<String, ChatRoom>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let floor = m.floors.iter().find(|f| f.id == floor_id);
        let floor_name = floor.map(|f| f.name.clone()).unwrap_or_else(|| floor_id.to_string());
        let room_id = project_room_id(floor_id);
        let room = rooms.get(&room_id);
        let pin_count = room.map(|r| r.active_key_points().len()).unwrap_or(0);
        let ceo_cli = m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli());
        let ceo_model = m.founder.as_ref().and_then(|f| f.model.as_deref());
        let ceo_effort = m.founder.as_ref().and_then(|f| f.effort.as_deref());
        let header_picker = self.company.ai_picker.as_deref() == Some("hdr-proj");
        let member_count = m.everyone().count();
        let member_label = if member_count == 1 { "1 member".to_string() } else { format!("{member_count} members") };

        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(S2))
            .h(px(52.0))
            .px(px(S4))
            .border_b_1()
            .border_color(line())
            .bg(c(ground()))
            .child(div().w_0().flex_1().min_w_0())
            .child(
                div()
                    .id("co-proj-island")
                    .flex_none()
                    .cursor_pointer()
                    .px(px(14.0))
                    .py(px(5.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.06)))
                    .tooltip(tip("Click to toggle group details & decisions"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.right_open = !this.company.right_open;
                        cx.notify();
                    }))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("#{floor_name}")))
                            .child(text(META, ink3()).child("\u{203a}")),
                    )
                    .child(text(META, ink3()).child(format!("{member_label} · Project Group"))),
            )
            .child(
                div()
                    .w_0()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(self.co_presence_strip(m, cx))
                    .when(pin_count > 0, |d| {
                        d.child(
                            button(
                                "co-proj-pins-btn",
                                format!("Pins ({pin_count})"),
                                if !self.company.pins_hidden { Btn::Primary } else { Btn::Secondary },
                                true,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.company.pins_hidden = !this.company.pins_hidden;
                                cx.notify();
                            })),
                        )
                    })
                    .child(self.co_ai_pill("co-hdr-proj-ai", "hdr-proj", &ceo_cli, ceo_model, ceo_effort, cx)),
            );

        let pins_strip = self.co_key_points_strip(&room_id, room, cx);
        let msgs = room.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let search_bar = self.co_search_bar(&room_id, msgs, cx);

        let mut items: Vec<Div> = Vec::new();
        if header_picker {
            items.push(self.co_ai_popover(
                "co-hdr-proj-pop",
                &ceo_cli,
                ceo_model,
                ceo_effort,
                super::model_picker::PickerTarget::Person { id: FOUNDER_ID.into(), show_apply_all: true },
                cx,
            ));
        }
        if msgs.is_empty() {
            items.push(
                div()
                    .w_full()
                    .py(px(56.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(text(PAGE, ink()).child(format!("#{floor_name}")))
                    .child(text(BODY, ink3()).child("Team group discussion · @mention a teammate or click their name to DM & assign work.")),
            );
        } else {
            self.co_push_timeline(&room_id, msgs, m, &mut items, cx);
        }
        for person in m.everyone() {
            if let Some(live) = self.co_live_agent_bubble(person, &room_id, cx) {
                items.push(live);
            }
        }

        let feed = self.co_wrap_chat_feed("co-proj-chat-scroll", &room_id, msgs.len(), items, 4.0, cx);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(pins_strip)
            .children(search_bar)
            .child(feed)
            .into_any_element()
    }

    /// Helper: builds a clean channel slug for mission titles.
    #[allow(dead_code)]
    pub(super) fn co_mission_slug(title: &str) -> String {
        channel_slug(title)
    }
}

/// Helper to merge legacy Mission feed entries when a mission chat room has not been populated yet.
pub(super) fn mission_has_room_msgs(rooms: &BTreeMap<String, ChatRoom>, job_id: &str) -> bool {
    rooms.get(&mission_room_id(job_id)).is_some_and(|r| !r.messages.is_empty())
}

#[allow(dead_code)]
pub(super) fn mission_room_ref<'a>(rooms: &'a BTreeMap<String, ChatRoom>, ms: &MissionState) -> Option<&'a ChatRoom> {
    rooms.get(&mission_room_id(&ms.job_id))
}

#[cfg(test)]
mod typing_tests {
    use super::typing_dot_wave;

    #[test]
    fn wave_is_bounded_staggered_and_smooth() {
        for i in 0..3u8 {
            for step in 0..=100 {
                let d = step as f32 / 100.0;
                let w = typing_dot_wave(d, i);
                assert!((0.0..=1.0001).contains(&w), "out of bounds {w} at d={d}, i={i}");
            }
        }
        // Dot 0 peaks at delta = 0.27 (half of 0.54 window), while dot 2 peaks 0.32 later
        assert!(typing_dot_wave(0.27, 0) > 0.99);
        assert!(typing_dot_wave(0.27, 0) > typing_dot_wave(0.27, 2));
        assert!(typing_dot_wave(0.59, 2) > 0.99);
    }
}
