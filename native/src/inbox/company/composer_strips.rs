//! Inline contextual strips rendered inside the Team Workspace composer pill:
//! Inline Reply quote banner, staged multi-file attachment tray (with 36x36 image previews),
//! active non-default option/style/pin/mode chips, and send-error notice.

use std::path::{Path, PathBuf};

use super::look::*;
use super::state::{ComposerMode, MAX_STAGED_ATTACHMENTS};
use super::*;

fn is_previewable_image(ext: &str, path: &str) -> bool {
    matches!(ext, "PNG" | "JPG" | "JPEG" | "WEBP" | "GIF") && Path::new(path).is_file()
}

impl Inbox {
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

    /// Staged multi-file attachment cards tray (up to `MAX_STAGED_ATTACHMENTS`), with 36x36 image previews.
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
            let leading = if is_previewable_image(&att.ext, &att.path) {
                div()
                    .flex_none()
                    .size(px(36.0))
                    .rounded(px(7.0))
                    .overflow_hidden()
                    .bg(white_at(0.06))
                    .shadow(vec![ring(line())])
                    .child(img(PathBuf::from(&att.path)).size(px(36.0)).object_fit(ObjectFit::Cover))
                    .into_any_element()
            } else {
                div()
                    .flex_none()
                    .px(px(5.0))
                    .py(px(2.0))
                    .rounded(px(6.0))
                    .bg(c(badge_color).opacity(0.18))
                    .child(text(META, badge_color).font_weight(FontWeight::SEMIBOLD).child(att.ext.clone()))
                    .into_any_element()
            };
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .pl(px(5.0))
                    .pr(px(5.0))
                    .py(px(4.0))
                    .rounded(px(10.0))
                    .bg(c(panel()))
                    .shadow(vec![ring(line())])
                    .child(leading)
                    .child(
                        div()
                            .max_w(px(145.0))
                            .min_w_0()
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

    /// Tiny removable chips shown ONLY when user explicitly chose non-default mode, Pin, or style/MCP tags.
    #[inline(never)]
    pub(super) fn co_composer_active_tags(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mode = self.company.composer_mode;
        let pin = self.company.pin_next;
        let tags = &self.company.composer_tags;
        if mode == ComposerMode::Chat && pin.is_none() && tags.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().items_center().gap(px(5.0));
        if mode != ComposerMode::Chat {
            let (label, tone) = match mode {
                ComposerMode::Mission => ("Mission Plan", honey()),
                ComposerMode::Solo => ("1 AI", work()),
                ComposerMode::Chat => unreachable!(),
            };
            row = row.child(
                div()
                    .id("co-act-mode")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(c(tone).opacity(0.16))
                    .shadow(vec![ring(c(tone).opacity(0.42))])
                    .hover(move |h| h.bg(c(tone).opacity(0.24)))
                    .tooltip(tip("Click to return to Chat mode"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.composer_mode = ComposerMode::Chat;
                        this.company.solo_mode = false;
                        cx.notify();
                    }))
                    .child(text(META, tone).child(label))
                    .child(text(META, tone).child("×")),
            );
        }
        if let Some(pk) = pin {
            row = row.child(
                div()
                    .id("co-act-pin")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(8.0))
                    .py(px(2.0))
                    .rounded_full()
                    .bg(c(work()).opacity(0.16))
                    .shadow(vec![ring(c(work()).opacity(0.42))])
                    .hover(|h| h.bg(c(work()).opacity(0.24)))
                    .tooltip(tip("Click to unpin next message"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.company.pin_next = None;
                        cx.notify();
                    }))
                    .child(text(META, work()).child(format!("Pin: {}", pk.label())))
                    .child(text(META, work()).child("×")),
            );
        }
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
