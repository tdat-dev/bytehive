//! Floating popovers rendered directly above the Team Workspace composer pill:
//! AI engine picker, `@mention` autocomplete, `/slash` command menu, and Tools / Style selector.

use crate::company::chat::KeyPointKind;
use crate::company::types::{FOUNDER_ID, Rank};

use super::composer_view::ComposerCtx;
use super::look::*;
use super::model::OfficeModel;
use super::state::{ComposerMode, ComposerPopup};
use super::workspace::ai_label;
use super::*;

pub(super) struct SlashCommandSpec {
    pub(super) cmd: &'static str,
    pub(super) badge: &'static str,
    pub(super) desc: &'static str,
}

pub(super) const SLASH_COMMANDS: [SlashCommandSpec; 10] = [
    SlashCommandSpec { cmd: "mission", badge: "MODE", desc: "Switch to Mission Plan mode (CEO multi-stage delegation)" },
    SlashCommandSpec { cmd: "hire", badge: "TEAM", desc: "Ask CEO to hire & save a new specialist role" },
    SlashCommandSpec { cmd: "review", badge: "QA", desc: "Review current changes, edge cases & test coverage" },
    SlashCommandSpec { cmd: "plan", badge: "SPEC", desc: "Ask CEO for a step-by-step architecture plan first" },
    SlashCommandSpec { cmd: "fix", badge: "BUG", desc: "Diagnose root cause, patch cleanly & add regression test" },
    SlashCommandSpec { cmd: "research", badge: "DOCS", desc: "Deep codebase/web research & compare options" },
    SlashCommandSpec { cmd: "solo", badge: "MODE", desc: "Switch to 1 AI quick standalone agent mode" },
    SlashCommandSpec { cmd: "brain", badge: "CTX", desc: "Open this project's shared Team Brain editor" },
    SlashCommandSpec { cmd: "pin", badge: "PIN", desc: "Cycle lossless Key Point pin (Decision / Rule / Question)" },
    SlashCommandSpec { cmd: "clear", badge: "RESET", desc: "Clear composer draft, attachments, quote & tags" },
];

const COMPOSER_STYLE_TAGS: [&str; 5] = [
    "Deep think",
    "Concise",
    "Write tests",
    "Step-by-step",
    "Vietnamese",
];

impl Inbox {
    /// Collects the inline composer popup menu (`@mention`, `/slash`, or `Tools`), if open.
    #[inline(never)]
    pub(super) fn co_composer_popups(
        &self,
        m: &OfficeModel,
        ctx: &ComposerCtx<'_>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::with_capacity(1);
        let menu = match ctx.active_popup {
            Some(ComposerPopup::Mention) => self.co_composer_mention_popup(m, ctx, cx),
            Some(ComposerPopup::Slash) => self.co_composer_slash_popup(ctx, cx),
            Some(ComposerPopup::Tools) => self.co_composer_tools_popup(cx),
            None => None,
        };
        if let Some(el) = menu {
            out.push(el);
        }
        out
    }

    /// Floating 316px Antigravity-style model popover anchored cleanly above the composer model pill.
    #[inline(never)]
    pub(super) fn co_composer_ai_popover(&self, ctx: &ComposerCtx<'_>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !ctx.cmp_picker_open {
            return None;
        }
        let target = if ctx.mode == ComposerMode::Solo {
            super::model_picker::PickerTarget::Solo
        } else if let Some(p) = ctx.active_agent {
            super::model_picker::PickerTarget::Person { id: p.id.clone(), show_apply_all: p.rank == Rank::Founder }
        } else {
            super::model_picker::PickerTarget::Person { id: FOUNDER_ID.into(), show_apply_all: true }
        };
        Some(
            div()
                .absolute()
                .bottom(relative(1.0))
                .left(px(if ctx.compact { 0.0 } else { 40.0 }))
                .pb(px(8.0))
                .child(self.co_ai_popover(
                    "co-cmp-pop",
                    &ctx.active_cli,
                    ctx.active_model.as_deref(),
                    ctx.active_effort.as_deref(),
                    target,
                    cx,
                ))
                .into_any_element(),
        )
    }

    #[inline(never)]
    fn co_composer_mention_popup(
        &self,
        m: &OfficeModel,
        ctx: &ComposerCtx<'_>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let q = ctx.live_mention.as_deref().unwrap_or("");
        let in_scope = |pid: &str| ctx.active_ch_members.is_none_or(|list| list.iter().any(|x| x == pid));
        let total = composer_nav::mention_candidates(m, q, ctx.active_ch_members).len();
        let active_idx = if total == 0 { 0 } else { self.company.popup_nav.active_idx.min(total - 1) };
        let mut rows = div().flex().flex_col().gap(px(2.0));
        let mut matched = 0usize;
        for p in m.everyone().filter(|p| in_scope(&p.id)) {
            let is_ceo = p.rank == Rank::Founder;
            let name = if is_ceo { "CEO".to_string() } else { p.name.clone() };
            let role = if is_ceo { "Team Lead".to_string() } else { p.title.clone() };
            if !q.is_empty() && !name.to_ascii_lowercase().contains(q) && !role.to_ascii_lowercase().contains(q) {
                continue;
            }
            let is_sel = matched == active_idx;
            matched += 1;
            let insert_name = name.clone();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("co-mmenu-{}", p.id)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .when(is_sel, |d| d.bg(c(review()).opacity(0.18)).shadow(vec![ring(c(review()).opacity(0.42))]))
                    .when(!is_sel, |d| d.hover(|h| h.bg(white_at(0.08))))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_insert_mention(&insert_name, window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .min_w_0()
                            .child(self.co_avatar(&name, &p.shirt, &p.cli, is_ceo, 26.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w_0()
                                    .child(text(ROW, ink()).child(format!("@{name}")))
                                    .child(text(META, ink3()).truncate().child(role)),
                            ),
                    )
                    .child(text(META, ink3()).child(ai_label(&p.cli))),
            );
        }
        let group_tok = if ctx.active_ch_members.is_some() { "channel" } else { "team" };
        let group_desc = if ctx.active_ch_members.is_some() {
            "Notify all members in this channel"
        } else {
            "Notify all specialists on this project"
        };
        if q.is_empty() || group_tok.contains(q) || "all".contains(q) || "team".contains(q) {
            let is_sel = matched == active_idx;
            matched += 1;
            rows = rows.child(
                div()
                    .id("co-mmenu-team")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .when(is_sel, |d| d.bg(c(review()).opacity(0.18)).shadow(vec![ring(c(review()).opacity(0.42))]))
                    .when(!is_sel, |d| d.hover(|h| h.bg(white_at(0.08))))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_insert_mention(group_tok, window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(
                                div()
                                    .size(px(26.0))
                                    .rounded_full()
                                    .bg(c(work()).opacity(0.18))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(text(META, work()).font_weight(FontWeight::SEMIBOLD).child("#")),
                            )
                            .child(text(ROW, ink()).child(format!("@{group_tok}")))
                            .child(text(META, ink3()).child(group_desc)),
                    ),
            );
        }
        if matched == 0 {
            return None;
        }
        Some(
            card()
                .p(px(8.0))
                .bg(c(raised()))
                .shadow(vec![ring(line_control()), lift()])
                .gap(px(4.0))
                .child(self.co_popup_header("MENTION TEAMMATE", "co-mmenu-close", cx))
                .child(div().id("co-mmenu-scroll").max_h(px(230.0)).overflow_y_scroll().child(rows))
                .into_any_element(),
        )
    }

    #[inline(never)]
    fn co_composer_slash_popup(&self, ctx: &ComposerCtx<'_>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let q = ctx.live_slash.as_deref().unwrap_or("");
        let total = composer_nav::slash_candidates(q).len();
        let active_idx = if total == 0 { 0 } else { self.company.popup_nav.active_idx.min(total - 1) };
        let mut rows = div().flex().flex_col().gap(px(2.0));
        let mut matched = 0usize;
        for spec in &SLASH_COMMANDS {
            if !q.is_empty() && !spec.cmd.contains(q) && !spec.desc.to_ascii_lowercase().contains(q) {
                continue;
            }
            let is_sel = matched == active_idx;
            matched += 1;
            let cmd = spec.cmd;
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("co-slash-{cmd}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .when(is_sel, |d| d.bg(c(review()).opacity(0.18)).shadow(vec![ring(c(review()).opacity(0.42))]))
                    .when(!is_sel, |d| d.hover(|h| h.bg(white_at(0.08))))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_apply_slash_command(cmd, window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(white_at(0.08))
                                    .font_family("Geist Mono")
                                    .child(text(META, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("/{cmd}"))),
                            )
                            .child(text(META, ink2()).truncate().child(spec.desc)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(white_at(0.05))
                            .child(text(META, ink3()).child(spec.badge)),
                    ),
            );
        }
        if matched == 0 {
            return None;
        }
        Some(
            card()
                .p(px(8.0))
                .bg(c(raised()))
                .shadow(vec![ring(line_control()), lift()])
                .gap(px(4.0))
                .child(self.co_popup_header("COMMANDS & SKILLS", "co-smenu-close", cx))
                .child(div().id("co-smenu-scroll").max_h(px(250.0)).overflow_y_scroll().child(rows))
                .into_any_element(),
        )
    }

    #[inline(never)]
    fn co_composer_tools_popup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mode = self.company.composer_mode;
        let pin = self.company.pin_next;
        let tags = &self.company.composer_tags;

        let mode_chip = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .cursor_pointer()
                .h(px(26.0))
                .px(px(10.0))
                .rounded_full()
                .flex()
                .items_center()
                .when(on, |d| d.bg(c(review()).opacity(0.2)).shadow(vec![ring(c(review()).opacity(0.55))]))
                .when(!on, |d| d.bg(white_at(0.06)).hover(|h| h.bg(white_at(0.11))))
                .child(text(META, if on { review() } else { ink2() }).font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(label))
        };
        let mode_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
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
            })));

        let pin_section = (mode == ComposerMode::Chat).then(|| {
            let mut row = div().flex().flex_wrap().gap(px(5.0));
            for (id, label, val) in [
                ("co-pin-off", "Off", None),
                ("co-pin-dec", "Decision", Some(KeyPointKind::Decision)),
                ("co-pin-con", "Rule", Some(KeyPointKind::Constraint)),
                ("co-pin-q", "Question", Some(KeyPointKind::Question)),
                ("co-pin-art", "File", Some(KeyPointKind::Artifact)),
            ] {
                let on = pin == val;
                row = row.child(
                    div()
                        .id(id)
                        .cursor_pointer()
                        .h(px(24.0))
                        .px(px(9.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .when(on, |d| d.bg(c(work()).opacity(0.2)).shadow(vec![ring(c(work()).opacity(0.5))]))
                        .when(!on, |d| d.bg(white_at(0.06)).hover(|h| h.bg(white_at(0.11))))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.company.pin_next = val;
                            cx.notify();
                        }))
                        .child(text(META, if on { work() } else { ink2() }).child(label)),
                );
            }
            div()
                .pt(px(6.0))
                .border_t_1()
                .border_color(line())
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(text(META, ink3()).child("Pin next message (max 3 in #team-hq · 5 others)"))
                .child(row)
        });

        let mut style_chips = div().flex().flex_wrap().gap(px(6.0));
        for label in &COMPOSER_STYLE_TAGS {
            let on = tags.iter().any(|t| t == label);
            let tag_val = *label;
            style_chips = style_chips.child(
                div()
                    .id(SharedString::from(format!("co-tag-{tag_val}")))
                    .cursor_pointer()
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .when(on, |d| d.bg(c(review()).opacity(0.2)).shadow(vec![ring(c(review()).opacity(0.55))]))
                    .when(!on, |d| d.bg(white_at(0.06)).hover(|h| h.bg(white_at(0.11))))
                    .on_click(cx.listener(move |this, _, _, cx| this.co_toggle_composer_tag(tag_val, cx)))
                    .when(on, |d| d.child(icon("check", 11.0, c(review()))))
                    .child(text(META, if on { review() } else { ink2() }).child(tag_val)),
            );
        }

        let mut quick_ctx = div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .child(
                button("co-tool-attach", "+ Attach Files", Btn::Secondary, true, false)
                    .on_click(cx.listener(|this, _, window, cx| this.co_attach_files(window, cx))),
            )
            .child(
                button("co-tool-brain", "Open Team Brain", Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                    this.company.composer_popup = None;
                    this.company.page_tab = super::state::TeamTab::Brain;
                    cx.notify();
                })),
            );

        let mcps: &[String] = self
            .company
            .host_mcps_cache
            .as_deref()
            .or_else(|| self.company.studio.as_ref().map(|s| s.host_mcps.as_slice()))
            .unwrap_or(&[]);
        for mcp in mcps.iter().take(6) {
            let tag_name = format!("MCP: {mcp}");
            let on = tags.iter().any(|t| t == &tag_name);
            let tag_click = tag_name.clone();
            quick_ctx = quick_ctx.child(
                div()
                    .id(SharedString::from(format!("co-tool-mcp-{mcp}")))
                    .cursor_pointer()
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .when(on, |d| d.bg(c(work()).opacity(0.2)).shadow(vec![ring(c(work()).opacity(0.5))]))
                    .when(!on, |d| d.bg(white_at(0.06)).hover(|h| h.bg(white_at(0.11))))
                    .on_click(cx.listener(move |this, _, _, cx| this.co_toggle_composer_tag(&tag_click, cx)))
                    .child(text(META, if on { work() } else { ink2() }).child(tag_name)),
            );
        }

        Some(
            card()
                .p(px(10.0))
                .bg(c(raised()))
                .shadow(vec![ring(line_control()), lift()])
                .gap(px(8.0))
                .child(self.co_popup_header("TOOLS & OPTIONS", "co-tools-close", cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(text(META, ink3()).child("Mode"))
                        .child(mode_row),
                )
                .children(pin_section)
                .child(
                    div()
                        .pt(px(6.0))
                        .border_t_1()
                        .border_color(line())
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(text(META, ink3()).child("Response style"))
                        .child(style_chips),
                )
                .child(
                    div()
                        .pt(px(6.0))
                        .border_t_1()
                        .border_color(line())
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(text(META, ink3()).child("Context & MCP"))
                        .child(quick_ctx),
                )
                .into_any_element(),
        )
    }

    #[inline(never)]
    fn co_popup_header(&self, title: &'static str, close_id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(6.0))
            .pb(px(2.0))
            .child(text(META, ink3()).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(
                div()
                    .id(close_id)
                    .cursor_pointer()
                    .size(px(20.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|h| h.bg(white_at(0.09)))
                    .tooltip(tip("Close (Esc)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.composer_popup = None;
                        cx.notify();
                    }))
                    .child(icon("x", 12.0, c(ink3()))),
            )
            .into_any_element()
    }
}
