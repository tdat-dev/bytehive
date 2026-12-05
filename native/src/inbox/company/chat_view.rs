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

use crate::company::chat::{ChatMessage, ChatRoom, KeyPoint, KeyPointKind, mission_room_id, project_room_id};
use crate::company::mission::MissionState;
use crate::company::types::{FOUNDER_ID, Rank};

use super::look::*;
use super::model::{OfficeModel, OfficePerson, OfficeState};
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

/// Animated 3-dot bouncing typing indicator (Telegram / Zalo / Google Chat / Grok style).
pub(super) fn co_typing_dots(tone: u32, size: f32) -> Div {
    let phase = (now_ms() / 320) % 3;
    let mut row = div().flex().items_center().gap(px(3.5)).h(px(size + 4.0));
    for i in 0..3u64 {
        let active = phase == i;
        let trail = (phase + 2) % 3 == i;
        let op = if active { 1.0 } else if trail { 0.55 } else { 0.22 };
        let lift = if active { 3.0 } else { 0.0 };
        row = row.child(
            div()
                .size(px(size))
                .mb(px(lift))
                .rounded_full()
                .bg(c(tone).opacity(op)),
        );
    }
    row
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
        let mut items = div().flex().flex_col().gap(px(5.0));
        for kp in &active {
            let tone = pin_tone(kp.kind);
            let rid = room_id.to_string();
            let kpid = kp.id.clone();
            items = items.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(8.0))
                    .bg(c(panel()))
                    .shadow(vec![ring(c(tone).opacity(0.32))])
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded_full()
                                    .bg(c(tone).opacity(0.18))
                                    .child(text(META, tone).font_weight(FontWeight::SEMIBOLD).child(kp.id.clone())),
                            )
                            .child(text(META, ink()).truncate().child(kp.text.clone()))
                            .child(text(META, ink3()).flex_none().child(format!("by {}", kp.author))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("co-kp-res-{rid}-{kpid}")))
                            .flex_none()
                            .cursor_pointer()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(white_at(0.06))
                            .hover(|h| h.bg(white_at(0.12)))
                            .tooltip(tip("Mark resolved (removes from active digest)"))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_resolve_pin(&rid, &kpid, cx)))
                            .child(text(META, ink2()).child("Done")),
                    ),
            );
        }
        Some(
            div()
                .flex_none()
                .px(px(S4))
                .py(px(8.0))
                .border_b_1()
                .border_color(line())
                .bg(c(chrome()))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(text(META, honey()).font_weight(FontWeight::SEMIBOLD).child(format!("PINNED KEY POINTS ({}) · Preserved across compactions", active.len())))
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
                )
                .child(items),
        )
    }

    /// Renders a persisted chat timeline with Telegram/Zalo-style date divider pills between days.
    pub(super) fn co_chat_timeline(&self, room_id: &str, msgs: &[ChatMessage], m: &OfficeModel, cx: &mut Context<Self>) -> Vec<Div> {
        let mut out: Vec<Div> = Vec::with_capacity(msgs.len() + 2);
        let mut last_day: Option<String> = None;
        for msg in msgs {
            let day = format_msg_day(msg.ts);
            if day.is_some() && day != last_day {
                if let Some(label) = &day {
                    out.push(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .py(px(4.0))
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
                last_day = day;
            }
            out.push(self.co_chat_msg_row(room_id, msg, m, cx));
        }
        out
    }

    /// Renders one persisted chat message in Grok Bot (`--sand-*`) iMessage/Messenger style:
    /// - Owner bubbles sit right-aligned (`rounded 18px`, `#363638` dark / `#1C1C1C` light, or Bot-Tint in DMs).
    /// - Agent/CEO bubbles sit left-aligned (`#1F1F1F` dark / `#F1F1F1` light, `rounded 18px`) with avatar
    ///   aligned cleanly to the bubble's bottom-left edge and header/actions aligned flush with bubble left.
    pub(super) fn co_chat_msg_row(&self, room_id: &str, msg: &ChatMessage, m: &OfficeModel, cx: &mut Context<Self>) -> Div {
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
            return div()
                .w_full()
                .flex()
                .justify_center()
                .py(px(2.0))
                .child(
                    div()
                        .max_w(px(560.0))
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(white_at(0.06))
                        .child(text(META, ink3()).child(msg.text.clone())),
                );
        }

        let rid_pin = room_id.to_string();
        let seq = msg.seq;
        let already_pinned = msg.pin_id.is_some();

        // Owner bubble: right-aligned Grok Bot bubble
        if is_owner {
            let bubble_fill = dm_partner.map(|p| bot_tint_for(&p.name)).unwrap_or_else(user_bubble);
            let mut footer = div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .pr(px(4.0));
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
            if !time_str.is_empty() {
                footer = footer.child(text(META, ink3()).child(time_str));
            }

            return div()
                .w_full()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(3.0))
                .pl(px(64.0))
                .child(
                    div()
                        .max_w(px(520.0))
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded_tl(px(R_BUBBLE))
                        .rounded_tr(px(R_BUBBLE))
                        .rounded_bl(px(R_BUBBLE))
                        .rounded_br(px(5.0))
                        .bg(c(bubble_fill))
                        .child(text(BODY, 0xf5f5f5).child(msg.text.clone())),
                )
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

        let mut bubble = div()
            .max_w(px(560.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded_tl(px(R_BUBBLE))
            .rounded_tr(px(R_BUBBLE))
            .rounded_br(px(R_BUBBLE))
            .rounded_bl(px(5.0))
            .bg(c(agent_bubble()))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(text(BODY, ink()).child(msg.text.clone()));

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

        let mut actions = div().flex().items_center().gap(px(6.0)).pl(px(4.0));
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

        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(3.0))
            .pr(px(48.0))
            .when(!is_dm, |d| d.child(div().pl(px(38.0)).child(head)))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_end()
                    .gap(px(8.0))
                    .child(avatar_el)
                    .child(bubble),
            )
            .when(can_dm || !already_pinned, |d| d.child(div().pl(px(38.0)).child(actions)))
    }

    /// Grok Bot (`sand-message-typing`) iMessage-style 3-dot bouncing typing bubble.
    pub(super) fn co_live_agent_bubble(&self, person: &OfficePerson, cx: &mut Context<Self>) -> Option<Div> {
        if person.state != OfficeState::Working {
            return None;
        }
        let is_ceo = person.rank == Rank::Founder;
        let label = if is_ceo { "CEO".to_string() } else { person.name.clone() };
        let pid_trace = person.id.clone();

        let pill = div()
            .px(px(14.0))
            .py(px(10.0))
            .rounded_tl(px(R_BUBBLE))
            .rounded_tr(px(R_BUBBLE))
            .rounded_br(px(R_BUBBLE))
            .rounded_bl(px(5.0))
            .bg(c(agent_bubble()))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(co_typing_dots(ink3(), 6.5))
            .child(
                div()
                    .id(SharedString::from(format!("co-live-tr-{}", person.id)))
                    .cursor_pointer()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.08)))
                    .tooltip(tip(format!("{label} is thinking — click to inspect live trace")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.right_open = true;
                        this.company.right_panel = RightPanel::Trace { person_id: pid_trace.clone() };
                        cx.notify();
                    }))
                    .child(text(META, ink3()).child("Trace")),
            );

        Some(
            div()
                .w_full()
                .flex()
                .items_end()
                .gap(px(8.0))
                .pr(px(48.0))
                .child(self.co_avatar(&label, &person.shirt, &person.cli, is_ceo, 30.0))
                .child(pill),
        )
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
            .child(div().flex_1().min_w_0())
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
                    .items_center()
                    .gap(px(8.0))
                    .child(self.co_presence_strip(m, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("#{floor_name}")))
                                    .child(text(META, ink3()).child("\u{203a}")),
                            )
                            .child(text(META, ink3()).child(format!("{member_label} · Project Group"))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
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
                    .child(self.co_ai_pill("co-hdr-proj-ai", "hdr-proj", &ceo_cli, cx)),
            );

        let pins_strip = self.co_key_points_strip(&room_id, room, cx);

        let mut col = div()
            .w_full()
            .max_w(px(CHAT_COL_W))
            .mx_auto()
            .flex()
            .flex_col()
            .gap(px(18.0));

        if header_picker {
            col = col.child(self.co_ai_popover(
                "co-hdr-proj-pop",
                &ceo_cli,
                true,
                |this, id, cx| this.co_set_person_cli(FOUNDER_ID, id, cx),
                cx,
            ));
        }

        let msgs = room.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        if msgs.is_empty() {
            col = col.child(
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
            for row in self.co_chat_timeline(&room_id, msgs, m, cx) {
                col = col.child(row);
            }
        }

        for person in m.everyone() {
            if let Some(live) = self.co_live_agent_bubble(person, cx) {
                col = col.child(live);
            }
        }

        let feed = div()
            .id("co-proj-chat-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(S6))
            .py(px(20.0))
            .child(col);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(pins_strip)
            .child(feed)
            .into_any_element()
    }

    /// Unified Chat Composer with @mention quick chips, lossless Pin toggle, and Chat / Mission / 1 Agent modes.
    pub(super) fn co_chat_composer(&self, m: &OfficeModel, compact: bool, cx: &mut Context<Self>) -> Option<Div> {
        let ask = self.company.ask.as_ref()?;
        let mode = self.company.composer_mode;
        let active_floor = self.co_active_floor(m);
        let active_agent = match &self.company.center {
            CenterView::Agent(pid) if mode != ComposerMode::Solo => m.person(pid),
            _ => None,
        };
        let active_cli = if mode == ComposerMode::Solo {
            self.co_preferred_cli()
        } else if let Some(p) = active_agent {
            p.cli.clone()
        } else {
            m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli())
        };

        let cmp_picker_open = self.company.ai_picker.as_deref() == Some("composer");
        let popover = cmp_picker_open.then(|| {
            if mode == ComposerMode::Solo {
                self.co_ai_popover(
                    "co-cmp-pop",
                    &active_cli,
                    false,
                    |this, id, _| {
                        this.company.solo_cli = id.to_string();
                        this.prefs.default_cli = id.to_string();
                        this.prefs.save();
                    },
                    cx,
                )
            } else if let Some(p) = active_agent {
                let pid = p.id.clone();
                self.co_ai_popover("co-cmp-pop", &active_cli, false, move |this, id, cx| this.co_set_person_cli(&pid, id, cx), cx)
            } else {
                self.co_ai_popover("co-cmp-pop", &active_cli, true, |this, id, cx| this.co_set_person_cli(FOUNDER_ID, id, cx), cx)
            }
        });

        // Subtle @mention chips inside Grok composer (only when specialists exist or in group chat)
        let mut mention_row = div().flex().flex_wrap().items_center().gap(px(4.0));
        let show_mentions = mode == ComposerMode::Chat && active_agent.is_none() && active_floor.is_some_and(|f| !f.people.is_empty());
        if show_mentions {
            mention_row = mention_row.child(
                div()
                    .id("co-mchip-ceo")
                    .cursor_pointer()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(white_at(0.05))
                    .hover(|h| h.bg(white_at(0.11)))
                    .on_click(cx.listener(|this, _, window, cx| this.co_insert_mention("CEO", window, cx)))
                    .child(text(META, ink3()).child("@CEO")),
            );
            if let Some(fl) = active_floor {
                for p in fl.people.iter().take(6) {
                    let pname = p.name.clone();
                    let label = format!("@{}", p.name);
                    mention_row = mention_row.child(
                        div()
                            .id(SharedString::from(format!("co-mchip-{}", p.id)))
                            .cursor_pointer()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded_full()
                            .bg(white_at(0.05))
                            .hover(|h| h.bg(white_at(0.11)))
                            .on_click(cx.listener(move |this, _, window, cx| this.co_insert_mention(&pname, window, cx)))
                            .child(text(META, ink3()).child(label)),
                    );
                }
            }
        }

        let dm_bar = active_agent.map(|p| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .pb(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().size(px(6.0)).rounded_full().bg(c(work())))
                        .child(text(META, ink2()).child(format!("Private DM · {}", p.name))),
                )
                .child(
                    div()
                        .id("co-dm-back-group")
                        .cursor_pointer()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_full()
                        .hover(|h| h.bg(white_at(0.08)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.solo_mode = false;
                            this.company.composer_mode = ComposerMode::Chat;
                            this.co_set_center(CenterView::Ceo, cx);
                        }))
                        .child(text(META, ink3()).child("Back to #team-hq")),
                )
        });

        let typed = ask.read(cx).value().trim().to_string();
        let primary = !typed.is_empty();
        let error = self.company.box_failure.clone().map(|e| div().px(px(S3)).py(px(S2)).rounded(px(R_CONTROL)).bg(danger_soft()).child(text(META, danger()).child(e)));

        let pin_active = self.company.pin_next;
        let pin_label = match pin_active {
            None => "Pin",
            Some(KeyPointKind::Decision) => "Pin: Decision",
            Some(KeyPointKind::Constraint) => "Pin: Rule",
            Some(KeyPointKind::Question) => "Pin: Question",
            Some(KeyPointKind::Artifact) => "Pin: File",
        };

        let mode_chip = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .cursor_pointer()
                .h(px(26.0))
                .px(px(10.0))
                .rounded_full()
                .flex()
                .items_center()
                .text_size(px(12.0))
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(c(if active { ink() } else { ink3() }))
                .when(active, |d| d.bg(white_at(0.11)))
                .when(!active, |d| d.hover(|h| h.bg(white_at(0.06)).text_color(c(ink2()))))
                .child(label)
        };

        let send_tip = match mode {
            ComposerMode::Solo => "Send to 1 AI",
            ComposerMode::Mission => "Start Mission",
            ComposerMode::Chat => "Send (Enter)",
        };

        let (cta_bg, cta_ink) = if let Some(p) = active_agent {
            (bot_tint_for(&p.name), 0xffffff)
        } else {
            (ink(), on_primary())
        };

        let bottom_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .pt(px(4.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .p(px(2.0))
                            .rounded_full()
                            .bg(white_at(0.05))
                            .child(mode_chip("co-mode-chat", "Chat", mode == ComposerMode::Chat).on_click(cx.listener(|this, _, _, cx| {
                                this.company.composer_mode = ComposerMode::Chat;
                                this.company.solo_mode = false;
                                cx.notify();
                            })))
                            .child(mode_chip("co-mode-mission", "Mission", mode == ComposerMode::Mission).on_click(cx.listener(|this, _, _, cx| {
                                this.company.composer_mode = ComposerMode::Mission;
                                this.company.solo_mode = false;
                                cx.notify();
                            })))
                            .child(mode_chip("co-mode-solo", "1 AI", mode == ComposerMode::Solo).on_click(cx.listener(|this, _, _, cx| {
                                this.company.composer_mode = ComposerMode::Solo;
                                this.company.solo_mode = true;
                                cx.notify();
                            }))),
                    )
                    .child(self.co_ai_pill("co-cmp-ai", "composer", &active_cli, cx))
                    .when(mode == ComposerMode::Chat, |d| {
                        d.child(
                            div()
                                .id("co-pin-next")
                                .cursor_pointer()
                                .h(px(26.0))
                                .px(px(9.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .bg(if pin_active.is_some() { c(work()).opacity(0.14) } else { white_at(0.05) })
                                .hover(|h| h.bg(white_at(0.10)))
                                .tooltip(tip("Pin this message into Key Points so it is never forgotten"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.pin_next = match this.company.pin_next {
                                        None => Some(KeyPointKind::Decision),
                                        Some(KeyPointKind::Decision) => Some(KeyPointKind::Constraint),
                                        Some(KeyPointKind::Constraint) => Some(KeyPointKind::Question),
                                        Some(KeyPointKind::Question) | Some(KeyPointKind::Artifact) => None,
                                    };
                                    cx.notify();
                                }))
                                .child(text(META, if pin_active.is_some() { work() } else { ink3() }).child(pin_label)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(!compact && mode == ComposerMode::Mission, |f| f.child(text(META, honey()).child("Plan mode")))
                    .child(
                        div()
                            .id("co-send")
                            .cursor_pointer()
                            .size(px(32.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if primary { c(cta_bg) } else { white_at(0.14) })
                            .text_size(px(16.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(if primary { cta_ink } else { ink2() }))
                            .hover(move |h| if primary { h.bg(c(cta_bg).opacity(0.85)) } else { h.bg(white_at(0.22)) })
                            .tooltip(tip(send_tip))
                            .on_click(cx.listener(|this, _, window, cx| this.co_submit_composer(window, cx)))
                            .child("\u{2191}"),
                    ),
            );

        // Grok Bot floating pill composer (`rounded 24px`, crisp hairline + subtle shadow)
        Some(
            div()
                .flex_none()
                .w_full()
                .px(px(S6))
                .pt(px(4.0))
                .pb(px(16.0))
                .child(
                    div()
                        .w_full()
                        .max_w(px(CHAT_COL_W))
                        .mx_auto()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(popover)
                        .child(
                            div()
                                .w_full()
                                .px(px(16.0))
                                .pt(px(11.0))
                                .pb(px(9.0))
                                .rounded(px(24.0))
                                .bg(c(raised()))
                                .shadow(vec![ring(line_control()), lift()])
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .children(dm_bar)
                                .when(show_mentions, |d| d.child(mention_row))
                                .child(Textarea::new(ask).appearance(false).with_size(px(BODY.0 / 0.875)))
                                .child(bottom_bar),
                        )
                        .children(error),
                ),
        )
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
