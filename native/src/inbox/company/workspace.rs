//! CEO Command Center & Mission Room: 3-column Team-first workspace.
//! Left: CEO + Active Missions + Team Roster + Quick Solo.
//! Center: Mission Pipeline + Team Feed / Deliverables + Unified Composer (CEO or Quick Solo).
//! Right: Needs You rail (only owner decisions).

use crate::company::mission::{MissionStage, MissionState, StageStatus};
use crate::company::types::FOUNDER_ID;

use super::look::*;
use super::model::{OfficeModel, OfficePerson, OfficeState};
use super::rows::Target;
use super::state::MissionTab;
use super::words::*;
use super::*;

const SIDE_W: f32 = 248.0;
const SOLO_CLIS: [&str; 4] = ["claude", "codex", "agy", "opencode"];

fn dot_color(s: OfficeState) -> u32 {
    match s {
        OfficeState::Needs => HONEY,
        OfficeState::Working => WORK,
        OfficeState::Review => REVIEW,
        OfficeState::Idle | OfficeState::Stopped => STOP,
    }
}

fn stage_tone(s: StageStatus) -> u32 {
    match s {
        StageStatus::Done => WORK,
        StageStatus::Active => HONEY,
        StageStatus::InReview => REVIEW,
        StageStatus::ChangesRequested | StageStatus::Blocked => DANGER,
        StageStatus::Waiting => STOP,
    }
}

impl Inbox {
    /// Center + Left columns of the CEO & Team Workspace.
    pub(super) fn co_workspace(&mut self, m: &OfficeModel, missions: &std::collections::BTreeMap<String, MissionState>, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let sidebar = self.co_sidebar(m, missions, cx);
        let center = self.co_center(m, missions, compact, cx);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(S3))
            .ml(px(S4))
            .child(sidebar)
            .child(center)
            .into_any_element()
    }

    fn co_sidebar(&self, m: &OfficeModel, missions: &std::collections::BTreeMap<String, MissionState>, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div()
            .id("co-team-sidebar")
            .flex_none()
            .w(px(SIDE_W))
            .mb(px(DOCK_H))
            .p(px(S3))
            .rounded(px(R_PANEL))
            .bg(c(PANEL))
            .shadow(vec![ring(line())])
            .flex()
            .flex_col()
            .gap(px(S3))
            .overflow_y_scroll();

        // 1. CEO card at top
        if let Some(ceo) = &m.founder {
            let tone = dot_color(ceo.state);
            let ceo_row = div()
                .id("co-ceo-row")
                .flex()
                .items_center()
                .gap(px(S2))
                .p(px(S2))
                .rounded(px(12.0))
                .bg(c(RAISED))
                .shadow(vec![ring(line())])
                .cursor_pointer()
                .hover(|s| s.bg(c(OVER)))
                .tooltip(tip("Open CEO terminal"))
                .on_click(cx.listener(|this, _, window, cx| this.co_go(Target::Desk(FOUNDER_ID.into()), window, cx)))
                .child(div().flex_none().size(px(30.0)).rounded_full().bg(c(HONEY).opacity(0.2)).flex().items_center().justify_center().child(text(ROW, HONEY).child("C")))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(text(ROW, INK).child("CEO"))
                        .child(div().flex().items_center().gap(px(6.0)).child(div().size(px(7.0)).rounded_full().bg(c(tone))).child(text(META, INK_3).truncate().child(ceo.doing.clone().unwrap_or_else(|| "Ready to coordinate".into())))),
                );
            col = col.child(ceo_row);
        }

        // 2. Active Missions
        let mut m_list = div().flex().flex_col().gap(px(2.0)).child(text(META, INK_3).px(px(S1)).child("ACTIVE MISSIONS"));
        if m.jobs.is_empty() {
            m_list = m_list.child(text(META, INK_3).px(px(S1)).py(px(S1)).child("No active missions yet."));
        } else {
            let active_id = self.selected_mission_id(m, missions);
            for j in &m.jobs {
                let id = j.id.clone();
                let selected = active_id.as_deref() == Some(id.as_str());
                let stage_meta = missions.get(&j.id).map(|ms| {
                    let done = ms.stages.iter().filter(|s| s.status == StageStatus::Done).count();
                    format!("{done}/{} stages", ms.stages.len())
                });
                let sub = stage_meta.unwrap_or_else(|| j.label.to_string());
                m_list = m_list.child(
                    div()
                        .id(SharedString::from(format!("co-m-{id}")))
                        .flex()
                        .flex_col()
                        .px(px(S2))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .cursor_pointer()
                        .when(selected, |s| s.bg(c(RAISED)).shadow(vec![ring(line())]))
                        .when(!selected, |s| s.hover(|h| h.bg(white_at(0.03))))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.company.selected_mission = Some(id.clone());
                            this.company.selected_artifact = None;
                            cx.notify();
                        }))
                        .child(text(ROW, INK).truncate().child(j.title.clone()))
                        .child(text(META, INK_3).truncate().child(sub)),
                );
            }
        }
        col = col.child(m_list);

        // 3. Team Roster (Specialists)
        let specialists: Vec<&OfficePerson> = m.floors.iter().flat_map(|f| f.people.iter()).collect();
        let mut r_list = div().flex().flex_col().gap(px(2.0)).child(text(META, INK_3).px(px(S1)).child("TEAM ROSTER"));
        if specialists.is_empty() {
            r_list = r_list.child(text(META, INK_3).px(px(S1)).py(px(S1)).child("Message CEO to assemble specialists."));
        } else {
            for p in specialists {
                let pid = p.id.clone();
                let tone = dot_color(p.state);
                r_list = r_list.child(
                    div()
                        .id(SharedString::from(format!("co-r-{pid}")))
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .px(px(S2))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(white_at(0.04)))
                        .tooltip(tip(open_desk(&p.name)))
                        .on_click(cx.listener(move |this, _, window, cx| this.co_go(Target::Desk(pid.clone()), window, cx)))
                        .child(div().flex_none().size(px(8.0)).rounded_full().bg(c(tone)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(text(ROW, INK).truncate().child(p.name.clone()))
                                .child(text(META, INK_3).truncate().child(format!("{} · {}", p.title, p.cli))),
                        ),
                );
            }
        }
        col = col.child(r_list);

        // 4. Quick Solo agents (only when any standalone solo agent exists)
        let solos: Vec<(usize, String, String)> = self
            .fleet
            .seats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.spec.person.is_none())
            .map(|(i, s)| (i, s.spec.title.clone().unwrap_or_else(|| s.spec.name.clone()), s.spec.cli.clone()))
            .collect();
        if !solos.is_empty() {
            let mut s_list = div().flex().flex_col().gap(px(2.0)).child(text(META, INK_3).px(px(S1)).child("QUICK SOLO"));
            for (idx, title, cli) in solos {
                s_list = s_list.child(
                    div()
                        .id(SharedString::from(format!("co-solo-{idx}")))
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .px(px(S2))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(white_at(0.04)))
                        .on_click(cx.listener(move |this, _, window, cx| this.co_open_solo_seat(idx, window, cx)))
                        .child(div().flex_none().size(px(7.0)).rounded_full().bg(c(REVIEW)))
                        .child(div().flex_1().min_w_0().child(text(ROW, INK).truncate().child(title)).child(text(META, INK_3).child(cli))),
                );
            }
            col = col.child(s_list);
        }

        col.into_any_element()
    }

    fn selected_mission_id(&self, m: &OfficeModel, missions: &std::collections::BTreeMap<String, MissionState>) -> Option<String> {
        if let Some(id) = &self.company.selected_mission
            && (m.jobs.iter().any(|j| &j.id == id) || missions.contains_key(id))
        {
            return Some(id.clone());
        }
        m.jobs.first().map(|j| j.id.clone()).or_else(|| missions.keys().next().cloned())
    }

    fn co_center(&self, m: &OfficeModel, missions: &std::collections::BTreeMap<String, MissionState>, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected_mission_id(m, missions);
        let mission = selected.as_deref().and_then(|id| missions.get(id));
        let job = selected.as_deref().and_then(|id| m.jobs.iter().find(|j| j.id == id));

        let body: AnyElement = if let Some(ms) = mission {
            self.co_mission_room(ms, m, cx)
        } else if let Some(j) = job {
            div()
                .flex_1()
                .min_h_0()
                .p(px(S4))
                .flex()
                .flex_col()
                .gap(px(S3))
                .child(text(TITLE, INK).child(j.title.clone()))
                .child(text(BODY, INK_2).child(format!("Status: {}. CEO is coordinating this mission.", j.label)))
                .child(self.co_floors(m, cx))
                .into_any_element()
        } else {
            self.co_welcome_room(m, cx)
        };

        let composer = self.co_unified_composer(m, compact, cx);
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .mb(px(DOCK_H))
            .rounded(px(R_PANEL))
            .bg(c(PANEL))
            .shadow(vec![ring(line())])
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(body)
            .children(composer)
            .into_any_element()
    }

    fn co_welcome_room(&self, m: &OfficeModel, cx: &mut Context<Self>) -> AnyElement {
        let floors: Vec<String> = m.floors.iter().map(|f| f.name.clone()).collect();
        let proj = if floors.is_empty() { "No project folder open yet.".into() } else { format!("Projects connected: {}", floors.join(", ")) };
        div()
            .flex_1()
            .min_h_0()
            .p(px(S6))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(S3))
            .child(text(PAGE, INK).child("Your Specialist Team is Ready"))
            .child(text(LEAD, INK_2).child("Message the CEO below with a real goal. The CEO assembles the right specialists, runs handoffs between stages, and brings you only plans and final approvals."))
            .child(text(BODY, INK_3).child("Need a small one-off task? Toggle to 1 Agent (Quick Solo) below and tell one agent directly."))
            .child(text(META, INK_3).child(proj))
            .child(
                div().flex().flex_wrap().gap(px(S2)).pt(px(S2)).children(EXAMPLES.iter().map(|ex| {
                    let s = *ex;
                    button(SharedString::from(format!("co-ex-{s}")), s, Btn::Secondary, true, false)
                        .text_color(c(INK_2))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.company.solo_mode = false;
                            this.co_chip(s, window, cx);
                        }))
                })),
            )
            .into_any_element()
    }

    fn co_mission_room(&self, ms: &MissionState, m: &OfficeModel, cx: &mut Context<Self>) -> AnyElement {
        let done = ms.stages.iter().filter(|s| s.status == StageStatus::Done).count();
        let total = ms.stages.len();

        // Horizontal specialist pipeline strip
        let mut strip = div().flex().flex_wrap().items_center().gap(px(S2));
        for (i, st) in ms.stages.iter().enumerate() {
            if i > 0 {
                strip = strip.child(text(META, INK_3).child("->"));
            }
            strip = strip.child(self.co_stage_pill(st, cx));
        }

        // Sub-tabs: Team Feed | Deliverables
        let tab = self.company.mission_tab;
        let feed_btn = button("co-tab-feed", "Team Feed", if tab == MissionTab::Feed { Btn::Primary } else { Btn::Secondary }, true, false)
            .on_click(cx.listener(|this, _, _, cx| {
                this.company.mission_tab = MissionTab::Feed;
                cx.notify();
            }));
        let deliv_btn = button("co-tab-deliv", "Deliverables", if tab == MissionTab::Deliverables { Btn::Primary } else { Btn::Secondary }, true, false)
            .on_click(cx.listener(|this, _, _, cx| {
                this.company.mission_tab = MissionTab::Deliverables;
                cx.notify();
            }));

        let content: AnyElement = match tab {
            MissionTab::Feed => self.co_mission_feed(ms),
            MissionTab::Deliverables => self.co_mission_deliverables(ms, m, cx),
        };

        div()
            .flex_1()
            .min_h_0()
            .p(px(S4))
            .flex()
            .flex_col()
            .gap(px(S3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S2))
                    .child(text(TITLE, INK).truncate().child(ms.title.clone()))
                    .child(text(META, INK_3).child(format!("{done}/{total} stages done"))),
            )
            .child(text(BODY, INK_2).child(ms.summary.clone()))
            .child(strip)
            .child(div().flex().items_center().gap(px(S2)).child(feed_btn).child(deliv_btn))
            .child(content)
            .into_any_element()
    }

    fn co_stage_pill(&self, st: &MissionStage, cx: &mut Context<Self>) -> AnyElement {
        let tone = stage_tone(st.status);
        let who = st.assignee_name.as_deref().unwrap_or(&st.role);
        let target = st.assignee_id.clone();
        let pill = div()
            .id(SharedString::from(format!("co-st-{}", st.id)))
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(10.0))
            .bg(c(RAISED))
            .shadow(vec![ring(c(tone).opacity(0.45))])
            .when(target.is_some(), |d| {
                let pid = target.clone().unwrap_or_default();
                d.cursor_pointer().hover(|h| h.bg(c(OVER))).on_click(cx.listener(move |this, _, window, cx| {
                    this.co_go(Target::Desk(pid.clone()), window, cx);
                }))
            })
            .child(div().size(px(8.0)).rounded_full().bg(c(tone)))
            .child(text(ROW, INK).child(st.title.clone()))
            .child(text(META, INK_3).child(format!("{who} · {}", st.status.label())));
        pill.into_any_element()
    }

    fn co_mission_feed(&self, ms: &MissionState) -> AnyElement {
        let mut list = div().id("co-feed-scroll").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(S2));
        if ms.feed.is_empty() {
            list = list.child(text(BODY, INK_3).child("No team messages yet."));
        } else {
            for e in ms.feed.iter().rev() {
                let badge = match e.kind.as_str() {
                    "handoff" => (WORK, "Handoff"),
                    "verdict" => (REVIEW, "QA Verdict"),
                    "ceo" => (HONEY, "CEO"),
                    _ => (INK_3, "Team"),
                };
                let mut item = card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .child(text(ROW, INK).child(e.from_name.clone()))
                        .child(text(META, badge.0).child(badge.1))
                        .children(e.stage.as_ref().map(|s| text(META, INK_3).child(format!("#{s}")))),
                ).child(text(BODY, INK_2).child(e.text.clone()));
                if let Some(art) = &e.artifact {
                    item = item.child(text(META, REVIEW).child(format!("Artifact: {art}")));
                }
                list = list.child(item);
            }
        }
        list.into_any_element()
    }

    fn co_mission_deliverables(&self, ms: &MissionState, m: &OfficeModel, cx: &mut Context<Self>) -> AnyElement {
        let items: Vec<(String, String, Option<String>)> = ms
            .stages
            .iter()
            .filter_map(|s| {
                let art = s.output_artifact.clone()?;
                let floor_dir = m.floors.iter().find(|f| f.id == s.floor).map(|f| f.dir.clone());
                Some((s.title.clone(), art, floor_dir))
            })
            .collect();
        if items.is_empty() {
            return div().flex_1().min_h_0().child(text(BODY, INK_3).child("No deliverables declared for this mission yet.")).into_any_element();
        }
        let mut list = div().flex().flex_col().gap(px(S2));
        for (idx, (title, art, floor_dir)) in items.into_iter().enumerate() {
            let full = floor_dir.map(|d| std::path::Path::new(&d).join(&art));
            let exists = full.as_ref().is_some_and(|p| p.exists());
            let selected = self.company.selected_artifact.as_deref() == Some(art.as_str());
            let art_click = art.clone();
            let mut row = card()
                .id(SharedString::from(format!("co-art-{idx}")))
                .cursor_pointer()
                .hover(|h| h.bg(c(OVER)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.company.selected_artifact = Some(art_click.clone());
                    cx.notify();
                }))
                .child(div().flex().justify_between().child(text(ROW, INK).child(title)).child(text(META, if exists { WORK } else { INK_3 }).child(if exists { "Ready" } else { "Pending" })))
                .child(text(META, INK_2).child(art));
            if selected
                && let Some(p) = full
                && let Ok(raw) = std::fs::read_to_string(&p)
            {
                let snippet: String = raw.chars().take(1800).collect();
                row = row.child(div().mt(px(S2)).p(px(S2)).rounded(px(8.0)).bg(c(GROUND)).child(text(META, INK_2).child(snippet)));
            }
            list = list.child(row);
        }
        div().id("co-deliv-scroll").flex_1().min_h_0().overflow_y_scroll().child(list).into_any_element()
    }

    /// Unified Composer at the foot of Center Stage: toggle between Message CEO and Quick Solo (1 Agent).
    fn co_unified_composer(&self, m: &OfficeModel, compact: bool, cx: &mut Context<Self>) -> Option<Div> {
        let ask = self.company.ask.as_ref()?;
        let solo = self.company.solo_mode;
        let active_cli = if self.company.solo_cli.is_empty() { "claude" } else { self.company.solo_cli.as_str() };
        let mode_bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S1))
                    .child(button("co-mode-ceo", "Message CEO (Team)", if !solo { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.solo_mode = false;
                        cx.notify();
                    })))
                    .child(button("co-mode-solo", "1 Agent (Quick Solo)", if solo { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.solo_mode = true;
                        cx.notify();
                    }))),
            )
            .when(solo, |bar| {
                bar.child(div().flex().items_center().gap(px(S1)).children(SOLO_CLIS.iter().map(|cli| {
                    let chosen = active_cli == *cli;
                    let val = (*cli).to_string();
                    button(SharedString::from(format!("co-cli-{cli}")), *cli, if chosen { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        this.company.solo_cli = val.clone();
                        cx.notify();
                    }))
                })))
            });

        let typed = ask.read(cx).value().trim().to_string();
        let send_label = if solo { SEND_SOLO } else { SEND };
        let primary = !typed.is_empty() && (solo || m.needs.is_empty());
        let send = button("co-send", send_label, if primary { Btn::Primary } else { Btn::Secondary }, false, false)
            .on_click(cx.listener(|this, _, window, cx| this.co_submit_composer(window, cx)));
        let foot = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .when(!compact, |f| f.child(text(META, INK_3).child(SEND_HINT)))
            .child(send);
        let error = self.company.box_failure.clone().map(|e| div().px(px(S3)).py(px(S2)).rounded(px(R_CONTROL)).bg(danger_soft()).child(text(BODY, DANGER).child(e)));

        Some(
            div()
                .flex_none()
                .p(px(S3))
                .border_t_1()
                .border_color(line())
                .bg(c(RAISED).opacity(0.6))
                .flex()
                .flex_col()
                .gap(px(S2))
                .child(mode_bar)
                .child(field().child(Textarea::new(ask).appearance(false).with_size(px(LEAD.0 / 0.875))))
                .child(foot)
                .children(error),
        )
    }
}
