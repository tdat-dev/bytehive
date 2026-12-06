//! Team Studio: visual Role Pack editor for specialist agents.
//! Lets the owner inspect, customize, and create Role Packs (CLI, MCP servers,
//! writable path scope, SOP prompt, and domain memory) without editing JSON by hand.

use crate::company::launch::available_host_mcp_servers;
use crate::company::models::CliModelCatalog;
use crate::company::org::valid_role_id;
use crate::company::types::{Look, Rank, RoleDef};
use crate::presets::PRESETS;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};

use super::look::*;
use super::*;

pub(in crate::inbox) struct StudioState {
    pub selected_id: Option<String>,
    pub creating: bool,
    pub id_input: Entity<InputState>,
    pub title_input: Entity<InputState>,
    pub dept_input: Entity<InputState>,
    pub mcp_input: Entity<InputState>,
    pub paths_input: Entity<InputState>,
    pub prompt_input: Entity<TextareaState>,
    pub memory_input: Entity<TextareaState>,
    pub model_input: Entity<InputState>,
    pub cli: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub skills_ui: super::studio_skills::StudioSkillsState,
    pub host_mcps: Vec<String>,
    pub status: Option<String>,
    pub error: Option<String>,
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

impl Inbox {
    fn ensure_studio(&mut self, roles: &[RoleDef], window: &mut Window, cx: &mut Context<Self>) {
        if self.company.studio.is_some() {
            return;
        }
        let first = roles.first();
        let initial_skills = first
            .and_then(|r| self.co_active_engine().map(|e| e.load_role_skills(r)))
            .unwrap_or_default();
        let skills_ui = Self::studio_skills_init(first, initial_skills, window, cx);
        let st = StudioState {
            selected_id: first.map(|r| r.id.clone()),
            creating: false,
            id_input: cx.new(|cx| InputState::new(window, cx).placeholder("e.g. data-analyst").default_value(first.map(|r| r.id.clone()).unwrap_or_default())),
            title_input: cx.new(|cx| InputState::new(window, cx).placeholder("Role title").default_value(first.map(|r| r.title.clone()).unwrap_or_default())),
            dept_input: cx.new(|cx| InputState::new(window, cx).placeholder("Department").default_value(first.map(|r| r.department.clone()).unwrap_or_default())),
            mcp_input: cx.new(|cx| InputState::new(window, cx).placeholder("playwright, stitch (comma separated)").default_value(first.map(|r| r.mcp_servers.join(", ")).unwrap_or_default())),
            paths_input: cx.new(|cx| InputState::new(window, cx).placeholder("src/**, docs/**").default_value(first.map(|r| r.writable_paths.join(", ")).unwrap_or_default())),
            prompt_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(6, 14).default_value(first.map(|r| r.prompt.clone()).unwrap_or_default())),
            memory_input: cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 8).placeholder("Domain lessons learned across missions...").default_value(first.and_then(|r| r.memory.clone()).unwrap_or_default())),
            model_input: cx.new(|cx| InputState::new(window, cx).placeholder("Default (CLI) or custom model ID").default_value(first.and_then(|r| r.model.clone()).unwrap_or_default())),
            cli: first.map(|r| r.cli.clone()).unwrap_or_else(|| self.co_preferred_cli()),
            model: first.and_then(|r| r.model.clone()),
            effort: first.and_then(|r| r.effort.clone()),
            skills_ui,
            host_mcps: available_host_mcp_servers(),
            status: None,
            error: None,
        };
        self.company.studio = Some(st);
    }

    fn studio_load_role(&mut self, role: &RoleDef, window: &mut Window, cx: &mut Context<Self>) {
        let skills = self.co_active_engine().map(|e| e.load_role_skills(role)).unwrap_or_default();
        let Some(st) = &mut self.company.studio else { return };
        st.selected_id = Some(role.id.clone());
        st.creating = false;
        st.cli = role.cli.clone();
        st.model = role.model.clone();
        st.effort = role.effort.clone();
        st.status = None;
        st.error = None;
        let id = role.id.clone();
        let title = role.title.clone();
        let dept = role.department.clone();
        let mcps = role.mcp_servers.join(", ");
        let paths = role.writable_paths.join(", ");
        let prompt = role.prompt.clone();
        let mem = role.memory.clone().unwrap_or_default();
        let model_val = role.model.clone().unwrap_or_default();
        st.id_input.update(cx, |i, cx| i.set_value(id, window, cx));
        st.title_input.update(cx, |i, cx| i.set_value(title, window, cx));
        st.dept_input.update(cx, |i, cx| i.set_value(dept, window, cx));
        st.mcp_input.update(cx, |i, cx| i.set_value(mcps, window, cx));
        st.paths_input.update(cx, |i, cx| i.set_value(paths, window, cx));
        st.prompt_input.update(cx, |i, cx| i.set_value(prompt, window, cx));
        st.memory_input.update(cx, |i, cx| i.set_value(mem, window, cx));
        st.model_input.update(cx, |i, cx| i.set_value(model_val, window, cx));
        Self::studio_skills_load(&mut st.skills_ui, role, skills, window, cx);
        cx.notify();
    }

    fn studio_new_role(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_cli = self.co_preferred_cli();
        let Some(st) = &mut self.company.studio else { return };
        st.selected_id = None;
        st.creating = true;
        st.cli = default_cli;
        st.model = None;
        st.effort = None;
        st.status = None;
        st.error = None;
        st.id_input.update(cx, |i, cx| i.set_value("", window, cx));
        st.title_input.update(cx, |i, cx| i.set_value("", window, cx));
        st.dept_input.update(cx, |i, cx| i.set_value("Operations", window, cx));
        st.mcp_input.update(cx, |i, cx| i.set_value("", window, cx));
        st.paths_input.update(cx, |i, cx| i.set_value("", window, cx));
        st.prompt_input.update(cx, |i, cx| i.set_value("You are a specialist on this team.\n\nStandard operating procedure:\n1. Read mission_status and upstream artifacts.\n2. Produce verified deliverables and call stage_submit.", window, cx));
        st.memory_input.update(cx, |i, cx| i.set_value("", window, cx));
        st.model_input.update(cx, |i, cx| i.set_value("", window, cx));
        Self::studio_skills_reset(&mut st.skills_ui, window, cx);
        cx.notify();
    }

    fn studio_save(&mut self, roles: &[RoleDef], cx: &mut Context<Self>) {
        let Some(st) = &mut self.company.studio else { return };
        let id = st.id_input.read(cx).value().trim().to_lowercase();
        let title = st.title_input.read(cx).value().trim().to_string();
        let dept = st.dept_input.read(cx).value().trim().to_string();
        let mcps = split_csv(&st.mcp_input.read(cx).value());
        let paths = split_csv(&st.paths_input.read(cx).value());
        let prompt = st.prompt_input.read(cx).value().to_string();
        let mem_raw = st.memory_input.read(cx).value().trim().to_string();
        let cli = st.cli.clone();
        let model_typed = st.model_input.read(cx).value().trim().to_string();
        let raw_model = (!model_typed.is_empty()).then_some(model_typed.as_str());
        let (clean_model, clean_effort) = CliModelCatalog::sanitize_for_cli(&cli, raw_model, st.effort.as_deref());
        let (handoff_template, skill_drafts) = Self::studio_skills_collect(&mut st.skills_ui, cx);
        let skill_names: Vec<String> = skill_drafts.iter().map(|s| s.name.clone()).collect();

        if !valid_role_id(&id) {
            if let Some(st) = &mut self.company.studio {
                st.error = Some("Role id must be 2 to 31 lowercase letters, digits, or dashes.".into());
            }
            cx.notify();
            return;
        }
        if title.is_empty() || prompt.trim().is_empty() {
            if let Some(st) = &mut self.company.studio {
                st.error = Some("Title and SOP prompt cannot be empty.".into());
            }
            cx.notify();
            return;
        }
        let existing = roles.iter().find(|r| r.id == id);
        let def = RoleDef {
            id: id.clone(),
            title,
            department: if dept.is_empty() { "Team".into() } else { dept },
            rank: existing.map(|r| r.rank.clone()).unwrap_or(Rank::Staff),
            cli,
            model: clean_model,
            effort: clean_effort,
            deny_tools: existing.map(|r| r.deny_tools.clone()).unwrap_or_default(),
            look: existing.map(|r| r.look.clone()).unwrap_or(Look { shirt: "#5fd08a".into(), hair: "#2a2e3a".into(), prop: "laptop".into(), edited: None, extra: Default::default() }),
            prompt,
            skills: skill_names,
            mcp_servers: mcps,
            writable_paths: paths,
            handoff_template,
            memory: (!mem_raw.is_empty()).then_some(mem_raw),
        };
        let saved_cli = def.cli.clone();
        let res = self.co_engine(cx, |e, host| e.save_role_pack_with_skills(host, def, &skill_drafts));
        let ok = matches!(res, Some(Ok(())));
        if ok {
            let affected: Vec<String> = self
                .co_active_engine()
                .and_then(|e| e.view().company)
                .map(|c| c.people.into_iter().filter(|p| p.role == id).map(|p| p.id).collect())
                .unwrap_or_default();
            for pid in affected {
                self.co_sync_seat_cli(&pid, &saved_cli);
                self.co_sync_seat_model(&pid);
            }
        }
        if let Some(st) = &mut self.company.studio {
            match res {
                Some(Ok(())) => {
                    st.selected_id = Some(id);
                    st.creating = false;
                    st.error = None;
                    st.status = Some("Role Pack saved and synced.".into());
                }
                Some(Err(e)) => {
                    st.status = None;
                    st.error = Some(e);
                }
                None => {
                    st.error = Some("Company engine is still loading.".into());
                }
            }
        }
        cx.notify();
    }

    pub(super) fn co_studio(&mut self, roles: Vec<RoleDef>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.co_ensure_installed_clis();
        self.ensure_studio(&roles, window, cx);
        let Some(st) = &self.company.studio else {
            return div().into_any_element();
        };
        let selected_id = st.selected_id.clone();
        let creating = st.creating;
        let cli_now = st.cli.clone();
        let effort_now = st.effort.clone();
        let model_in = st.model_input.clone();
        let host_mcps = st.host_mcps.clone();
        let status = st.status.clone();
        let error = st.error.clone();
        let id_in = st.id_input.clone();
        let title_in = st.title_input.clone();
        let dept_in = st.dept_input.clone();
        let mcp_in = st.mcp_input.clone();
        let paths_in = st.paths_input.clone();
        let prompt_in = st.prompt_input.clone();
        let mem_in = st.memory_input.clone();

        let quality_badge = self.co_studio_quality_badge(
            &prompt_in.read(cx).value(),
            Some(st.skills_ui.handoff_input.read(cx).value().trim()).filter(|s| !s.is_empty()),
        );
        let skills_section = self.co_studio_handoff_and_skills_section(&st.skills_ui, cx);

        // Left: Role list
        let mut left = div()
            .id("co-studio-list")
            .flex_none()
            .w(px(260.0))
            .my(px(S3))
            .ml(px(S4))
            .p(px(S3))
            .rounded(px(R_PANEL))
            .bg(c(panel()))
            .shadow(vec![ring(line())])
            .flex()
            .flex_col()
            .gap(px(S2))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text(TITLE, ink()).child("Role Packs"))
                    .child(button("co-new-role", "+ New", Btn::Primary, true, false).on_click(cx.listener(|this, _, window, cx| this.studio_new_role(window, cx)))),
            );
        for r in &roles {
            let role_clone = r.clone();
            let active = !creating && selected_id.as_deref() == Some(r.id.as_str());
            left = left.child(
                div()
                    .id(SharedString::from(format!("co-role-{}", r.id)))
                    .px(px(S2))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .when(active, |d| d.bg(c(raised())).shadow(vec![ring(line())]))
                    .when(!active, |d| d.hover(|h| h.bg(white_at(0.05))))
                    .on_click(cx.listener(move |this, _, window, cx| this.studio_load_role(&role_clone, window, cx)))
                    .child(text(ROW, ink()).child(r.title.clone()))
                    .child(text(META, ink3()).child(format!(
                        "{} · {}",
                        r.department,
                        CliModelCatalog::format_engine_badge(&r.cli, r.model.as_deref(), r.effort.as_deref())
                    ))),
            );
        }

        // Right: Role editor form
        let mcp_chips = (!host_mcps.is_empty()).then(|| {
            let cur_mcps = split_csv(&mcp_in.read(cx).value());
            div().flex().flex_wrap().gap(px(6.0)).children(host_mcps.into_iter().take(12).map(|name| {
                let on = cur_mcps.iter().any(|m| m.eq_ignore_ascii_case(&name));
                let n = name.clone();
                let inp = mcp_in.clone();
                button(SharedString::from(format!("co-mcp-{name}")), name, if on { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(move |_, _, window, cx| {
                    let mut list = split_csv(&inp.read(cx).value());
                    if let Some(pos) = list.iter().position(|x| x.eq_ignore_ascii_case(&n)) {
                        list.remove(pos);
                    } else {
                        list.push(n.clone());
                    }
                    let next = list.join(", ");
                    inp.update(cx, |i, cx| i.set_value(next, window, cx));
                    cx.notify();
                }))
            }))
        });

        let roles_for_save = roles.clone();
        let right = div()
            .id("co-studio-form")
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
                    .child(text(PAGE, ink()).child(if creating { "Create Specialist Role" } else { "Edit Role Pack" }))
                    .child(button("co-save-role", "Save Role Pack", Btn::Primary, false, false).on_click(cx.listener(move |this, _, _, cx| this.studio_save(&roles_for_save, cx)))),
            )
            .child(quality_badge)
            .children(status.map(|s| div().px(px(S3)).py(px(S2)).rounded(px(R_CONTROL)).bg(c(work()).opacity(0.14)).child(text(BODY, work()).child(s))))
            .children(error.map(|e| div().px(px(S3)).py(px(S2)).rounded(px(R_CONTROL)).bg(danger_soft()).child(text(BODY, danger()).child(e))))
            .child(
                div()
                    .flex()
                    .gap(px(S3))
                    .child(div().flex_1().flex().flex_col().gap(px(S1)).child(text(META, ink3()).child("Role ID")).child(field().px(px(S2)).child(Input::new(&id_in).appearance(false).with_size(px(13.0 / 0.875)))))
                    .child(div().flex_1().flex().flex_col().gap(px(S1)).child(text(META, ink3()).child("Title")).child(field().px(px(S2)).child(Input::new(&title_in).appearance(false).with_size(px(13.0 / 0.875)))))
                    .child(div().flex_1().flex().flex_col().gap(px(S1)).child(text(META, ink3()).child("Department")).child(field().px(px(S2)).child(Input::new(&dept_in).appearance(false).with_size(px(13.0 / 0.875))))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S1))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(text(META, ink3()).child("AI Engine"))
                            .child(button("co-st-apply-all", "Apply to all roles", Btn::Secondary, true, false).on_click(cx.listener({
                                let apply_cli = cli_now.clone();
                                let apply_e = effort_now.clone();
                                let minp = model_in.clone();
                                move |this, _, _, cx| {
                                    let typed = minp.read(cx).value().trim().to_string();
                                    let eff_m = (!typed.is_empty()).then_some(typed.as_str());
                                    this.co_set_team_ai_config(&apply_cli, eff_m, apply_e.as_deref(), cx);
                                }
                            }))),
                    )
                    .child(div().flex().flex_wrap().gap(px(6.0)).children(PRESETS.iter().map(|p| {
                        let on = cli_now.eq_ignore_ascii_case(p.id) || cli_now.eq_ignore_ascii_case(p.program);
                        let val = p.id.to_string();
                        let minp = model_in.clone();
                        let installed = self.company.installed_clis.as_deref().is_none_or(|list| list.contains(&p.id));
                        div()
                            .id(SharedString::from(format!("co-st-cli-{}", p.id)))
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
                            .when(on, |d| d.bg(c(honey()).opacity(0.22)).text_color(c(ink())).shadow(vec![ring(c(honey()).opacity(0.6))]))
                            .when(!on, |d| d.bg(white_at(0.05)).text_color(c(ink2())).hover(|h| h.bg(white_at(0.1)).text_color(c(ink()))))
                            .when(!installed && !on, |d| d.opacity(0.45))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let cur_m = minp.read(cx).value().trim().to_string();
                                let cur_ref = (!cur_m.is_empty()).then_some(cur_m.as_str());
                                let next_m = this.company.studio.as_mut().and_then(|st| {
                                    let (cm, ce) = CliModelCatalog::sanitize_for_cli(&val, cur_ref, st.effort.as_deref());
                                    st.cli = val.clone();
                                    st.model = cm.clone();
                                    st.effort = ce;
                                    cm
                                });
                                minp.update(cx, |i, cx| i.set_value(next_m.unwrap_or_default(), window, cx));
                                cx.notify();
                            }))
                            .child(self.mark(p.program, 16.0, 4.0))
                            .child(p.label)
                    })))
                    .child(self.co_studio_model_effort_rows(
                        &cli_now,
                        Some(model_in.read(cx).value().trim()).filter(|s| !s.is_empty()),
                        effort_now.as_deref(),
                        &model_in,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S1))
                    .child(text(META, ink3()).child("Specialist MCP Servers (attached alongside bytehive)"))
                    .child(field().px(px(S2)).child(Input::new(&mcp_in).appearance(false).with_size(px(13.0 / 0.875))))
                    .children(mcp_chips),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S1))
                    .child(text(META, ink3()).child("Writable Path Scope (comma-separated globs)"))
                    .child(field().px(px(S2)).child(Input::new(&paths_in).appearance(false).with_size(px(13.0 / 0.875)))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S1))
                    .child(text(META, ink3()).child("Role SOP & Instructions (prompt.md)"))
                    .child(field().child(Textarea::new(&prompt_in).appearance(false).with_size(px(13.0 / 0.875)))),
            )
            .child(skills_section)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S1))
                    .child(text(META, ink3()).child("Role Domain Memory (memory.md)"))
                    .child(field().child(Textarea::new(&mem_in).appearance(false).with_size(px(13.0 / 0.875)))),
            );

        div().flex().flex_1().min_w_0().min_h_0().child(left).child(right).into_any_element()
    }
}
