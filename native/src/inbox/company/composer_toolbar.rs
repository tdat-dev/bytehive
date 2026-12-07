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

fn tools_icon_btn(id: &'static str, active_opts: usize, active: bool, tip_str: &'static str) -> Stateful<Div> {
    let tone = if active { review() } else { ink2() };
    div()
        .id(id)
        .group("co-cmp-tools-g")
        .cursor_pointer()
        .h(px(26.0))
        .when(active_opts == 0, |d| d.w(px(26.0)))
        .when(active_opts > 0, |d| d.px(px(8.0)).gap(px(4.0)))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if active { c(review()).opacity(0.18) } else { white_at(0.06) })
        .when(active, |d| d.shadow(vec![ring(c(review()).opacity(0.45))]))
        .hover(|h| h.bg(white_at(0.12)))
        .tooltip(tip(tip_str))
        .child(
            svg()
                .path("icons/sliders-horizontal.svg")
                .size(px(13.5))
                .flex_none()
                .text_color(c(tone))
                .group_hover("co-cmp-tools-g", move |s| s.text_color(c(if active { review() } else { ink() }))),
        )
        .when(active_opts > 0, |d| {
            d.child(text(META, tone).font_weight(FontWeight::SEMIBOLD).child(format!("{active_opts}")))
        })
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
            .child(icon("plus", 14.0, c(if has_staged { work() } else { ink2() })))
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

        let tools_btn = tools_icon_btn(
            "co-cmp-tools",
            active_opts,
            ctx.active_popup == Some(ComposerPopup::Tools) || active_opts > 0,
            "Tools, mode (Chat/Mission/1 AI), Pin & MCP options",
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.co_close_ai_picker();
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
                .hover(|h| h.bg(c(danger()).opacity(0.85)))
                .tooltip(tip("Stop active agent turn"))
                .on_click(cx.listener(|this, _, _, cx| this.co_stop_active_agent(cx)))
                .child(div().size(px(10.0)).rounded(px(2.0)).bg(c(0xffffff)))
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
            .hover(move |h| if has_payload { h.bg(c(cta_bg).opacity(0.85)) } else { h.bg(white_at(0.22)) })
            .tooltip(tip(send_tip))
            .on_click(cx.listener(|this, _, window, cx| this.co_submit_composer(window, cx)))
            .child(icon("arrow-up", 15.5, c(if has_payload { cta_ink } else { ink2() })))
            .into_any_element()
    }
}
