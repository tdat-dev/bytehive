//! Shared activity UI primitives: active-work badge, step rows, expandable step list,
//! and the persisted `MessageActivity` collapsible accordion inside completed bubbles.

use gpui_kit::*;

use crate::company::activity::{ActivityPhase, ActivityStep, MessageActivity, StepKind, StepStatus};

use super::super::look::*;
use super::super::*;

const DEFAULT_VISIBLE_STEPS: usize = 4;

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

fn clip_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Compact green active-work pill displayed next to working agent names in headers & cards.
pub(in crate::inbox::company) fn render_working_badge(doing: Option<&str>) -> Div {
    let label = match doing.map(str::trim).filter(|s| !s.is_empty()) {
        Some(task) => format!("Working · {}", clip_label(task, 26)),
        None => "Working".to_string(),
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(7.0))
        .py(px(1.0))
        .rounded_full()
        .bg(c(work()).opacity(0.16))
        .child(div().size(px(5.0)).rounded_full().bg(c(work())))
        .child(text(META, work()).font_weight(FontWeight::MEDIUM).child(label))
}

pub(super) fn render_step_row(step: &ActivityStep) -> Div {
    let tone = step_tone(step.kind, step.status);
    let (glyph, glyph_tone) = match step.status {
        StepStatus::Running => ("●", honey()),
        StepStatus::Done => ("✓", work()),
        StepStatus::Failed => ("×", danger()),
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .min_w_0()
        .child(div().flex_none().text_size(px(11.0)).line_height(px(16.0)).text_color(c(glyph_tone)).child(glyph))
        .child(
            div()
                .flex_none()
                .px(px(5.0))
                .py(px(0.5))
                .rounded(px(4.0))
                .bg(c(tone).opacity(0.16))
                .font_family("Geist Mono")
                .text_size(px(10.0))
                .line_height(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(tone))
                .child(step.kind.badge()),
        )
        .child(text(META, ink2()).truncate().min_w_0().flex_1().child(step.label.clone()))
}

pub(super) fn render_activity_body(
    id_key: &str,
    thinking: Option<&str>,
    steps: &[ActivityStep],
    expanded_steps: bool,
    hide_thinking: bool,
    cx: &mut Context<Inbox>,
) -> Div {
    let mut body = div().flex().flex_col().gap(px(5.0)).min_w_0();

    if let Some(thought) = thinking.filter(|s| !s.trim().is_empty()) {
        let th_key = format!("th:{id_key}");
        let mut box_el = div()
            .pl(px(8.0))
            .py(px(3.0))
            .border_l_2()
            .border_color(c(honey()).opacity(0.55))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .min_w_0()
            .child(
                div()
                    .id(SharedString::from(format!("co-th-tog-{id_key}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.company.expanded_traces.remove(&th_key) {
                            this.company.expanded_traces.insert(th_key.clone());
                        }
                        cx.notify();
                    }))
                    .child(text(META, honey()).font_weight(FontWeight::MEDIUM).child(if hide_thinking { "Thinking ▸" } else { "Thinking ▾" })),
            );
        if !hide_thinking {
            box_el = box_el.child(text(META, ink2()).min_w_0().child(thought.to_string()));
        }
        body = body.child(box_el);
    }

    if !steps.is_empty() {
        let total = steps.len();
        let skip = if expanded_steps || total <= DEFAULT_VISIBLE_STEPS { 0 } else { total - DEFAULT_VISIBLE_STEPS };
        let mut list = div().flex().flex_col().gap(px(3.0)).min_w_0();
        for step in steps.iter().skip(skip) {
            list = list.child(render_step_row(step));
        }
        if total > DEFAULT_VISIBLE_STEPS {
            let st_key = format!("st:{id_key}");
            let label = if expanded_steps { "Show fewer ▴".to_string() } else { format!("Show all {total} steps ▾") };
            list = list.child(
                div()
                    .id(SharedString::from(format!("co-st-tog-{id_key}")))
                    .cursor_pointer()
                    .pt(px(2.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.company.expanded_traces.remove(&st_key) {
                            this.company.expanded_traces.insert(st_key.clone());
                        }
                        cx.notify();
                    }))
                    .child(text(META, review()).child(label)),
            );
        }
        body = body.child(list);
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
    let arrow = if expanded { "▾" } else { "▸" };

    let mut wrap = div()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .min_w_0()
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
                .child(text(META, ink3()).child(arrow)),
        );

    if expanded {
        let mut details = div()
            .p(px(8.0))
            .rounded(px(10.0))
            .bg(white_at(0.04))
            .shadow(vec![ring(line())])
            .flex()
            .flex_col()
            .gap(px(5.0))
            .min_w_0();
        if let Some(thought) = act.thinking_summary.as_deref().filter(|s| !s.trim().is_empty()) {
            details = details.child(
                div()
                    .pl(px(8.0))
                    .border_l_2()
                    .border_color(c(honey()).opacity(0.55))
                    .child(text(META, ink2()).min_w_0().child(thought.to_string())),
            );
        }
        for step in &act.steps {
            details = details.child(render_step_row(step));
        }
        wrap = wrap.child(details);
    }
    wrap
}
