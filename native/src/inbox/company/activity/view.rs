//! Sleek Claude Code-style live agent analysis blocks rendered inline in the chat stream.

use gpui_kit::*;

use crate::company::activity::{LiveAgentActivity, format_elapsed};
use crate::company::types::Rank;
use crate::fleet::now_ms;

use super::super::chat_view::co_typing_dots;
use super::super::look::*;
use super::super::model::{OfficePerson, OfficeState};
use super::super::state::RightPanel;
use super::super::*;
use super::accordion::{phase_tone, render_activity_body};

/// Renders the Claude Code-style live analysis card inside the chat stream for one working agent.
pub(in crate::inbox::company) fn render_live_activity_card(
    this: &Inbox,
    person: &OfficePerson,
    cx: &mut Context<Inbox>,
) -> Option<Div> {
    if person.state != OfficeState::Working {
        return None;
    }
    let is_ceo = person.rank == Rank::Founder;
    let label = if is_ceo { "CEO".to_string() } else { person.name.clone() };
    let screen = this
        .fleet
        .seats
        .iter()
        .find(|s| s.spec.person.as_deref() == Some(person.id.as_str()))
        .and_then(|s| s.terminal.as_ref())
        .map(|t| t.read(cx).screen_text())
        .unwrap_or_default();
    let live: LiveAgentActivity = this
        .company
        .activity_tracker
        .borrow_mut()
        .observe_working(&person.id, &screen, &person.cli, now_ms());

    let pid_trace = person.id.clone();
    let phase_c = phase_tone(live.phase);
    let elapsed = format_elapsed(live.elapsed_secs);
    let phase_timer = format!("{} · {}", live.phase.label(), elapsed);
    let card_key = format!("live-{}", person.id);
    let expanded_steps = this.company.expanded_traces.contains(&format!("st:{card_key}"));
    let hide_thinking = this.company.expanded_traces.contains(&format!("th:{card_key}"));

    let header = div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(co_typing_dots(SharedString::from(format!("co-dots-live-{}", person.id)), phase_c, 5.0))
                .child(text(META, ink()).font_weight(FontWeight::SEMIBOLD).flex_none().child(label.clone()))
                .child(text(META, phase_c).font_weight(FontWeight::MEDIUM).min_w_0().truncate().child(phase_timer)),
        )
        .child(
            div()
                .id(SharedString::from(format!("co-live-tr-{}", person.id)))
                .flex_none()
                .cursor_pointer()
                .px(px(6.0))
                .py(px(1.0))
                .rounded_full()
                .bg(white_at(0.06))
                .hover(|h| h.bg(white_at(0.12)))
                .tooltip(tip(format!("Inspect live terminal trace for {label}")))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.company.right_open = true;
                    this.company.right_panel = RightPanel::Trace { person_id: pid_trace.clone() };
                    cx.notify();
                }))
                .child(text(META, ink3()).child("Trace")),
        );

    let mut card = div()
        .flex_1()
        .max_w(px(640.0))
        .min_w_0()
        .overflow_hidden()
        .px(px(13.0))
        .py(px(9.0))
        .rounded_tl(px(R_BUBBLE))
        .rounded_tr(px(R_BUBBLE))
        .rounded_br(px(R_BUBBLE))
        .rounded_bl(px(5.0))
        .bg(c(agent_bubble()))
        .shadow(vec![ring(c(phase_c).opacity(0.24))])
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(header);

    if live.thinking_preview.is_some() || !live.steps.is_empty() {
        card = card.child(render_activity_body(&card_key, live.thinking_preview.as_deref(), &live.steps, expanded_steps, hide_thinking, cx));
    }

    Some(
        div()
            .w_full()
            .min_w_0()
            .pt(px(10.0))
            .flex()
            .items_end()
            .gap(px(8.0))
            .pr(px(48.0))
            .child(this.co_avatar(&label, &person.shirt, &person.cli, is_ceo, 30.0))
            .child(card),
    )
}

/// Renders the Claude Code-style live activity card for a Quick Solo working agent.
pub(in crate::inbox::company) fn render_live_solo_card(
    this: &Inbox,
    index: usize,
    seat_id: &str,
    cli: &str,
    ai_name: &str,
    screen: &str,
    cx: &mut Context<Inbox>,
) -> Div {
    let key = format!("solo:{seat_id}");
    let live = this.company.activity_tracker.borrow_mut().observe_working(&key, screen, cli, now_ms());
    let phase_c = phase_tone(live.phase);
    let phase_timer = format!("{} · {}", live.phase.label(), format_elapsed(live.elapsed_secs));
    let expanded_steps = this.company.expanded_traces.contains(&format!("st:{key}"));
    let hide_thinking = this.company.expanded_traces.contains(&format!("th:{key}"));

    let mut card = div()
        .flex_1()
        .max_w(px(600.0))
        .min_w_0()
        .overflow_hidden()
        .px(px(13.0))
        .py(px(9.0))
        .rounded_tl(px(R_BUBBLE))
        .rounded_tr(px(R_BUBBLE))
        .rounded_br(px(R_BUBBLE))
        .rounded_bl(px(5.0))
        .bg(c(agent_bubble()))
        .shadow(vec![ring(c(phase_c).opacity(0.24))])
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(co_typing_dots(SharedString::from(format!("co-dots-solo-{index}")), phase_c, 5.0))
                .child(text(META, ink()).font_weight(FontWeight::SEMIBOLD).flex_none().child(ai_name.to_string()))
                .child(text(META, phase_c).font_weight(FontWeight::MEDIUM).min_w_0().truncate().child(phase_timer)),
        );

    if live.thinking_preview.is_some() || !live.steps.is_empty() {
        card = card.child(render_activity_body(&key, live.thinking_preview.as_deref(), &live.steps, expanded_steps, hide_thinking, cx));
    }

    div().w_full().min_w_0().flex().items_end().gap(px(8.0)).pr(px(48.0)).child(this.mark(cli, 28.0, 7.0)).child(card)
}
