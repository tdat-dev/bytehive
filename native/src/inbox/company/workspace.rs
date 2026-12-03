//! CEO Command Center & Team Agents Workspace (3-column Team-first UI).
//! Left: Project Connector + CEO + Active Missions + Team Roster (+ Add Specialist) + Quick Solo.
//! Center: Clean Agent Collaboration Rooms (CEO Room, Mission War Room, Specialist Room, Solo Room)
//!         with per-member selectable AI engine and ZERO unsolicited raw terminal screens.
//! Right: Needs You rail (only owner decisions).

use crate::company::mission::{MissionStage, MissionState, StageStatus};
use crate::company::types::{FOUNDER_ID, Rank, RoleDef};
use crate::presets::PRESETS;

use super::look::*;
use super::model::{OfficeModel, OfficePerson, OfficeState};
use super::state::{CenterView, MissionTab};
use super::words::*;
use super::*;

const SIDE_W: f32 = 264.0;

fn dot_color(s: OfficeState) -> u32 {
    match s {
        OfficeState::Needs => HONEY,
        OfficeState::Working => WORK,
        OfficeState::Review => REVIEW,
        OfficeState::Idle | OfficeState::Stopped => STOP,
    }
}

fn state_word(s: OfficeState) -> &'static str {
    match s {
        OfficeState::Needs => "Needs input",
        OfficeState::Working => "Working",
        OfficeState::Review => "Ready for review",
        OfficeState::Idle => "Ready",
        OfficeState::Stopped => "Standby",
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

fn ai_label(cli: &str) -> String {
    crate::presets::preset(cli).map(|p| p.label.to_string()).unwrap_or_else(|| cli.to_string())
}

/// Strips raw CLI terminal box-drawing borders, prompt bars, and empty lines so
/// Agent Rooms display clean, readable status lines instead of terminal chrome.
pub(crate) fn clean_agent_output(raw: &str, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            // Skip horizontal rules and pure box-drawing chrome
            let non_chrome = l.chars().filter(|c| !matches!(c, '─' | '━' | '═' | '│' | '┃' | '╭' | '╮' | '╰' | '╯' | '┌' | '┐' | '└' | '┘' | '├' | '┤' | '┬' | '┴' | '┼' | '-' | '_' | ' ')).count();
            non_chrome > 1
        })
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            !matches!(*l, ">" | "›" | "$" | "#")
                && !low.contains("? for shortcuts")
                && !low.contains("bypass permissions")
                && !low.contains("shift+tab to cycle")
                && !low.contains("esc to interrupt")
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
    /// Available AI presets ordered with installed CLIs first.
    fn co_ai_choices(&self, extra_active: Option<&str>) -> Vec<(&'static str, &'static str, &'static str, bool)> {
        let installed = self.company.installed_clis.as_deref().unwrap_or(&[]);
        let mut out = Vec::new();
        for p in PRESETS {
            let ok = installed.contains(&p.id);
            let is_active = extra_active.is_some_and(|a| p.id.eq_ignore_ascii_case(a) || p.program.eq_ignore_ascii_case(a));
            if ok || is_active {
                out.push((p.id, p.label, p.program, ok));
            }
        }
        if out.is_empty() {
            for p in PRESETS.iter().take(5) {
                out.push((p.id, p.label, p.program, false));
            }
        }
        out
    }

    /// Reusable AI Engine selector strip showing real brand icons and installed engines.
    fn co_ai_strip<F>(&self, id_prefix: &'static str, active_cli: &str, on_pick: F, cx: &mut Context<Self>) -> Div
    where
        F: Fn(&mut Self, &'static str, &mut Context<Self>) + Clone + 'static,
    {
        let choices = self.co_ai_choices(Some(active_cli));
        let active_id = crate::presets::preset(active_cli).map(|p| p.id).unwrap_or(active_cli);
        let mut row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (id, label, prog, installed) in choices {
            let on = id.eq_ignore_ascii_case(active_id);
            let cb = on_pick.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("{id_prefix}-{id}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(28.0))
                    .pl(px(6.0))
                    .pr(px(10.0))
                    .rounded_full()
                    .text_size(px(12.0))
                    .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .when(on, |d| d.bg(c(HONEY).opacity(0.22)).text_color(c(INK)).shadow(vec![ring(c(HONEY).opacity(0.6))]))
                    .when(!on, |d| d.bg(white_at(0.05)).text_color(c(INK_2)).hover(|h| h.bg(white_at(0.1)).text_color(c(INK))))
                    .when(!installed && !on, |d| d.opacity(0.55))
                    .on_click(cx.listener(move |this, _, _, cx| cb(this, id, cx)))
                    .child(self.mark(prog, 16.0, 4.0))
                    .child(label),
            );
        }
        row
    }

    /// Center + Left columns of the CEO & Team Agents Workspace.
    pub(super) fn co_workspace(
        &mut self,
        m: &OfficeModel,
        missions: &std::collections::BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.co_ensure_installed_clis();
        let sidebar = self.co_sidebar(m, missions, roles, cx);
        let center = self.co_center(m, missions, roles, compact, cx);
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

    fn co_sidebar(
        &self,
        m: &OfficeModel,
        missions: &std::collections::BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        cx: &mut Context<Self>,
    ) -> AnyElement {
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

        // 0. Connected project bar + direct "+ Project" picker
        let proj_names: Vec<String> = m.floors.iter().map(|f| f.name.clone()).collect();
        let proj_text = if proj_names.is_empty() { "No project connected".to_string() } else { proj_names.join(", ") };
        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S1))
                .px(px(S2))
                .py(px(6.0))
                .rounded(px(10.0))
                .bg(white_at(0.03))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(text(META, INK_3).child("PROJECT"))
                        .child(text(ROW, INK).truncate().child(proj_text)),
                )
                .child(button("co-pick-project", "+ Folder", Btn::Secondary, true, false).on_click(cx.listener(|this, _, window, cx| this.co_pick_project(window, cx)))),
        );

        // 1. CEO card at top (opens CEO Room inside Center Stage, never raw terminal)
        if let Some(ceo) = &m.founder {
            let tone = dot_color(ceo.state);
            let active = matches!(self.company.center, CenterView::Ceo);
            let ceo_ai = ai_label(&ceo.cli);
            let ceo_row = div()
                .id("co-ceo-row")
                .flex()
                .items_center()
                .gap(px(S2))
                .p(px(S2))
                .rounded(px(12.0))
                .bg(c(RAISED))
                .shadow(vec![ring(if active { c(HONEY).opacity(0.55) } else { line() })])
                .cursor_pointer()
                .hover(|s| s.bg(c(OVER)))
                .tooltip(tip("Open CEO Command Room"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.company.center = CenterView::Ceo;
                    this.company.solo_mode = false;
                    this.company.inspect_console = false;
                    cx.notify();
                }))
                .child(self.mark(&ceo.cli, 30.0, 9.0))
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
                                .child(text(ROW, INK).child("CEO"))
                                .child(text(META, HONEY).child(ceo_ai)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(div().size(px(7.0)).rounded_full().bg(c(tone)))
                                .child(text(META, INK_3).truncate().child(ceo.doing.clone().unwrap_or_else(|| state_word(ceo.state).into()))),
                        ),
                );
            col = col.child(ceo_row);
        }

        // 2. Active Missions
        let mut m_list = div().flex().flex_col().gap(px(2.0)).child(text(META, INK_3).px(px(S1)).child("ACTIVE MISSIONS"));
        if m.jobs.is_empty() {
            m_list = m_list.child(text(META, INK_3).px(px(S1)).py(px(S1)).child("No active missions yet."));
        } else {
            for j in &m.jobs {
                let id = j.id.clone();
                let selected = matches!(&self.company.center, CenterView::Mission(cur) if cur == &id);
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
                            this.company.center = CenterView::Mission(id.clone());
                            this.company.selected_artifact = None;
                            this.company.solo_mode = false;
                            cx.notify();
                        }))
                        .child(text(ROW, INK).truncate().child(j.title.clone()))
                        .child(text(META, INK_3).truncate().child(sub)),
                );
            }
        }
        col = col.child(m_list);

        // 3. Team Roster (Specialists) + "+ Add" inline specialist assembler
        let specialists: Vec<&OfficePerson> = m.floors.iter().flat_map(|f| f.people.iter()).collect();
        let adding = self.company.adding_specialist;
        let mut r_list = div().flex().flex_col().gap(px(4.0)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(S1))
                .child(text(META, INK_3).child("TEAM ROSTER"))
                .child(button("co-toggle-hire", if adding { "Close" } else { "+ Add" }, Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                    this.company.adding_specialist = !this.company.adding_specialist;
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
            let cli_for_hire = hire_cli.clone();
            let mut role_btns = div().flex().flex_wrap().gap(px(4.0));
            for r in staff_roles {
                let rid = r.id.clone();
                let title = r.title.clone();
                let cli_click = cli_for_hire.clone();
                role_btns = role_btns.child(
                    button(SharedString::from(format!("co-hire-r-{rid}")), format!("+ {title}"), Btn::Secondary, true, false)
                        .on_click(cx.listener(move |this, _, _, cx| this.co_hire_specialist(&rid, &cli_click, cx))),
                );
            }
            r_list = r_list.child(
                card()
                    .p(px(S2))
                    .gap(px(S2))
                    .child(text(META, INK_3).child("1. Pick AI engine"))
                    .child(self.co_ai_strip(
                        "co-hire-ai",
                        &hire_cli,
                        |this, id, cx| {
                            this.company.hire_cli = id.to_string();
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(text(META, INK_3).child("2. Add specialist role"))
                    .child(role_btns),
            );
        }
        if specialists.is_empty() {
            r_list = r_list.child(text(META, INK_3).px(px(S1)).py(px(S1)).child("Click + Add or message CEO to build your team."));
        } else {
            for p in specialists {
                let pid = p.id.clone();
                let tone = dot_color(p.state);
                let selected = matches!(&self.company.center, CenterView::Agent(cur) if cur == &pid);
                let p_ai = ai_label(&p.cli);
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
                        .when(selected, |s| s.bg(c(RAISED)).shadow(vec![ring(line())]))
                        .when(!selected, |s| s.hover(|s| s.bg(white_at(0.04))))
                        .tooltip(tip(open_desk(&p.name)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.company.center = CenterView::Agent(pid.clone());
                            this.company.solo_mode = false;
                            this.company.inspect_console = false;
                            cx.notify();
                        }))
                        .child(self.mark(&p.cli, 22.0, 6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(div().flex_none().size(px(7.0)).rounded_full().bg(c(tone)))
                                        .child(text(ROW, INK).truncate().child(p.name.clone())),
                                )
                                .child(text(META, INK_3).truncate().child(format!("{} · {p_ai}", p.title))),
                        ),
                );
            }
        }
        col = col.child(r_list);

        // 4. Quick Solo agents (only shown when any standalone solo agent exists)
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
                let selected = matches!(self.company.center, CenterView::Solo(cur) if cur == idx);
                let label = ai_label(&cli);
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
                        .when(selected, |s| s.bg(c(RAISED)).shadow(vec![ring(line())]))
                        .when(!selected, |s| s.hover(|s| s.bg(white_at(0.04))))
                        .on_click(cx.listener(move |this, _, window, cx| this.co_open_solo_seat(idx, window, cx)))
                        .child(self.mark(&cli, 20.0, 5.0))
                        .child(div().flex_1().min_w_0().child(text(ROW, INK).truncate().child(title)).child(text(META, INK_3).child(label))),
                );
            }
            col = col.child(s_list);
        }

        col.into_any_element()
    }

    fn co_center(
        &self,
        m: &OfficeModel,
        missions: &std::collections::BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body: AnyElement = match &self.company.center {
            CenterView::Ceo => self.co_ceo_room(m, missions, roles, cx),
            CenterView::Mission(id) => {
                if let Some(ms) = missions.get(id) {
                    self.co_mission_room(ms, m, cx)
                } else if let Some(j) = m.jobs.iter().find(|j| &j.id == id) {
                    self.co_job_planning_room(j, m, cx)
                } else {
                    self.co_ceo_room(m, missions, roles, cx)
                }
            }
            CenterView::Agent(pid) => {
                if let Some(p) = m.person(pid) {
                    self.co_agent_room(p, m, missions, cx)
                } else {
                    self.co_ceo_room(m, missions, roles, cx)
                }
            }
            CenterView::Solo(idx) => {
                if *idx < self.fleet.seats.len() {
                    self.co_solo_room(*idx, cx)
                } else {
                    self.co_ceo_room(m, missions, roles, cx)
                }
            }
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

    /// Clean CEO Command Room: choose AI engine for CEO/team, assemble specialists,
    /// view conversation and structured activity (no raw terminal screen).
    fn co_ceo_room(
        &self,
        m: &OfficeModel,
        missions: &std::collections::BTreeMap<String, MissionState>,
        roles: &[RoleDef],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ceo_cli = m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli());
        let ceo_state = m.founder.as_ref().map(|f| f.state).unwrap_or(OfficeState::Idle);
        let ceo_cli_all = ceo_cli.clone();
        let specialists: Vec<&OfficePerson> = m.floors.iter().flat_map(|f| f.people.iter()).collect();
        let staff_roles: Vec<&RoleDef> = roles.iter().filter(|r| r.rank != Rank::Founder).collect();

        // Clean parsed live activity from CEO seat (stripped of terminal chrome)
        let ceo_live: Vec<String> = self
            .co_seat(FOUNDER_ID)
            .and_then(|i| self.fleet.seats[i].terminal.as_ref())
            .map(|t| clean_agent_output(&t.read(cx).screen_text(), 8))
            .unwrap_or_default();

        let owner_msgs: Vec<String> = self.company.owner_log.iter().filter(|n| n.target == FOUNDER_ID).map(|n| n.text.clone()).collect();

        let mut scroll = div()
            .id("co-ceo-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(S4))
            .flex()
            .flex_col()
            .gap(px(S3));

        // Header
        scroll = scroll.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .child(self.mark(&ceo_cli, 34.0, 10.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(text(PAGE, INK).child("CEO Command Room"))
                                .child(text(META, INK_3).child("Tell the CEO your goal. The CEO plans stages, delegates to specialists, and brings you approvals.")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded_full()
                        .bg(c(dot_color(ceo_state)).opacity(0.14))
                        .child(div().size(px(7.0)).rounded_full().bg(c(dot_color(ceo_state))))
                        .child(text(META, INK).child(state_word(ceo_state))),
                ),
        );

        // AI Engine Selector card (explicitly selectable, never silently forced to Claude)
        scroll = scroll.child(
            card()
                .gap(px(S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S2))
                        .child(text(ROW, INK).child("Choose AI Engine"))
                        .child(button("co-apply-all-ai", format!("Apply {} to all roles", ai_label(&ceo_cli)), Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                            this.co_set_team_ai(&ceo_cli_all, cx);
                        }))),
                )
                .child(self.co_ai_strip(
                    "co-ceo-ai",
                    &ceo_cli,
                    |this, id, cx| this.co_set_person_cli(FOUNDER_ID, id, cx),
                    cx,
                ))
                .child(text(META, INK_3).child("Each specialist can also run on a different AI engine inside their own room or in Team Studio.")),
        );

        // Connect project callout when no floor connected yet
        if m.floors.is_empty() {
            scroll = scroll.child(
                card()
                    .bg(c(HONEY).opacity(0.08))
                    .shadow(vec![ring(c(HONEY).opacity(0.35))])
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(S3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(text(ROW, INK).child("Connect a project folder to begin"))
                            .child(text(META, INK_2).child("Your CEO and specialist team will collaborate directly inside that repository.")),
                    )
                    .child(button("co-connect-first", "Connect Project Folder", Btn::Primary, false, false).on_click(cx.listener(|this, _, window, cx| this.co_pick_project(window, cx)))),
            );
        }

        // Team Lineup / Quick-Assemble specialists
        if specialists.is_empty() {
            let cli_for_quick = ceo_cli.clone();
            let mut quick_btns = div().flex().flex_wrap().gap(px(6.0));
            for r in staff_roles {
                let rid = r.id.clone();
                let title = r.title.clone();
                let cli_use = cli_for_quick.clone();
                quick_btns = quick_btns.child(
                    button(SharedString::from(format!("co-quick-hire-{rid}")), format!("+ {title}"), Btn::Secondary, true, false)
                        .on_click(cx.listener(move |this, _, _, cx| this.co_hire_specialist(&rid, &cli_use, cx))),
                );
            }
            scroll = scroll.child(
                card()
                    .gap(px(S2))
                    .child(text(ROW, INK).child("Assemble Your Specialist Team"))
                    .child(text(META, INK_3).child("Add specialists directly now, or let the CEO propose and hire them when you send a mission."))
                    .child(quick_btns),
            );
        } else {
            let mut team_grid = div().flex().flex_wrap().gap(px(S2));
            for p in specialists {
                let pid = p.id.clone();
                let tone = dot_color(p.state);
                let ai = ai_label(&p.cli);
                team_grid = team_grid.child(
                    div()
                        .id(SharedString::from(format!("co-ceo-tm-{pid}")))
                        .cursor_pointer()
                        .min_w(px(190.0))
                        .p(px(S2))
                        .rounded(px(10.0))
                        .bg(c(RAISED))
                        .shadow(vec![ring(line())])
                        .hover(|h| h.bg(c(OVER)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.company.center = CenterView::Agent(pid.clone());
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .child(self.mark(&p.cli, 24.0, 6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(div().size(px(7.0)).rounded_full().bg(c(tone)))
                                        .child(text(ROW, INK).truncate().child(p.name.clone())),
                                )
                                .child(text(META, INK_3).truncate().child(format!("{} · {ai}", p.title))),
                        ),
                );
            }
            scroll = scroll.child(div().flex().flex_col().gap(px(S2)).child(text(META, INK_3).child("YOUR TEAM")).child(team_grid));
        }

        // Conversation & Mission Updates
        if !owner_msgs.is_empty() || !missions.is_empty() || !ceo_live.is_empty() {
            let mut feed = div().flex().flex_col().gap(px(S2)).child(text(META, INK_3).child("CEO ACTIVITY"));
            for msg in owner_msgs.iter().rev().take(6) {
                feed = feed.child(
                    card()
                        .bg(c(HONEY).opacity(0.07))
                        .child(text(META, HONEY).child("You -> CEO"))
                        .child(text(BODY, INK).child(msg.clone())),
                );
            }
            if !ceo_live.is_empty() {
                feed = feed.child(
                    card()
                        .child(text(META, WORK).child(format!("CEO ({}) live update", ai_label(&ceo_cli))))
                        .child(text(BODY, INK_2).child(ceo_live.join("\n"))),
                );
            }
            scroll = scroll.child(feed);
        } else {
            scroll = scroll.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S2))
                    .child(text(META, INK_3).child("TRY A TEAM MISSION"))
                    .child(div().flex().flex_wrap().gap(px(S2)).children(EXAMPLES.iter().map(|ex| {
                        let s = *ex;
                        button(SharedString::from(format!("co-ex-{s}")), s, Btn::Secondary, true, false)
                            .text_color(c(INK_2))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.company.solo_mode = false;
                                this.co_chip(s, window, cx);
                            }))
                    }))),
            );
        }

        scroll.into_any_element()
    }

    /// Shown when a mission was just sent to the CEO and is being planned (before stages are approved).
    fn co_job_planning_room(&self, j: &super::model::OfficeJob, m: &OfficeModel, cx: &mut Context<Self>) -> AnyElement {
        let ceo_cli = m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli());
        let ceo_live: Vec<String> = self
            .co_seat(FOUNDER_ID)
            .and_then(|i| self.fleet.seats[i].terminal.as_ref())
            .map(|t| clean_agent_output(&t.read(cx).screen_text(), 10))
            .unwrap_or_default();
        div()
            .id("co-job-plan-scroll")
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
                    .child(text(TITLE, INK).truncate().child(j.title.clone()))
                    .child(text(META, HONEY).child(j.label)),
            )
            .child(
                card()
                    .child(text(ROW, INK).child(format!("CEO ({}) is structuring the specialist pipeline", ai_label(&ceo_cli))))
                    .child(text(BODY, INK_2).child("When the plan is ready, it will appear in the Needs You rail on the right for your approval.")),
            )
            .when(!ceo_live.is_empty(), |d| {
                d.child(card().child(text(META, WORK).child("CEO progress")).child(text(BODY, INK_2).child(ceo_live.join("\n"))))
            })
            .into_any_element()
    }

    /// Clean Specialist Agent Room inside Center Stage: profile, per-specialist AI selector,
    /// assigned mission stage, team messages, clean activity (never jumps to raw terminal).
    fn co_agent_room(
        &self,
        p: &OfficePerson,
        m: &OfficeModel,
        missions: &std::collections::BTreeMap<String, MissionState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pid = p.id.clone();
        let pid_ai = pid.clone();
        let pid_wake = pid.clone();
        let tone = dot_color(p.state);
        let seat_idx = self.co_seat(&p.id);
        let has_changes = seat_idx.is_some_and(|i| self.fleet.seats[i].changes.count.unwrap_or(0) > 0);
        let clean_lines: Vec<String> = seat_idx
            .and_then(|i| self.fleet.seats[i].terminal.as_ref())
            .map(|t| clean_agent_output(&t.read(cx).screen_text(), 14))
            .unwrap_or_default();

        // Collect stages assigned to this specialist across missions
        let my_stages: Vec<(String, &MissionStage)> = missions
            .values()
            .flat_map(|ms| ms.stages.iter().filter(|st| st.assignee_id.as_deref() == Some(p.id.as_str())).map(move |st| (ms.title.clone(), st)))
            .collect();

        // Collect messages involving this specialist
        let mut msgs: Vec<(String, String)> = self
            .company
            .owner_log
            .iter()
            .filter(|n| n.target == p.id)
            .map(|n| ("You".to_string(), n.text.clone()))
            .collect();
        for ms in missions.values() {
            for e in &ms.feed {
                if e.from_id == p.id || e.from_name.eq_ignore_ascii_case(&p.name) {
                    msgs.push((format!("{} ({})", e.from_name, e.kind), e.text.clone()));
                }
            }
        }

        let mut header_acts = div().flex().items_center().gap(px(S1));
        if p.state == OfficeState::Stopped {
            header_acts = header_acts.child(button("co-ag-wake", "Wake", Btn::Primary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                let r = this.co_engine(cx, |e, host| e.wake_person(host, &pid_wake));
                this.co_result(r, cx);
            })));
        }
        if let Some(idx) = seat_idx {
            if has_changes {
                header_acts = header_acts.child(button("co-ag-changes", "Changes", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                    this.open_changes(idx, window, cx);
                })));
            }
            header_acts = header_acts.child(
                button("co-ag-debug", "Debug Console", Btn::Secondary, true, false)
                    .tooltip(tip("Optional: open underlying CLI process console"))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_open_console(idx, window, cx))),
            );
        }

        let mut scroll = div()
            .id("co-agent-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(S4))
            .flex()
            .flex_col()
            .gap(px(S3));

        // Header
        scroll = scroll.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .child(self.mark(&p.cli, 34.0, 10.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(text(PAGE, INK).child(p.name.clone()))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(5.0))
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded_full()
                                                .bg(c(tone).opacity(0.16))
                                                .child(div().size(px(6.0)).rounded_full().bg(c(tone)))
                                                .child(text(META, INK).child(state_word(p.state))),
                                        ),
                                )
                                .child(text(META, INK_3).child(m.role_of(p))),
                        ),
                )
                .child(header_acts),
        );

        // Per-specialist AI engine switcher
        scroll = scroll.child(
            card()
                .gap(px(S2))
                .child(text(META, INK_3).child(format!("AI ENGINE FOR {}", p.name.to_uppercase())))
                .child(self.co_ai_strip(
                    "co-ag-ai",
                    &p.cli,
                    move |this, id, cx| this.co_set_person_cli(&pid_ai, id, cx),
                    cx,
                )),
        );

        // Assigned mission stages
        if !my_stages.is_empty() {
            let mut st_box = div().flex().flex_col().gap(px(S2)).child(text(META, INK_3).child("ASSIGNED STAGES"));
            for (m_title, st) in my_stages {
                let st_tone = stage_tone(st.status);
                st_box = st_box.child(
                    card()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(text(ROW, INK).child(st.title.clone()))
                                .child(text(META, st_tone).child(st.status.label())),
                        )
                        .child(text(META, INK_3).child(format!("Mission: {m_title}")))
                        .children(st.output_artifact.as_ref().map(|a| text(META, REVIEW).child(format!("Deliverable: {a}")))),
                );
            }
            scroll = scroll.child(st_box);
        }

        // Messages & handoffs
        if !msgs.is_empty() {
            let mut m_box = div().flex().flex_col().gap(px(S2)).child(text(META, INK_3).child("MESSAGES & HANDOFFS"));
            for (from, body) in msgs.into_iter().rev().take(10) {
                m_box = m_box.child(card().child(text(META, HONEY).child(from)).child(text(BODY, INK_2).child(body)));
            }
            scroll = scroll.child(m_box);
        }

        // Clean parsed activity (no raw terminal box chrome)
        scroll = scroll.child(
            card()
                .gap(px(S1))
                .child(text(META, INK_3).child("CURRENT ACTIVITY"))
                .child(text(BODY, INK_2).child(if clean_lines.is_empty() {
                    format!("{} is standing by. Send an instruction below or coordinate via the CEO.", p.name)
                } else {
                    clean_lines.join("\n")
                })),
        );

        scroll.into_any_element()
    }

    /// Clean Quick Solo Room inside Center Stage (no raw terminal takeover).
    fn co_solo_room(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let seat = &self.fleet.seats[index];
        let status = seat.status(cx);
        let state = super::model::office_state(Some(&status));
        let tone = dot_color(state);
        let title = seat.spec.title.clone().unwrap_or_else(|| seat.spec.name.clone());
        let ai = ai_label(&seat.spec.cli);
        let target_key = format!("solo:{}", seat.spec.id);
        let msgs: Vec<String> = self.company.owner_log.iter().filter(|n| n.target == target_key).map(|n| n.text.clone()).collect();
        let clean_lines: Vec<String> = seat
            .terminal
            .as_ref()
            .map(|t| clean_agent_output(&t.read(cx).screen_text(), 18))
            .unwrap_or_default();

        let mut scroll = div()
            .id("co-solo-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(S4))
            .flex()
            .flex_col()
            .gap(px(S3));

        scroll = scroll.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S2))
                        .child(self.mark(&seat.spec.cli, 34.0, 10.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(text(TITLE, INK).truncate().child(title))
                                .child(text(META, INK_3).child(format!("Quick Solo · {ai} · {}", state_word(state)))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S1))
                        .child(button("co-solo-changes", "Changes", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                            this.open_changes(index, window, cx);
                        })))
                        .child(button("co-solo-new", "+ New Solo", Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                            this.company.center = CenterView::Ceo;
                            this.company.solo_mode = true;
                            cx.notify();
                        })))
                        .child(
                            button("co-solo-debug", "Debug Console", Btn::Secondary, true, false)
                                .tooltip(tip("Optional: open underlying CLI process console"))
                                .on_click(cx.listener(move |this, _, window, cx| this.co_open_console(index, window, cx))),
                        ),
                ),
        );

        for msg in msgs {
            scroll = scroll.child(card().bg(c(HONEY).opacity(0.07)).child(text(META, HONEY).child("You")).child(text(BODY, INK).child(msg)));
        }

        scroll = scroll.child(
            card()
                .gap(px(S1))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().size(px(7.0)).rounded_full().bg(c(tone)))
                        .child(text(META, INK_3).child(format!("{} OUTPUT", ai.to_uppercase()))),
                )
                .child(text(BODY, INK_2).child(if clean_lines.is_empty() {
                    "Agent is starting up...".to_string()
                } else {
                    clean_lines.join("\n")
                })),
        );

        scroll.into_any_element()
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
        let feed_btn = button("co-tab-feed", "Team Feed", if tab == MissionTab::Feed { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
            this.company.mission_tab = MissionTab::Feed;
            cx.notify();
        }));
        let deliv_btn = button("co-tab-deliv", "Deliverables", if tab == MissionTab::Deliverables { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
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
        div()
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
                d.cursor_pointer().hover(|h| h.bg(c(OVER))).on_click(cx.listener(move |this, _, _, cx| {
                    this.company.center = CenterView::Agent(pid.clone());
                    this.company.solo_mode = false;
                    cx.notify();
                }))
            })
            .child(div().size(px(8.0)).rounded_full().bg(c(tone)))
            .child(text(ROW, INK).child(st.title.clone()))
            .child(text(META, INK_3).child(format!("{who} · {}", st.status.label())))
            .into_any_element()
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
                let mut item = card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S2))
                            .child(text(ROW, INK).child(e.from_name.clone()))
                            .child(text(META, badge.0).child(badge.1))
                            .children(e.stage.as_ref().map(|s| text(META, INK_3).child(format!("#{s}")))),
                    )
                    .child(text(BODY, INK_2).child(e.text.clone()));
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

    /// Unified Composer at the foot of Center Stage: always exposes AI Engine selection
    /// for both Team (CEO / Specialist) and Quick Solo (1 Agent) modes.
    fn co_unified_composer(&self, m: &OfficeModel, compact: bool, cx: &mut Context<Self>) -> Option<Div> {
        let ask = self.company.ask.as_ref()?;
        let solo = self.company.solo_mode;
        let active_agent = match &self.company.center {
            CenterView::Agent(pid) if !solo => m.person(pid),
            _ => None,
        };
        let active_cli = if solo {
            self.co_preferred_cli()
        } else if let Some(p) = active_agent {
            p.cli.clone()
        } else {
            m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli())
        };

        let ai_strip = if solo {
            self.co_ai_strip(
                "co-cmp-solo-ai",
                &active_cli,
                |this, id, cx| {
                    this.company.solo_cli = id.to_string();
                    this.prefs.default_cli = id.to_string();
                    this.prefs.save();
                    cx.notify();
                },
                cx,
            )
        } else if let Some(p) = active_agent {
            let pid = p.id.clone();
            self.co_ai_strip(
                "co-cmp-ag-ai",
                &active_cli,
                move |this, id, cx| this.co_set_person_cli(&pid, id, cx),
                cx,
            )
        } else {
            self.co_ai_strip(
                "co-cmp-ceo-ai",
                &active_cli,
                |this, id, cx| this.co_set_person_cli(FOUNDER_ID, id, cx),
                cx,
            )
        };

        let mode_bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S1))
                    .child(button("co-mode-ceo", "Message CEO (Team)", if !solo && active_agent.is_none() { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.solo_mode = false;
                        if matches!(this.company.center, CenterView::Agent(_) | CenterView::Solo(_)) {
                            this.company.center = CenterView::Ceo;
                        }
                        cx.notify();
                    })))
                    .when_some(active_agent, |row, p| {
                        row.child(button("co-mode-direct", format!("Direct: {}", p.name), Btn::Primary, true, false))
                    })
                    .child(button("co-mode-solo", "1 Agent (Quick Solo)", if solo { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                        this.company.solo_mode = true;
                        cx.notify();
                    }))),
            )
            .child(ai_strip);

        let typed = ask.read(cx).value().trim().to_string();
        let send_label: String = if solo {
            if matches!(self.company.center, CenterView::Solo(_)) {
                "Send to Solo Agent".into()
            } else {
                SEND_SOLO.into()
            }
        } else if let Some(p) = active_agent {
            format!("Send to {}", p.name)
        } else {
            SEND.into()
        };
        let primary = !typed.is_empty() && (solo || active_agent.is_some() || m.needs.is_empty());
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

#[cfg(test)]
mod tests {
    use super::clean_agent_output;

    #[test]
    fn clean_agent_output_strips_terminal_chrome_and_keeps_messages() {
        let raw = "────────────────────────\n│ Working on design spec │\n╰──────────────────────╯\n> \n? for shortcuts\nDrafted docs/ui-spec.md\n";
        let out = clean_agent_output(raw, 10);
        assert_eq!(out, vec!["Working on design spec", "Drafted docs/ui-spec.md"]);
    }
}
