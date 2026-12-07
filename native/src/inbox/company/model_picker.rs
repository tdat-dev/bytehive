//! Antigravity-style compact vertical AI Engine, Model, Effort & Custom Model ID picker UI.
//! Keeps composer, hire, and Team Studio selectors cohesive, snappy, and modular.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;

use crate::company::models::{CliModelCatalog, ModelChoice};
use crate::presets::PRESETS;

use super::look::*;
use super::*;

const POPOVER_W: f32 = 316.0;

#[derive(Default)]
pub(in crate::inbox) struct ModelPickerUi {
    pub custom_input: Option<Entity<InputState>>,
    pub custom_open: bool,
}

#[derive(Clone)]
pub(super) enum PickerTarget {
    Person { id: String, show_apply_all: bool },
    Solo,
    Hire,
}

fn effort_segment(id: String, label: &'static str, active: bool) -> Stateful<Div> {
    div()
        .id(SharedString::from(id)).cursor_pointer().flex_1().min_w_0().h(px(23.0)).px(px(4.0)).rounded(px(6.0))
        .flex().items_center().justify_center().whitespace_nowrap().text_size(px(11.0))
        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .when(active, |d| d.bg(white_at(0.14)).text_color(c(ink())).shadow(vec![ring(line_control())]))
        .when(!active, |d| d.text_color(c(ink3())).hover(|h| h.bg(white_at(0.07)).text_color(c(ink2()))))
        .child(label)
}

impl Inbox {
    /// Available AI presets ordered with installed CLIs first.
    fn co_ai_choices(&self, extra_active: Option<&str>) -> Vec<(&'static str, &'static str, &'static str, bool)> {
        let installed = self.company.installed_clis.as_deref().unwrap_or(&[]);
        let mut out: Vec<_> = PRESETS.iter().filter_map(|p| {
            let ok = installed.contains(&p.id);
            let active = extra_active.is_some_and(|a| p.id.eq_ignore_ascii_case(a) || p.program.eq_ignore_ascii_case(a));
            (ok || active).then_some((p.id, p.label, p.program, ok))
        }).collect();
        if out.is_empty() {
            out = PRESETS.iter().take(5).map(|p| (p.id, p.label, p.program, false)).collect();
        }
        out
    }

    pub(super) fn co_close_ai_picker(&mut self) {
        self.company.ai_picker = None;
        self.company.model_picker.custom_open = false;
    }

    fn co_toggle_ai_picker(&mut self, picker_key: &str, seed_model: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.company.room_menu = false;
        self.company.composer_popup = None;
        if self.company.ai_picker.as_deref() == Some(picker_key) {
            self.co_close_ai_picker();
            cx.notify();
            return;
        }
        self.company.model_picker.custom_open = false;
        let seed = seed_model.unwrap_or("").to_string();
        if let Some(inp) = self.company.model_picker.custom_input.clone() {
            inp.update(cx, |i, cx| i.set_value(seed, window, cx));
        } else {
            let inp = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. gpt-5.4 or provider/model").default_value(seed));
            self.company.model_picker.custom_input = Some(inp);
        }
        self.company.ai_picker = Some(picker_key.to_string());
        cx.notify();
    }

    fn co_picker_apply_cli(&mut self, target: &PickerTarget, cli_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let next_model = match target {
            PickerTarget::Person { id, .. } => {
                self.co_set_person_cli(id, cli_id, cx);
                self.co_active_engine().and_then(|e| e.view().company)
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
        close_after: bool,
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
        if close_after {
            self.co_close_ai_picker();
        }
        cx.notify();
    }

    /// Compact AI model trigger pill (`[icon] Antigravity · Gemini 4 Neon · High`).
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
            .id(id).cursor_pointer().flex().items_center().gap(px(5.0))
            .h(px(26.0)).pl(px(6.0)).pr(px(7.0)).max_w(px(270.0)).rounded_full()
            .bg(if open { white_at(0.14) } else { white_at(0.06) })
            .shadow(vec![ring(if open { line_control() } else { line() })])
            .hover(|h| h.bg(white_at(0.12)))
            .on_click(cx.listener(move |this, _, window, cx| this.co_toggle_ai_picker(picker_key, seed_model.as_deref(), window, cx)))
            .child(self.mark(prog, 14.0, 3.5))
            .child(div().min_w_0().overflow_hidden().child(text(META, if open { ink() } else { ink2() }).font_weight(FontWeight::MEDIUM).truncate().child(badge)))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 12.0, c(if open { ink2() } else { ink3() })))
    }

    /// Antigravity-style compact vertical popover: header + single-row Engine tabs ->
    /// vertical Model list -> single-row segmented Effort bar -> collapsible footer.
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
        let embedded = matches!(target, PickerTarget::Hire);

        let mut panel = div()
            .flex().flex_col().gap(px(6.0)).p(px(8.0)).rounded(px(14.0))
            .bg(c(raised())).shadow(vec![ring(line_control()), lift()])
            .occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        panel = if embedded { panel.w_full() } else { panel.w(px(POPOVER_W)).max_w_full() };

        panel
            .child(self.co_picker_header(id_prefix, cx))
            .child(self.co_picker_engine_tabs(id_prefix, active_cli, active_id, &target, cx))
            .child(self.co_picker_model_list(id_prefix, active_id, eff_model.as_deref(), eff_effort.as_deref(), &target, cx))
            .children(self.co_picker_effort_bar(id_prefix, active_id, eff_model.as_deref(), eff_effort.as_deref(), &target, cx))
            .child(self.co_picker_footer(id_prefix, active_id, eff_model.as_deref(), eff_effort.as_deref(), &target, cx))
    }

    fn co_picker_header(&self, id_prefix: &'static str, cx: &mut Context<Self>) -> Div {
        div().flex().items_center().justify_between().px(px(4.0))
            .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(c(ink3())).child("MODEL"))
            .child(div().id(SharedString::from(format!("{id_prefix}-close"))).cursor_pointer().size(px(20.0)).rounded(px(6.0))
                .flex().items_center().justify_center().hover(|h| h.bg(white_at(0.09))).tooltip(tip("Close (Esc)"))
                .on_click(cx.listener(|this, _, _, cx| { this.co_close_ai_picker(); cx.notify(); }))
                .child(icon("x", 12.0, c(ink3()))))
    }

    fn co_picker_engine_tabs(&self, id_prefix: &'static str, active_cli: &str, active_id: &str, target: &PickerTarget, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("{id_prefix}-cli-tabs")))
            .w_full().overflow_x_scroll().flex().flex_row().flex_nowrap().items_center().gap(px(2.0))
            .p(px(2.5)).rounded(px(9.0)).bg(white_at(0.05))
            .children(self.co_ai_choices(Some(active_cli)).into_iter().map(|(id, full_label, prog, ok)| {
                let on = id.eq_ignore_ascii_case(active_id);
                let t = target.clone();
                div()
                    .id(SharedString::from(format!("{id_prefix}-cli-{id}")))
                    .cursor_pointer().flex_none().whitespace_nowrap().flex().items_center().gap(px(3.5))
                    .h(px(24.0)).px(px(6.0)).rounded(px(7.0)).text_size(px(10.5))
                    .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .when(on, |d| d.bg(white_at(0.14)).text_color(c(ink())).shadow(vec![ring(line_control())]))
                    .when(!on, |d| d.text_color(c(ink2())).hover(|h| h.bg(white_at(0.07)).text_color(c(ink()))))
                    .when(!ok && !on, |d| d.opacity(0.48))
                    .tooltip(tip(full_label))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_picker_apply_cli(&t, id, window, cx)))
                    .child(self.mark(prog, 12.0, 3.0))
                    .child(CliModelCatalog::short_engine_name(id))
            }))
    }

    fn co_picker_model_list(
        &self,
        id_prefix: &'static str,
        active_id: &str,
        eff_model: Option<&str>,
        eff_effort: Option<&str>,
        target: &PickerTarget,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut choices = CliModelCatalog::model_choices(active_id);
        if let Some(cur) = eff_model
            && !choices.iter().any(|c| c.id != "default" && c.id.eq_ignore_ascii_case(cur))
        {
            let at = usize::from(choices.first().is_some_and(|c| c.id == "default"));
            choices.insert(at, ModelChoice { id: cur.to_string(), label: cur.to_string(), hint: Some("Custom".into()) });
        }
        div()
            .id(SharedString::from(format!("{id_prefix}-mod-list")))
            .max_h(px(236.0)).overflow_y_scroll().flex().flex_col().gap(px(2.0))
            .children(choices.into_iter().enumerate().map(|(idx, choice)| {
                let is_def = choice.id == "default";
                let on = if is_def { eff_model.is_none() } else { eff_model.is_some_and(|m| m.eq_ignore_ascii_case(&choice.id)) };
                let (t, cli_s, keep_e, next_m) = (target.clone(), active_id.to_string(), eff_effort.map(str::to_string), (!is_def).then_some(choice.id));
                div()
                    .id(SharedString::from(format!("{id_prefix}-mod-{idx}")))
                    .cursor_pointer().flex_none().h(px(30.0)).px(px(7.0)).rounded(px(8.0)).flex().items_center().justify_between().gap(px(8.0))
                    .when(on, |d| d.bg(white_at(0.10)))
                    .when(!on, |d| d.hover(|h| h.bg(white_at(0.07))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.co_picker_apply_model_effort(&t, &cli_s, next_m.clone(), keep_e.clone(), true, window, cx);
                    }))
                    .child(div().flex_1().min_w_0().flex().items_center().gap(px(6.0))
                        .child(div().w(px(14.0)).flex_none().flex().items_center().justify_center()
                            .when(on, |d| d.child(icon("check", 12.5, c(work())))))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(12.5))
                            .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(c(if on { ink() } else { ink2() })).child(choice.label)))
                    .when_some(choice.hint, |row, tag| {
                        row.child(div().flex_none().px(px(6.0)).py(px(1.0)).rounded(px(5.0))
                            .bg(if on { white_at(0.09) } else { white_at(0.05) }).text_size(px(10.5))
                            .font_weight(FontWeight::MEDIUM).text_color(c(if on { ink2() } else { ink3() })).child(tag))
                    })
            }))
    }

    fn co_picker_effort_bar(
        &self,
        id_prefix: &'static str,
        active_id: &str,
        eff_model: Option<&str>,
        eff_effort: Option<&str>,
        target: &PickerTarget,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let efforts = CliModelCatalog::effort_choices(active_id);
        if efforts.is_empty() { return None; }
        let (t_d, c_d, m_d) = (target.clone(), active_id.to_string(), eff_model.map(str::to_string));
        let bar = div()
            .w_full().flex().flex_row().flex_nowrap().items_center().gap(px(2.0)).p(px(2.0)).rounded(px(8.0)).bg(white_at(0.05))
            .child(effort_segment(format!("{id_prefix}-eff-default"), "Auto", eff_effort.is_none()).on_click(cx.listener(
                move |this, _, window, cx| this.co_picker_apply_model_effort(&t_d, &c_d, m_d.clone(), None, false, window, cx),
            )))
            .children(efforts.iter().map(|choice| {
                let on = eff_effort.is_some_and(|e| e.eq_ignore_ascii_case(choice.id));
                let (t, cli_s, keep_m, eid) = (target.clone(), active_id.to_string(), eff_model.map(str::to_string), choice.id.to_string());
                effort_segment(format!("{id_prefix}-eff-{}", choice.id), choice.short_label(), on).on_click(cx.listener(
                    move |this, _, window, cx| this.co_picker_apply_model_effort(&t, &cli_s, keep_m.clone(), Some(eid.clone()), false, window, cx),
                ))
            }));
        Some(div().pt(px(6.0)).border_t_1().border_color(line()).flex().flex_col().gap(px(4.0))
            .child(div().px(px(4.0)).text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(c(ink3())).child("Effort"))
            .child(bar))
    }

    fn co_picker_footer(
        &self,
        id_prefix: &'static str,
        active_id: &str,
        eff_model: Option<&str>,
        eff_effort: Option<&str>,
        target: &PickerTarget,
        cx: &mut Context<Self>,
    ) -> Div {
        let custom_open = self.company.model_picker.custom_open;
        let show_apply_all = matches!(target, PickerTarget::Person { show_apply_all: true, .. });
        let toggle_row = div().flex().items_center().justify_between().gap(px(6.0))
            .child(div().id(SharedString::from(format!("{id_prefix}-custom-toggle"))).cursor_pointer().px(px(6.0)).py(px(3.0)).rounded(px(6.0))
                .flex().items_center().gap(px(4.0))
                .text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(c(ink3()))
                .hover(|h| h.bg(white_at(0.07)).text_color(c(ink())))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.company.model_picker.custom_open = !this.company.model_picker.custom_open;
                    if this.company.model_picker.custom_open && let Some(inp) = this.company.model_picker.custom_input.clone() {
                        inp.update(cx, |i, cx| i.focus(window, cx));
                    }
                    cx.notify();
                }))
                .child(icon(if custom_open { "chevron-down" } else { "chevron-right" }, 11.5, c(ink3())))
                .child("Custom model ID"))
            .when(show_apply_all, |row| {
                let (apply_cli, apply_m, apply_e) = (active_id.to_string(), eff_model.map(str::to_string), eff_effort.map(str::to_string));
                let badge = CliModelCatalog::format_engine_badge(&apply_cli, apply_m.as_deref(), apply_e.as_deref());
                row.child(div().id("co-pop-apply-all").cursor_pointer().px(px(7.0)).py(px(3.0)).rounded(px(6.0))
                    .text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(c(review()))
                    .hover(|h| h.bg(c(review()).opacity(0.14))).tooltip(tip(format!("Apply {badge} to every team role")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.co_set_team_ai_config(&apply_cli, apply_m.as_deref(), apply_e.as_deref(), cx);
                        this.co_close_ai_picker();
                    }))
                    .child("Apply to team"))
            });
        let custom_input_row = custom_open.then(|| {
            self.company.model_picker.custom_input.as_ref().map(|inp| {
                let (inp_c, t, cli_s, keep_e) = (inp.clone(), target.clone(), active_id.to_string(), eff_effort.map(str::to_string));
                div().flex().items_center().gap(px(5.0))
                    .child(div().flex_1().min_w_0().px(px(8.0)).py(px(2.0)).rounded(px(8.0)).bg(c(ground())).shadow(vec![ring(line_control())])
                        .child(Input::new(inp).appearance(false).with_size(px(12.0 / 0.875))))
                    .child(button(SharedString::from(format!("{id_prefix}-custom-apply")), "Apply", Btn::Secondary, true, false).on_click(cx.listener(
                        move |this, _, window, cx| {
                            let val = inp_c.read(cx).value().trim().to_string();
                            this.co_picker_apply_model_effort(&t, &cli_s, (!val.is_empty()).then_some(val), keep_e.clone(), true, window, cx);
                        },
                    )))
            })
        }).flatten();
        div().pt(px(6.0)).border_t_1().border_color(line()).flex().flex_col().gap(px(6.0)).child(toggle_row).children(custom_input_row)
    }
}
