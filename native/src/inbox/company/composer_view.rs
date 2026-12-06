//! Modular Grok Bot-grade Rich Chat Composer for the Team Workspace.
//!
//! Decomposed into small `#[inline(never)]` sub-builders returning `AnyElement` /
//! `Option<AnyElement>` across `composer_view.rs`, `composer_strips.rs`,
//! `composer_popups.rs`, and `composer_toolbar.rs` so GPUI `Div` temporaries drop
//! immediately after each sub-section rather than accumulating on the main-thread stack.

use crate::company::channels::ChannelDef;

use super::look::*;
use super::model::{OfficeModel, OfficePerson};
use super::state::{CenterView, ComposerMode, ComposerPopup, extract_trigger_query};
use super::*;

/// Immutable per-frame snapshot shared by all composer sub-builders.
pub(super) struct ComposerCtx<'a> {
    pub mode: ComposerMode,
    pub active_ch_members: Option<&'a [String]>,
    pub active_agent: Option<&'a OfficePerson>,
    pub active_cli: String,
    pub active_model: Option<String>,
    pub active_effort: Option<String>,
    pub raw_draft: String,
    pub typed: String,
    pub has_payload: bool,
    pub has_any_draft: bool,
    pub live_mention: Option<String>,
    pub live_slash: Option<String>,
    pub cmp_picker_open: bool,
    pub active_popup: Option<ComposerPopup>,
    pub compact: bool,
}

impl Inbox {
    /// Grok Bot-grade Rich Chat Composer:
    /// - Live `@` Mention autocomplete popover & `/` Slash Commands/Skills menu
    /// - Tools / Response Style directives & MCP context popover
    /// - Native multi-file `+` Attach tray (up to 6 staged files with extension badges & sizes)
    /// - Inline "In reply to ..." quote banner with cancel button
    /// - Smart Send (`↑`) / Stop (`■`) CTA, live draft metadata, Pin toggle & Mode switcher
    #[inline(never)]
    pub(super) fn co_chat_composer(
        &self,
        m: &OfficeModel,
        channels: &[ChannelDef],
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ask = self.company.ask.as_ref()?;
        let ctx = self.co_composer_ctx(m, channels, compact, ask, cx);
        let popups = self.co_composer_popups(m, &ctx, cx);

        let mut pill_top = Vec::with_capacity(5);
        if let Some(el) = self.co_composer_dm_bar(ctx.active_agent, cx) {
            pill_top.push(el);
        }
        if let Some(el) = self.co_composer_reply_banner(cx) {
            pill_top.push(el);
        }
        if let Some(el) = self.co_composer_staged_tray(cx) {
            pill_top.push(el);
        }
        if let Some(el) = self.co_composer_active_tags(cx) {
            pill_top.push(el);
        }
        if let Some(el) = self.co_composer_mention_strip(m, &ctx, cx) {
            pill_top.push(el);
        }

        let toolbar = self.co_composer_toolbar(m, &ctx, cx);
        let error = self.co_composer_error();
        Some(self.co_composer_shell(ask, popups, pill_top, toolbar, error, cx))
    }

    #[inline(never)]
    fn co_composer_ctx<'a>(
        &'a self,
        m: &'a OfficeModel,
        channels: &'a [ChannelDef],
        compact: bool,
        ask: &Entity<TextareaState>,
        cx: &App,
    ) -> ComposerCtx<'a> {
        let mode = self.company.composer_mode;
        let active_ch_members: Option<&[String]> = match &self.company.center {
            CenterView::Channel(cid) => channels.iter().find(|c| &c.id == cid).map(|c| c.members.as_slice()),
            _ => None,
        };
        let active_agent = match &self.company.center {
            CenterView::Agent(pid) if mode != ComposerMode::Solo => m.person(pid),
            _ => None,
        };
        let (active_cli, active_model, active_effort) = if mode == ComposerMode::Solo {
            (self.co_preferred_cli(), self.company.solo_model.clone(), self.company.solo_effort.clone())
        } else if let Some(p) = active_agent {
            (p.cli.clone(), p.model.clone(), p.effort.clone())
        } else {
            (
                m.founder.as_ref().map(|f| f.cli.clone()).unwrap_or_else(|| self.co_preferred_cli()),
                m.founder.as_ref().and_then(|f| f.model.clone()),
                m.founder.as_ref().and_then(|f| f.effort.clone()),
            )
        };

        let raw_draft = ask.read(cx).value().to_string();
        let typed = raw_draft.trim().to_string();
        let has_payload = !typed.is_empty() || !self.company.staged_files.is_empty();
        let has_any_draft = has_payload
            || self.company.reply_to.is_some()
            || !self.company.composer_tags.is_empty()
            || self.company.pin_next.is_some();

        let live_mention = extract_trigger_query(&raw_draft, '@').map(|(_, q)| q.to_ascii_lowercase());
        let live_slash = if live_mention.is_none() {
            extract_trigger_query(&raw_draft, '/').map(|(_, q)| q.to_ascii_lowercase())
        } else {
            None
        };

        let cmp_picker_open = self.company.ai_picker.as_deref() == Some("composer");
        let active_popup = if cmp_picker_open {
            None
        } else if let Some(explicit) = self.company.composer_popup {
            Some(explicit)
        } else if live_mention.is_some() {
            Some(ComposerPopup::Mention)
        } else if live_slash.is_some() {
            Some(ComposerPopup::Slash)
        } else {
            None
        };

        ComposerCtx {
            mode,
            active_ch_members,
            active_agent,
            active_cli,
            active_model,
            active_effort,
            raw_draft,
            typed,
            has_payload,
            has_any_draft,
            live_mention,
            live_slash,
            cmp_picker_open,
            active_popup,
            compact,
        }
    }

    #[inline(never)]
    fn co_composer_shell(
        &self,
        ask: &Entity<TextareaState>,
        popups: Vec<AnyElement>,
        pill_top: Vec<AnyElement>,
        toolbar: AnyElement,
        error: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pill = div()
            .w_full()
            .px(px(16.0))
            .pt(px(11.0))
            .pb(px(9.0))
            .rounded(px(24.0))
            .bg(c(raised()))
            .shadow(vec![ring(line_control()), lift()])
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.co_stage_paths(paths.paths(), Some(window), cx);
            }))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(pill_top)
            .child(Textarea::new(ask).appearance(false).with_size(px(BODY.0 / 0.875)))
            .child(toolbar)
            .into_any_element();

        div()
            .flex_none()
            .w_full()
            .px(px(S6))
            .pt(px(4.0))
            .pb(px(16.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(CHAT_COL_W))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(popups)
                    .child(pill)
                    .children(error),
            )
            .into_any_element()
    }
}
