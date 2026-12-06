//! Bottom toolbar for the Team Workspace rich composer:
//! Left controls (+, @, /, Tools, Chat/Mission/1 AI mode switch, AI pill, Pin) and
//! right status / wake preview / Clear / Send (`↑`) or Stop (`■`) CTA.

use crate::company::chat::KeyPointKind;
use crate::company::types::Rank;

use super::composer_view::ComposerCtx;
use super::look::*;
use super::model::{OfficeModel, OfficeState};
use super::state::{CenterView, ComposerMode, ComposerPopup};
use super::workspace::ai_label;
use super::*;

fn mode_chip(id: &'static str, label: &'static str, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .h(px(26.0))
        .px(px(10.0))
        .rounded_full()
        .flex()
        .items_center()
        .text_size(px(12.0))
        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
        .text_color(c(if active { ink() } else { ink3() }))
        .when(active, |d| d.bg(white_at(0.11)))
        .when(!active, |d| d.hover(|h| h.bg(white_at(0.06)).text_color(c(ink2()))))
        .child(label)
}

fn tool_btn(id: &'static str, label: String, active: bool, tip_str: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .h(px(26.0))
        .px(px(8.0))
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
            .pt(px(4.0))
            .child(left)
            .child(right)
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_toolbar_left(&self, ctx: &ComposerCtx<'_>, cx: &mut Context<Self>) -> AnyElement {
        let has_staged = !self.company.staged_files.is_empty();
        let tags_len = self.company.composer_tags.len();
        let tools_label = if tags_len == 0 {
            "Tools".to_string()
        } else {
            format!("Tools ({tags_len})")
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

        let at_btn = tool_btn("co-cmp-at", "@".into(), ctx.active_popup == Some(ComposerPopup::Mention), "Mention a teammate (@)")
            .on_click(cx.listener(|this, _, _, cx| {
                this.company.ai_picker = None;
                this.company.composer_popup = if this.company.composer_popup == Some(ComposerPopup::Mention) {
                    None
                } else {
                    Some(ComposerPopup::Mention)
                };
                cx.notify();
            }))
            .into_any_element();

        let slash_btn = tool_btn("co-cmp-slash", "/".into(), ctx.active_popup == Some(ComposerPopup::Slash), "Slash commands & skills (/)")
            .on_click(cx.listener(|this, _, _, cx| {
                this.company.ai_picker = None;
                this.company.composer_popup = if this.company.composer_popup == Some(ComposerPopup::Slash) {
                    None
                } else {
                    Some(ComposerPopup::Slash)
                };
                cx.notify();
            }))
            .into_any_element();

        let tools_btn = tool_btn(
            "co-cmp-tools",
            tools_label,
            ctx.active_popup == Some(ComposerPopup::Tools) || tags_len > 0,
            "Response style, directives & MCP tools",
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

        let mode_group = self.co_composer_mode_group(ctx.mode, cx);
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
        let pin_btn = (ctx.mode == ComposerMode::Chat).then(|| self.co_composer_pin_btn(cx));

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(5.0))
            .child(attach_btn)
            .child(at_btn)
            .child(slash_btn)
            .child(tools_btn)
            .child(div().w(px(1.0)).h(px(16.0)).mx(px(2.0)).bg(line()))
            .child(mode_group)
            .child(ai_pill)
            .children(pin_btn)
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_mode_group(&self, mode: ComposerMode, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded_full()
            .bg(white_at(0.05))
            .child(mode_chip("co-mode-chat", "Chat", mode == ComposerMode::Chat).on_click(cx.listener(|this, _, _, cx| {
                this.company.composer_mode = ComposerMode::Chat;
                this.company.solo_mode = false;
                cx.notify();
            })))
            .child(mode_chip("co-mode-mission", "Mission", mode == ComposerMode::Mission).on_click(cx.listener(|this, _, _, cx| {
                this.company.composer_mode = ComposerMode::Mission;
                this.company.solo_mode = false;
                cx.notify();
            })))
            .child(mode_chip("co-mode-solo", "1 AI", mode == ComposerMode::Solo).on_click(cx.listener(|this, _, _, cx| {
                this.company.composer_mode = ComposerMode::Solo;
                this.company.solo_mode = true;
                cx.notify();
            })))
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_pin_btn(&self, cx: &mut Context<Self>) -> AnyElement {
        let pin_active = self.company.pin_next;
        let pin_label = match pin_active {
            None => "Pin",
            Some(KeyPointKind::Decision) => "Pin: Decision",
            Some(KeyPointKind::Constraint) => "Pin: Rule",
            Some(KeyPointKind::Question) => "Pin: Question",
            Some(KeyPointKind::Artifact) => "Pin: File",
        };
        div()
            .id("co-pin-next")
            .cursor_pointer()
            .h(px(26.0))
            .px(px(9.0))
            .rounded_full()
            .flex()
            .items_center()
            .bg(if pin_active.is_some() { c(work()).opacity(0.16) } else { white_at(0.05) })
            .hover(|h| h.bg(white_at(0.11)))
            .tooltip(tip("Pin this message into Key Points so it is never forgotten"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.company.pin_next = match this.company.pin_next {
                    None => Some(KeyPointKind::Decision),
                    Some(KeyPointKind::Decision) => Some(KeyPointKind::Constraint),
                    Some(KeyPointKind::Constraint) => Some(KeyPointKind::Question),
                    Some(KeyPointKind::Question) => Some(KeyPointKind::Artifact),
                    Some(KeyPointKind::Artifact) => None,
                };
                cx.notify();
            }))
            .child(text(META, if pin_active.is_some() { work() } else { ink3() }).child(pin_label))
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_toolbar_right(
        &self,
        m: &OfficeModel,
        ctx: &ComposerCtx<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wake_strip = (!ctx.compact).then(|| self.co_composer_wake_strip(m, ctx));
        let clear_btn = ctx.has_any_draft.then(|| self.co_composer_clear_btn(cx));
        let cta = self.co_composer_cta(m, ctx, cx);

        div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .children(wake_strip)
            .children(clear_btn)
            .child(cta)
            .into_any_element()
    }

    /// Live `"Will wake: ..."` pill and character/attachment metadata hint.
    #[inline(never)]
    fn co_composer_wake_strip(&self, m: &OfficeModel, ctx: &ComposerCtx<'_>) -> AnyElement {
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
        let staged_len = self.company.staged_files.len();
        let meta_hint = if staged_len > 0 && !ctx.typed.is_empty() {
            format!("{} chars · {} files", ctx.typed.chars().count(), staged_len)
        } else if staged_len > 0 {
            format!("{} file{}", staged_len, if staged_len == 1 { "" } else { "s" })
        } else if !ctx.typed.is_empty() {
            format!("{} chars", ctx.typed.chars().count())
        } else if ctx.mode == ComposerMode::Mission {
            "Plan mode".into()
        } else {
            "Enter ↵".into()
        };

        div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(
                div()
                    .px(px(7.0))
                    .py(px(1.5))
                    .rounded_full()
                    .bg(white_at(0.05))
                    .child(text(META, if ctx.mode == ComposerMode::Mission { honey() } else { ink2() }).child(wake_preview)),
            )
            .child(text(META, ink3()).child(meta_hint))
            .into_any_element()
    }

    #[inline(never)]
    fn co_composer_clear_btn(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("co-cmp-clear")
            .cursor_pointer()
            .px(px(7.0))
            .py(px(2.0))
            .rounded_full()
            .hover(|h| h.bg(white_at(0.08)))
            .tooltip(tip("Clear draft, attachments, reply & tags"))
            .on_click(cx.listener(|this, _, window, cx| this.co_clear_composer_all(window, cx)))
            .child(text(META, ink3()).child("Clear"))
            .into_any_element()
    }

    /// Smart Send (`↑`) or Stop (`■`) CTA button.
    #[inline(never)]
    fn co_composer_cta(&self, m: &OfficeModel, ctx: &ComposerCtx<'_>, cx: &mut Context<Self>) -> AnyElement {
        let active_working = match &self.company.center {
            CenterView::Agent(pid) => m.person(pid).is_some_and(|p| p.state == OfficeState::Working),
            CenterView::Channel(_) => ctx.active_ch_members.is_some_and(|list| {
                m.everyone().any(|p| list.iter().any(|id| id == &p.id) && p.state == OfficeState::Working)
            }),
            CenterView::Solo(idx) => self
                .fleet
                .seats
                .get(*idx)
                .is_some_and(|s| super::model::office_state(Some(&s.status(cx))) == OfficeState::Working),
            _ => m.founder.as_ref().is_some_and(|f| f.state == OfficeState::Working),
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
