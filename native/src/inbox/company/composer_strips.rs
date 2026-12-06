//! Inline contextual strips rendered inside the Team Workspace composer pill:
//! Private DM banner, inline Reply quote banner, staged multi-file attachment tray,
//! active style/MCP directive tags, quick `@mention` chips, and send-error notice.

use crate::company::types::Rank;

use super::composer_view::ComposerCtx;
use super::look::*;
use super::model::{OfficeModel, OfficePerson};
use super::state::{CenterView, ComposerMode, MAX_STAGED_ATTACHMENTS};
use super::*;

impl Inbox {
    /// Private DM context strip with one-click jump back to `#team-hq`.
    #[inline(never)]
    pub(super) fn co_composer_dm_bar(
        &self,
        active_agent: Option<&OfficePerson>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = active_agent?;
        let dm_label = if p.rank == Rank::Founder { "CEO".to_string() } else { p.name.clone() };
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .pb(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().size(px(6.0)).rounded_full().bg(c(work())))
                        .child(text(META, ink2()).child(format!("Private DM · {dm_label}"))),
                )
                .child(
                    div()
                        .id("co-dm-back-group")
                        .cursor_pointer()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_full()
                        .hover(|h| h.bg(white_at(0.08)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.solo_mode = false;
                            this.company.composer_mode = ComposerMode::Chat;
                            this.co_set_center(CenterView::Hq, cx);
                        }))
                        .child(text(META, ink3()).child("Back to #team-hq")),
                )
                .into_any_element(),
        )
    }

    /// Inline "In reply to ..." quote banner with cancel button.
    #[inline(never)]
    pub(super) fn co_composer_reply_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.company.reply_to.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .bg(white_at(0.05))
                .border_l_2()
                .border_color(c(review()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(text(META, review()).font_weight(FontWeight::MEDIUM).child(format!("In reply to {} (#{})", r.author, r.seq)))
                        .child(text(META, ink2()).truncate().child(r.excerpt.clone())),
                )
                .child(
                    div()
                        .id("co-reply-clear")
                        .cursor_pointer()
                        .size(px(22.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|h| h.bg(white_at(0.10)))
                        .tooltip(tip("Cancel reply (Esc)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.reply_to = None;
                            cx.notify();
                        }))
                        .child(text(META, ink3()).child("x")),
                )
                .into_any_element(),
        )
    }

    /// Staged multi-file attachment cards tray (up to `MAX_STAGED_ATTACHMENTS`).
    #[inline(never)]
    pub(super) fn co_composer_staged_tray(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let staged = &self.company.staged_files;
        if staged.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (idx, att) in staged.iter().enumerate() {
            let badge_color = match att.ext.as_str() {
                "PNG" | "JPG" | "JPEG" | "WEBP" | "GIF" | "SVG" => work(),
                "RS" | "TS" | "TSX" | "JS" | "PY" | "GO" => review(),
                "MD" | "TXT" | "PDF" | "JSON" | "TOML" => honey(),
                _ => ink2(),
            };
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .pl(px(6.0))
                    .pr(px(5.0))
                    .py(px(4.0))
                    .rounded(px(10.0))
                    .bg(c(panel()))
                    .shadow(vec![ring(line())])
                    .child(
                        div()
                            .px(px(5.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(c(badge_color).opacity(0.18))
                            .child(text(META, badge_color).font_weight(FontWeight::SEMIBOLD).child(att.ext.clone())),
                    )
                    .child(
                        div()
                            .max_w(px(150.0))
                            .flex()
                            .flex_col()
                            .child(text(META, ink()).truncate().child(att.name.clone()))
                            .child(text(META, ink3()).child(att.size_label.clone())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("co-att-rm-{idx}")))
                            .cursor_pointer()
                            .size(px(20.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|h| h.bg(danger_soft()))
                            .tooltip(tip("Remove attachment"))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_remove_attachment(idx, cx)))
                            .child(text(META, ink3()).child("x")),
                    ),
            );
        }
        if staged.len() < MAX_STAGED_ATTACHMENTS {
            row = row.child(
                div()
                    .id("co-att-add-more")
                    .cursor_pointer()
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .bg(white_at(0.05))
                    .hover(|h| h.bg(white_at(0.10)))
                    .flex()
                    .items_center()
                    .on_click(cx.listener(|this, _, window, cx| this.co_attach_files(window, cx)))
                    .child(text(META, ink3()).child(format!("+ Add ({}/{})", staged.len(), MAX_STAGED_ATTACHMENTS))),
            );
        }
        Some(row.into_any_element())
    }

    /// Active response-style & MCP modifier chips inside the composer pill.
    #[inline(never)]
    pub(super) fn co_composer_active_tags(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tags = &self.company.composer_tags;
        if tags.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().items_center().gap(px(5.0));
        for tag in tags {
            let t_rm = tag.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("co-act-tag-{tag}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(c(review()).opacity(0.16))
                    .shadow(vec![ring(c(review()).opacity(0.42))])
                    .hover(|h| h.bg(c(review()).opacity(0.24)))
                    .tooltip(tip("Click to remove style/tool modifier"))
                    .on_click(cx.listener(move |this, _, _, cx| this.co_toggle_composer_tag(&t_rm, cx)))
                    .child(text(META, review()).child(tag.clone()))
                    .child(text(META, review()).child("×")),
            );
        }
        Some(row.into_any_element())
    }

    /// Quick one-click `@mention` chip strip for group chat rooms.
    #[inline(never)]
    pub(super) fn co_composer_mention_strip(
        &self,
        m: &OfficeModel,
        ctx: &ComposerCtx<'_>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let active_floor = self.co_active_floor(m);
        let show = ctx.mode == ComposerMode::Chat
            && ctx.active_agent.is_none()
            && (ctx.active_ch_members.is_some_and(|list| !list.is_empty())
                || active_floor.is_some_and(|f| !f.people.is_empty()));
        if !show {
            return None;
        }
        let mut row = div().flex().flex_wrap().items_center().gap(px(4.0));
        if let Some(members) = ctx.active_ch_members {
            for p in m.everyone().filter(|p| members.iter().any(|id| id == &p.id)).take(7) {
                let pname = if p.rank == Rank::Founder { "CEO".to_string() } else { p.name.clone() };
                row = row.child(self.co_mention_chip(format!("co-mchip-{}", p.id), pname, false, cx));
            }
            row = row.child(self.co_mention_chip("co-mchip-channel".into(), "channel".into(), true, cx));
        } else {
            row = row.child(self.co_mention_chip("co-mchip-ceo".into(), "CEO".into(), false, cx));
            if let Some(fl) = active_floor {
                for p in fl.people.iter().take(6) {
                    row = row.child(self.co_mention_chip(format!("co-mchip-{}", p.id), p.name.clone(), false, cx));
                }
            }
        }
        Some(row.into_any_element())
    }

    #[inline(never)]
    fn co_mention_chip(&self, id: String, target: String, accent: bool, cx: &mut Context<Self>) -> AnyElement {
        let label = format!("@{target}");
        div()
            .id(SharedString::from(id))
            .cursor_pointer()
            .px(px(7.0))
            .py(px(2.0))
            .rounded_full()
            .bg(if accent { c(work()).opacity(0.12) } else { white_at(0.05) })
            .hover(move |h| h.bg(if accent { c(work()).opacity(0.22) } else { white_at(0.11) }))
            .on_click(cx.listener(move |this, _, window, cx| this.co_insert_mention(&target, window, cx)))
            .child(text(META, if accent { work() } else { ink3() }).child(label))
            .into_any_element()
    }

    #[inline(never)]
    pub(super) fn co_composer_error(&self) -> Option<AnyElement> {
        let e = self.company.box_failure.clone()?;
        Some(
            div()
                .px(px(S3))
                .py(px(S2))
                .rounded(px(R_CONTROL))
                .bg(danger_soft())
                .child(text(META, danger()).child(e))
                .into_any_element(),
        )
    }
}
