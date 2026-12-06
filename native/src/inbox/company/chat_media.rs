//! Styled Quote Reply parsing + jump card and inline image thumbnails with zoom lightbox.

use std::path::PathBuf;

use gpui_kit::*;

use super::look::*;
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedQuote {
    pub author: String,
    pub seq: u64,
    pub excerpt: String,
}

/// Extracts a leading `> Replying to <Author> (#<seq>): "<excerpt>"` quote header from a message.
pub(super) fn extract_quote_reply(text: &str) -> (Option<ParsedQuote>, &str) {
    let Some(first_line) = text.lines().next() else { return (None, text) };
    let Some(rest) = first_line.trim_start().strip_prefix("> Replying to ") else {
        return (None, text);
    };
    let Some((author_part, after_paren)) = rest.split_once(" (#") else {
        return (None, text);
    };
    let Some((seq_str, after_colon)) = after_paren.split_once("): ") else {
        return (None, text);
    };
    let Ok(seq) = seq_str.trim().parse::<u64>() else {
        return (None, text);
    };
    let excerpt = after_colon.trim().trim_matches('"').to_string();
    let remainder = text.get(first_line.len()..).unwrap_or("").trim_start_matches(['\r', '\n']);
    (Some(ParsedQuote { author: author_part.trim().to_string(), seq, excerpt }), remainder)
}

/// Finds image file paths inside `[Attached files]` sections for inline bubble previews.
pub(super) fn extract_image_paths(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_attached = false;
    for line in text.lines() {
        let t = line.trim();
        if t == "[Attached files]" {
            in_attached = true;
            continue;
        }
        if in_attached {
            if let Some(p) = t.strip_prefix("- ") {
                let path = p.trim();
                if is_image_ext(path) && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(path)) {
                    out.push(path.to_string());
                }
            } else if !t.is_empty() {
                in_attached = false;
            }
        }
    }
    out
}

fn is_image_ext(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|ext| lower.ends_with(ext))
}

impl Inbox {
    /// Renders a clickable styled Quote Reply banner inside a chat bubble.
    pub(super) fn co_quote_card(&self, room_id: &str, msg_seq: u64, quote: &ParsedQuote, on_tinted: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let rid = room_id.to_string();
        let seq = quote.seq;
        let bg = if on_tinted { hsla(0.0, 0.0, 1.0, 0.12) } else { white_at(0.06) };
        let bar = if on_tinted { hsla(0.0, 0.0, 1.0, 0.55) } else { c(review()) };
        div()
            .id(SharedString::from(format!("co-qjump-{room_id}-{msg_seq}-{seq}")))
            .cursor_pointer()
            .px(px(9.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .bg(bg)
            .border_l_2()
            .border_color(bar)
            .hover(move |h| h.bg(if on_tinted { hsla(0.0, 0.0, 1.0, 0.18) } else { white_at(0.10) }))
            .tooltip(tip(format!("Jump to message #{seq}")))
            .on_click(cx.listener(move |this, _, _, cx| this.co_jump_to_msg(&rid, seq, cx)))
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(text(META, if on_tinted { 0xdbeeff } else { review() }).font_weight(FontWeight::SEMIBOLD).child(format!("↩ {} (#{seq})", quote.author)))
            .child(text(META, if on_tinted { 0xe8e8e8 } else { ink2() }).truncate().child(quote.excerpt.clone()))
    }

    /// Renders clickable inline image thumbnails for attached images that exist on disk.
    pub(super) fn co_image_strip(&self, id_prefix: &str, paths: &[String], cx: &mut Context<Self>) -> Option<Div> {
        let existing: Vec<String> = paths.iter().filter(|p| std::path::Path::new(p).is_file()).cloned().collect();
        if existing.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap(px(6.0)).pt(px(2.0));
        for (idx, p) in existing.into_iter().enumerate() {
            let full = p.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("co-img-{id_prefix}-{idx}")))
                    .cursor_pointer()
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .shadow(vec![ring(line_control())])
                    .max_w(px(220.0))
                    .max_h(px(150.0))
                    .tooltip(tip("Click to zoom image"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.chat_search.lightbox_path = Some(full.clone());
                        cx.notify();
                    }))
                    .child(img(PathBuf::from(p)).max_w(px(220.0)).max_h(px(150.0)).object_fit(ObjectFit::Contain)),
            );
        }
        Some(row)
    }

    /// Renders the fullscreen image zoom lightbox modal when an inline thumbnail is clicked.
    pub(super) fn co_lightbox_modal(&self, cx: &mut Context<Self>) -> Option<Div> {
        let path = self.company.chat_search.lightbox_path.as_ref()?.clone();
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(hsla(0.0, 0.0, 0.0, 0.78))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .p(px(28.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.company.chat_search.lightbox_path = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .max_w(relative(0.88))
                        .max_h(relative(0.82))
                        .p(px(10.0))
                        .rounded(px(14.0))
                        .bg(c(raised()))
                        .shadow(vec![ring(line_control()), lift()])
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(text(META, ink2()).truncate().child(name))
                                .child(
                                    div()
                                        .id("co-lb-close")
                                        .cursor_pointer()
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(white_at(0.08))
                                        .hover(|h| h.bg(white_at(0.16)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.company.chat_search.lightbox_path = None;
                                            cx.notify();
                                        }))
                                        .child(text(META, ink()).child("Close (Esc)")),
                                ),
                        )
                        .child(img(PathBuf::from(path)).max_w(px(960.0)).max_h(px(640.0)).object_fit(ObjectFit::Contain)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ParsedQuote, extract_image_paths, extract_quote_reply};

    #[test]
    fn parses_quote_reply_header_and_attached_images() {
        let raw = "> Replying to Nam (#42): \"Fixed UTF-8 bug\"\n\nLooks great!\n\n[Attached files]\n- D:\\uploads\\shot.png\n- D:\\notes.md";
        let (q, body) = extract_quote_reply(raw);
        assert_eq!(q, Some(ParsedQuote { author: "Nam".into(), seq: 42, excerpt: "Fixed UTF-8 bug".into() }));
        assert!(body.starts_with("Looks great!"));
        assert_eq!(extract_image_paths(body), vec!["D:\\uploads\\shot.png"]);
    }
}
