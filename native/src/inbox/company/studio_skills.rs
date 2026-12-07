//! Team Studio Harness Readiness badge, Handoff Template editor, and Role Skills (`SKILL.md`) editor.
//! Kept decoupled from `studio.rs` so both modules stay cohesive and under LOC limits.

use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::*;

use crate::company::models::CliModelCatalog;
use crate::company::role_factory::{MIN_PROMPT_CHARS, RolePackValidator, RoleSkillDraft};
use crate::company::types::RoleDef;

use super::look::*;
use super::*;

pub(in crate::inbox) struct StudioSkillsState {
    pub handoff_input: Entity<TextareaState>,
    pub skills: Vec<RoleSkillDraft>,
    pub selected_skill: Option<usize>,
    pub adding_skill: bool,
    pub new_skill_name: Entity<InputState>,
    pub skill_content_input: Entity<TextareaState>,
    pub skill_error: Option<String>,
}

impl Inbox {
    pub(super) fn studio_skills_init(
        role: Option<&RoleDef>,
        skills: Vec<RoleSkillDraft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> StudioSkillsState {
        let handoff = role.and_then(|r| r.handoff_template.clone()).unwrap_or_default();
        let selected_skill = (!skills.is_empty()).then_some(0);
        let first_body = skills.first().map(|s| s.content.clone()).unwrap_or_default();
        StudioSkillsState {
            handoff_input: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(3, 7)
                    .placeholder("## Summary\n- Deliverables & key decisions\n## Verification\n- Checks run")
                    .default_value(handoff)
            }),
            skills,
            selected_skill,
            adding_skill: false,
            new_skill_name: cx.new(|cx| InputState::new(window, cx).placeholder("skill-slug (e.g. seo-audit)")),
            skill_content_input: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(5, 12)
                    .placeholder("# Skill Title\nActionable frameworks, checklists, and guardrails...")
                    .default_value(first_body)
            }),
            skill_error: None,
        }
    }

    pub(super) fn studio_skills_load(
        st: &mut StudioSkillsState,
        role: &RoleDef,
        skills: Vec<RoleSkillDraft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handoff = role.handoff_template.clone().unwrap_or_default();
        let first_body = skills.first().map(|s| s.content.clone()).unwrap_or_default();
        st.skills = skills;
        st.selected_skill = (!st.skills.is_empty()).then_some(0);
        st.adding_skill = false;
        st.skill_error = None;
        st.handoff_input.update(cx, |i, cx| i.set_value(handoff, window, cx));
        st.new_skill_name.update(cx, |i, cx| i.set_value("", window, cx));
        st.skill_content_input.update(cx, |i, cx| i.set_value(first_body, window, cx));
    }

    pub(super) fn studio_skills_reset(st: &mut StudioSkillsState, window: &mut Window, cx: &mut Context<Self>) {
        st.skills.clear();
        st.selected_skill = None;
        st.adding_skill = false;
        st.skill_error = None;
        let tpl = "## Summary\n- What changed & key decisions\n## Verification\n- Evidence & checks run\n## Next\n- Edge cases or follow-ups";
        st.handoff_input.update(cx, |i, cx| i.set_value(tpl, window, cx));
        st.new_skill_name.update(cx, |i, cx| i.set_value("", window, cx));
        st.skill_content_input.update(cx, |i, cx| i.set_value("", window, cx));
    }

    pub(super) fn studio_skills_sync_active(st: &mut StudioSkillsState, cx: &App) {
        if let Some(idx) = st.selected_skill
            && let Some(slot) = st.skills.get_mut(idx)
        {
            slot.content = st.skill_content_input.read(cx).value().to_string();
        }
    }

    pub(super) fn studio_skills_collect(st: &mut StudioSkillsState, cx: &App) -> (Option<String>, Vec<RoleSkillDraft>) {
        Self::studio_skills_sync_active(st, cx);
        let handoff_raw = st.handoff_input.read(cx).value().trim().to_string();
        let handoff = (!handoff_raw.is_empty()).then_some(handoff_raw);
        (handoff, st.skills.clone())
    }

    fn studio_select_skill(&mut self, next_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(studio) = &mut self.company.studio else { return };
        Self::studio_skills_sync_active(&mut studio.skills_ui, cx);
        if next_idx < studio.skills_ui.skills.len() {
            studio.skills_ui.selected_skill = Some(next_idx);
            let body = studio.skills_ui.skills[next_idx].content.clone();
            studio.skills_ui.skill_content_input.update(cx, |i, cx| i.set_value(body, window, cx));
        }
        cx.notify();
    }

    fn studio_add_skill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(studio) = &mut self.company.studio else { return };
        Self::studio_skills_sync_active(&mut studio.skills_ui, cx);
        let slug = studio.skills_ui.new_skill_name.read(cx).value().trim().to_ascii_lowercase();
        if !RolePackValidator::valid_skill_slug(&slug) {
            studio.skills_ui.skill_error = Some("Skill slug must be 2-40 lowercase letters, digits, or single dashes starting with a letter.".into());
            cx.notify();
            return;
        }
        if studio.skills_ui.skills.iter().any(|s| s.name == slug) {
            studio.skills_ui.skill_error = Some(format!("Skill '{slug}' already exists on this role."));
            cx.notify();
            return;
        }
        let template = format!("# {slug}\n\n## When to use\n- ...\n\n## Checklist & Guardrails\n1. ...\n");
        studio.skills_ui.skills.push(RoleSkillDraft { name: slug, content: template.clone() });
        let idx = studio.skills_ui.skills.len() - 1;
        studio.skills_ui.selected_skill = Some(idx);
        studio.skills_ui.adding_skill = false;
        studio.skills_ui.skill_error = None;
        studio.skills_ui.new_skill_name.update(cx, |i, cx| i.set_value("", window, cx));
        studio.skills_ui.skill_content_input.update(cx, |i, cx| i.set_value(template, window, cx));
        cx.notify();
    }

    fn studio_remove_selected_skill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(studio) = &mut self.company.studio else { return };
        let Some(idx) = studio.skills_ui.selected_skill else { return };
        if idx < studio.skills_ui.skills.len() {
            studio.skills_ui.skills.remove(idx);
        }
        if studio.skills_ui.skills.is_empty() {
            studio.skills_ui.selected_skill = None;
            studio.skills_ui.skill_content_input.update(cx, |i, cx| i.set_value("", window, cx));
        } else {
            let next = idx.min(studio.skills_ui.skills.len() - 1);
            studio.skills_ui.selected_skill = Some(next);
            let body = studio.skills_ui.skills[next].content.clone();
            studio.skills_ui.skill_content_input.update(cx, |i, cx| i.set_value(body, window, cx));
        }
        studio.skills_ui.skill_error = None;
        cx.notify();
    }

    /// Live Harness Readiness pill + missing pillar chips for the Role Pack currently being edited.
    pub(super) fn co_studio_quality_badge(&self, prompt: &str, handoff: Option<&str>) -> Div {
        let q = RolePackValidator::evaluate_quality(prompt, handoff);
        let badge_bg = if q.strong { c(work()).opacity(0.18) } else { c(honey()).opacity(0.18) };
        let badge_fg = if q.strong { work() } else { honey() };
        let label = if q.strong {
            format!("Strong {}/4 · {} chars", q.score, q.prompt_chars)
        } else {
            format!("Needs depth {}/4 · {} chars", q.score, q.prompt_chars)
        };
        let mut hints: Vec<String> = q.missing_pillars.iter().map(|p| format!("Missing: {p}")).collect();
        if q.prompt_chars < MIN_PROMPT_CHARS {
            hints.push(format!("Prompt < {MIN_PROMPT_CHARS} chars"));
        }
        if !q.has_handoff {
            hints.push("Add Handoff Template".into());
        }
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded_full()
                    .bg(badge_bg)
                    .child(text(META, badge_fg).font_weight(FontWeight::SEMIBOLD).child(label)),
            )
            .children(hints.into_iter().map(|h| {
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(white_at(0.05))
                    .child(text(META, ink3()).child(h))
            }))
    }

    /// Editable Handoff Template + Role Skills (`SKILL.md`) section for Team Studio.
    pub(super) fn co_studio_handoff_and_skills_section(&self, st: &StudioSkillsState, cx: &mut Context<Self>) -> Div {
        let handoff_in = st.handoff_input.clone();
        let adding = st.adding_skill;
        let new_name_in = st.new_skill_name.clone();
        let content_in = st.skill_content_input.clone();
        let selected = st.selected_skill;
        let skill_err = st.skill_error.clone();

        let skill_pills = div().flex().flex_wrap().gap(px(6.0)).children(st.skills.iter().enumerate().map(|(idx, sk)| {
            let on = selected == Some(idx);
            div()
                .id(SharedString::from(format!("co-st-sk-{idx}")))
                .cursor_pointer()
                .h(px(26.0))
                .px(px(10.0))
                .rounded_full()
                .flex()
                .items_center()
                .text_size(px(12.0))
                .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .when(on, |d| d.bg(c(work()).opacity(0.22)).text_color(c(ink())).shadow(vec![ring(c(work()).opacity(0.55))]))
                .when(!on, |d| d.bg(white_at(0.05)).text_color(c(ink2())).hover(|h| h.bg(white_at(0.10)).text_color(c(ink()))))
                .on_click(cx.listener(move |this, _, window, cx| this.studio_select_skill(idx, window, cx)))
                .child(sk.name.clone())
        }));

        let active_editor = selected.and_then(|i| st.skills.get(i)).map(|sk| {
            let slug = sk.name.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(S1))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(text(META, ink3()).child(format!("skills/{slug}/SKILL.md")))
                        .child(
                            button("co-st-rm-skill", "Remove Skill", Btn::Secondary, true, false)
                                .on_click(cx.listener(|this, _, window, cx| this.studio_remove_selected_skill(window, cx))),
                        ),
                )
                .child(field().child(Textarea::new(&content_in).appearance(false).with_size(px(13.0 / 0.875))))
        });

        div()
            .flex()
            .flex_col()
            .gap(px(S3))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S1))
                    .child(text(META, ink3()).child("Handoff Template (deliverables & verification contract)"))
                    .child(field().child(Textarea::new(&handoff_in).appearance(false).with_size(px(13.0 / 0.875)))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(text(META, ink3()).child(format!("Role Skills ({}) · SKILL.md", st.skills.len())))
                            .child(
                                button("co-st-add-skill-btn", if adding { "Cancel" } else { "+ Add Skill" }, Btn::Secondary, true, false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(s) = &mut this.company.studio {
                                            s.skills_ui.adding_skill = !s.skills_ui.adding_skill;
                                            s.skills_ui.skill_error = None;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(skill_err.map(|e| div().px(px(S2)).py(px(4.0)).rounded(px(R_CONTROL)).bg(danger_soft()).child(text(META, danger()).child(e))))
                    .when(adding, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S2))
                                .child(div().flex_1().child(field().px(px(S2)).child(Input::new(&new_name_in).appearance(false).with_size(px(13.0 / 0.875)))))
                                .child(button("co-st-confirm-skill", "Add", Btn::Primary, true, false).on_click(cx.listener(|this, _, window, cx| {
                                    this.studio_add_skill(window, cx);
                                }))),
                        )
                    })
                    .child(skill_pills)
                    .children(active_editor),
            )
    }

    /// Reusable Model + Custom Model + Effort selector rows for Team Studio Role Pack editing.
    pub(super) fn co_studio_model_effort_rows(
        &self,
        cli_now: &str,
        model_now: Option<&str>,
        effort_now: Option<&str>,
        custom_input: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (eff_model, eff_effort) = CliModelCatalog::sanitize_for_cli(cli_now, model_now, effort_now);
        let model_chips = div().flex().flex_wrap().gap(px(5.0)).children(
            CliModelCatalog::model_choices(cli_now).into_iter().enumerate().map(|(idx, choice)| {
                let is_def = choice.id == "default";
                let on = if is_def { eff_model.is_none() } else { eff_model.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(&choice.id)) };
                let (next_m, inp) = ((!is_def).then_some(choice.id), custom_input.clone());
                studio_choice_chip(format!("co-st-mod-{idx}"), choice.label, on, work()).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(st) = &mut this.company.studio { st.model = next_m.clone(); }
                    inp.update(cx, |i, cx| i.set_value(next_m.clone().unwrap_or_default(), window, cx));
                    cx.notify();
                }))
            }),
        );
        let efforts = CliModelCatalog::effort_choices(cli_now);
        let effort_block = (!efforts.is_empty()).then(|| {
            let chips = div().flex().flex_wrap().gap(px(5.0))
                .child(studio_choice_chip("co-st-eff-default".into(), "Default", eff_effort.is_none(), honey()).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(st) = &mut this.company.studio { st.effort = None; }
                    cx.notify();
                })))
                .children(efforts.iter().map(|choice| {
                    let on = eff_effort.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(choice.id));
                    let eid = choice.id.to_string();
                    studio_choice_chip(format!("co-st-eff-{}", choice.id), choice.label, on, honey()).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(st) = &mut this.company.studio { st.effort = Some(eid.clone()); }
                        cx.notify();
                    }))
                }));
            div().flex().flex_col().gap(px(S1)).child(text(META, ink3()).child("Default Reasoning Effort")).child(chips)
        });
        div().flex().flex_col().gap(px(S2))
            .child(div().flex().flex_col().gap(px(S1)).child(text(META, ink3()).child("Default Model (or custom model ID)"))
                .child(model_chips).child(field().px(px(S2)).child(Input::new(custom_input).appearance(false).with_size(px(13.0 / 0.875)))))
            .children(effort_block)
    }
}

fn studio_choice_chip(id: String, label: impl Into<SharedString>, active: bool, accent: u32) -> Stateful<Div> {
    div()
        .id(SharedString::from(id)).cursor_pointer().flex().items_center().h(px(25.0)).px(px(9.0)).rounded_full().text_size(px(11.5))
        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .when(active, |d| d.bg(c(accent).opacity(0.22)).text_color(c(ink())).shadow(vec![ring(c(accent).opacity(0.55))]))
        .when(!active, |d| d.bg(white_at(0.05)).text_color(c(ink2())).hover(|h| h.bg(white_at(0.10)).text_color(c(ink()))))
        .child(label.into())
}
