//! Minimalist ChatGPT/Claude-style bottom toolbar for the Team Workspace composer:
//! Left controls (+ Attach, compact AI Model pill, Tools/Options popover trigger) and
//! right contextual wake preview (only on `@mention` or non-default mode) + Send (`↑`) / Stop (`■`) CTA.

use crate::company::chat::parse_mentions;
use crate::company::types::Rank;

use super::composer_view::ComposerCtx;
use super::look::*;
use super::model::{OfficeModel, OfficeState};
use super::state::{CenterView, ComposerMode, ComposerPopup};
use super::workspace::ai_label;
use super::*;

fn tool_btn(id: &'static str, label: String, active: bool, tip_str: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .h(px(26.0))
        .px(px(9.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if active { c(review()).opacity(0.18) } else { white_at(0.06) })
        .when(active, |d| d.shadow(vec![ring(c(review()).opacity(0.45))]))
        .hover(|h| h.bg(white_at(0.12)))
        .tooltip(tip(tip_str))
        .child(text(META, if active { review() } else { ink2() }).font_weight(FontWeight::MEDIUM).child(label))
}

impl Inbox {
    /// Bottom action bar inside the composer pill.
    #[inline(never)]
    pub(super) fn co_composer_toolbar(
        &self,
        m: &OfficeModel,
        ctx: &ComposerCtx<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let left = self.co_composer_toolbar_left(ctx, cx);
        let right = self.co_composer_toolbar_right(m, ctx, cx);
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S2))
            .pt(px(2.0))
            .child(left)
            .child(right)
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_toolbar_left(&self, ctx: &ComposerCtx<'_>, cx: &mut Context<Self>) -> AnyElement {
        let has_staged = !self.company.staged_files.is_empty();
        let active_opts = self.company.composer_tags.len()
            + usize::from(ctx.mode != ComposerMode::Chat)
            + usize::from(self.company.pin_next.is_some());
        let tools_label = if active_opts == 0 {
            "Tools".to_string()
        } else {
            format!("Tools ({active_opts})")
        };

        let attach_btn = div()
            .id("co-cmp-attach")
            .cursor_pointer()
            .size(px(26.0))
            .rounded_full()
            .bg(if has_staged { c(work()).opacity(0.18) } else { white_at(0.06) })
            .hover(|h| h.bg(white_at(0.13)))
            .flex()
            .items_center()
            .justify_center()
            .tooltip(tip("Attach files or images (up to 6)"))
            .on_click(cx.listener(|this, _, window, cx| this.co_attach_files(window, cx)))
            .child(text(ROW, if has_staged { work() } else { ink2() }).child("+"))
            .into_any_element();

        let ai_pill = self
            .co_ai_pill(
                "co-cmp-ai",
                "composer",
                &ctx.active_cli,
                ctx.active_model.as_deref(),
                ctx.active_effort.as_deref(),
                cx,
            )
            .into_any_element();

        let tools_btn = tool_btn(
            "co-cmp-tools",
            tools_label,
            ctx.active_popup == Some(ComposerPopup::Tools) || active_opts > 0,
            "Mode (Chat/Mission/1 AI), Pin, response style & MCP tools",
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.company.ai_picker = None;
            if this.company.composer_popup == Some(ComposerPopup::Tools) {
                this.company.composer_popup = None;
            } else {
                if this.company.host_mcps_cache.is_none() {
                    this.company.host_mcps_cache = Some(crate::company::launch::available_host_mcp_servers());
                }
                this.company.composer_popup = Some(ComposerPopup::Tools);
            }
            cx.notify();
        }))
        .into_any_element();

        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(attach_btn)
            .child(ai_pill)
            .child(tools_btn)
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_toolbar_right(
        &self,
        m: &OfficeModel,
        ctx: &ComposerCtx<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let show_wake = !ctx.compact && (!parse_mentions(&ctx.raw_draft).is_empty() || ctx.mode != ComposerMode::Chat);
        let wake_chip = show_wake.then(|| self.co_composer_wake_chip(m, ctx));
        let cta = self.co_composer_cta(m, ctx, cx);

        div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .children(wake_chip)
            .child(cta)
            .into_any_element()
    }

    /// Subtle `"Will wake: ..."` chip rendered only when the draft has `@mentions` or non-default mode.
    #[inline(never)]
    fn co_composer_wake_chip(&self, m: &OfficeModel, ctx: &ComposerCtx<'_>) -> AnyElement {
        let solo_label = match self.company.center {
            CenterView::Solo(idx) => self.fleet.seats.get(idx).map(|s| ai_label(&s.spec.cli)),
            _ => Some(ai_label(&ctx.active_cli)),
        };
        let wake_preview = composer_nav::will_wake_preview(
            &self.company.center,
            ctx.mode,
            &ctx.raw_draft,
            m,
            solo_label.as_deref(),
            ctx.active_ch_members,
        );
        div()
            .px(px(8.0))
            .py(px(2.0))
            .rounded_full()
            .bg(white_at(0.05))
            .child(text(META, if ctx.mode == ComposerMode::Mission { honey() } else { ink2() }).child(wake_preview))
            .into_any_element()
    }

    /// Smart Send (`↑`) or room-scoped Stop (`■`) CTA button.
    #[inline(never)]
    fn co_composer_cta(&self, m: &OfficeModel, ctx: &ComposerCtx<'_>, cx: &mut Context<Self>) -> AnyElement {
        let active_working = match &self.company.center {
            CenterView::Solo(idx) => self
                .fleet
                .seats
                .get(*idx)
                .is_some_and(|s| super::model::office_state(Some(&s.status(cx))) == OfficeState::Working),
            _ => self.co_current_room_id().is_some_and(|rid| {
                m.everyone().any(|p| p.is_working_in_room(&rid))
            }),
        };
        if active_working && !ctx.has_payload {
            return div()
                .id("co-stop-turn")
                .cursor_pointer()
                .size(px(32.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(c(danger()))
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c(0xffffff))
                .hover(|h| h.bg(c(danger()).opacity(0.85)))
                .tooltip(tip("Stop active agent turn"))
                .on_click(cx.listener(|this, _, _, cx| this.co_stop_active_agent(cx)))
                .child("\u{25a0}")
                .into_any_element();
        }

        let send_tip = match ctx.mode {
            ComposerMode::Solo => "Send to 1 AI (Enter)",
            ComposerMode::Mission => "Start Mission Plan (Enter)",
            ComposerMode::Chat => "Send message (Enter · Shift+Enter newline)",
        };
        let (cta_bg, cta_ink) = if let Some(p) = ctx.active_agent {
            (
                if p.rank == Rank::Founder { ink() } else { bot_tint_for(&p.name) },
                if p.rank == Rank::Founder { on_primary() } else { 0xffffff },
            )
        } else {
            (ink(), on_primary())
        };
        let has_payload = ctx.has_payload;
        div()
            .id("co-send")
            .cursor_pointer()
            .size(px(32.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(if has_payload { c(cta_bg) } else { white_at(0.14) })
            .text_size(px(16.0))
            .font_weight(FontWeight::BOLD)
            .text_color(c(if has_payload { cta_ink } else { ink2() }))
            .hover(move |h| if has_payload { h.bg(c(cta_bg).opacity(0.85)) } else { h.bg(white_at(0.22)) })
            .tooltip(tip(send_tip))
            .on_click(cx.listener(|this, _, window, cx| this.co_submit_composer(window, cx)))
            .child("\u{2191}")
            .into_any_element()
    }
}
