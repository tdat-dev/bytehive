//! Styled Quote Reply parsing + jump card, clean `[Attached files]` stripping,
//! bounded inline image thumbnails (explicit aspect-ratio sizing), file chips, and zoom lightbox.

use std::path::{Path, PathBuf};

use gpui_kit::*;

use super::look::*;
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedQuote {
    pub author: String,
    pub seq: u64,
    pub excerpt: String,
}

/// Cleaned message body with attached image/file paths separated for inline rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ParsedMessageMedia {
    pub body: String,
    pub images: Vec<String>,
    pub files: Vec<String>,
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

/// Separates `[Attached files]` sections and standalone/markdown local image paths from message prose
/// so chat bubbles render clean prose + real inline thumbnails + compact file chips.
pub(super) fn extract_media_attachments(text: &str) -> ParsedMessageMedia {
    let mut out = ParsedMessageMedia::default();
    let mut kept: Vec<&str> = Vec::new();
    let mut in_attached = false;

    for line in text.lines() {
        let t = line.trim();
        if t == "[Attached files]" {
            in_attached = true;
            continue;
        }
        if in_attached {
            if let Some(p) = t.strip_prefix("- ") {
                push_media_path(&mut out, p.trim());
                continue;
            }
            if t.is_empty() {
                continue;
            }
            in_attached = false;
        }
        if let Some(img_path) = parse_standalone_image_line(t) {
            push_unique(&mut out.images, img_path);
            continue;
        }
        kept.push(line);
    }

    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    while kept.first().is_some_and(|l| l.trim().is_empty()) {
        kept.remove(0);
    }
    out.body = kept.join("\n");
    out
}

fn push_media_path(out: &mut ParsedMessageMedia, raw: &str) {
    let clean = strip_path_wrappers(raw);
    if clean.is_empty() {
        return;
    }
    if is_image_ext(clean) {
        push_unique(&mut out.images, clean.to_string());
    } else {
        push_unique(&mut out.files, clean.to_string());
    }
}

fn push_unique(list: &mut Vec<String>, val: String) {
    if !list.iter().any(|x| x.eq_ignore_ascii_case(&val)) {
        list.push(val);
    }
}

fn strip_path_wrappers(s: &str) -> &str {
    let t = s.trim().trim_matches(|c| matches!(c, '`' | '"' | '\'' | '<' | '>'));
    t.strip_prefix("file:///")
        .or_else(|| t.strip_prefix("file://"))
        .unwrap_or(t)
}

fn parse_standalone_image_line(trimmed: &str) -> Option<String> {
    if trimmed.is_empty() {
        return None;
    }
    // Markdown image syntax on its own line: `![alt](path)`
    if let Some(rest) = trimmed.strip_prefix("![")
        && let Some((_, after_mid)) = rest.split_once("](")
        && let Some(inner) = after_mid.strip_suffix(')')
    {
        let clean = strip_path_wrappers(inner);
        if is_local_path(clean) && is_image_ext(clean) {
            return Some(clean.to_string());
        }
    }
    // Standalone local absolute image path (optionally quoted/backticked)
    let clean = strip_path_wrappers(trimmed);
    if is_local_path(clean) && is_image_ext(clean) {
        return Some(clean.to_string());
    }
    None
}

fn is_local_path(p: &str) -> bool {
    let b = p.as_bytes();
    let win_abs = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let unc = p.starts_with("\\\\");
    let unix_abs = p.starts_with('/') && !p.starts_with("//");
    (win_abs || unc || unix_abs) && !p.contains("://")
}

pub(super) fn is_image_ext(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|ext| lower.ends_with(ext))
}

/// Computes explicit bounded display dimensions `(w, h)` from image headers so GPUI flex layouts
/// never collapse `img(PathBuf)` to 0x0.
pub(super) fn bounded_image_size(path: &str, max_w: f32, max_h: f32, min_side: f32, fallback: (f32, f32)) -> (f32, f32) {
    if let Ok((w, h)) = image::image_dimensions(path)
        && w > 0
        && h > 0
    {
        let scale = (max_w / w as f32).min(max_h / h as f32).min(1.0);
        let tw = (w as f32 * scale).clamp(min_side, max_w);
        let th = (h as f32 * scale).clamp(min_side, max_h);
        return (tw, th);
    }
    fallback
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
            .w_full()
            .min_w_0()
            .overflow_hidden()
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
            .child(text(META, if on_tinted { 0xe8e8e8 } else { ink2() }).min_w_0().truncate().child(quote.excerpt.clone()))
    }

    /// Renders clickable inline image thumbnails with explicit bounded dimensions for images on disk.
    pub(super) fn co_image_strip(&self, id_prefix: &str, paths: &[String], cx: &mut Context<Self>) -> Option<Div> {
        let existing: Vec<String> = paths.iter().filter(|p| Path::new(p).is_file()).cloned().collect();
        if existing.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap(px(6.0)).pt(px(2.0)).min_w_0();
        for (idx, p) in existing.into_iter().enumerate() {
            let full = p.clone();
            let (tw, th) = bounded_image_size(&p, 260.0, 165.0, 72.0, (260.0, 165.0));
            row = row.child(
                div()
                    .id(SharedString::from(format!("co-img-{id_prefix}-{idx}")))
                    .flex_none()
                    .cursor_pointer()
                    .w(px(tw))
                    .h(px(th))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .bg(hsla(0.0, 0.0, 0.0, 0.20))
                    .shadow(vec![ring(line_control())])
                    .tooltip(tip("Click to zoom image"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.company.chat_search.lightbox_path = Some(full.clone());
                        cx.notify();
                    }))
                    .child(img(PathBuf::from(p)).w(px(tw)).h(px(th)).object_fit(ObjectFit::Contain)),
            );
        }
        Some(row)
    }

    /// Renders compact file chips for non-image attachments (or missing image paths).
    pub(super) fn co_file_chips(&self, files: &[String], missing_images: &[String], on_tinted: bool) -> Option<Div> {
        let all: Vec<&String> = files
            .iter()
            .chain(missing_images.iter().filter(|p| !Path::new(p.as_str()).is_file()))
            .collect();
        if all.is_empty() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap(px(5.0)).pt(px(2.0)).min_w_0();
        for p in all {
            let path = Path::new(p);
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
            let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_else(|| "FILE".into());
            let chip_bg = if on_tinted { hsla(0.0, 0.0, 1.0, 0.14) } else { white_at(0.07) };
            let badge_bg = if on_tinted { hsla(0.0, 0.0, 1.0, 0.20) } else { c(honey()).opacity(0.18) };
            let badge_fg = if on_tinted { 0xffffff } else { honey() };
            let name_fg = if on_tinted { 0xf5f5f5 } else { ink2() };
            row = row.child(
                div()
                    .max_w(px(240.0))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(7.0))
                    .py(px(3.0))
                    .rounded(px(8.0))
                    .bg(chip_bg)
                    .child(
                        div()
                            .flex_none()
                            .px(px(4.0))
                            .py(px(0.5))
                            .rounded(px(4.0))
                            .bg(badge_bg)
                            .child(text(META, badge_fg).font_weight(FontWeight::SEMIBOLD).child(ext)),
                    )
                    .child(text(META, name_fg).min_w_0().truncate().child(name)),
            );
        }
        Some(row)
    }

    /// Renders the fullscreen image zoom lightbox modal when an inline thumbnail is clicked.
    pub(super) fn co_lightbox_modal(&self, cx: &mut Context<Self>) -> Option<Div> {
        let path = self.company.chat_search.lightbox_path.as_ref()?.clone();
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
        let (lw, lh) = bounded_image_size(&path, 920.0, 620.0, 160.0, (760.0, 500.0));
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
                        .max_h(relative(0.84))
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
                                .child(text(META, ink2()).min_w_0().truncate().child(name))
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
                        .child(img(PathBuf::from(path)).w(px(lw)).h(px(lh)).object_fit(ObjectFit::Contain)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ParsedQuote, bounded_image_size, extract_media_attachments, extract_quote_reply};

    #[test]
    fn parses_quote_reply_and_strips_attached_image_and_file_paths_from_prose() {
        let raw = "> Replying to Nam (#42): \"Fixed UTF-8 bug\"\n\nLooks great!\n\n[Attached files]\n- D:\\uploads\\shot.png\n- D:\\notes.md";
        let (q, body) = extract_quote_reply(raw);
        assert_eq!(q, Some(ParsedQuote { author: "Nam".into(), seq: 42, excerpt: "Fixed UTF-8 bug".into() }));
        let media = extract_media_attachments(body);
        assert_eq!(media.body, "Looks great!");
        assert_eq!(media.images, vec!["D:\\uploads\\shot.png"]);
        assert_eq!(media.files, vec!["D:\\notes.md"]);
    }

    #[test]
    fn strips_standalone_and_markdown_local_image_paths() {
        let raw = "Check this bug:\n![screen](C:\\Users\\tvmar\\.bytehive\\uploads\\paste-1.png)\nD:\\captures\\second.webp\nDone.";
        let media = extract_media_attachments(raw);
        assert_eq!(media.body, "Check this bug:\nDone.");
        assert_eq!(
            media.images,
            vec!["C:\\Users\\tvmar\\.bytehive\\uploads\\paste-1.png", "D:\\captures\\second.webp"]
        );
    }

    #[test]
    fn bounded_image_size_preserves_aspect_ratio_for_real_png_and_falls_back_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let png = tmp.path().join("wide.png");
        let img = image::RgbaImage::new(1200, 600);
        img.save(&png).unwrap();
        let (w, h) = bounded_image_size(png.to_str().unwrap(), 260.0, 165.0, 72.0, (260.0, 165.0));
        assert!((w - 260.0).abs() < 0.5 && (h - 130.0).abs() < 0.5, "got ({w}, {h})");
        assert_eq!(bounded_image_size("Z:\\missing\\nope.png", 260.0, 165.0, 72.0, (260.0, 165.0)), (260.0, 165.0));
    }
}
