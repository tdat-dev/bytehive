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
use super::workspace::{ai_label, channel_slug, clean_agent_output, parse_hex_color};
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
        KeyPointKind::Decision => WORK,
        KeyPointKind::Constraint => HONEY,
        KeyPointKind::Artifact => REVIEW,
        KeyPointKind::Question => DANGER,
    }
}

fn msg_badge(kind: &str) -> (u32, &'static str) {
    match kind {
        "owner" => (INK_2, "Owner"),
        "ceo" => (HONEY, "CEO"),
        "handoff" => (WORK, "Handoff"),
        "verdict" => (REVIEW, "QA"),
        "decision" => (WORK, "Pinned"),
        "system" => (INK_3, "System"),
        _ => (0x60a5fa, "Team"),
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
                    .bg(c(PANEL))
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
                            .child(text(META, INK).truncate().child(kp.text.clone()))
                            .child(text(META, INK_3).flex_none().child(format!("by {}", kp.author))),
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
                            .child(text(META, INK_2).child("Done")),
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
                .bg(c(RAISED).opacity(0.7))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(text(META, HONEY).font_weight(FontWeight::SEMIBOLD).child(format!("PINNED KEY POINTS ({}) · Preserved across compactions", active.len())))
                        .child(
                            div()
                                .id("co-kp-hide")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.pins_hidden = true;
                                    cx.notify();
                                }))
                                .child(text(META, INK_3).child("Hide")),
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
                                    .bg(white_at(0.05))
                                    .child(text(META, INK_3).child(label.clone())),
                            ),
                    );
                }
                last_day = day;
            }
            out.push(self.co_chat_msg_row(room_id, msg, m, cx));
        }
        out
    }

    /// Renders one persisted chat message as a Telegram / Zalo / Google Chat / Grok-bot bubble:
    /// - Owner messages sit right-aligned in a warm accent bubble with timestamp + delivered dots.
    /// - Teammate messages sit left-aligned with clickable human avatar, AI badge, role chip,
    ///   and a 1-click "DM / Assign" shortcut in group rooms so task assignment stays private.
    pub(super) fn co_chat_msg_row(&self, room_id: &str, msg: &ChatMessage, m: &OfficeModel, cx: &mut Context<Self>) -> Div {
        let is_owner = msg.from_id == "owner";
        let is_system = msg.from_id == "system";
        let is_ceo = msg.from_id == FOUNDER_ID || msg.kind == "ceo";
        let is_dm = room_id.starts_with("dm-");
        let person = m.person(&msg.from_id);
        let shirt = person.map(|p| p.shirt.as_str()).unwrap_or(if is_ceo { "#f5a524" } else { "#60a5fa" });
        let name_tint = parse_hex_color(shirt, if is_ceo { HONEY } else { 0x60a5fa });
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
                        .py(px(5.0))
                        .rounded_full()
                        .bg(white_at(0.05))
                        .child(text(META, INK_3).child(msg.text.clone())),
                );
        }

        let rid_pin = room_id.to_string();
        let seq = msg.seq;
        let already_pinned = msg.pin_id.is_some();

        // Owner message: right-aligned Telegram / Zalo / Google Chat bubble
        if is_owner {
            let mut footer = div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .pt(px(2.0));
            if let Some(pid) = &msg.pin_id {
                footer = footer.child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded_full()
                        .bg(c(WORK).opacity(0.2))
                        .child(text(META, WORK).child(format!("Pinned {pid}"))),
                );
            } else {
                footer = footer.child(
                    div()
                        .id(SharedString::from(format!("co-pin-m-{rid_pin}-{seq}")))
                        .cursor_pointer()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(5.0))
                        .hover(|h| h.bg(c(HONEY).opacity(0.22)))
                        .tooltip(tip("Pin as key decision (never lost on compaction)"))
                        .on_click(cx.listener(move |this, _, _, cx| this.co_pin_msg(&rid_pin, seq, KeyPointKind::Decision, cx)))
                        .child(text(META, INK_3).child("Pin")),
                );
            }
            if !time_str.is_empty() {
                footer = footer.child(text(META, INK_3).child(time_str));
            }
            footer = footer.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(div().size(px(4.5)).rounded_full().bg(c(HONEY)))
                    .child(div().size(px(4.5)).rounded_full().bg(c(HONEY).opacity(0.7))),
            );

            return div()
                .w_full()
                .flex()
                .justify_end()
                .pl(px(56.0))
                .child(
                    div()
                        .max_w(px(560.0))
                        .px(px(14.0))
                        .py(px(9.0))
                        .rounded_tl(px(16.0))
                        .rounded_tr(px(16.0))
                        .rounded_bl(px(16.0))
                        .rounded_br(px(4.0))
                        .bg(c(HONEY).opacity(0.15))
                        .shadow(vec![ring(c(HONEY).opacity(0.36))])
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(text(BODY, INK).child(msg.text.clone()))
                        .child(footer),
                );
        }

        // Teammate / CEO / Grok-bot style left-aligned bubble
        let sender_id_avatar = msg.from_id.clone();
        let can_dm = !is_dm && !is_ceo && m.person(&msg.from_id).is_some();
        let avatar_el = div()
            .id(SharedString::from(format!("co-av-{rid_pin}-{seq}")))
            .flex_none()
            .when(can_dm, |d| {
                d.cursor_pointer()
                    .tooltip(tip(format!("Open private DM with {} to assign work", msg.from_name)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(sender_id_avatar.clone()), cx);
                    }))
            })
            .child(self.co_avatar(&msg.from_name, shirt, cli, is_ceo, 34.0));

        let mut head = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.0))
            .child(text(ROW, name_tint).font_weight(FontWeight::SEMIBOLD).child(msg.from_name.clone()))
            .child(div().px(px(6.0)).py(px(1.0)).rounded_full().bg(c(badge_tone).opacity(0.16)).child(text(META, badge_tone).child(badge_word)))
            .child(text(META, INK_3).child(ai_label(cli)));

        if !time_str.is_empty() {
            head = head.child(text(META, INK_3).child(time_str));
        }
        if let Some(pid) = &msg.pin_id {
            head = head.child(div().px(px(6.0)).py(px(1.0)).rounded_full().bg(c(WORK).opacity(0.18)).child(text(META, WORK).child(format!("Pinned {pid}"))));
        }

        let mut bubble = div()
            .max_w(px(620.0))
            .px(px(14.0))
            .py(px(10.0))
            .rounded_tl(px(4.0))
            .rounded_tr(px(16.0))
            .rounded_bl(px(16.0))
            .rounded_br(px(16.0))
            .bg(c(RAISED))
            .shadow(vec![ring(if is_ceo { c(HONEY).opacity(0.24) } else { line() })])
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(text(BODY, INK).child(msg.text.clone()));

        if let Some(art) = &msg.artifact {
            let art_path = art.clone();
            let author = msg.from_name.clone();
            let floor_dir = self.co_active_floor(m).map(|f| f.dir.clone());
            bubble = bubble.child(
                card()
                    .p(px(S2))
                    .bg(c(PANEL))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(text(META, REVIEW).truncate().child(art.clone()))
                    .child(button(SharedString::from(format!("co-art-{seq}")), "Inspect", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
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
            let dm_name = msg.from_name.clone();
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("co-dm-btn-{rid_pin}-{seq}")))
                    .cursor_pointer()
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(c(WORK).opacity(0.12))
                    .hover(|h| h.bg(c(WORK).opacity(0.24)))
                    .tooltip(tip(format!("Message {dm_name} privately to assign a task")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(dm_target.clone()), cx);
                    }))
                    .child(text(META, WORK).child(format!("DM {dm_name} to assign"))),
            );
        }
        if !already_pinned {
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("co-pin-m-{rid_pin}-{seq}")))
                    .cursor_pointer()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(white_at(0.04))
                    .hover(|h| h.bg(c(HONEY).opacity(0.18)))
                    .tooltip(tip("Pin as key decision (never lost on compaction)"))
                    .on_click(cx.listener(move |this, _, _, cx| this.co_pin_msg(&rid_pin, seq, KeyPointKind::Decision, cx)))
                    .child(text(META, INK_3).child("Pin")),
            );
        }

        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(10.0))
            .pr(px(48.0))
            .child(avatar_el)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(4.0))
                    .child(head)
                    .child(bubble)
                    .when(can_dm || !already_pinned, |d| d.child(actions)),
            )
    }

    /// Grok-bot / Telegram-style live typing & streaming reply bubble shown while a teammate is working.
    pub(super) fn co_live_agent_bubble(&self, person: &OfficePerson, cx: &mut Context<Self>) -> Option<Div> {
        let working = person.state == OfficeState::Working;
        let idx = self.co_seat(&person.id);
        let lines = idx
            .and_then(|i| self.fleet.seats[i].terminal.as_ref())
            .map(|t| clean_agent_output(&t.read(cx).screen_text(), 8))
            .unwrap_or_default();
        if !working {
            return None;
        }
        let is_ceo = person.rank == Rank::Founder;
        let label = if is_ceo { "CEO".to_string() } else { person.name.clone() };
        let tone = if is_ceo { HONEY } else { WORK };
        let pid_trace = person.id.clone();

        let mut bubble = div()
            .max_w(px(560.0))
            .px(px(14.0))
            .py(px(10.0))
            .rounded_tl(px(4.0))
            .rounded_tr(px(16.0))
            .rounded_bl(px(16.0))
            .rounded_br(px(16.0))
            .bg(c(RAISED).opacity(0.92))
            .shadow(vec![ring(c(tone).opacity(0.42))])
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(co_typing_dots(tone, 6.5))
                    .child(text(META, tone).font_weight(FontWeight::MEDIUM).child(format!("{label} is typing")))
                    .child(text(META, INK_3).child(format!("· {}", ai_label(&person.cli)))),
            );

        if !lines.is_empty() {
            bubble = bubble.child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .bg(c(GROUND).opacity(0.65))
                    .child(text(META, INK_2).child(lines.join("\n"))),
            );
        }

        Some(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(10.0))
                .pr(px(48.0))
                .child(self.co_avatar(&label, &person.shirt, &person.cli, is_ceo, 34.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(3.0))
                        .child(bubble)
                        .child(
                            div()
                                .id(SharedString::from(format!("co-live-tr-{}", person.id)))
                                .cursor_pointer()
                                .pl(px(4.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.company.right_panel = RightPanel::Trace { person_id: pid_trace.clone() };
                                    cx.notify();
                                }))
                                .child(text(META, INK_3).child("Inspect live trace")),
                        ),
                ),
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

        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .px(px(S4))
            .py(px(12.0))
            .border_b_1()
            .border_color(line())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(text(TITLE, WORK).child("#"))
                            .child(text(TITLE, INK).truncate().child(floor_name.clone()))
                            .child(div().px(px(7.0)).py(px(1.0)).rounded_full().bg(c(WORK).opacity(0.14)).child(text(META, WORK).child("Team Group"))),
                    )
                    .child(text(META, INK_3).truncate().child("Shared project group chat · Delta-only sync (0 broadcast wake) · Pin decisions so nothing is lost")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when(pin_count > 0, |d| {
                        d.child(
                            button(
                                "co-proj-pins-btn",
                                format!("Key Points ({pin_count})"),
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
                    .child(self.co_presence_strip(m, cx))
                    .child(self.co_ai_pill("co-hdr-proj-ai", "hdr-proj", &ceo_cli, cx)),
            );

        let pins_strip = self.co_key_points_strip(&room_id, room, cx);

        let mut feed = div()
            .id("co-proj-chat-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(S4))
            .flex()
            .flex_col()
            .gap(px(S2));

        if header_picker {
            feed = feed.child(self.co_ai_popover(
                "co-hdr-proj-pop",
                &ceo_cli,
                true,
                |this, id, cx| this.co_set_person_cli(FOUNDER_ID, id, cx),
                cx,
            ));
        }

        let msgs = room.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        if msgs.is_empty() {
            feed = feed.child(
                card()
                    .bg(c(RAISED))
                    .gap(px(6.0))
                    .child(text(ROW, INK).font_weight(FontWeight::SEMIBOLD).child(format!("Welcome to #{floor_name} Team Group")))
                    .child(text(BODY, INK_2).child("Discuss ideas here together like Telegram / Google Chat. Only @mentioned teammates wake up (unread delta only). Click any teammate on the left or under a message to DM and assign work privately.")),
            );
        } else {
            for row in self.co_chat_timeline(&room_id, msgs, m, cx) {
                feed = feed.child(row);
            }
        }

        for person in m.everyone() {
            if let Some(live) = self.co_live_agent_bubble(person, cx) {
                feed = feed.child(live);
            }
        }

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

        // Quick @mention chips for selective zero-waste waking (CEO + active floor specialists)
        let mut mention_row = div().flex().flex_wrap().items_center().gap(px(5.0));
        if mode == ComposerMode::Chat && active_agent.is_none() {
            mention_row = mention_row.child(text(META, INK_3).child("Notify:"));
            mention_row = mention_row.child(
                div()
                    .id("co-mchip-ceo")
                    .cursor_pointer()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(white_at(0.06))
                    .hover(|h| h.bg(c(HONEY).opacity(0.2)))
                    .on_click(cx.listener(|this, _, window, cx| this.co_insert_mention("CEO", window, cx)))
                    .child(text(META, INK_2).child("@CEO")),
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
                            .bg(white_at(0.06))
                            .hover(|h| h.bg(c(WORK).opacity(0.2)))
                            .on_click(cx.listener(move |this, _, window, cx| this.co_insert_mention(&pname, window, cx)))
                            .child(text(META, INK_2).child(label)),
                    );
                }
            }
            let pin_active = self.company.pin_next;
            let pin_label = match pin_active {
                None => "+ Pin Key Point",
                Some(KeyPointKind::Decision) => "Pin: Decision",
                Some(KeyPointKind::Constraint) => "Pin: Rule",
                Some(KeyPointKind::Question) => "Pin: Question",
                Some(KeyPointKind::Artifact) => "Pin: Artifact",
            };
            mention_row = mention_row.child(
                div()
                    .id("co-pin-next")
                    .ml_auto()
                    .cursor_pointer()
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(if pin_active.is_some() { c(WORK).opacity(0.22) } else { white_at(0.05) })
                    .shadow(vec![ring(if pin_active.is_some() { c(WORK).opacity(0.55) } else { line() })])
                    .hover(|h| h.bg(c(WORK).opacity(0.18)))
                    .tooltip(tip("Cycle pin type to lock this message in the lossless Key Points ledger"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.pin_next = match this.company.pin_next {
                            None => Some(KeyPointKind::Decision),
                            Some(KeyPointKind::Decision) => Some(KeyPointKind::Constraint),
                            Some(KeyPointKind::Constraint) => Some(KeyPointKind::Question),
                            Some(KeyPointKind::Question) | Some(KeyPointKind::Artifact) => None,
                        };
                        cx.notify();
                    }))
                    .child(text(META, if pin_active.is_some() { WORK } else { INK_3 }).child(pin_label)),
            );
        }

        let dm_bar = active_agent.map(|p| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().px(px(7.0)).py(px(2.0)).rounded_full().bg(c(WORK).opacity(0.16)).child(text(META, WORK).child("Private DM")))
                        .child(text(META, INK_2).child(format!("Assign task or chat 1-1 with {} ({})", p.name, p.title))),
                )
                .child(
                    div()
                        .id("co-dm-back-group")
                        .cursor_pointer()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded_full()
                        .bg(white_at(0.05))
                        .hover(|h| h.bg(white_at(0.1)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.solo_mode = false;
                            this.company.composer_mode = ComposerMode::Chat;
                            this.co_set_center(CenterView::Ceo, cx);
                        }))
                        .child(text(META, INK_3).child("Back to Team Group")),
                )
        });

        let typed = ask.read(cx).value().trim().to_string();
        let send_label: String = match mode {
            ComposerMode::Solo => {
                if matches!(self.company.center, CenterView::Solo(_)) { "Send".into() } else { "Ask 1 Agent".into() }
            }
            ComposerMode::Mission => "Start Mission".into(),
            ComposerMode::Chat => {
                if let Some(p) = active_agent {
                    format!("Assign / DM {}", p.name)
                } else {
                    "Send to Team".into()
                }
            }
        };
        let primary = !typed.is_empty();
        let error = self.company.box_failure.clone().map(|e| div().px(px(S3)).py(px(S2)).rounded(px(R_CONTROL)).bg(danger_soft()).child(text(BODY, DANGER).child(e)));

        let proj_pill = active_floor.map(|f| {
            div()
                .px(px(7.0))
                .py(px(2.0))
                .rounded_full()
                .bg(white_at(0.06))
                .child(text(META, INK_3).child(format!("Project: {}", f.name)))
        });

        let bottom_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .child(button("co-mode-chat", "Chat", if mode == ComposerMode::Chat { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.composer_mode = ComposerMode::Chat;
                        this.company.solo_mode = false;
                        cx.notify();
                    })))
                    .child(button("co-mode-mission", "New Mission", if mode == ComposerMode::Mission { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.composer_mode = ComposerMode::Mission;
                        this.company.solo_mode = false;
                        cx.notify();
                    })))
                    .child(button("co-mode-solo", "1 Agent", if mode == ComposerMode::Solo { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.composer_mode = ComposerMode::Solo;
                        this.company.solo_mode = true;
                        cx.notify();
                    })))
                    .child(self.co_ai_pill("co-cmp-ai", "composer", &active_cli, cx))
                    .children(proj_pill),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(!compact, |f| f.child(text(META, INK_3).child("Enter to send")))
                    .child(button("co-send", send_label, if primary { Btn::Primary } else { Btn::Secondary }, false, false).on_click(cx.listener(|this, _, window, cx| this.co_submit_composer(window, cx)))),
            );

        Some(
            div()
                .flex_none()
                .p(px(S3))
                .border_t_1()
                .border_color(line())
                .bg(c(RAISED).opacity(0.55))
                .flex()
                .flex_col()
                .gap(px(S2))
                .children(popover)
                .children(dm_bar)
                .when(mode == ComposerMode::Chat && active_agent.is_none(), |d| d.child(mention_row))
                .child(field().child(Textarea::new(ask).appearance(false).with_size(px(LEAD.0 / 0.875))))
                .child(bottom_bar)
                .children(error),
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
