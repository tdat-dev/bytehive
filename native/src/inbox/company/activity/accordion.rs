//! Shared Claude Code-style activity UI primitives: compact monospace step tree,
//! muted italic thought excerpt, and persisted `MessageActivity` collapsible accordion.

use gpui_kit::*;

use crate::company::activity::{ActivityPhase, ActivityStep, MessageActivity, StepKind, StepStatus};

use super::super::look::*;
use super::super::*;

const DEFAULT_VISIBLE_STEPS: usize = 5;

pub(super) fn phase_tone(phase: ActivityPhase) -> u32 {
    match phase {
        ActivityPhase::Thinking => honey(),
        ActivityPhase::Reading => review(),
        ActivityPhase::Editing => work(),
        ActivityPhase::Running => honey(),
        ActivityPhase::CallingTool => review(),
        ActivityPhase::Working => work(),
    }
}

fn step_tone(kind: StepKind, status: StepStatus) -> u32 {
    if status == StepStatus::Failed {
        return danger();
    }
    match kind {
        StepKind::Read => review(),
        StepKind::Edit => work(),
        StepKind::Command => honey(),
        StepKind::McpTool => review(),
        StepKind::Checklist => ink2(),
    }
}

pub(super) fn render_step_row(step: &ActivityStep) -> Div {
    let tone = step_tone(step.kind, step.status);
    let status_el: AnyElement = match step.status {
        StepStatus::Running => div()
            .flex_none()
            .size(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .child(div().size(px(5.5)).rounded_full().bg(c(honey())))
            .into_any_element(),
        StepStatus::Done => icon("check", 11.5, c(work())).into_any_element(),
        StepStatus::Failed => icon("x", 11.5, c(danger())).into_any_element(),
    };
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(status_el)
        .child(
            div()
                .flex_none()
                .px(px(4.5))
                .py(px(0.5))
                .rounded(px(4.0))
                .bg(c(tone).opacity(0.14))
                .font_family("Geist Mono")
                .text_size(px(10.0))
                .line_height(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(tone))
                .child(step.kind.badge()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family("Geist Mono")
                .text_size(px(11.5))
                .line_height(px(16.0))
                .text_color(c(ink2()))
                .whitespace_nowrap()
                .truncate()
                .child(step.label.clone()),
        )
}

/// Claude Code-style live tree: compact steps list followed by italic muted live thought excerpt.
pub(super) fn render_activity_body(
    id_key: &str,
    thinking: Option<&str>,
    steps: &[ActivityStep],
    expanded_steps: bool,
    hide_thinking: bool,
    cx: &mut Context<Inbox>,
) -> Div {
    let mut body = div().w_full().min_w_0().flex().flex_col().gap(px(5.0));

    if !steps.is_empty() {
        let total = steps.len();
        let skip = if expanded_steps || total <= DEFAULT_VISIBLE_STEPS { 0 } else { total - DEFAULT_VISIBLE_STEPS };
        let mut list = div()
            .w_full()
            .min_w_0()
            .pl(px(8.0))
            .border_l_2()
            .border_color(line())
            .flex()
            .flex_col()
            .gap(px(3.0));
        for step in steps.iter().skip(skip) {
            list = list.child(render_step_row(step));
        }
        if total > DEFAULT_VISIBLE_STEPS {
            let st_key = format!("st:{id_key}");
            let label = if expanded_steps { "Show fewer".to_string() } else { format!("Show all {total} steps") };
            list = list.child(
                div()
                    .id(SharedString::from(format!("co-st-tog-{id_key}")))
                    .cursor_pointer()
                    .pt(px(1.0))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.company.expanded_traces.remove(&st_key) {
                            this.company.expanded_traces.insert(st_key.clone());
                        }
                        cx.notify();
                    }))
                    .child(text(META, review()).child(label))
                    .child(icon(if expanded_steps { "chevron-up" } else { "chevron-down" }, 11.5, c(review()))),
            );
        }
        body = body.child(list);
    }

    if let Some(thought) = thinking.filter(|s| !s.trim().is_empty()) {
        let th_key = format!("th:{id_key}");
        let mut thought_box = div()
            .w_full()
            .min_w_0()
            .pl(px(8.0))
            .py(px(2.0))
            .border_l_2()
            .border_color(c(honey()).opacity(0.45))
            .flex()
            .flex_col()
            .gap(px(2.0));
        if hide_thinking {
            thought_box = thought_box.child(
                div()
                    .id(SharedString::from(format!("co-th-tog-{id_key}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.expanded_traces.remove(&th_key);
                        cx.notify();
                    }))
                    .child(text(META, ink3()).child("Show thought"))
                    .child(icon("chevron-right", 11.5, c(ink3()))),
            );
        } else {
            thought_box = thought_box.child(
                div()
                    .id(SharedString::from(format!("co-th-tog-{id_key}")))
                    .w_full()
                    .min_w_0()
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .italic()
                    .text_color(c(ink3()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.expanded_traces.insert(th_key.clone());
                        cx.notify();
                    }))
                    .child(thought.to_string()),
            );
        }
        body = body.child(thought_box);
    }

    body
}

/// Renders the compact collapsible persisted activity accordion inside a completed agent/CEO/solo bubble.
pub(in crate::inbox::company) fn render_persisted_accordion(
    this: &Inbox,
    key: String,
    act: &MessageActivity,
    cx: &mut Context<Inbox>,
) -> Div {
    let expanded = this.company.expanded_traces.contains(&key);
    let summary = act.summary_label();
    let toggle_key = key.clone();

    let mut wrap = div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .id(SharedString::from(format!("co-act-{key}")))
                .cursor_pointer()
                .self_start()
                .flex()
                .items_center()
                .gap(px(5.0))
                .px(px(8.0))
                .py(px(2.5))
                .rounded_full()
                .bg(white_at(0.06))
                .hover(|h| h.bg(white_at(0.11)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.company.expanded_traces.remove(&toggle_key) {
                        this.company.expanded_traces.insert(toggle_key.clone());
                    }
                    cx.notify();
                }))
                .child(text(META, honey()).child("✦"))
                .child(text(META, ink2()).font_weight(FontWeight::MEDIUM).child(summary))
                .child(icon(if expanded { "chevron-down" } else { "chevron-right" }, 12.0, c(ink3()))),
        );

    if expanded {
        let mut details = div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .p(px(8.0))
            .rounded(px(10.0))
            .bg(white_at(0.04))
            .shadow(vec![ring(line())])
            .flex()
            .flex_col()
            .gap(px(4.0));
        for step in &act.steps {
            details = details.child(render_step_row(step));
        }
        if let Some(thought) = act.thinking_summary.as_deref().filter(|s| !s.trim().is_empty()) {
            details = details.child(
                div()
                    .w_full()
                    .min_w_0()
                    .pl(px(8.0))
                    .border_l_2()
                    .border_color(c(honey()).opacity(0.45))
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .italic()
                    .text_color(c(ink3()))
                    .child(thought.to_string()),
            );
        }
        wrap = wrap.child(details);
    }
    wrap
}
