//! 1:1 Grok Bot (`--sand-*`) Light Design System extracted from Grok Bot desktop:
//! - Pure white chat pane (`#FFFFFF`), soft warm-grey sidebar (`#F5F5F5`), chrome (`#FCFCFC`)
//! - Crisp charcoal primary ink (`#1C1C1C`), soft iMessage-style agent bubbles (`#F1F1F1`),
//!   solid black (`#1C1C1C`) or Bot-Tinted vibrant user bubbles with pure white text (`#FFFFFF`)
//! - Exact Grok Bot typography (`12 / 13 / 14 / 15 / 17 / 22`), `18px` bubble radius,
//!   `280px` sidebar, `320px` collapsible right Info Pane.

use gpui_kit::*;

/// Exact `--sand-bg-pane` (`#FFFFFF`): pure white main chat canvas.
pub(super) const GROUND: u32 = 0xffffff;
/// Exact `--sand-bg-sidebar` (`#F5F5F5`): soft Apple-grey sidebar.
pub(super) const PANEL: u32 = 0xf5f5f5;
/// Exact `--sand-bg-chrome` (`#FCFCFC`): subtle top chrome & right Info Pane.
pub(super) const CHROME: u32 = 0xfcfcfc;
/// Exact `--sand-bg-elevated` (`#FFFFFF`): elevated cards, composer pill, popovers.
pub(super) const RAISED: u32 = 0xffffff;
/// Exact `--sand-bg-elevated-hover` / `--sand-fill-bubble-agent` (`#F1F1F1`).
pub(super) const OVER: u32 = 0xf1f1f1;
/// Exact `--sand-fill-bubble-agent` (`#1C1C1C0F` composited on `#FFFFFF` = `#F1F1F1`).
pub(super) const AGENT_BUBBLE: u32 = 0xf1f1f1;
/// Exact `--sand-fill-bubble-user` (`#1C1C1C`) with pure white text `#FFFFFF`.
pub(super) const USER_BUBBLE: u32 = 0x1c1c1c;
/// Exact `--sand-text-primary` (`#1C1C1C`).
pub(super) const INK: u32 = 0x1c1c1c;
/// Exact `--sand-text-secondary` (`#1C1C1CAD` on `#FFFFFF`).
pub(super) const INK_2: u32 = 0x5f5f5f;
/// Exact `--sand-text-tertiary` (`#1C1C1C8F` on `#FFFFFF`).
pub(super) const INK_3: u32 = 0x7a7a7a;
/// Exact `--sand-bg-warn-primary` (`#DA830E`).
pub(super) const HONEY: u32 = 0xda830e;
/// Exact `--sand-bg-success-primary` (`#10AB61`).
pub(super) const WORK: u32 = 0x10ab61;
/// Exact `--sand-bg-accent-primary` (`#1680F3`, Grok Bot official blue).
pub(super) const REVIEW: u32 = 0x1680f3;
pub(super) const STOP: u32 = 0x9e9e9e;
/// Exact `--sand-bg-danger-primary` (`#E72E3B`).
pub(super) const DANGER: u32 = 0xe72e3b;

/// Exact Grok Bot `--sand-fill-<hue>-bubble-user` Bot-Tint palette for 1-1 DMs & avatars.
pub(super) const BOT_TINTS: [u32; 7] = [
    0x126fd4, // blue
    0x0d9655, // green
    0x7442d1, // purple
    0xd2550a, // orange
    0xc82779, // magenta
    0x0d9381, // cyan
    0xc82532, // red
];

/// Maps any specialist's shirt hex or name deterministically to a crisp Grok Bot Bot-Tint color.
pub(super) fn bot_tint_for(seed: &str) -> u32 {
    let mut h: usize = 5381;
    for b in seed.bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as usize);
    }
    BOT_TINTS[h % BOT_TINTS.len()]
}

pub(super) const S1: f32 = 4.0;
pub(super) const S2: f32 = 8.0;
pub(super) const S3: f32 = 12.0;
pub(super) const S4: f32 = 16.0;
pub(super) const S6: f32 = 24.0;
pub(super) const R_CONTROL: f32 = 12.0;
pub(super) const R_CARD: f32 = 14.0;
pub(super) const R_PANEL: f32 = 16.0;
/// Exact `--sand-transcript-prose-bubble-radius: 18px`.
pub(super) const R_BUBBLE: f32 = 18.0;
/// Grok Bot centered conversation column width.
pub(super) const CHAT_COL_W: f32 = 720.0;
/// How much of a card's foot may be out of sight before it counts as below.
pub(super) const CUT: f32 = 16.0;
/// Exact Grok Bot Info Pane width (`IT.width = 320`).
pub(super) const RAIL_W: f32 = 320.0;
pub(super) const RAIL_W_NARROW: f32 = 280.0;

pub(super) fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Exact `--sand-border-tertiary-translucent` (`#1C1C1C14` = 8% charcoal hairline).
pub(super) fn line() -> Hsla {
    hsla(0.0, 0.0, 0.11, 0.08)
}

/// Exact `--sand-border-secondary-translucent` (`#1C1C1C1F` = 12% charcoal control ring).
pub(super) fn line_control() -> Hsla {
    hsla(0.0, 0.0, 0.11, 0.13)
}

/// Exact Grok Bot subtle charcoal fill (`#1C1C1C` at `alpha`) — replaces dark-mode white fills.
pub(super) fn white_at(alpha: f32) -> Hsla {
    hsla(0.0, 0.0, 0.11, alpha)
}

/// `--sand-bg-danger-secondary` (`#FB2B3E17`).
pub(super) fn danger_soft() -> Hsla {
    c(DANGER).opacity(0.11)
}

/// `inset 0 0 0 1px`.
pub(super) fn ring(color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: true }
}

/// Exact Grok Bot soft light-mode floating shadow (`--sand-shadow-popover-ambient`).
pub(super) fn lift() -> BoxShadow {
    BoxShadow { color: hsla(0.0, 0.0, 0.11, 0.09), offset: point(px(0.0), px(4.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false }
}

/// Exact Grok Bot (`--sand-font-size-*` & `--sand-line-height-*`) type scale.
pub(super) const META: (f32, f32, FontWeight) = (12.0, 16.0, FontWeight::NORMAL);
pub(super) const BODY: (f32, f32, FontWeight) = (14.5, 22.0, FontWeight::NORMAL);
pub(super) const ROW: (f32, f32, FontWeight) = (14.0, 20.0, FontWeight::MEDIUM);
pub(super) const LEAD: (f32, f32, FontWeight) = (15.0, 22.0, FontWeight::NORMAL);
pub(super) const TITLE: (f32, f32, FontWeight) = (17.0, 24.0, FontWeight::SEMIBOLD);
pub(super) const PAGE: (f32, f32, FontWeight) = (24.0, 32.0, FontWeight::SEMIBOLD);

/// Grok Bot pill buttons: Primary (`#1C1C1C` fill, `#FFFFFF` ink), Secondary (`#1C1C1C0F` fill, `#1C1C1C` ink), Danger (`#E72E3B`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Btn {
    Secondary,
    Primary,
    Danger,
}

pub(super) fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Btn, small: bool, off: bool) -> Stateful<Div> {
    let (bg, ink, hover_bg, hover_ink) = match kind {
        Btn::Secondary => (Some(white_at(0.06)), c(INK), Some(white_at(0.11)), c(INK)),
        Btn::Primary => (Some(c(0x1c1c1c)), c(0xffffff), Some(c(0x363636)), c(0xffffff)),
        Btn::Danger => (None, c(DANGER), Some(danger_soft()), c(DANGER)),
    };
    let mut b = div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(if small { S1 } else { S2 }))
        .h(px(if small { 26.0 } else { 32.0 }))
        .px(px(if small { 10.0 } else { 14.0 }))
        .rounded_full()
        .text_size(px(if small { 12.0 } else { 13.0 }))
        .line_height(px(18.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .whitespace_nowrap()
        .child(label.into());
    if let Some(bg) = bg {
        b = b.bg(bg);
    }
    if off {
        return b.opacity(0.45);
    }
    b.cursor_pointer().hover(move |s| {
        let s = s.text_color(hover_ink);
        match hover_bg {
            Some(h) => s.bg(h),
            None => s,
        }
    })
}

/// Clean elevated card on `#FFFFFF` with subtle `#1C1C1C14` hairline.
pub(super) fn card() -> Div {
    div().flex().flex_col().gap(px(S2)).p(px(S3)).rounded(px(R_CARD)).bg(c(RAISED)).shadow(vec![ring(line())])
}

/// Input frame on `#FFFFFF` with `#1C1C1C1F` hairline.
pub(super) fn field() -> Div {
    div().rounded(px(12.0)).bg(c(GROUND)).shadow(vec![ring(line_control())]).px(px(S2)).py(px(S2))
}

/// Text in one of Grok Bot's type scale steps.
pub(super) fn text(t: (f32, f32, FontWeight), tone: u32) -> Div {
    div().text_size(px(t.0)).line_height(px(t.1)).font_weight(t.2).text_color(c(tone))
}
