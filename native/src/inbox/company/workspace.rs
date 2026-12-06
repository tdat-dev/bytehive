//! Benchmarked v2 Team Agents Workspace (Atoms + Linear + Slack Agent OS + Devin/Factory + Sintra/CrewAI).
//!
//! Layout:
//! - Left (256px): Workspace header, Channels (#team-hq, #mission-...), Department-grouped Team DMs
//!                 with human avatars + subtle AI corner badges, and Quick Ask (1 agent).
//! - Center:       Human conversation stream with Presence strip, pinned Mission Pipeline,
//!                 collapsible Receipt/Handoff cards, 1-click Squad presets, and a clean Slack-style composer
//!                 with a compact AI Engine dropdown popover (no wall of CLI buttons, no raw terminal jumps).
//! - Right (340px): Dual-surface rail toggling between Decisions (Needs You) and Artifact/Trace Inspector.
//! - Top tabs:     Workspace | Team Studio | Team Brain | Office 3D.

use std::collections::BTreeMap;

use crate::company::channels::ChannelDef;
use crate::company::chat::{ChatRoom, HQ_ROOM, dm_room_id, mission_room_id, project_room_id};
use crate::company::kanban::{AgentTask, TaskStatus};
use crate::company::mission::{MissionStage, MissionState, StageStatus};
use crate::company::types::{FOUNDER_ID, Rank, RoleDef};

use super::chat_view::{co_typing_dots, mission_has_room_msgs};
use super::look::*;
use super::model::{OfficeModel, OfficePerson, OfficeState};
use super::model_picker::PickerTarget;
use super::state::{CenterView, ComposerMode, RightPanel};
use super::words::*;
use super::*;

const SIDE_W: f32 = 280.0;

struct SquadPreset {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    roles: &'static [&'static str],
    accent: u32,
}

const SQUADS: [SquadPreset; 3] = [
    SquadPreset {
        id: "product",
        title: "Product Squad",
        subtitle: "Researcher, Designer, Developer, QA",
        roles: &["researcher", "designer", "developer", "qa"],
        accent: 0x60a5fa,
    },
    SquadPreset {
        id: "engineering",
        title: "Engineering Squad",
        subtitle: "Developer, QA",
        roles: &["developer", "qa"],
        accent: 0x34d399,
    },
    SquadPreset {
        id: "growth",
        title: "Growth & Content",
        subtitle: "Researcher, Marketing, Copywriter",
        roles: &["researcher", "marketing", "copywriter"],
        accent: 0xfb923c,
    },
];

fn dot_color(s: OfficeState) -> u32 {
    match s {
        OfficeState::Needs => honey(),
        OfficeState::Working => work(),
        OfficeState::Review => review(),
        OfficeState::Idle | OfficeState::Stopped => stop(),
    }
}

fn state_word(s: OfficeState) -> &'static str {
    match s {
        OfficeState::Needs => "Needs your input",
        OfficeState::Working => "Working",
        OfficeState::Review => "Ready for review",
        OfficeState::Idle => "Online",
        OfficeState::Stopped => "Standby",
    }
}

fn stage_tone(s: StageStatus) -> u32 {
    match s {
        StageStatus::Done => work(),
        StageStatus::Active => honey(),
        StageStatus::InReview => review(),
        StageStatus::ChangesRequested | StageStatus::Blocked => danger(),
        StageStatus::Waiting => stop(),
    }
}

fn unread_pill(count: usize) -> Option<Div> {
    let label = super::chat_scroll::unread_badge_label(count)?;
    Some(
        div()
            .flex_none()
            .min_w(px(19.0))
            .px(px(6.0))
            .py(px(1.5))
            .rounded_full()
            .bg(c(review()))
            .flex()
            .items_center()
            .justify_center()
            .child(text(META, 0xffffff).font_weight(FontWeight::SEMIBOLD).child(label)),
    )
}

fn task_count_pill(open: usize, in_review: usize) -> Option<Div> {
    if open == 0 {
        return None;
    }
    let (tone, bg, label) = if in_review > 0 {
        (honey(), c(honey()).opacity(0.16), format!("{in_review} rev"))
    } else {
        (ink3(), white_at(0.07), format!("{open}t"))
    };
    Some(
        div()
            .flex_none()
            .px(px(6.0))
            .py(px(1.5))
            .rounded_full()
            .bg(bg)
            .child(text(META, tone).font_weight(FontWeight::MEDIUM).child(label)),
    )
}

pub(super) fn ai_label(cli: &str) -> String {
    crate::presets::preset(cli).map(|p| p.label.to_string()).unwrap_or_else(|| cli.to_string())
}

/// Parses "#rrggbb" into a u32 color, falling back to a calm avatar tint.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn parse_hex_color(hex: &str, fallback: u32) -> u32 {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        u32::from_str_radix(trimmed, 16).unwrap_or(fallback)
    } else {
        fallback
    }
}

/// Two-letter human initials for circular teammate avatars ("Founder" -> "CE", "Ana" -> "AN").
pub(crate) fn person_initials(name: &str, is_ceo: bool) -> String {
    if is_ceo {
        return "CE".into();
    }
    let parts: Vec<&str> = name.split_whitespace().filter(|w| !w.is_empty()).collect();
    if parts.len() >= 2 {
        let a = parts[0].chars().next().unwrap_or('?');
        let b = parts[1].chars().next().unwrap_or('?');
        format!("{}{}", a.to_uppercase(), b.to_uppercase())
    } else {
        let s: String = name.chars().take(2).collect();
        if s.is_empty() { "AI".into() } else { s.to_uppercase() }
    }
}

/// Turns a mission title into a Slack-style channel slug ("Build landing page" -> "build-landing-page").
pub(crate) fn channel_slug(title: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
        if slug.len() >= 24 {
            break;
        }
    }
    let clean = slug.trim_matches('-').to_string();
    if clean.is_empty() { "mission".into() } else { clean }
}

/// Strips raw CLI terminal box-drawing borders, prompt bars, and empty lines so
/// Trace Inspector and Activity cards display clean human-readable lines.
pub(crate) fn clean_agent_output(raw: &str, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let non_chrome = l
                .chars()
                .filter(|c| {
                    !matches!(
                        c,
                        '─' | '━' | '═' | '│' | '┃' | '╭' | '╮' | '╰' | '╯' | '┌' | '┐' | '└' | '┘' | '├' | '┤' | '┬' | '┴' | '┼'
                        | '▀' | '▄' | '█' | '▌' | '▐' | '░' | '▒' | '▓' | '-' | '_' | ' '
                    )
                })
                .count();
            non_chrome > 1
        })
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            !matches!(*l, ">" | "›" | "$" | "#")
                && !l.starts_with('●')
                && !l.contains('▀')
                && !l.contains('▄')
                && !l.contains('█')
                && !low.contains("? for shortcuts")
                && !low.contains("bypass permissions")
                && !low.contains("shift+tab to cycle")
                && !low.contains("esc to interrupt")
                && !low.contains("ctrl+o to expand")
        })
        .map(|l| l.trim_start_matches(['│', '┃', ' ']).trim_end_matches(['│', '┃', ' ']).to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() > max_lines {
        let drain = lines.len() - max_lines;
        lines.drain(0..drain);
    }
    lines
}

impl Inbox {
    /// Grok Bot circular character avatar: solid Bot-Tint circle with crisp white
    /// bold initials + non-overlapping corner AI badge.
    pub(super) fn co_avatar(&self, name: &str, _shirt_hex: &str, cli: &str, is_ceo: bool, size: f32) -> Div {
        let tint = if is_ceo {
            if is_dark() { 0x2b2b30 } else { 0x1c1c1c }
        } else {
            bot_tint_for(name)
        };
        let init = person_initials(name, is_ceo);
        let badge = (size * 0.36).clamp(11.0, 14.0);
        let font = (size * 0.35).clamp(9.5, 14.0);
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .bg(c(tint))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(font))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(0xf5f5f5))
                    .child(init),
            )
            .child(
                div()
                    .absolute()
                    .right(px(-2.0))
                    .bottom(px(-2.0))
                    .p(px(1.0))
                    .rounded_full()
                    .bg(c(ground()))
                    .shadow(vec![ring(line())])
                    .child(self.mark(cli, badge, badge * 0.35)),
            )
    }

    /// Center + collapsible Left Sidebar of the Grok-style Team Workspace.
    pub(super) fn co_workspace(
        &mut self,
        m: &OfficeModel,
        missions: &BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        rooms: &BTreeMap<String, ChatRoom>,
        channels: &[ChannelDef],
        kanban: &[AgentTask],
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.co_ensure_installed_clis();
        let center = self.co_center(m, missions, roles, rooms, channels, kanban, compact, cx);
        let mut row = div().flex().flex_1().min_w_0().min_h_0();
        if !self.company.sidebar_hidden {
            row = row.child(self.co_sidebar(m, missions, roles, rooms, channels, kanban, cx));
        }
        row.child(center).into_any_element()
    }

    /// Grok Bot (`280px`) Left Sidebar with uniform `px(12)` outer grid + `28px` leading icon alignment:
    /// - Search bar (`Ctrl+K`) + `+` Hire button
    /// - Fixed-size compact Pinned Bots row (`w-58px` tiles, never stretched full-width)
    /// - Aligned group channels + Direct Messages (`CEO` + specialists) + Quick Ask
    /// - Bottom footer: Project switcher + History & Settings
    fn co_sidebar(
        &self,
        m: &OfficeModel,
        missions: &BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        rooms: &BTreeMap<String, ChatRoom>,
        channels: &[ChannelDef],
        kanban: &[AgentTask],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = is_dark();
        let row_active_bg = if dark { white_at(0.10) } else { c(raised()) };

        // Top Search + New Bot bar (flush with 12px outer inset)
        let top_tools = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(12.0))
            .pt(px(10.0))
            .pb(px(6.0))
            .child(
                div()
                    .id("co-sb-search")
                    .flex_1()
                    .min_w_0()
                    .h(px(32.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .bg(white_at(0.06))
                    .shadow(vec![ring(line())])
                    .hover(|h| h.bg(white_at(0.10)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .tooltip(tip("Search or jump to any teammate (Ctrl+K)"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx)))
                    .child(icon("search", 13.5, c(ink3())))
                    .child(text(META, ink3()).truncate().child("Search")),
            )
            .child(
                div()
                    .id("co-sb-plus-hire")
                    .flex_none()
                    .size(px(32.0))
                    .rounded(px(10.0))
                    .bg(if self.company.adding_specialist { c(ink()) } else { white_at(0.06) })
                    .shadow(vec![ring(line())])
                    .hover(|h| h.bg(if self.company.adding_specialist { c(if dark { 0xdbdbdb } else { 0x363636 }) } else { white_at(0.12) }))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(tip("Create / Hire a new Bot specialist"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.adding_specialist = !this.company.adding_specialist;
                        this.company.ai_picker = None;
                        cx.notify();
                    }))
                    .child(text(TITLE, if self.company.adding_specialist { on_primary() } else { ink() }).child("+")),
            );

        // Compact Pinned Bots horizontal tile strip (`58px` fixed width per tile so single-bot never stretches)
        let mut pinned_strip = div().flex().flex_wrap().items_start().gap(px(6.0)).px(px(2.0)).py(px(2.0));
        let mut has_pinned = false;
        for p in m.everyone().take(4) {
            has_pinned = true;
            let pid = p.id.clone();
            let is_ceo = p.rank == Rank::Founder;
            let short_name = if is_ceo { "CEO".to_string() } else { p.name.clone() };
            let active = matches!(&self.company.center, CenterView::Agent(cur) if cur == &pid);
            let dot_tone = if p.state == OfficeState::Working { Some(work()) } else if p.state == OfficeState::Needs { Some(honey()) } else { None };
            pinned_strip = pinned_strip.child(
                div()
                    .id(SharedString::from(format!("co-pin-bot-{pid}")))
                    .w(px(58.0))
                    .cursor_pointer()
                    .py(px(6.0))
                    .px(px(4.0))
                    .rounded(px(12.0))
                    .when(active, |d| d.bg(row_active_bg).shadow(vec![ring(line())]))
                    .when(!active, |d| d.hover(|h| h.bg(white_at(0.06))))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(5.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(pid.clone()), cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .child(self.co_avatar(&short_name, &p.shirt, &p.cli, is_ceo, 40.0))
                            .when_some(dot_tone, |av, t| {
                                av.child(
                                    div()
                                        .absolute()
                                        .top(px(0.0))
                                        .right(px(0.0))
                                        .size(px(10.0))
                                        .rounded_full()
                                        .bg(c(t))
                                        .shadow(vec![ring(c(panel()))]),
                                )
                            }),
                    )
                    .child(text(META, if active { ink() } else { ink2() }).truncate().child(short_name)),
            );
        }

        let mut col = div()
            .id("co-team-sidebar-scroll")
            .flex_1()
            .min_h_0()
            .px(px(12.0))
            .py(px(4.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .overflow_y_scroll();

        if has_pinned {
            col = col.child(pinned_strip);
        }

        // Uniform section heading helper aligned cleanly at px(8) inside the px(12) rail
        let sec_label = |label: &'static str| {
            text(META, ink3()).font_weight(FontWeight::MEDIUM).px(px(8.0)).pb(px(2.0)).child(label)
        };

        // 1. CHANNELS (# team-hq + active project group room + dynamic custom channels + active missions)
        let active_floor = self.co_active_floor(m);
        let hq_selected = matches!(self.company.center, CenterView::Hq);
        let hq_pins = rooms.get(HQ_ROOM).map(|r| r.active_key_points().len()).unwrap_or(0);
        let hq_unread = self.co_room_unread(HQ_ROOM, rooms);
        let mut ch_list = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .pb(px(2.0))
                    .child(text(META, ink3()).font_weight(FontWeight::MEDIUM).child("Channels"))
                    .child(button("co-new-channel-btn", "+ New", Btn::Secondary, true, false).on_click(cx.listener(|this, _, window, cx| {
                        this.co_open_create_channel(window, cx);
                    }))),
            )
            .child(
                div()
                    .id("co-ch-hq")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(hq_selected, |s| s.bg(row_active_bg).shadow(vec![ring(line())]))
                    .when(!hq_selected, |s| s.hover(|h| h.bg(white_at(0.05))))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Hq, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(28.0))
                                    .rounded(px(8.0))
                                    .bg(c(honey()).opacity(0.15))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(text(ROW, honey()).child("#")),
                            )
                            .child(text(ROW, if hq_selected || hq_unread > 0 { ink() } else { ink2() }).truncate().child("team-hq")),
                    )
                    .child(unread_pill(hq_unread).unwrap_or_else(|| {
                        div()
                            .flex_none()
                            .px(px(7.0))
                            .py(px(1.5))
                            .rounded_full()
                            .bg(white_at(0.06))
                            .child(text(META, ink3()).child(if hq_pins > 0 { format!("{hq_pins} pins") } else { "All".into() }))
                    })),
            );

        // Active Project Group Discussion Room (#<project>)
        if let Some(fl) = active_floor {
            let fid = fl.id.clone();
            let selected = matches!(&self.company.center, CenterView::ProjectRoom(cur) if cur == &fid);
            let proom = project_room_id(&fid);
            let pcount = rooms.get(&proom).map(|r| r.active_key_points().len()).unwrap_or(0);
            let punread = self.co_room_unread(&proom, rooms);
            ch_list = ch_list.child(
                div()
                    .id(SharedString::from(format!("co-ch-proj-{fid}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(row_active_bg).shadow(vec![ring(c(work()).opacity(0.4))]))
                    .when(!selected, |s| s.hover(|h| h.bg(white_at(0.05))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::ProjectRoom(fid.clone()), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(28.0))
                                    .rounded(px(8.0))
                                    .bg(c(work()).opacity(0.15))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(text(ROW, work()).child("#")),
                            )
                            .child(text(ROW, if selected || punread > 0 { ink() } else { ink2() }).truncate().child(fl.name.clone())),
                    )
                    .child(unread_pill(punread).unwrap_or_else(|| {
                        div()
                            .flex_none()
                            .px(px(7.0))
                            .py(px(1.5))
                            .rounded_full()
                            .bg(c(work()).opacity(0.14))
                            .child(text(META, work()).child(if pcount > 0 { format!("{pcount} pins") } else { "Group".into() }))
                    })),
            );
        }

        // Dynamic custom group channels (`ch-<slug>`)
        for ch in channels.iter().filter(|c| !c.archived) {
            let cid = ch.id.clone();
            let selected = matches!(&self.company.center, CenterView::Channel(cur) if cur == &cid);
            let cunread = self.co_room_unread(&cid, rooms);
            let mcount = ch.members.len();
            ch_list = ch_list.child(
                div()
                    .id(SharedString::from(format!("co-ch-custom-{cid}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(row_active_bg).shadow(vec![ring(c(review()).opacity(0.4))]))
                    .when(!selected, |s| s.hover(|h| h.bg(white_at(0.05))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Channel(cid.clone()), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(28.0))
                                    .rounded(px(8.0))
                                    .bg(c(review()).opacity(0.15))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(text(ROW, review()).child("#")),
                            )
                            .child(text(ROW, if selected || cunread > 0 { ink() } else { ink2() }).truncate().child(ch.name.clone())),
                    )
                    .child(unread_pill(cunread).unwrap_or_else(|| {
                        div()
                            .flex_none()
                            .px(px(7.0))
                            .py(px(1.5))
                            .rounded_full()
                            .bg(white_at(0.06))
                            .child(text(META, ink3()).child(format!("{mcount}")))
                    })),
            );
        }

        for j in &m.jobs {
            let id = j.id.clone();
            let selected = matches!(&self.company.center, CenterView::Mission(cur) if cur == &id);
            let slug = channel_slug(&j.title);
            let munread = self.co_room_unread(&mission_room_id(&j.id), rooms);
            let badge = missions.get(&j.id).map(|ms| {
                let done = ms.stages.iter().filter(|s| s.status == StageStatus::Done).count();
                format!("{done}/{}", ms.stages.len())
            });
            ch_list = ch_list.child(
                div()
                    .id(SharedString::from(format!("co-m-{id}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(row_active_bg).shadow(vec![ring(line())]))
                    .when(!selected, |s| s.hover(|h| h.bg(white_at(0.05))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.selected_mission = Some(id.clone());
                        this.company.solo_mode = false;
                        this.co_set_center(CenterView::Mission(id.clone()), cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(28.0))
                                    .rounded(px(8.0))
                                    .bg(white_at(0.06))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(text(ROW, ink3()).child("#")),
                            )
                            .child(text(ROW, if selected || munread > 0 { ink() } else { ink2() }).truncate().child(slug)),
                    )
                    .children(unread_pill(munread).or_else(|| {
                        badge.map(|b| div().flex_none().px(px(7.0)).py(px(1.5)).rounded_full().bg(white_at(0.06)).child(text(META, ink3()).child(b)))
                    })),
            );
        }
        col = col.child(ch_list);

        // 2. DIRECT MESSAGES (uniform px(8) container alignment + 28px avatar column)
        let adding = self.company.adding_specialist;
        let mut dir = div().flex().flex_col().gap(px(3.0)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .px(px(8.0))
                .pb(px(2.0))
                .child(text(META, ink3()).font_weight(FontWeight::MEDIUM).child("Direct Messages"))
                .child(button("co-toggle-hire", if adding { "Done" } else { "+ Hire" }, Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                    this.company.adding_specialist = !this.company.adding_specialist;
                    this.company.ai_picker = None;
                    cx.notify();
                }))),
        );

        if adding {
            let hire_cli = if self.company.hire_cli.is_empty() {
                m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli())
            } else {
                self.company.hire_cli.clone()
            };
            let staff_roles: Vec<&RoleDef> = roles.iter().filter(|r| r.rank != Rank::Founder).collect();
            let mut role_btns = div().flex().flex_wrap().gap(px(4.0));
            for r in staff_roles {
                let rid = r.id.clone();
                let title = r.title.clone();
                let cli_click = hire_cli.clone();
                role_btns = role_btns.child(
                    button(SharedString::from(format!("co-hire-r-{rid}")), format!("+ {title}"), Btn::Secondary, true, false)
                        .on_click(cx.listener(move |this, _, _, cx| this.co_hire_specialist(&rid, &cli_click, cx))),
                );
            }
            let picker_open = self.company.ai_picker.as_deref() == Some("hire");
            let hire_model = self.company.hire_model.as_deref();
            let hire_effort = self.company.hire_effort.as_deref();
            dir = dir.child(
                card()
                    .p(px(S2))
                    .gap(px(S2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(text(META, ink3()).child("Engine"))
                            .child(self.co_ai_pill("co-hire-ai-btn", "hire", &hire_cli, hire_model, hire_effort, cx)),
                    )
                    .when(picker_open, |d| {
                        d.child(self.co_ai_popover(
                            "co-hire-pop",
                            &hire_cli,
                            hire_model,
                            hire_effort,
                            PickerTarget::Hire,
                            cx,
                        ))
                    })
                    .child(role_btns),
            );
        }

        // CEO private 1-1 DM (`dm-founder`) directly under Direct Messages (separate from #team-hq)
        if let Some(ceo) = &m.founder {
            let tone = dot_color(ceo.state);
            let active = matches!(&self.company.center, CenterView::Agent(cur) if cur == FOUNDER_ID);
            let ceo_unread = self.co_room_unread(&dm_room_id(FOUNDER_ID), rooms);
            dir = dir.child(
                div()
                    .id("co-ceo-row")
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(active, |s| s.bg(row_active_bg).shadow(vec![ring(line())]))
                    .when(!active, |s| s.hover(|h| h.bg(white_at(0.05))))
                    .tooltip(tip("Open private 1-1 DM with CEO (separate from #team-hq)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(FOUNDER_ID.into()), cx);
                    }))
                    .child(self.co_avatar("CEO", &ceo.shirt, &ceo.cli, true, 28.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.0))
                                            .min_w_0()
                                            .child(text(ROW, ink()).child("CEO"))
                                            .when(ceo.state == OfficeState::Working, |d| d.child(co_typing_dots("co-dots-sb-ceo", honey(), 4.5)))
                                            .when(ceo.state != OfficeState::Working, |d| d.child(div().size(px(6.0)).rounded_full().bg(c(tone)))),
                                    )
                                    .children(unread_pill(ceo_unread)),
                            )
                            .child(text(META, if ceo.state == OfficeState::Working { honey() } else { ink3() }).truncate().child(if ceo.state == OfficeState::Working {
                                "typing...".into()
                            } else {
                                ceo.doing.clone().unwrap_or_else(|| "Private DM · Team Lead".into())
                            })),
                    ),
            );
        }

        // Specialists grouped by Department (this isolated project's team only)
        let specialists: Vec<&OfficePerson> = m.floors.iter().flat_map(|f| f.people.iter()).collect();
        if specialists.is_empty() {
            dir = dir.child(text(META, ink3()).px(px(8.0)).pt(px(2.0)).child("No specialists on this project yet. Pick a squad or click + Hire."));
        } else {
            let mut by_dept: BTreeMap<String, Vec<&OfficePerson>> = BTreeMap::new();
            for p in specialists {
                let dept = roles
                    .iter()
                    .find(|r| r.title.eq_ignore_ascii_case(&p.title))
                    .map(|r| r.department.clone())
                    .unwrap_or_else(|| "Specialists".into());
                by_dept.entry(dept).or_default().push(p);
            }
            for (dept, people) in by_dept {
                let mut grp = div().flex().flex_col().gap(px(2.0)).pt(px(4.0)).child(text(META, ink3()).px(px(8.0)).child(dept));
                for p in people {
                    let pid = p.id.clone();
                    let tone = dot_color(p.state);
                    let selected = matches!(&self.company.center, CenterView::Agent(cur) if cur == &pid);
                    let dm_rid = dm_room_id(&pid);
                    let dm_unread = self.co_room_unread(&dm_rid, rooms);
                    let kb_open = kanban.iter().filter(|t| t.assignee_id == pid && t.status != TaskStatus::Done).count();
                    let kb_rev = kanban.iter().filter(|t| t.assignee_id == pid && t.status == TaskStatus::InReview).count();
                    let is_typing = p.state == OfficeState::Working;
                    let sub_line = if is_typing {
                        "typing...".to_string()
                    } else {
                        p.doing.clone().unwrap_or_else(|| p.title.clone())
                    };
                    grp = grp.child(
                        div()
                            .id(SharedString::from(format!("co-r-{pid}")))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .cursor_pointer()
                            .when(selected, |s| s.bg(row_active_bg).shadow(vec![ring(line())]))
                            .when(!selected, |s| s.hover(|h| h.bg(white_at(0.05))))
                            .tooltip(tip(format!("Open private DM with {} to assign tasks", p.name)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.company.solo_mode = false;
                                this.company.composer_mode = ComposerMode::Chat;
                                this.co_set_center(CenterView::Agent(pid.clone()), cx);
                            }))
                            .child(self.co_avatar(&p.name, &p.shirt, &p.cli, false, 28.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .min_w_0()
                                                    .child(text(ROW, ink()).truncate().child(p.name.clone()))
                                                    .when(is_typing, |d| d.child(co_typing_dots(SharedString::from(format!("co-dots-sb-{}", p.id)), work(), 4.5)))
                                                    .when(!is_typing, |d| d.child(div().flex_none().size(px(6.0)).rounded_full().bg(c(tone)))),
                                            )
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .children(task_count_pill(kb_open, kb_rev))
                                                    .children(unread_pill(dm_unread)),
                                            ),
                                    )
                                    .child(text(META, if is_typing { work() } else { ink3() }).truncate().child(sub_line)),
                            ),
                    );
                }
                dir = dir.child(grp);
            }
        }
        col = col.child(dir);

        // 3. QUICK ASK (1-off tasks strictly scoped to the active project folder, uniform 28px icon slot)
        let active_dir = self.co_active_dir();
        let solos: Vec<(usize, String, String)> = self
            .fleet
            .seats
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.spec.person.is_none()
                    && active_dir.as_deref().is_some_and(|ad| crate::presets::same_folder(&s.spec.cwd, ad))
            })
            .map(|(i, s)| (i, s.spec.title.clone().unwrap_or_else(|| s.spec.name.clone()), s.spec.cli.clone()))
            .collect();
        let mut s_list = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(line())
            .child(sec_label("Quick Ask"));
        for (idx, title, cli) in solos {
            let selected = matches!(self.company.center, CenterView::Solo(cur) if cur == idx);
            s_list = s_list.child(
                div()
                    .id(SharedString::from(format!("co-solo-{idx}")))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(selected, |s| s.bg(row_active_bg).shadow(vec![ring(line())]))
                    .when(!selected, |s| s.hover(|h| h.bg(white_at(0.05))))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_open_solo_seat(idx, window, cx)))
                    .child(
                        div()
                            .flex_none()
                            .size(px(28.0))
                            .rounded(px(8.0))
                            .bg(white_at(0.06))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.mark(&cli, 16.0, 4.0)),
                    )
                    .child(div().flex_1().min_w_0().child(text(ROW, ink()).truncate().child(title)).child(text(META, ink3()).child(ai_label(&cli)))),
            );
        }
        s_list = s_list.child(
            div()
                .id("co-quick-ask-new")
                .flex()
                .items_center()
                .gap(px(10.0))
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .cursor_pointer()
                .hover(|h| h.bg(white_at(0.05)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.company.solo_mode = true;
                    this.company.composer_mode = ComposerMode::Solo;
                    this.company.center = CenterView::Hq;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_none()
                        .size(px(28.0))
                        .rounded(px(8.0))
                        .bg(white_at(0.05))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(text(ROW, ink3()).child("+")),
                )
                .child(text(META, ink2()).child("Ask 1 agent directly")),
        );
        col = col.child(s_list);

        let footer = div()
            .flex_none()
            .px(px(12.0))
            .py(px(8.0))
            .border_t_1()
            .border_color(line())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(self.co_project_switcher(m, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("co-sb-sessions")
                            .cursor_pointer()
                            .flex_1()
                            .h(px(30.0))
                            .px(px(8.0))
                            .rounded(px(8.0))
                            .hover(|h| h.bg(white_at(0.07)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .tooltip(tip("Past sessions (Alt+O)"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_sessions(window, cx)))
                            .child(icon("sessions", 14.0, c(ink2())))
                            .child(text(META, ink2()).child("History")),
                    )
                    .child(
                        div()
                            .id("co-sb-settings")
                            .cursor_pointer()
                            .flex_1()
                            .h(px(30.0))
                            .px(px(8.0))
                            .rounded(px(8.0))
                            .hover(|h| h.bg(white_at(0.07)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.0))
                            .tooltip(tip("Settings (Ctrl+,)"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)))
                            .child(icon("settings", 14.0, c(ink2())))
                            .child(text(META, ink2()).child("Settings")),
                    ),
            );

        div()
            .id("co-team-sidebar")
            .flex_none()
            .w(px(SIDE_W))
            .min_h_0()
            .bg(c(panel()))
            .border_r_1()
            .border_color(line())
            .flex()
            .flex_col()
            .child(top_tools)
            .child(col)
            .child(footer)
            .into_any_element()
    }

    /// Overlapping teammate avatar strip shown in the top-right of #team-hq and #mission headers.
    pub(super) fn co_presence_strip(&self, m: &OfficeModel, cx: &mut Context<Self>) -> Div {
        let mut strip = div().flex().items_center().gap(px(4.0));
        for p in m.everyone().take(6) {
            let pid = p.id.clone();
            let is_ceo = p.rank == Rank::Founder;
            let tip_text = format!("{} · {} ({})", if is_ceo { "CEO" } else { p.name.as_str() }, p.title, ai_label(&p.cli));
            strip = strip.child(
                div()
                    .id(SharedString::from(format!("co-pres-{pid}")))
                    .cursor_pointer()
                    .tooltip(tip(tip_text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_mode = false;
                        this.company.composer_mode = ComposerMode::Chat;
                        this.co_set_center(CenterView::Agent(pid.clone()), cx);
                    }))
                    .child(self.co_avatar(if is_ceo { "CEO" } else { &p.name }, &p.shirt, &p.cli, is_ceo, 26.0)),
            );
        }
        strip
    }

    fn co_center(
        &self,
        m: &OfficeModel,
        missions: &BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        rooms: &BTreeMap<String, ChatRoom>,
        channels: &[ChannelDef],
        kanban: &[AgentTask],
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewing_board = matches!(&self.company.center, CenterView::Agent(pid) if pid != FOUNDER_ID && self.co_is_board_open(pid));
        let body: AnyElement = match &self.company.center {
            CenterView::Hq => self.co_team_hq(m, missions, rooms, cx),
            CenterView::ProjectRoom(fid) => self.co_project_group_room(fid, m, rooms, cx),
            CenterView::Channel(cid) => {
                if let Some(ch) = channels.iter().find(|c| &c.id == cid && !c.archived) {
                    self.co_channel_room(ch, m, rooms, cx)
                } else {
                    self.co_team_hq(m, missions, rooms, cx)
                }
            }
            CenterView::Mission(id) => {
                if let Some(ms) = missions.get(id) {
                    self.co_mission_channel(ms, m, rooms, cx)
                } else if let Some(j) = m.jobs.iter().find(|j| &j.id == id) {
                    self.co_job_planning_channel(j, m, rooms, cx)
                } else {
                    self.co_team_hq(m, missions, rooms, cx)
                }
            }
            CenterView::Agent(pid) => {
                if let Some(p) = m.person(pid) {
                    self.co_dm_room(p, m, missions, roles, rooms, kanban, cx)
                } else {
                    self.co_team_hq(m, missions, rooms, cx)
                }
            }
            CenterView::Solo(idx) => {
                if *idx < self.fleet.seats.len() {
                    self.co_solo_room(*idx, rooms, cx)
                } else {
                    self.co_team_hq(m, missions, rooms, cx)
                }
            }
        };

        let presence_bar = (!viewing_board).then(|| self.co_live_presence_bar(m, channels)).flatten();
        let composer = (!viewing_board).then(|| self.co_chat_composer(m, channels, compact, cx)).flatten();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(c(ground()))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(body)
            .children(presence_bar)
            .children(composer)
            .into_any_element()
    }

    /// Canonical room id for the currently visible CenterView (`None` for Quick Solo).
    pub(super) fn co_current_room_id(&self) -> Option<String> {
        match &self.company.center {
            CenterView::Hq => Some(HQ_ROOM.to_string()),
            CenterView::ProjectRoom(fid) => Some(project_room_id(fid)),
            CenterView::Channel(cid) => Some(cid.clone()),
            CenterView::Mission(jid) => Some(mission_room_id(jid)),
            CenterView::Agent(pid) => Some(dm_room_id(pid)),
            CenterView::Solo(_) => None,
        }
    }

    /// Subtle Grok-style centered live typing strip above the floating composer, strictly scoped to the active room.
    fn co_live_presence_bar(&self, m: &OfficeModel, channels: &[ChannelDef]) -> Option<Div> {
        let room_id = self.co_current_room_id()?;
        let ch_members: Option<&[String]> = match &self.company.center {
            CenterView::Channel(cid) => channels.iter().find(|c| &c.id == cid).map(|c| c.members.as_slice()),
            _ => None,
        };
        let active: Vec<String> = m
            .everyone()
            .filter(|p| p.is_working_in_room(&room_id))
            .filter(|p| ch_members.is_none_or(|list| list.iter().any(|id| id == &p.id)))
            .map(|p| {
                let who = if p.rank == Rank::Founder { "CEO".to_string() } else { p.name.clone() };
                format!("{who} is thinking")
            })
            .collect();
        if active.is_empty() {
            return None;
        }
        Some(
            div()
                .flex_none()
                .w_full()
                .px(px(S6))
                .pb(px(2.0))
                .child(
                    div()
                        .w_full()
                        .max_w(px(CHAT_COL_W))
                        .mx_auto()
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(co_typing_dots("co-dots-strip", work(), 4.5))
                        .child(text(META, ink3()).truncate().child(active.join("  ·  "))),
                ),
        )
    }

    /// # team-hq: Grok-style centered team discussion canvas led by the CEO.
    fn co_team_hq(&self, m: &OfficeModel, missions: &BTreeMap<String, MissionState>, rooms: &BTreeMap<String, ChatRoom>, cx: &mut Context<Self>) -> AnyElement {
        let ceo_cli = m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli());
        let ceo_model = m.founder.as_ref().and_then(|f| f.model.as_deref());
        let ceo_effort = m.founder.as_ref().and_then(|f| f.effort.as_deref());
        let active_floor = self.co_active_floor(m);
        let proj_name = active_floor.map(|f| f.name.clone()).unwrap_or_else(|| "your project".into());
        let specialists: Vec<&OfficePerson> = active_floor
            .map(|f| f.people.iter().collect())
            .unwrap_or_else(|| m.floors.iter().flat_map(|f| f.people.iter()).collect());
        let header_picker = self.company.ai_picker.as_deref() == Some("hdr-ceo");
        let menu_open = self.company.room_menu;
        let ceo_seat = self.co_seat(FOUNDER_ID);
        let hq_room = rooms.get(HQ_ROOM);
        let pin_count = hq_room.map(|r| r.active_key_points().len()).unwrap_or(0);

        // Centered Grok Bot Floating Header Island (equal flex-1 flanks guarantee exact pixel centering)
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
                    .id("co-hq-island")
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
                            .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child("#team-hq"))
                            .child(text(META, ink3()).child("\u{203a}")),
                    )
                    .child(text(META, ink3()).child(format!("{member_label} · {proj_name} · Shared Channel"))),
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
                                "co-hq-pins-btn",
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
                    .child(self.co_ai_pill("co-hdr-ceo-ai", "hdr-ceo", &ceo_cli, ceo_model, ceo_effort, cx))
                    .child(
                        div()
                            .id("co-hq-more")
                            .cursor_pointer()
                            .h(px(28.0))
                            .px(px(9.0))
                            .rounded_full()
                            .bg(white_at(0.06))
                            .hover(|h| h.bg(white_at(0.11)))
                            .flex()
                            .items_center()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.company.ai_picker = None;
                                this.company.room_menu = !this.company.room_menu;
                                cx.notify();
                            }))
                            .child(text(META, ink2()).child("...")),
                    ),
            );

        let pins_strip = self.co_key_points_strip(HQ_ROOM, hq_room, cx);
        let room_msgs = hq_room.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let search_bar = self.co_search_bar(HQ_ROOM, room_msgs, cx);

        // Centered Grok reading column (direct children of scroll feed so jump-to-seq works accurately)
        let mut items: Vec<Div> = Vec::new();

        if header_picker {
            items.push(self.co_ai_popover(
                "co-hdr-ceo-pop",
                &ceo_cli,
                ceo_model,
                ceo_effort,
                PickerTarget::Person { id: FOUNDER_ID.into(), show_apply_all: true },
                cx,
            ));
        }

        if menu_open {
            items.push(
                card()
                    .p(px(S2))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(button("co-hq-trace", "Inspect CEO Trace", Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.right_open = true;
                        this.company.right_panel = RightPanel::Trace { person_id: FOUNDER_ID.into() };
                        this.company.room_menu = false;
                        cx.notify();
                    })))
                    .when_some(ceo_seat, |row, idx| {
                        row.child(button("co-hq-console", "Debug Console", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                            this.company.room_menu = false;
                            this.co_open_console(idx, window, cx);
                        })))
                    }),
            );
        }

        if m.floors.is_empty() {
            items.push(
                card()
                    .bg(c(raised()))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(S3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(text(ROW, ink()).child("Connect a project folder"))
                            .child(text(META, ink3()).child("Each folder gets its own isolated team and chat history.")),
                    )
                    .child(button("co-connect-first", "Connect Folder", Btn::Primary, false, false).on_click(cx.listener(|this, _, window, cx| this.co_pick_project(window, cx)))),
            );
        }

        if let Some(ms) = missions.values().next_back() {
            items.push(self.co_pinned_pipeline(ms, m, cx));
        }

        let has_timeline = !room_msgs.is_empty() || missions.values().any(|ms| !ms.feed.is_empty());

        if !has_timeline {
            let mut hero = div()
                .w_full()
                .pt(px(48.0))
                .pb(px(16.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(16.0))
                .child(text(PAGE, ink()).child(format!("What are we building in {proj_name}?")))
                .child(text(BODY, ink3()).child("Discuss with your CEO & team here, or click any teammate on the left to DM & assign tasks."))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .children(EXAMPLES.iter().map(|ex| {
                            let s = *ex;
                            div()
                                .id(SharedString::from(format!("co-ex-{s}")))
                                .cursor_pointer()
                                .px(px(14.0))
                                .py(px(8.0))
                                .rounded_full()
                                .bg(c(raised()))
                                .shadow(vec![ring(line())])
                                .hover(|h| h.bg(c(over())))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.company.solo_mode = false;
                                    this.company.composer_mode = ComposerMode::Chat;
                                    this.co_chip(s, window, cx);
                                }))
                                .child(text(META, ink2()).child(s))
                        })),
                );

            if specialists.is_empty() {
                let mut squad_row = div().w_full().flex().flex_wrap().justify_center().gap(px(10.0)).pt(px(8.0));
                for sq in &SQUADS {
                    let title = sq.title;
                    let roles = sq.roles;
                    let accent = sq.accent;
                    let cli_use = ceo_cli.clone();
                    squad_row = squad_row.child(
                        div()
                            .id(SharedString::from(format!("co-sq-{}", sq.id)))
                            .w(px(230.0))
                            .p(px(14.0))
                            .rounded(px(14.0))
                            .bg(c(panel()))
                            .shadow(vec![ring(line())])
                            .cursor_pointer()
                            .hover(|h| h.bg(c(raised())))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_hire_squad(title, roles, &cli_use, cx)))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(text(ROW, ink()).child(title))
                                    .child(text(META, accent).child("+ Hire")),
                            )
                            .child(text(META, ink3()).child(sq.subtitle)),
                    );
                }
                hero = hero.child(squad_row);
            }
            items.push(hero);
        } else {
            self.co_push_timeline(HQ_ROOM, room_msgs, m, &mut items, cx);
            if room_msgs.is_empty() {
                for ms in missions.values() {
                    for (i, e) in ms.feed.iter().enumerate() {
                        items.push(self.co_feed_entry(ms, m, i, e, cx));
                    }
                }
            }
        }

        for person in m.everyone() {
            if let Some(live) = self.co_live_agent_bubble(person, HQ_ROOM, cx) {
                items.push(live);
            }
        }

        let feed = self.co_wrap_chat_feed("co-hq-scroll", HQ_ROOM, room_msgs.len(), items, 4.0, cx);

        div().flex_1().min_h_0().flex().flex_col().child(header).children(pins_strip).children(search_bar).child(feed).into_any_element()
    }

    /// Pinned horizontal specialist pipeline (CrewAI + Codex Control Tower pattern).
    fn co_pinned_pipeline(&self, ms: &MissionState, m: &OfficeModel, cx: &mut Context<Self>) -> Div {
        let done = ms.stages.iter().filter(|s| s.status == StageStatus::Done).count();
        let total = ms.stages.len();
        let mut strip = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (i, st) in ms.stages.iter().enumerate() {
            if i > 0 {
                strip = strip.child(text(META, ink3()).child("->"));
            }
            strip = strip.child(self.co_stage_pill(ms, st, m, cx));
        }
        card()
            .p(px(S2))
            .bg(c(raised()))
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text(META, ink2()).font_weight(FontWeight::SEMIBOLD).truncate().child(ms.title.clone()))
                    .child(text(META, ink3()).child(format!("{done}/{total} stages"))),
            )
            .child(strip)
    }

    fn co_stage_pill(&self, ms: &MissionState, st: &MissionStage, m: &OfficeModel, cx: &mut Context<Self>) -> AnyElement {
        let tone = stage_tone(st.status);
        let who = st.assignee_name.as_deref().unwrap_or(&st.role).to_string();
        let assignee_id = st.assignee_id.clone();
        let art = st.output_artifact.clone();
        let floor_dir = m.floors.iter().find(|f| f.id == st.floor).map(|f| f.dir.clone());
        let title_click = st.title.clone();
        let who_click = who.clone();
        let status_label = st.status.label().to_string();
        div()
            .id(SharedString::from(format!("co-st-{}-{}", ms.job_id, st.id)))
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(9.0))
            .py(px(5.0))
            .rounded(px(9.0))
            .bg(c(panel()))
            .shadow(vec![ring(c(tone).opacity(0.45))])
            .cursor_pointer()
            .hover(|h| h.bg(c(over())))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(path) = &art {
                    this.company.right_panel = RightPanel::Artifact {
                        title: title_click.clone(),
                        author: who_click.clone(),
                        path: path.clone(),
                        floor_dir: floor_dir.clone(),
                        verdict: Some(status_label.clone()),
                    };
                } else if let Some(pid) = &assignee_id {
                    this.company.right_panel = RightPanel::Trace { person_id: pid.clone() };
                }
                cx.notify();
            }))
            .child(div().size(px(7.0)).rounded_full().bg(c(tone)))
            .child(text(META, ink()).font_weight(FontWeight::MEDIUM).child(st.title.clone()))
            .child(text(META, ink3()).child(who))
            .into_any_element()
    }

    /// Renders each team update as a colleague message with collapsible Receipt/Handoff Card.
    fn co_feed_entry(&self, ms: &MissionState, m: &OfficeModel, idx: usize, e: &crate::company::mission::FeedEntry, cx: &mut Context<Self>) -> Div {
        let person = m.person(&e.from_id);
        let is_ceo = e.from_id == FOUNDER_ID || e.kind == "ceo";
        let shirt = person.map(|p| p.shirt.as_str()).unwrap_or(if is_ceo { "#f5a524" } else { "#60a5fa" });
        let cli = person.map(|p| p.cli.as_str()).unwrap_or("claude");
        let role_title = person.map(|p| p.title.as_str()).unwrap_or("Specialist");
        let (badge_tone, badge_word) = match e.kind.as_str() {
            "handoff" => (work(), "Handoff"),
            "verdict" => (review(), "QA Verdict"),
            "ceo" => (honey(), "CEO"),
            _ => (ink3(), "Update"),
        };

        let trace_key = format!("{}-{idx}", ms.job_id);
        let expanded = self.company.expanded_traces.contains(&trace_key);
        let live_trace: Vec<String> = if expanded {
            self.co_seat(&e.from_id)
                .and_then(|i| self.fleet.seats[i].terminal.as_ref())
                .map(|t| clean_agent_output(&t.read(cx).screen_text(), 8))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let mut content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(e.from_name.clone()))
                    .child(text(META, ink3()).child(role_title.to_string()))
                    .child(div().px(px(6.0)).py(px(1.0)).rounded_full().bg(c(badge_tone).opacity(0.16)).child(text(META, badge_tone).child(badge_word)))
                    .children(e.stage.as_ref().map(|s| text(META, ink3()).child(format!("#{s}")))),
            )
            .child(text(BODY, ink2()).child(e.text.clone()));

        if let Some(art) = &e.artifact {
            let floor_dir = e
                .stage
                .as_ref()
                .and_then(|sid| ms.stages.iter().find(|s| &s.id == sid))
                .and_then(|st| m.floors.iter().find(|f| f.id == st.floor))
                .map(|f| f.dir.clone())
                .or_else(|| m.floors.first().map(|f| f.dir.clone()));
            let art_title = e
                .stage
                .as_ref()
                .and_then(|sid| ms.stages.iter().find(|s| &s.id == sid).map(|s| s.title.clone()))
                .unwrap_or_else(|| art.clone());
            let author = format!("{} · {}", e.from_name, role_title);
            let art_path = art.clone();
            let verdict = (e.kind == "verdict").then(|| e.text.clone());
            let tk = trace_key.clone();
            let pid_trace = e.from_id.clone();

            content = content.child(
                card()
                    .p(px(S2))
                    .bg(c(raised()))
                    .shadow(vec![ring(c(badge_tone).opacity(0.3))])
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(text(ROW, ink()).truncate().child(art.clone()))
                                    .child(text(META, ink3()).child(format!("Deliverable by {}", e.from_name))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(button(SharedString::from(format!("co-ins-{idx}")), "Inspect", Btn::Primary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                                        this.company.right_panel = RightPanel::Artifact {
                                            title: art_title.clone(),
                                            author: author.clone(),
                                            path: art_path.clone(),
                                            floor_dir: floor_dir.clone(),
                                            verdict: verdict.clone(),
                                        };
                                        cx.notify();
                                    })))
                                    .child(button(SharedString::from(format!("co-tr-{idx}")), if expanded { "Hide Trace" } else { "Trace" }, Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.company.expanded_traces.remove(&tk) {
                                            this.company.expanded_traces.insert(tk.clone());
                                        }
                                        this.company.right_panel = RightPanel::Trace { person_id: pid_trace.clone() };
                                        cx.notify();
                                    }))),
                            ),
                    )
                    .when(expanded && !live_trace.is_empty(), |c_box| {
                        c_box.child(div().p(px(S2)).rounded(px(8.0)).bg(c(ground())).child(text(META, ink2()).child(live_trace.join("\n"))))
                    }),
            );
        }

        div()
            .flex()
            .items_start()
            .gap(px(10.0))
            .child(self.co_avatar(&e.from_name, shirt, cli, is_ceo, 30.0))
            .child(content)
    }

    /// # mission-<slug> channel: centered header island + pinned pipeline + live persisted group chat stream.
    fn co_mission_channel(&self, ms: &MissionState, m: &OfficeModel, rooms: &BTreeMap<String, ChatRoom>, cx: &mut Context<Self>) -> AnyElement {
        let slug = channel_slug(&ms.title);
        let done = ms.stages.iter().filter(|s| s.status == StageStatus::Done).count();
        let total = ms.stages.len();
        let mroom_id = mission_room_id(&ms.job_id);
        let mroom = rooms.get(&mroom_id);
        let pins_strip = self.co_key_points_strip(&mroom_id, mroom, cx);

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
                    .id("co-mission-island")
                    .flex_none()
                    .cursor_pointer()
                    .px(px(14.0))
                    .py(px(5.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.06)))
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
                            .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("#{slug}")))
                            .child(text(META, ink3()).child("\u{203a}")),
                    )
                    .child(text(META, ink3()).truncate().child(ms.summary.clone())),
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
                    .child(div().px(px(9.0)).py(px(4.0)).rounded_full().bg(white_at(0.06)).child(text(META, ink2()).child(format!("{done}/{total} done")))),
            );

        let m_msgs = mroom.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let search_bar = self.co_search_bar(&mroom_id, m_msgs, cx);
        let mut items: Vec<Div> = vec![self.co_pinned_pipeline(ms, m, cx)];

        if mission_has_room_msgs(rooms, &ms.job_id) {
            self.co_push_timeline(&mroom_id, m_msgs, m, &mut items, cx);
        } else if ms.feed.is_empty() {
            items.push(div().child(text(BODY, ink3()).child("Mission is live. Team handoffs and deliverables will stream in here as specialists complete stages.")));
        } else {
            for (i, e) in ms.feed.iter().enumerate() {
                items.push(self.co_feed_entry(ms, m, i, e, cx));
            }
        }
        for person in m.everyone() {
            if let Some(live) = self.co_live_agent_bubble(person, &mroom_id, cx) {
                items.push(live);
            }
        }

        let m_count = mroom.map_or(ms.feed.len(), |r| r.messages.len());
        let feed = self.co_wrap_chat_feed("co-mission-scroll", &mroom_id, m_count, items, 4.0, cx);

        div().flex_1().min_h_0().flex().flex_col().child(header).children(pins_strip).children(search_bar).child(feed).into_any_element()
    }

    fn co_job_planning_channel(&self, j: &super::model::OfficeJob, m: &OfficeModel, rooms: &BTreeMap<String, ChatRoom>, cx: &mut Context<Self>) -> AnyElement {
        let ceo_cli = m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli());
        let ceo_shirt = m.founder.as_ref().map(|f| f.shirt.clone()).unwrap_or_else(|| "#f5a524".into());
        let slug = channel_slug(&j.title);
        let mroom_id = mission_room_id(&j.id);
        let mroom = rooms.get(&mroom_id);
        let pins_strip = self.co_key_points_strip(&mroom_id, mroom, cx);
        let p_msgs = mroom.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let search_bar = self.co_search_bar(&mroom_id, p_msgs, cx);
        let mut items: Vec<Div> = Vec::new();

        if !p_msgs.is_empty() {
            self.co_push_timeline(&mroom_id, p_msgs, m, &mut items, cx);
        } else {
            items.push(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.0))
                    .child(self.co_avatar("CEO", &ceo_shirt, &ceo_cli, true, 30.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child("CEO"))
                            .child(text(BODY, ink2()).child(format!("Working on \"{}\". Replies and plans will appear here and under Decisions.", j.title))),
                    ),
            );
        }

        if let Some(ceo) = &m.founder
            && let Some(live) = self.co_live_agent_bubble(ceo, &mroom_id, cx)
        {
            items.push(live);
        }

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
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(format!("#{slug}"))),
            )
            .child(
                div()
                    .w_0()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(text(META, honey()).child(j.label)),
            );

        let p_count = p_msgs.len();
        let feed = self.co_wrap_chat_feed("co-plan-scroll", &mroom_id, p_count, items, 4.0, cx);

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

    /// 1-1 Private DM Room with CEO (`dm-founder`) or a Specialist (`dm-<person_id>`),
    /// with a `Chat | Board (N)` toggle for inspecting any specialist's personal Kanban board.
    fn co_dm_room(
        &self,
        p: &OfficePerson,
        m: &OfficeModel,
        missions: &BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        rooms: &BTreeMap<String, ChatRoom>,
        kanban: &[AgentTask],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_ceo = p.rank == Rank::Founder;
        let board_open = !is_ceo && self.co_is_board_open(&p.id);
        let kb_open = kanban.iter().filter(|t| t.assignee_id == p.id && t.status != TaskStatus::Done).count();
        let display_name = if is_ceo { "CEO".to_string() } else { p.name.clone() };
        let pid = p.id.clone();
        let pid_ai = pid.clone();
        let pid_wake = pid.clone();
        let pid_trace = pid.clone();
        let tone = dot_color(p.state);
        let seat_idx = self.co_seat(&p.id);
        let has_changes = seat_idx.is_some_and(|i| self.fleet.seats[i].changes.count.unwrap_or(0) > 0);
        let picker_open = self.company.ai_picker.as_deref() == Some("hdr-agent");
        let menu_open = self.company.room_menu;
        let dept = roles
            .iter()
            .find(|r| r.title.eq_ignore_ascii_case(&p.title))
            .map(|r| r.department.clone())
            .unwrap_or_else(|| "Team".into());
        let subtitle = if is_ceo {
            "Private 1-1 DM · Team Lead".to_string()
        } else {
            format!("{} · {dept}", m.role_of(p))
        };

        // Centered Grok Bot Header Island for 1-1 Bot DM (equal flex-1 flanks guarantee exact alignment)
        let pid_island = p.id.clone();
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
                    .id("co-dm-island")
                    .flex_none()
                    .cursor_pointer()
                    .px(px(14.0))
                    .py(px(5.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.06)))
                    .tooltip(tip(format!("Click to view {display_name}'s details & live trace")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.right_open = !this.company.right_open;
                        if this.company.right_open {
                            this.company.right_panel = RightPanel::Trace { person_id: pid_island.clone() };
                        }
                        cx.notify();
                    }))
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(self.co_avatar(&display_name, &p.shirt, &p.cli, is_ceo, 30.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(display_name.clone()))
                                    .child(div().size(px(6.5)).rounded_full().bg(c(tone)))
                                    .child(text(META, ink3()).child("\u{203a}")),
                            )
                            .child(text(META, ink3()).truncate().child(subtitle)),
                    ),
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
                    .when(!is_ceo, |row| {
                        let pid_c = p.id.clone();
                        let pid_b = p.id.clone();
                        let board_label = if kb_open > 0 { format!("Board ({kb_open})") } else { "Board".to_string() };
                        row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .p(px(2.0))
                                .rounded_full()
                                .bg(white_at(0.06))
                                .child(
                                    div()
                                        .id("co-dm-tab-chat")
                                        .cursor_pointer()
                                        .h(px(24.0))
                                        .px(px(9.0))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .when(!board_open, |d| d.bg(white_at(0.14)))
                                        .hover(|h| h.bg(white_at(0.10)))
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_set_agent_board(&pid_c, false, cx)))
                                        .child(text(META, if !board_open { ink() } else { ink3() }).font_weight(FontWeight::MEDIUM).child("Chat")),
                                )
                                .child(
                                    div()
                                        .id("co-dm-tab-board")
                                        .cursor_pointer()
                                        .h(px(24.0))
                                        .px(px(9.0))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .when(board_open, |d| d.bg(c(work()).opacity(0.22)))
                                        .hover(|h| h.bg(white_at(0.10)))
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_set_agent_board(&pid_b, true, cx)))
                                        .child(text(META, if board_open { work() } else { ink3() }).font_weight(FontWeight::MEDIUM).child(board_label)),
                                ),
                        )
                    })
                    .when(!board_open, |row| row.child(self.co_ai_pill("co-hdr-ag-ai", "hdr-agent", &p.cli, p.model.as_deref(), p.effort.as_deref(), cx)))
                    .when(has_changes, |row| {
                        let idx = seat_idx.unwrap_or(0);
                        row.child(button("co-dm-diff", "Changes", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                            this.open_changes(idx, window, cx);
                        })))
                    })
                    .when(!board_open, |row| {
                        row.child(
                            div()
                                .id("co-dm-more")
                                .cursor_pointer()
                                .h(px(28.0))
                                .px(px(9.0))
                                .rounded_full()
                                .bg(white_at(0.06))
                                .hover(|h| h.bg(white_at(0.11)))
                                .flex()
                                .items_center()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.ai_picker = None;
                                    this.company.room_menu = !this.company.room_menu;
                                    cx.notify();
                                }))
                                .child(text(META, ink2()).child("...")),
                        )
                    }),
            );

        if board_open {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .child(self.co_agent_kanban_board(p, m, kanban, cx))
                .into_any_element();
        }

        let mut items: Vec<Div> = Vec::new();

        if picker_open {
            items.push(self.co_ai_popover(
                "co-hdr-ag-pop",
                &p.cli,
                p.model.as_deref(),
                p.effort.as_deref(),
                PickerTarget::Person { id: pid_ai.clone(), show_apply_all: is_ceo },
                cx,
            ));
        }

        if menu_open {
            items.push(
                card()
                    .p(px(S2))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .when(p.state == OfficeState::Stopped, |row| {
                        row.child(button("co-dm-wake", "Wake Teammate", Btn::Primary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                            let r = this.co_engine(cx, |e, host| e.wake_person(host, &pid_wake));
                            this.co_result(r, cx);
                            this.company.room_menu = false;
                        })))
                    })
                    .child(button("co-dm-trace", "Inspect Trace", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        this.company.right_open = true;
                        this.company.right_panel = RightPanel::Trace { person_id: pid_trace.clone() };
                        this.company.room_menu = false;
                        cx.notify();
                    })))
                    .when_some(seat_idx, |row, idx| {
                        row.child(button("co-dm-console", "Debug Console", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                            this.company.room_menu = false;
                            this.co_open_console(idx, window, cx);
                        })))
                    }),
            );
        }

        // Assigned mission stage card (compact receipt)
        for ms in missions.values() {
            for st in ms.stages.iter().filter(|s| s.assignee_id.as_deref() == Some(p.id.as_str())) {
                let st_tone = stage_tone(st.status);
                let art = st.output_artifact.clone();
                let floor_dir = m.floors.iter().find(|f| f.id == st.floor).map(|f| f.dir.clone());
                let title_c = st.title.clone();
                let author_c = format!("{} · {}", p.name, p.title);
                let status_c = st.status.label().to_string();
                items.push(
                    card()
                        .p(px(S2))
                        .bg(c(raised()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(text(ROW, ink()).child(format!("Stage: {}", st.title)))
                                .child(text(META, st_tone).child(st.status.label())),
                        )
                        .child(text(META, ink3()).child(format!("Mission: {}", ms.title)))
                        .when_some(art, |c_box, path| {
                            c_box.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .pt(px(4.0))
                                    .child(text(META, review()).child(path.clone()))
                                    .child(button("co-dm-art-ins", "Inspect", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                                        this.company.right_open = true;
                                        this.company.right_panel = RightPanel::Artifact {
                                            title: title_c.clone(),
                                            author: author_c.clone(),
                                            path: path.clone(),
                                            floor_dir: floor_dir.clone(),
                                            verdict: Some(status_c.clone()),
                                        };
                                        cx.notify();
                                    }))),
                            )
                        }),
                );
            }
        }

        // Direct messages (persisted DM room + mission posts + Grok typing pill)
        let dm_rid = dm_room_id(&p.id);
        let dm_room = rooms.get(&dm_rid);
        let dm_msgs = dm_room.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let pins_strip = self.co_key_points_strip(&dm_rid, dm_room, cx);
        let search_bar = self.co_search_bar(&dm_rid, dm_msgs, cx);
        let mut any_msg = false;
        if !dm_msgs.is_empty() {
            any_msg = true;
            self.co_push_timeline(&dm_rid, dm_msgs, m, &mut items, cx);
        }
        for ms in missions.values() {
            for (i, e) in ms.feed.iter().enumerate() {
                if e.from_id == p.id || e.from_name.eq_ignore_ascii_case(&p.name) {
                    any_msg = true;
                    items.push(self.co_feed_entry(ms, m, i, e, cx));
                }
            }
        }
        if !any_msg {
            items.push(
                div()
                    .w_full()
                    .py(px(56.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(self.co_avatar(&display_name, &p.shirt, &p.cli, is_ceo, 44.0))
                    .child(text(TITLE, ink()).child(display_name))
                    .child(text(BODY, ink3()).child(if is_ceo {
                        "Private 1-1 DM with your CEO · separate from #team-hq".to_string()
                    } else {
                        format!("{} · Private DM for direct task assignment", p.title)
                    })),
            );
        }
        if let Some(live) = self.co_live_agent_bubble(p, &dm_rid, cx) {
            items.push(live);
        }

        let dm_count = dm_msgs.len();
        let feed = self.co_wrap_chat_feed("co-dm-scroll", &dm_rid, dm_count, items, 4.0, cx);

        div().flex_1().min_h_0().flex().flex_col().child(header).children(pins_strip).children(search_bar).child(feed).into_any_element()
    }

    /// Clean Quick Ask (1 Agent) room with persisted messenger bubbles and live typing indicator.
    fn co_solo_room(&self, index: usize, rooms: &BTreeMap<String, ChatRoom>, cx: &mut Context<Self>) -> AnyElement {
        let seat = &self.fleet.seats[index];
        let status = seat.status(cx);
        let state = super::model::office_state(Some(&status));
        let title = seat.spec.title.clone().unwrap_or_else(|| seat.spec.name.clone());
        let ai = ai_label(&seat.spec.cli);
        let target_key = format!("solo:{}", seat.spec.id);
        let solo_room_key = format!("solo-{}", seat.spec.id);
        let active_key = self.co_active_key().unwrap_or_default();
        let persisted_msgs = rooms.get(&solo_room_key).map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let fallback_msgs: Vec<String> = if persisted_msgs.is_empty() {
            self.company
                .owner_log
                .iter()
                .filter(|n| n.project == active_key && n.target == target_key)
                .map(|n| n.text.clone())
                .collect()
        } else {
            Vec::new()
        };
        let clean_lines: Vec<String> = seat.terminal.as_ref().map(|t| clean_agent_output(&t.read(cx).screen_text(), 18)).unwrap_or_default();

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
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(self.mark(&seat.spec.cli, 26.0, 7.0))
                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                    .child(text(META, ink3()).child(format!("{ai} · {}", state_word(state)))),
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
                    .child(button("co-solo-changes", "Changes", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                        this.open_changes(index, window, cx);
                    })))
                    .child(button("co-solo-debug", "...", Btn::Secondary, true, false).tooltip(tip("Open Debug Console")).on_click(cx.listener(move |this, _, window, cx| {
                        this.co_open_console(index, window, cx);
                    }))),
            );

        let search_bar = self.co_search_bar(&solo_room_key, persisted_msgs, cx);
        let mut items: Vec<Div> = Vec::new();
        let mut seq_map = std::collections::HashMap::with_capacity(persisted_msgs.len());
        let now = now_ms();

        for msg in persisted_msgs {
            let ck = format!("solo:{solo_room_key}:{}", msg.seq);
            let is_copied = self.company.copy_feedback.is_copied(&ck, now);
            let flashing = self.company.chat_search.is_flashing(&solo_room_key, msg.seq, now);
            let (parsed_quote, body_text) = chat_media::extract_quote_reply(&msg.text);
            let media = chat_media::extract_media_attachments(body_text);
            let payload = msg.text.clone();
            seq_map.insert(msg.seq, items.len());
            if msg.from_id == "owner" {
                let md_ctx = self.co_md_ctx(format!("md-solo-o-{solo_room_key}-{}", msg.seq), 0xf5f5f5, true, cx);
                let rid_del = solo_room_key.clone();
                let seq = msg.seq;
                let mut ob = div()
                    .max_w(px(540.0))
                    .min_w_0()
                    .overflow_hidden()
                    .px(px(14.0))
                    .py(px(8.0))
                    .rounded_tl(px(R_BUBBLE))
                    .rounded_tr(px(R_BUBBLE))
                    .rounded_bl(px(R_BUBBLE))
                    .rounded_br(px(5.0))
                    .bg(c(user_bubble()))
                    .when(flashing, |b| b.shadow(vec![ring(c(honey()).opacity(0.95))]))
                    .flex()
                    .flex_col()
                    .gap(px(5.0));
                if let Some(q) = &parsed_quote {
                    ob = ob.child(self.co_quote_card(&solo_room_key, seq, q, true, cx));
                }
                if !media.body.trim().is_empty() {
                    ob = ob.child(markdown::render_markdown(&media.body, &md_ctx));
                }
                if let Some(strip) = self.co_image_strip(&format!("so-{solo_room_key}-{seq}"), &media.images, cx) {
                    ob = ob.child(strip);
                }
                if let Some(chips) = self.co_file_chips(&media.files, &media.images, true) {
                    ob = ob.child(chips);
                }
                items.push(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(2.0))
                        .pl(px(64.0))
                        .child(ob)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("co-cp-so-{solo_room_key}-{seq}")))
                                        .cursor_pointer()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(5.0))
                                        .hover(|h| h.bg(white_at(0.06)))
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_copy_text(ck.clone(), payload.clone(), cx)))
                                        .child(text(META, if is_copied { work() } else { ink3() }).child(if is_copied { "Copied ✓" } else { "Copy" })),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("co-del-so-{solo_room_key}-{seq}")))
                                        .cursor_pointer()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(5.0))
                                        .hover(|h| h.bg(danger_soft()))
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_delete_owner_msg(&rid_del, seq, cx)))
                                        .child(text(META, ink3()).child("Delete")),
                                ),
                        ),
                );
            } else {
                let md_ctx = self.co_md_ctx(format!("md-solo-a-{solo_room_key}-{}", msg.seq), ink(), false, cx);
                let mut ab = div()
                    .max_w(px(560.0))
                    .min_w_0()
                    .overflow_hidden()
                    .px(px(14.0))
                    .py(px(8.0))
                    .rounded_tl(px(R_BUBBLE))
                    .rounded_tr(px(R_BUBBLE))
                    .rounded_br(px(R_BUBBLE))
                    .rounded_bl(px(5.0))
                    .bg(c(agent_bubble()))
                    .when(flashing, |b| b.shadow(vec![ring(c(review()).opacity(0.95))]))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(msg.activity.as_ref().map(|act| {
                        activity::render_persisted_accordion(self, format!("act:{solo_room_key}:{}", msg.seq), act, cx)
                    }));
                if let Some(q) = &parsed_quote {
                    ab = ab.child(self.co_quote_card(&solo_room_key, msg.seq, q, false, cx));
                }
                if !media.body.trim().is_empty() {
                    ab = ab.child(markdown::render_markdown(&media.body, &md_ctx));
                }
                if let Some(strip) = self.co_image_strip(&format!("sa-{solo_room_key}-{}", msg.seq), &media.images, cx) {
                    ab = ab.child(strip);
                }
                if let Some(chips) = self.co_file_chips(&media.files, &media.images, false) {
                    ab = ab.child(chips);
                }
                items.push(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(2.0))
                        .pr(px(48.0))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_end()
                                .gap(px(8.0))
                                .child(self.mark(&seat.spec.cli, 28.0, 7.0))
                                .child(ab),
                        )
                        .child(
                            div()
                                .pl(px(36.0))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("co-cp-sa-{solo_room_key}-{}", msg.seq)))
                                        .cursor_pointer()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded_full()
                                        .hover(|h| h.bg(white_at(0.08)))
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_copy_text(ck.clone(), payload.clone(), cx)))
                                        .child(text(META, if is_copied { work() } else { ink3() }).child(if is_copied { "Copied ✓" } else { "Copy" })),
                                ),
                        ),
                );
            }
        }
        self.company.chat_scroll.borrow_mut().set_seq_indices(&solo_room_key, seq_map);
        let fallback_count = fallback_msgs.len();
        for (fb_idx, msg) in fallback_msgs.into_iter().enumerate() {
            let md_ctx = self.co_md_ctx(format!("md-solo-fb-{solo_room_key}-{fb_idx}"), 0xf5f5f5, true, cx);
            items.push(
                div()
                    .w_full()
                    .flex()
                    .justify_end()
                    .pl(px(64.0))
                    .child(
                        div()
                            .max_w(px(540.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .rounded_tl(px(R_BUBBLE))
                            .rounded_tr(px(R_BUBBLE))
                            .rounded_bl(px(R_BUBBLE))
                            .rounded_br(px(5.0))
                            .bg(c(user_bubble()))
                            .child(markdown::render_markdown(&msg, &md_ctx)),
                    ),
            );
        }

        if state == OfficeState::Working {
            let live_screen = seat.terminal.as_ref().map(|t| t.read(cx).screen_text()).unwrap_or_default();
            items.push(activity::render_live_solo_card(self, index, &seat.spec.id, &seat.spec.cli, &ai, &live_screen, cx));
        } else if persisted_msgs.iter().all(|m| m.from_id == "owner") && !clean_lines.is_empty() {
            items.push(
                div()
                    .w_full()
                    .flex()
                    .items_end()
                    .gap(px(8.0))
                    .pr(px(48.0))
                    .child(self.mark(&seat.spec.cli, 28.0, 7.0))
                    .child(
                        div()
                            .max_w(px(560.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .rounded_tl(px(R_BUBBLE))
                            .rounded_tr(px(R_BUBBLE))
                            .rounded_br(px(R_BUBBLE))
                            .rounded_bl(px(5.0))
                            .bg(c(agent_bubble()))
                            .child(markdown::render_markdown(&clean_lines.join("\n"), &self.co_md_ctx(format!("md-solo-cl-{solo_room_key}"), ink2(), false, cx))),
                    ),
            );
        }

        let solo_count = persisted_msgs.len() + fallback_count + clean_lines.len();
        let scroll = self.co_wrap_chat_feed("co-solo-scroll", &solo_room_key, solo_count, items, 18.0, cx);

        div().flex_1().min_h_0().flex().flex_col().child(header).children(search_bar).child(scroll).into_any_element()
    }

    /// Dual-surface Right Column Inspector.
    pub(super) fn co_inspector(&self, m: &OfficeModel, cx: &mut Context<Self>) -> AnyElement {
        match &self.company.right_panel {
            RightPanel::Decisions => div().into_any_element(),
            RightPanel::Artifact { title, author, path, floor_dir, verdict } => {
                let full = floor_dir.as_ref().map(|d| std::path::Path::new(d).join(path));
                let body = full
                    .as_ref()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .map(|raw| raw.chars().take(4000).collect::<String>())
                    .unwrap_or_else(|| "Deliverable file has not been written yet.".into());
                div()
                    .id("co-ins-art-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(S4))
                    .flex()
                    .flex_col()
                    .gap(px(S3))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(text(TITLE, ink()).truncate().child(title.clone()))
                            .child(button("co-ins-close", "Close", Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                                this.company.right_panel = RightPanel::Decisions;
                                cx.notify();
                            }))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(text(META, honey()).child(format!("Authored by {author}")))
                            .child(text(META, ink3()).child(path.clone()))
                            .children(verdict.as_ref().map(|v| div().px(px(8.0)).py(px(3.0)).rounded(px(6.0)).bg(c(review()).opacity(0.14)).child(text(META, review()).child(v.clone())))),
                    )
                    .child(div().p(px(S3)).rounded(px(10.0)).bg(c(ground())).child(text(META, ink2()).child(body)))
                    .into_any_element()
            }
            RightPanel::Trace { person_id } => {
                let p = m.person(person_id);
                let name = p.map(|x| if x.rank == Rank::Founder { "CEO".into() } else { x.name.clone() }).unwrap_or_else(|| person_id.clone());
                let role = p.map(|x| x.title.clone()).unwrap_or_else(|| "Teammate".into());
                let cli = p.map(|x| x.cli.clone()).unwrap_or_else(|| "claude".into());
                let seat_idx = self.co_seat(person_id);
                let lines: Vec<String> = seat_idx
                    .and_then(|i| self.fleet.seats[i].terminal.as_ref())
                    .map(|t| clean_agent_output(&t.read(cx).screen_text(), 28))
                    .unwrap_or_default();
                div()
                    .id("co-ins-tr-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(S4))
                    .flex()
                    .flex_col()
                    .gap(px(S3))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(text(TITLE, ink()).truncate().child(format!("{name} Trace")))
                            .child(button("co-tr-close", "Close", Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                                this.company.right_panel = RightPanel::Decisions;
                                cx.notify();
                            }))),
                    )
                    .child(text(META, ink3()).child(format!("{role} · {}", ai_label(&cli))))
                    .child(
                        div()
                            .p(px(S3))
                            .rounded(px(10.0))
                            .bg(c(ground()))
                            .child(text(META, ink2()).child(if lines.is_empty() { "No live trace output yet.".into() } else { lines.join("\n") })),
                    )
                    .when_some(seat_idx, |col_d, idx| {
                        col_d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S2))
                                .child(button("co-tr-diff", "View Changes", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_changes(idx, window, cx);
                                })))
                                .child(button("co-tr-raw", "Open Raw Console", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                                    this.co_open_console(idx, window, cx);
                                }))),
                        )
                    })
                    .into_any_element()
            }
        }
    }

    /// Shared Team Brain tab scoped to the currently active project only.
    pub(super) fn co_brain(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.company.brain_input.is_none() {
            let initial = self.co_active_engine().map(|e| e.team_brain()).unwrap_or_default();
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(14, 28)
                    .placeholder("Write shared product context, design standards, brand voice, and engineering rules for this project.\nEvery specialist and the CEO in this project automatically inherits this Team Brain.")
                    .default_value(initial)
            });
            self.company.brain_input = Some(input);
            self.company.brain_loaded = true;
        } else if !self.company.brain_loaded
            && let Some(e) = self.co_active_engine()
            && let Some(input) = self.company.brain_input.clone()
        {
            let loaded = e.team_brain();
            input.update(cx, |i, cx| i.set_value(loaded, window, cx));
            self.company.brain_loaded = true;
        }

        let Some(input) = self.company.brain_input.clone() else {
            return div().into_any_element();
        };
        let status = self.company.brain_status.clone();
        let tpl_input = input.clone();
        let proj_name = self.co_active_dir().as_deref().map(crate::fleet::project_of).unwrap_or_else(|| "Project".into());

        div()
            .id("co-brain-scroll")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .my(px(S3))
            .mx(px(S4))
            .p(px(S4))
            .rounded(px(R_PANEL))
            .bg(c(panel()))
            .shadow(vec![ring(line())])
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(S3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S2))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(text(PAGE, ink()).child(format!("{proj_name} Team Brain")))
                            .child(text(BODY, ink3()).child("Dedicated context and rules read only by this project's CEO and specialists.")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S2))
                            .child(button("co-brain-tpl", "Insert Template", Btn::Secondary, false, false).on_click(cx.listener(move |_, _, window, cx| {
                                let tpl = "# Product & Audience\n- What we are building:\n- Target users:\n\n# Brand & UI Standards\n- Visual aesthetic:\n- Tone of voice:\n\n# Engineering & QA Rules\n- Tech stack:\n- Must pass before handoff:\n";
                                tpl_input.update(cx, |i, cx| i.set_value(tpl.to_string(), window, cx));
                                cx.notify();
                            })))
                            .child(button("co-brain-save", "Save & Sync to Team", Btn::Primary, false, false).on_click(cx.listener(|this, _, _, cx| this.co_save_brain(cx)))),
                    ),
            )
            .children(status.map(|s| div().px(px(S3)).py(px(S2)).rounded(px(R_CONTROL)).bg(c(work()).opacity(0.14)).child(text(BODY, work()).child(s))))
            .child(field().child(Textarea::new(&input).appearance(false).with_size(px(13.5 / 0.875))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{channel_slug, clean_agent_output, parse_hex_color, person_initials};

    #[test]
    fn clean_agent_output_strips_terminal_chrome_and_keeps_messages() {
        let raw = "────────────────────────\n│ Working on design spec │\n╰──────────────────────╯\n> \n? for shortcuts\nDrafted docs/ui-spec.md\n";
        let out = clean_agent_output(raw, 10);
        assert_eq!(out, vec!["Working on design spec", "Drafted docs/ui-spec.md"]);
    }

    #[test]
    fn avatar_helpers_format_initials_hex_and_channel_slugs() {
        assert_eq!(person_initials("Founder", true), "CE");
        assert_eq!(person_initials("Ana", false), "AN");
        assert_eq!(person_initials("Mia Tran", false), "MT");
        assert_eq!(parse_hex_color("#5fd08a", 0), 0x5fd08a);
        assert_eq!(parse_hex_color("invalid", 0x123456), 0x123456);
        assert_eq!(channel_slug("Build Landing Page v2!"), "build-landing-page-v2");
    }
}
