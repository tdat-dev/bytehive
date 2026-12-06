//! Per-CLI AI Engine, Model, Custom Model ID, and Reasoning/Effort selector UI.
//! Extracted from `workspace.rs` so header/composer/studio pickers stay modular and DRY.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;

use crate::company::models::CliModelCatalog;
use crate::presets::PRESETS;

use super::look::*;
use super::*;

#[derive(Default)]
pub(in crate::inbox) struct ModelPickerUi {
    pub custom_input: Option<Entity<InputState>>,
}

#[derive(Clone)]
pub(super) enum PickerTarget {
    Person { id: String, show_apply_all: bool },
    Solo,
    Hire,
}

fn choice_chip(id: String, label: impl Into<SharedString>, active: bool, accent: u32) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .cursor_pointer()
        .flex().items_center().h(px(25.0)).px(px(9.0)).rounded_full().text_size(px(11.5))
        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .when(active, |d| d.bg(c(accent).opacity(0.22)).text_color(c(ink())).shadow(vec![ring(c(accent).opacity(0.55))]))
        .when(!active, |d| d.bg(white_at(0.05)).text_color(c(ink2())).hover(|h| h.bg(white_at(0.10)).text_color(c(ink()))))
        .child(label.into())
}

impl Inbox {
    /// Available AI presets ordered with installed CLIs first.
    fn co_ai_choices(&self, extra_active: Option<&str>) -> Vec<(&'static str, &'static str, &'static str, bool)> {
        let installed = self.company.installed_clis.as_deref().unwrap_or(&[]);
        let mut out: Vec<_> = PRESETS
            .iter()
            .filter_map(|p| {
                let ok = installed.contains(&p.id);
                let active = extra_active.is_some_and(|a| p.id.eq_ignore_ascii_case(a) || p.program.eq_ignore_ascii_case(a));
                (ok || active).then_some((p.id, p.label, p.program, ok))
            })
            .collect();
        if out.is_empty() {
            out = PRESETS.iter().take(5).map(|p| (p.id, p.label, p.program, false)).collect();
        }
        out
    }

    fn co_toggle_ai_picker(&mut self, picker_key: &str, seed_model: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.company.room_menu = false;
        self.company.composer_popup = None;
        if self.company.ai_picker.as_deref() == Some(picker_key) {
            self.company.ai_picker = None;
            cx.notify();
            return;
        }
        let seed = seed_model.unwrap_or("").to_string();
        if let Some(inp) = self.company.model_picker.custom_input.clone() {
            inp.update(cx, |i, cx| i.set_value(seed, window, cx));
        } else {
            let inp = cx.new(|cx| InputState::new(window, cx).placeholder("Custom model ID (e.g. gpt-5.4)").default_value(seed));
            self.company.model_picker.custom_input = Some(inp);
        }
        self.company.ai_picker = Some(picker_key.to_string());
        cx.notify();
    }

    fn co_picker_apply_cli(&mut self, target: &PickerTarget, cli_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let next_model = match target {
            PickerTarget::Person { id, .. } => {
                self.co_set_person_cli(id, cli_id, cx);
                self.co_active_engine()
                    .and_then(|e| e.view().company)
                    .and_then(|c| c.people.into_iter().find(|p| p.id == *id))
                    .and_then(|p| CliModelCatalog::normalize_opt(p.model.as_deref()))
            }
            PickerTarget::Solo => {
                let (m, e) = CliModelCatalog::sanitize_for_cli(cli_id, self.company.solo_model.as_deref(), self.company.solo_effort.as_deref());
                self.company.solo_cli = cli_id.to_string();
                self.company.solo_model = m.clone();
                self.company.solo_effort = e;
                self.prefs.default_cli = cli_id.to_string();
                self.prefs.save();
                m
            }
            PickerTarget::Hire => {
                let (m, e) = CliModelCatalog::sanitize_for_cli(cli_id, self.company.hire_model.as_deref(), self.company.hire_effort.as_deref());
                self.company.hire_cli = cli_id.to_string();
                self.company.hire_model = m.clone();
                self.company.hire_effort = e;
                m
            }
        };
        if let Some(inp) = self.company.model_picker.custom_input.clone() {
            inp.update(cx, |i, cx| i.set_value(next_model.unwrap_or_default(), window, cx));
        }
        cx.notify();
    }

    fn co_picker_apply_model_effort(
        &mut self,
        target: &PickerTarget,
        cli_id: &str,
        model: Option<String>,
        effort: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (clean_m, clean_e) = CliModelCatalog::sanitize_for_cli(cli_id, model.as_deref(), effort.as_deref());
        match target {
            PickerTarget::Person { id, .. } => self.co_set_person_model_effort(id, clean_m.as_deref(), clean_e.as_deref(), cx),
            PickerTarget::Solo => {
                self.company.solo_model = clean_m.clone();
                self.company.solo_effort = clean_e.clone();
            }
            PickerTarget::Hire => {
                self.company.hire_model = clean_m.clone();
                self.company.hire_effort = clean_e.clone();
            }
        }
        if let Some(inp) = self.company.model_picker.custom_input.clone() {
            inp.update(cx, |i, cx| i.set_value(clean_m.unwrap_or_default(), window, cx));
        }
        cx.notify();
    }

    /// Compact AI badge pill (`[icon] Antigravity · Gemini 4 Neon · High v`) that toggles the popover.
    pub(super) fn co_ai_pill(
        &self,
        id: &'static str,
        picker_key: &'static str,
        active_cli: &str,
        active_model: Option<&str>,
        active_effort: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.company.ai_picker.as_deref() == Some(picker_key);
        let prog = crate::presets::preset(active_cli).map(|p| p.program).unwrap_or(active_cli);
        let badge = CliModelCatalog::format_engine_badge(active_cli, active_model, active_effort);
        let seed_model = active_model.map(str::to_string);
        div()
            .id(id).cursor_pointer().flex().items_center().gap(px(6.0))
            .h(px(28.0)).pl(px(6.0)).pr(px(10.0)).max_w(px(290.0)).rounded_full()
            .bg(if open { c(honey()).opacity(0.2) } else { white_at(0.07) })
            .shadow(vec![ring(if open { c(honey()).opacity(0.55) } else { line() })])
            .hover(|h| h.bg(white_at(0.13)))
            .on_click(cx.listener(move |this, _, window, cx| this.co_toggle_ai_picker(picker_key, seed_model.as_deref(), window, cx)))
            .child(self.mark(prog, 15.0, 4.0))
            .child(div().min_w_0().overflow_hidden().child(text(META, ink()).truncate().child(badge)))
            .child(text(META, ink3()).child("v"))
    }

    /// 3-section inline popover: CLI Engine -> Model (+ Custom Model ID) -> Effort/Reasoning.
    pub(super) fn co_ai_popover(
        &self,
        id_prefix: &'static str,
        active_cli: &str,
        active_model: Option<&str>,
        active_effort: Option<&str>,
        target: PickerTarget,
        cx: &mut Context<Self>,
    ) -> Div {
        let active_id = crate::presets::preset(active_cli).map(|p| p.id).unwrap_or(active_cli);
        let (eff_model, eff_effort) = CliModelCatalog::sanitize_for_cli(active_id, active_model, active_effort);

        let cli_row = div().flex().flex_wrap().gap(px(6.0)).children(self.co_ai_choices(Some(active_cli)).into_iter().map(|(id, label, prog, ok)| {
            let on = id.eq_ignore_ascii_case(active_id);
            let t = target.clone();
            div()
                .id(SharedString::from(format!("{id_prefix}-cli-{id}")))
                .cursor_pointer().flex().items_center().gap(px(6.0)).h(px(27.0)).pl(px(6.0)).pr(px(10.0)).rounded_full().text_size(px(12.0))
                .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .when(on, |d| d.bg(c(honey()).opacity(0.22)).text_color(c(ink())).shadow(vec![ring(c(honey()).opacity(0.6))]))
                .when(!on, |d| d.bg(white_at(0.06)).text_color(c(ink2())).hover(|h| h.bg(white_at(0.11)).text_color(c(ink()))))
                .when(!ok && !on, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, window, cx| this.co_picker_apply_cli(&t, id, window, cx)))
                .child(self.mark(prog, 14.0, 4.0))
                .child(label)
        }));

        let model_row = div().flex().flex_wrap().gap(px(5.0)).children(
            CliModelCatalog::model_choices(active_id).into_iter().enumerate().map(|(idx, choice)| {
                let is_def = choice.id == "default";
                let on = if is_def { eff_model.is_none() } else { eff_model.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(&choice.id)) };
                let (t, cli_s, keep_e, next_m) = (target.clone(), active_id.to_string(), eff_effort.clone(), (!is_def).then_some(choice.id));
                choice_chip(format!("{id_prefix}-mod-{idx}"), choice.label, on, work()).on_click(cx.listener(move |this, _, window, cx| {
                    this.co_picker_apply_model_effort(&t, &cli_s, next_m.clone(), keep_e.clone(), window, cx);
                }))
            }),
        );

        let custom_row = self.company.model_picker.custom_input.as_ref().map(|inp| {
            let (inp_c, t, cli_s, keep_e) = (inp.clone(), target.clone(), active_id.to_string(), eff_effort.clone());
            div().flex().items_center().gap(px(6.0))
                .child(div().flex_1().min_w_0().px(px(8.0)).py(px(2.0)).rounded(px(R_CONTROL)).bg(c(ground())).shadow(vec![ring(line())])
                    .child(Input::new(inp).appearance(false).with_size(px(12.0 / 0.875))))
                .child(button(SharedString::from(format!("{id_prefix}-custom-apply")), "Apply", Btn::Secondary, true, false).on_click(cx.listener(
                    move |this, _, window, cx| {
                        let val = inp_c.read(cx).value().trim().to_string();
                        this.co_picker_apply_model_effort(&t, &cli_s, (!val.is_empty()).then_some(val), keep_e.clone(), window, cx);
                    },
                )))
        });

        let efforts = CliModelCatalog::effort_choices(active_id);
        let effort_section = (!efforts.is_empty()).then(|| {
            let (t_d, c_d, m_d) = (target.clone(), active_id.to_string(), eff_model.clone());
            let row = div().flex().flex_wrap().gap(px(5.0))
                .child(choice_chip(format!("{id_prefix}-eff-default"), "Default", eff_effort.is_none(), honey()).on_click(cx.listener(
                    move |this, _, window, cx| this.co_picker_apply_model_effort(&t_d, &c_d, m_d.clone(), None, window, cx),
                )))
                .children(efforts.iter().map(|choice| {
                    let on = eff_effort.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(choice.id));
                    let (t, cli_s, keep_m, eid) = (target.clone(), active_id.to_string(), eff_model.clone(), choice.id.to_string());
                    choice_chip(format!("{id_prefix}-eff-{}", choice.id), choice.label, on, honey()).on_click(cx.listener(
                        move |this, _, window, cx| this.co_picker_apply_model_effort(&t, &cli_s, keep_m.clone(), Some(eid.clone()), window, cx),
                    ))
                }));
            div().flex().flex_col().gap(px(4.0)).child(text(META, ink3()).child("Reasoning Effort")).child(row)
        });

        let mut box_div = card().p(px(S2)).bg(c(raised())).shadow(vec![ring(c(honey()).opacity(0.35)), lift()]).gap(px(S2))
            .child(div().flex().items_center().justify_between()
                .child(text(META, ink3()).child("AI Engine"))
                .child(div().id(SharedString::from(format!("{id_prefix}-close"))).cursor_pointer().px(px(6.0)).rounded(px(6.0)).hover(|h| h.bg(white_at(0.08)))
                    .on_click(cx.listener(|this, _, _, cx| { this.company.ai_picker = None; cx.notify(); }))
                    .child(text(META, ink3()).child("x"))))
            .child(cli_row)
            .child(div().flex().flex_col().gap(px(4.0)).pt(px(4.0)).border_t_1().border_color(line())
                .child(text(META, ink3()).child("Model")).child(model_row).children(custom_row))
            .children(effort_section);

        if let PickerTarget::Person { show_apply_all: true, .. } = target {
            let (apply_cli, apply_m, apply_e) = (active_id.to_string(), eff_model.clone(), eff_effort.clone());
            let badge = CliModelCatalog::format_engine_badge(&apply_cli, apply_m.as_deref(), apply_e.as_deref());
            box_div = box_div.child(div().flex().items_center().justify_between().pt(px(4.0)).border_t_1().border_color(line())
                .child(text(META, ink3()).child("Apply engine, model & effort to whole team?"))
                .child(button("co-pop-apply-all", format!("Apply {badge} to all"), Btn::Secondary, true, false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.co_set_team_ai_config(&apply_cli, apply_m.as_deref(), apply_e.as_deref(), cx);
                        this.company.ai_picker = None;
                    },
                ))));
        }
        box_div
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
                choice_chip(format!("co-st-mod-{idx}"), choice.label, on, work()).on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(st) = &mut this.company.studio { st.model = next_m.clone(); }
                    inp.update(cx, |i, cx| i.set_value(next_m.clone().unwrap_or_default(), window, cx));
                    cx.notify();
                }))
            }),
        );
        let efforts = CliModelCatalog::effort_choices(cli_now);
        let effort_block = (!efforts.is_empty()).then(|| {
            let chips = div().flex().flex_wrap().gap(px(5.0))
                .child(choice_chip("co-st-eff-default".into(), "Default", eff_effort.is_none(), honey()).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(st) = &mut this.company.studio { st.effort = None; }
                    cx.notify();
                })))
                .children(efforts.iter().map(|choice| {
                    let on = eff_effort.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(choice.id));
                    let eid = choice.id.to_string();
                    choice_chip(format!("co-st-eff-{}", choice.id), choice.label, on, honey()).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(st) = &mut this.company.studio { st.effort = Some(eid.clone()); }
                        cx.notify();
                    }))
                }));
            div().flex().flex_col().gap(px(S1)).child(text(META, ink3()).child("Default Reasoning Effort")).child(chips)
        });

        div().flex().flex_col().gap(px(S2))
            .child(div().flex().flex_col().gap(px(S1))
                .child(text(META, ink3()).child("Default Model (or custom model ID)"))
                .child(model_chips)
                .child(field().px(px(S2)).child(Input::new(custom_input).appearance(false).with_size(px(13.0 / 0.875)))))
            .children(effort_block)
    }
}
