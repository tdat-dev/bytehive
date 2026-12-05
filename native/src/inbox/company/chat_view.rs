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
use super::state::{CenterView, ComposerMode, ComposerPopup, MAX_STAGED_ATTACHMENTS, RightPanel, extract_trigger_query};
use super::workspace::{ai_label, channel_slug};
use super::*;

struct SlashCommandSpec {
    cmd: &'static str,
    badge: &'static str,
    desc: &'static str,
}

const SLASH_COMMANDS: [SlashCommandSpec; 10] = [
    SlashCommandSpec { cmd: "mission", badge: "MODE", desc: "Switch to Mission Plan mode (CEO multi-stage delegation)" },
    SlashCommandSpec { cmd: "hire", badge: "TEAM", desc: "Ask CEO to hire & save a new specialist role" },
    SlashCommandSpec { cmd: "review", badge: "QA", desc: "Review current changes, edge cases & test coverage" },
    SlashCommandSpec { cmd: "plan", badge: "SPEC", desc: "Ask CEO for a step-by-step architecture plan first" },
    SlashCommandSpec { cmd: "fix", badge: "BUG", desc: "Diagnose root cause, patch cleanly & add regression test" },
    SlashCommandSpec { cmd: "research", badge: "DOCS", desc: "Deep codebase/web research & compare options" },
    SlashCommandSpec { cmd: "solo", badge: "MODE", desc: "Switch to 1 AI quick standalone agent mode" },
    SlashCommandSpec { cmd: "brain", badge: "CTX", desc: "Open this project's shared Team Brain editor" },
    SlashCommandSpec { cmd: "pin", badge: "PIN", desc: "Cycle lossless Key Point pin (Decision / Rule / Question)" },
    SlashCommandSpec { cmd: "clear", badge: "RESET", desc: "Clear composer draft, attachments, quote & tags" },
];

const COMPOSER_STYLE_TAGS: [&str; 5] = [
    "Deep think",
    "Concise",
    "Write tests",
    "Step-by-step",
    "Vietnamese",
];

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
            let rid_rep = room_id.to_string();
            let rep_text = msg.text.clone();
            let mut footer = div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .pr(px(4.0))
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
                        .max_w(px(580.0))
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
            .max_w(px(640.0))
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

        let rid_rep = room_id.to_string();
        let rep_author = display_name.clone();
        let rep_text = msg.text.clone();
        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(4.0))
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
            .child(div().pl(px(38.0)).child(actions))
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
            .child(co_typing_dots(SharedString::from(format!("co-dots-live-{}", person.id)), ink3(), 6.5))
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
            .child(div().w_full().flex().justify_center().child(col));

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

    /// Grok Bot-grade Rich Chat Composer:
    /// - Live `@` Mention autocomplete popover & `/` Slash Commands/Skills menu
    /// - Tools / Response Style directives & MCP context popover
    /// - Native multi-file `+` Attach tray (up to 6 staged files with extension badges & sizes)
    /// - Inline "In reply to ..." quote banner with cancel button
    /// - Smart Send (`↑`) / Stop (`■`) CTA, live draft metadata, Pin toggle & Mode switcher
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

        let raw_draft = ask.read(cx).value().to_string();
        let typed = raw_draft.trim().to_string();
        let staged = &self.company.staged_files;
        let tags = &self.company.composer_tags;
        let has_payload = !typed.is_empty() || !staged.is_empty();
        let has_any_draft = has_payload || self.company.reply_to.is_some() || !tags.is_empty() || self.company.pin_next.is_some();

        // Live trigger detection while typing `@query` or `/query`
        let live_mention = extract_trigger_query(&raw_draft, '@').map(|(_, q)| q.to_ascii_lowercase());
        let live_slash = if live_mention.is_none() {
            extract_trigger_query(&raw_draft, '/').map(|(_, q)| q.to_ascii_lowercase())
        } else {
            None
        };

        let cmp_picker_open = self.company.ai_picker.as_deref() == Some("composer");
        let active_popup = if cmp_picker_open {
            None
        } else if let Some(explicit) = self.company.composer_popup {
            Some(explicit)
        } else if live_mention.is_some() {
            Some(ComposerPopup::Mention)
        } else if live_slash.is_some() {
            Some(ComposerPopup::Slash)
        } else {
            None
        };

        // 1. Floating Popover Shelf directly above the composer pill (AI Engine / @Mention / /Slash / Tools)
        let ai_popover = cmp_picker_open.then(|| {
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

        let floating_menu: Option<Div> = match active_popup {
            Some(ComposerPopup::Mention) => {
                let q = live_mention.as_deref().unwrap_or("");
                let mut rows = div().flex().flex_col().gap(px(2.0));
                let mut matched = 0usize;
                for p in m.everyone() {
                    let is_ceo = p.rank == Rank::Founder;
                    let name = if is_ceo { "CEO".to_string() } else { p.name.clone() };
                    let role = if is_ceo { "Team Lead".to_string() } else { p.title.clone() };
                    if !q.is_empty() && !name.to_ascii_lowercase().contains(q) && !role.to_ascii_lowercase().contains(q) {
                        continue;
                    }
                    matched += 1;
                    let insert_name = name.clone();
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("co-mmenu-{}", p.id)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .hover(|h| h.bg(white_at(0.08)))
                            .on_click(cx.listener(move |this, _, window, cx| this.co_insert_mention(&insert_name, window, cx)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.0))
                                    .min_w_0()
                                    .child(self.co_avatar(&name, &p.shirt, &p.cli, is_ceo, 26.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .min_w_0()
                                            .child(text(ROW, ink()).child(format!("@{name}")))
                                            .child(text(META, ink3()).truncate().child(role)),
                                    ),
                            )
                            .child(text(META, ink3()).child(ai_label(&p.cli))),
                    );
                }
                if q.is_empty() || "team".contains(q) || "all".contains(q) {
                    matched += 1;
                    rows = rows.child(
                        div()
                            .id("co-mmenu-team")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .hover(|h| h.bg(white_at(0.08)))
                            .on_click(cx.listener(|this, _, window, cx| this.co_insert_mention("team", window, cx)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.0))
                                    .child(
                                        div()
                                            .size(px(26.0))
                                            .rounded_full()
                                            .bg(c(work()).opacity(0.18))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(text(META, work()).font_weight(FontWeight::SEMIBOLD).child("#")),
                                    )
                                    .child(text(ROW, ink()).child("@team"))
                                    .child(text(META, ink3()).child("Notify all specialists on this project")),
                            ),
                    );
                }
                if matched == 0 {
                    None
                } else {
                    Some(
                        card()
                            .p(px(8.0))
                            .bg(c(raised()))
                            .shadow(vec![ring(line_control()), lift()])
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(6.0))
                                    .pb(px(2.0))
                                    .child(text(META, ink3()).font_weight(FontWeight::SEMIBOLD).child("MENTION TEAMMATE"))
                                    .child(
                                        div()
                                            .id("co-mmenu-close")
                                            .cursor_pointer()
                                            .px(px(5.0))
                                            .rounded(px(6.0))
                                            .hover(|h| h.bg(white_at(0.08)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.company.composer_popup = None;
                                                cx.notify();
                                            }))
                                            .child(text(META, ink3()).child("Esc")),
                                    ),
                            )
                            .child(div().id("co-mmenu-scroll").max_h(px(230.0)).overflow_y_scroll().child(rows)),
                    )
                }
            }
            Some(ComposerPopup::Slash) => {
                let q = live_slash.as_deref().unwrap_or("");
                let mut rows = div().flex().flex_col().gap(px(2.0));
                let mut matched = 0usize;
                for spec in &SLASH_COMMANDS {
                    if !q.is_empty() && !spec.cmd.contains(q) && !spec.desc.to_ascii_lowercase().contains(q) {
                        continue;
                    }
                    matched += 1;
                    let cmd = spec.cmd;
                    rows = rows.child(
                        div()
                            .id(SharedString::from(format!("co-slash-{cmd}")))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .hover(|h| h.bg(white_at(0.08)))
                            .on_click(cx.listener(move |this, _, window, cx| this.co_apply_slash_command(cmd, window, cx)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex_none()
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(6.0))
                                            .bg(white_at(0.08))
                                            .font_family("Geist Mono")
                                            .child(text(META, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("/{cmd}"))),
                                    )
                                    .child(text(META, ink2()).truncate().child(spec.desc)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded_full()
                                    .bg(white_at(0.05))
                                    .child(text(META, ink3()).child(spec.badge)),
                            ),
                    );
                }
                if matched == 0 {
                    None
                } else {
                    Some(
                        card()
                            .p(px(8.0))
                            .bg(c(raised()))
                            .shadow(vec![ring(line_control()), lift()])
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(6.0))
                                    .pb(px(2.0))
                                    .child(text(META, ink3()).font_weight(FontWeight::SEMIBOLD).child("COMMANDS & SKILLS"))
                                    .child(
                                        div()
                                            .id("co-smenu-close")
                                            .cursor_pointer()
                                            .px(px(5.0))
                                            .rounded(px(6.0))
                                            .hover(|h| h.bg(white_at(0.08)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.company.composer_popup = None;
                                                cx.notify();
                                            }))
                                            .child(text(META, ink3()).child("Esc")),
                                    ),
                            )
                            .child(div().id("co-smenu-scroll").max_h(px(250.0)).overflow_y_scroll().child(rows)),
                    )
                }
            }
            Some(ComposerPopup::Tools) => {
                let mut style_chips = div().flex().flex_wrap().gap(px(6.0));
                for label in &COMPOSER_STYLE_TAGS {
                    let on = tags.iter().any(|t| t == label);
                    let tag_val = *label;
                    style_chips = style_chips.child(
                        div()
                            .id(SharedString::from(format!("co-tag-{tag_val}")))
                            .cursor_pointer()
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .when(on, |d| d.bg(c(review()).opacity(0.2)).shadow(vec![ring(c(review()).opacity(0.55))]))
                            .when(!on, |d| d.bg(white_at(0.06)).hover(|h| h.bg(white_at(0.11))))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_toggle_composer_tag(tag_val, cx)))
                            .child(text(META, if on { review() } else { ink2() }).child(if on { format!("✓ {tag_val}") } else { tag_val.to_string() })),
                    );
                }

                let mut quick_ctx = div().flex().flex_wrap().gap(px(6.0)).child(
                    button("co-tool-attach", "+ Attach Files", Btn::Secondary, true, false)
                        .on_click(cx.listener(|this, _, window, cx| this.co_attach_files(window, cx))),
                )
                .child(
                    button("co-tool-brain", "Open Team Brain", Btn::Secondary, true, false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.composer_popup = None;
                            this.company.page_tab = super::state::TeamTab::Brain;
                            cx.notify();
                        })),
                );
                let mcps: &[String] = self
                    .company
                    .host_mcps_cache
                    .as_deref()
                    .or_else(|| self.company.studio.as_ref().map(|s| s.host_mcps.as_slice()))
                    .unwrap_or(&[]);
                for mcp in mcps.iter().take(6) {
                    let tag_name = format!("MCP: {mcp}");
                    let on = tags.iter().any(|t| t == &tag_name);
                    let tag_click = tag_name.clone();
                    quick_ctx = quick_ctx.child(
                        div()
                            .id(SharedString::from(format!("co-tool-mcp-{mcp}")))
                            .cursor_pointer()
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .when(on, |d| d.bg(c(work()).opacity(0.2)).shadow(vec![ring(c(work()).opacity(0.5))]))
                            .when(!on, |d| d.bg(white_at(0.06)).hover(|h| h.bg(white_at(0.11))))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_toggle_composer_tag(&tag_click, cx)))
                            .child(text(META, if on { work() } else { ink2() }).child(tag_name)),
                    );
                }

                Some(
                    card()
                        .p(px(10.0))
                        .bg(c(raised()))
                        .shadow(vec![ring(line_control()), lift()])
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(text(META, ink3()).font_weight(FontWeight::SEMIBOLD).child("TOOLS & RESPONSE STYLE"))
                                .child(
                                    div()
                                        .id("co-tools-close")
                                        .cursor_pointer()
                                        .px(px(5.0))
                                        .rounded(px(6.0))
                                        .hover(|h| h.bg(white_at(0.08)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.company.composer_popup = None;
                                            cx.notify();
                                        }))
                                        .child(text(META, ink3()).child("Esc")),
                                ),
                        )
                        .child(style_chips)
                        .child(
                            div()
                                .pt(px(6.0))
                                .border_t_1()
                                .border_color(line())
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(text(META, ink3()).child("Context & Attachments"))
                                .child(quick_ctx),
                        ),
                )
            }
            None => None,
        };

        // 2. Inline Reply Banner ("In reply to ...")
        let reply_banner = self.company.reply_to.as_ref().map(|r| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .bg(white_at(0.05))
                .border_l_2()
                .border_color(c(review()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(text(META, review()).font_weight(FontWeight::MEDIUM).child(format!("In reply to {} (#{})", r.author, r.seq)))
                        .child(text(META, ink2()).truncate().child(r.excerpt.clone())),
                )
                .child(
                    div()
                        .id("co-reply-clear")
                        .cursor_pointer()
                        .size(px(22.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|h| h.bg(white_at(0.10)))
                        .tooltip(tip("Cancel reply (Esc)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.reply_to = None;
                            cx.notify();
                        }))
                        .child(text(META, ink3()).child("x")),
                )
        });

        // 3. Staged File Attachment Cards Tray
        let attachment_tray = (!staged.is_empty()).then(|| {
            let mut row = div().flex().flex_wrap().items_center().gap(px(6.0));
            for (idx, att) in staged.iter().enumerate() {
                let badge_color = match att.ext.as_str() {
                    "PNG" | "JPG" | "JPEG" | "WEBP" | "GIF" | "SVG" => work(),
                    "RS" | "TS" | "TSX" | "JS" | "PY" | "GO" => review(),
                    "MD" | "TXT" | "PDF" | "JSON" | "TOML" => honey(),
                    _ => ink2(),
                };
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .pl(px(6.0))
                        .pr(px(5.0))
                        .py(px(4.0))
                        .rounded(px(10.0))
                        .bg(c(panel()))
                        .shadow(vec![ring(line())])
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(c(badge_color).opacity(0.18))
                                .child(text(META, badge_color).font_weight(FontWeight::SEMIBOLD).child(att.ext.clone())),
                        )
                        .child(
                            div()
                                .max_w(px(150.0))
                                .flex()
                                .flex_col()
                                .child(text(META, ink()).truncate().child(att.name.clone()))
                                .child(text(META, ink3()).child(att.size_label.clone())),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("co-att-rm-{idx}")))
                                .cursor_pointer()
                                .size(px(20.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|h| h.bg(danger_soft()))
                                .tooltip(tip("Remove attachment"))
                                .on_click(cx.listener(move |this, _, _, cx| this.co_remove_attachment(idx, cx)))
                                .child(text(META, ink3()).child("x")),
                        ),
                );
            }
            if staged.len() < MAX_STAGED_ATTACHMENTS {
                row = row.child(
                    div()
                        .id("co-att-add-more")
                        .cursor_pointer()
                        .h(px(30.0))
                        .px(px(10.0))
                        .rounded(px(10.0))
                        .bg(white_at(0.05))
                        .hover(|h| h.bg(white_at(0.10)))
                        .flex()
                        .items_center()
                        .on_click(cx.listener(|this, _, window, cx| this.co_attach_files(window, cx)))
                        .child(text(META, ink3()).child(format!("+ Add ({}/{})", staged.len(), MAX_STAGED_ATTACHMENTS))),
                );
            }
            row
        });

        // 4. Active Directive Chips + Quick @mention Strip
        let active_tags_row = (!tags.is_empty()).then(|| {
            let mut row = div().flex().flex_wrap().items_center().gap(px(5.0));
            for tag in tags {
                let t_rm = tag.clone();
                row = row.child(
                    div()
                        .id(SharedString::from(format!("co-act-tag-{tag}")))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_full()
                        .bg(c(review()).opacity(0.16))
                        .shadow(vec![ring(c(review()).opacity(0.42))])
                        .hover(|h| h.bg(c(review()).opacity(0.24)))
                        .tooltip(tip("Click to remove style/tool modifier"))
                        .on_click(cx.listener(move |this, _, _, cx| this.co_toggle_composer_tag(&t_rm, cx)))
                        .child(text(META, review()).child(tag.clone()))
                        .child(text(META, review()).child("×")),
                );
            }
            row
        });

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

        let tool_btn = |id: &'static str, label: String, active: bool, tip_str: &'static str| {
            div()
                .id(id)
                .cursor_pointer()
                .h(px(26.0))
                .px(px(8.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(if active { c(review()).opacity(0.18) } else { white_at(0.06) })
                .when(active, |d| d.shadow(vec![ring(c(review()).opacity(0.45))]))
                .hover(|h| h.bg(white_at(0.12)))
                .tooltip(tip(tip_str))
                .child(text(META, if active { review() } else { ink2() }).font_weight(FontWeight::MEDIUM).child(label))
        };

        // Detect if active room's agent is currently working (enables Grok Bot Stop button when draft is empty)
        let active_working = match &self.company.center {
            CenterView::Agent(pid) => m.person(pid).is_some_and(|p| p.state == OfficeState::Working),
            CenterView::Solo(idx) => self.fleet.seats.get(*idx).is_some_and(|s| super::model::office_state(Some(&s.status(cx))) == OfficeState::Working),
            _ => m.founder.as_ref().is_some_and(|f| f.state == OfficeState::Working),
        };
        let show_stop = active_working && !has_payload;

        let send_tip = match mode {
            ComposerMode::Solo => "Send to 1 AI (Enter)",
            ComposerMode::Mission => "Start Mission Plan (Enter)",
            ComposerMode::Chat => "Send message (Enter · Shift+Enter newline)",
        };

        let (cta_bg, cta_ink) = if let Some(p) = active_agent {
            (bot_tint_for(&p.name), 0xffffff)
        } else {
            (ink(), on_primary())
        };

        let meta_hint = if !staged.is_empty() && !typed.is_empty() {
            format!("{} chars · {} files", typed.chars().count(), staged.len())
        } else if !staged.is_empty() {
            format!("{} file{}", staged.len(), if staged.len() == 1 { "" } else { "s" })
        } else if !typed.is_empty() {
            format!("{} chars", typed.chars().count())
        } else if mode == ComposerMode::Mission {
            "Plan mode".into()
        } else {
            "Enter ↵".into()
        };

        let tools_label = if tags.is_empty() {
            "Tools".to_string()
        } else {
            format!("Tools ({})", tags.len())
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
                    .gap(px(5.0))
                    .child(
                        div()
                            .id("co-cmp-attach")
                            .cursor_pointer()
                            .size(px(26.0))
                            .rounded_full()
                            .bg(if !staged.is_empty() { c(work()).opacity(0.18) } else { white_at(0.06) })
                            .hover(|h| h.bg(white_at(0.13)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(tip("Attach files or images (up to 6)"))
                            .on_click(cx.listener(|this, _, window, cx| this.co_attach_files(window, cx)))
                            .child(text(ROW, if !staged.is_empty() { work() } else { ink2() }).child("+")),
                    )
                    .child(
                        tool_btn("co-cmp-at", "@".into(), active_popup == Some(ComposerPopup::Mention), "Mention a teammate (@)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.company.ai_picker = None;
                                this.company.composer_popup = if this.company.composer_popup == Some(ComposerPopup::Mention) {
                                    None
                                } else {
                                    Some(ComposerPopup::Mention)
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        tool_btn("co-cmp-slash", "/".into(), active_popup == Some(ComposerPopup::Slash), "Slash commands & skills (/)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.company.ai_picker = None;
                                this.company.composer_popup = if this.company.composer_popup == Some(ComposerPopup::Slash) {
                                    None
                                } else {
                                    Some(ComposerPopup::Slash)
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        tool_btn("co-cmp-tools", tools_label, active_popup == Some(ComposerPopup::Tools) || !tags.is_empty(), "Response style, directives & MCP tools")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.company.ai_picker = None;
                                if this.company.composer_popup == Some(ComposerPopup::Tools) {
                                    this.company.composer_popup = None;
                                } else {
                                    if this.company.host_mcps_cache.is_none() {
                                        this.company.host_mcps_cache = Some(crate::company::launch::available_host_mcp_servers());
                                    }
                                    this.company.composer_popup = Some(ComposerPopup::Tools);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(2.0)).bg(line()))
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
                                .bg(if pin_active.is_some() { c(work()).opacity(0.16) } else { white_at(0.05) })
                                .hover(|h| h.bg(white_at(0.11)))
                                .tooltip(tip("Pin this message into Key Points so it is never forgotten"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.pin_next = match this.company.pin_next {
                                        None => Some(KeyPointKind::Decision),
                                        Some(KeyPointKind::Decision) => Some(KeyPointKind::Constraint),
                                        Some(KeyPointKind::Constraint) => Some(KeyPointKind::Question),
                                        Some(KeyPointKind::Question) => Some(KeyPointKind::Artifact),
                                        Some(KeyPointKind::Artifact) => None,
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
                    .gap(px(7.0))
                    .when(!compact, |f| f.child(text(META, if mode == ComposerMode::Mission { honey() } else { ink3() }).child(meta_hint)))
                    .when(has_any_draft, |f| {
                        f.child(
                            div()
                                .id("co-cmp-clear")
                                .cursor_pointer()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded_full()
                                .hover(|h| h.bg(white_at(0.08)))
                                .tooltip(tip("Clear draft, attachments, reply & tags"))
                                .on_click(cx.listener(|this, _, window, cx| this.co_clear_composer_all(window, cx)))
                                .child(text(META, ink3()).child("Clear")),
                        )
                    })
                    .child(if show_stop {
                        div()
                            .id("co-stop-turn")
                            .cursor_pointer()
                            .size(px(32.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(c(danger()))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0xffffff))
                            .hover(|h| h.bg(c(danger()).opacity(0.85)))
                            .tooltip(tip("Stop active agent turn"))
                            .on_click(cx.listener(|this, _, _, cx| this.co_stop_active_agent(cx)))
                            .child("\u{25a0}")
                    } else {
                        div()
                            .id("co-send")
                            .cursor_pointer()
                            .size(px(32.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if has_payload { c(cta_bg) } else { white_at(0.14) })
                            .text_size(px(16.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(if has_payload { cta_ink } else { ink2() }))
                            .hover(move |h| if has_payload { h.bg(c(cta_bg).opacity(0.85)) } else { h.bg(white_at(0.22)) })
                            .tooltip(tip(send_tip))
                            .on_click(cx.listener(|this, _, window, cx| this.co_submit_composer(window, cx)))
                            .child("\u{2191}")
                    }),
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
                        .children(ai_popover)
                        .children(floating_menu)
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
                                .children(reply_banner)
                                .children(attachment_tray)
                                .children(active_tags_row)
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
