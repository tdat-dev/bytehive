//! Dual Grok Bot (`--sand-*`) Dark & Light Design System extracted from Grok Bot desktop:
//! - Dark (`[data-sand-tone="dark"]`, default): `#161616` chat pane, `#0E0E0E` sidebar,
//!   `#121212` chrome, `#0B0B0B` rail, `#1F1F1F` elevated & agent bubbles, `#363638` user bubble,
//!   `#F5F5F5` primary ink, `#A8A8A8` secondary, `#8A8A8A` tertiary.
//! - Light (`:root` Sand Light): `#FFFFFF` chat pane, `#F5F5F5` sidebar, `#FCFCFC` chrome,
//!   `#EEEEEE` rail, `#F1F1F1` agent bubbles, `#1C1C1C` user bubble & primary ink.
//! - Uniform `28px` leading icon/avatar grid, `18px` iMessage bubble radius, `720px` chat column.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;

static DARK_MODE: AtomicBool = AtomicBool::new(true);

pub(super) fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

pub(super) fn set_dark_mode(dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
}

fn pick(dark: u32, light: u32) -> u32 {
    if is_dark() { dark } else { light }
}

/// `--sand-bg-pane`: main chat canvas (`#161616` dark / `#FFFFFF` light).
pub(super) fn ground() -> u32 {
    pick(0x161616, 0xffffff)
}
/// `--sand-bg-sidebar`: left channel & bot sidebar (`#0E0E0E` dark / `#F5F5F5` light).
pub(super) fn panel() -> u32 {
    pick(0x0e0e0e, 0xf5f5f5)
}
/// `--sand-bg-chrome`: top bar & collapsible Info Pane (`#121212` dark / `#FCFCFC` light).
pub(super) fn chrome() -> u32 {
    pick(0x121212, 0xfcfcfc)
}
/// Far-left Project Rail (`#0B0B0B` dark / `#EEEEEE` light).
pub(super) fn rail_bg() -> u32 {
    pick(0x0b0b0b, 0xeeeeee)
}
/// `--sand-bg-elevated`: cards, composer pill, popovers (`#1F1F1F` dark / `#FFFFFF` light).
pub(super) fn raised() -> u32 {
    pick(0x1f1f1f, 0xffffff)
}
/// `--sand-bg-elevated-hover` (`#28282A` dark / `#F1F1F1` light).
pub(super) fn over() -> u32 {
    pick(0x28282a, 0xf1f1f1)
}
/// `--sand-fill-bubble-agent` (`#1F1F1F` dark / `#F1F1F1` light).
pub(super) fn agent_bubble() -> u32 {
    pick(0x1f1f1f, 0xf1f1f1)
}
/// `--sand-fill-bubble-user` in group rooms (`#363638` dark / `#1C1C1C` light).
pub(super) fn user_bubble() -> u32 {
    pick(0x363638, 0x1c1c1c)
}
/// `--sand-text-primary` (`#F5F5F5` dark / `#1C1C1C` light).
pub(super) fn ink() -> u32 {
    pick(0xf5f5f5, 0x1c1c1c)
}
/// `--sand-text-secondary` (`#A8A8A8` dark / `#5F5F5F` light).
pub(super) fn ink2() -> u32 {
    pick(0xa8a8a8, 0x5f5f5f)
}
/// `--sand-text-tertiary` (`#8A8A8A` dark / `#7A7A7A` light).
pub(super) fn ink3() -> u32 {
    pick(0x8a8a8a, 0x7a7a7a)
}
/// `--sand-bg-warn-primary` (`#F69412` dark / `#DA830E` light).
pub(super) fn honey() -> u32 {
    pick(0xf69412, 0xda830e)
}
/// `--sand-bg-success-primary` (`#14C370` dark / `#10AB61` light).
pub(super) fn work() -> u32 {
    pick(0x14c370, 0x10ab61)
}
/// `--sand-bg-accent-primary` (`#4D9BFF` dark / `#1680F3` light).
pub(super) fn review() -> u32 {
    pick(0x4d9bff, 0x1680f3)
}
pub(super) fn stop() -> u32 {
    pick(0x6b6b70, 0x9e9e9e)
}
/// `--sand-bg-danger-primary` (`#FF6463` dark / `#E72E3B` light).
pub(super) fn danger() -> u32 {
    pick(0xff6463, 0xe72e3b)
}
/// Contrast ink drawn inside primary `#F5F5F5` (dark) or `#1C1C1C` (light) controls.
pub(super) fn on_primary() -> u32 {
    pick(0x161616, 0xffffff)
}

/// Grok Bot `--sand-fill-<hue>-bubble-user` Bot-Tint palette for 1-1 DMs & avatars.
pub(super) const BOT_TINTS: [u32; 7] = [
    0x126fd4, // blue
    0x0d9655, // green
    0x7845d7, // purple
    0xd2550a, // orange
    0xc82779, // magenta
    0x0e9886, // cyan
    0xcf2b35, // red
];

/// Maps any specialist name deterministically to a crisp Grok Bot Bot-Tint color.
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
/// `--sand-transcript-prose-bubble-radius: 18px`.
pub(super) const R_BUBBLE: f32 = 18.0;
/// Grok Bot centered conversation column width (`760-828px` desktop stage).
pub(super) const CHAT_COL_W: f32 = 800.0;
/// Far-left Project Switcher Rail width (`48px`).
pub(super) const PROJECT_RAIL_W: f32 = 48.0;
/// Collapsible Left Team Sidebar width (`280px`).
pub(super) const SIDE_W: f32 = 280.0;
/// How much of a card's foot may be out of sight before it counts as below.
pub(super) const CUT: f32 = 16.0;
/// Grok Bot Info Pane width (`320px`).
pub(super) const RAIL_W: f32 = 320.0;
pub(super) const RAIL_W_NARROW: f32 = 280.0;

pub(super) fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// `--sand-border-tertiary-translucent` (`#F5F5F514` dark / `#1C1C1C14` light).
pub(super) fn line() -> Hsla {
    if is_dark() { hsla(0.0, 0.0, 0.96, 0.08) } else { hsla(0.0, 0.0, 0.11, 0.08) }
}

/// `--sand-border-secondary-translucent` (`#F5F5F51F` dark / `#1C1C1C21` light).
pub(super) fn line_control() -> Hsla {
    if is_dark() { hsla(0.0, 0.0, 0.96, 0.14) } else { hsla(0.0, 0.0, 0.11, 0.13) }
}

/// Grok Bot translucent base mix (`#F5F5F5` at `alpha` in dark, `#1C1C1C` at `alpha` in light).
pub(super) fn white_at(alpha: f32) -> Hsla {
    if is_dark() { hsla(0.0, 0.0, 0.96, alpha) } else { hsla(0.0, 0.0, 0.11, alpha) }
}

/// `--sand-bg-danger-secondary`.
pub(super) fn danger_soft() -> Hsla {
    c(danger()).opacity(0.14)
}

/// `inset 0 0 0 1px`.
pub(super) fn ring(color: Hsla) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: true }
}

/// Subtle floating elevation shadow matching dark/light ground.
pub(super) fn lift() -> BoxShadow {
    let a = if is_dark() { 0.36 } else { 0.09 };
    BoxShadow { color: hsla(0.0, 0.0, 0.0, a), offset: point(px(0.0), px(4.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false }
}

/// Grok Bot (`--sand-font-size-*` & `--sand-line-height-*`) type scale.
pub(super) const META: (f32, f32, FontWeight) = (12.0, 16.0, FontWeight::NORMAL);
pub(super) const BODY: (f32, f32, FontWeight) = (14.5, 22.0, FontWeight::NORMAL);
pub(super) const ROW: (f32, f32, FontWeight) = (14.0, 20.0, FontWeight::MEDIUM);
pub(super) const LEAD: (f32, f32, FontWeight) = (15.0, 22.0, FontWeight::NORMAL);
pub(super) const TITLE: (f32, f32, FontWeight) = (17.0, 24.0, FontWeight::SEMIBOLD);
pub(super) const PAGE: (f32, f32, FontWeight) = (24.0, 32.0, FontWeight::SEMIBOLD);

/// Grok Bot pill buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Btn {
    Secondary,
    Primary,
    Danger,
}

pub(super) fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Btn, small: bool, off: bool) -> Stateful<Div> {
    let (bg, ink_c, hover_bg, hover_ink) = match kind {
        Btn::Secondary => (Some(white_at(0.07)), c(ink()), Some(white_at(0.13)), c(ink())),
        Btn::Primary => (
            Some(c(ink())),
            c(on_primary()),
            Some(c(if is_dark() { 0xdbdbdb } else { 0x363636 })),
            c(on_primary()),
        ),
        Btn::Danger => (None, c(danger()), Some(danger_soft()), c(danger())),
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
        .text_color(ink_c)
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

/// Elevated card (`RAISED` + `line()` hairline).
pub(super) fn card() -> Div {
    div().flex().flex_col().gap(px(S2)).p(px(S3)).rounded(px(R_CARD)).bg(c(raised())).shadow(vec![ring(line())])
}

/// Input frame (`GROUND` + `line_control()` hairline).
pub(super) fn field() -> Div {
    div().rounded(px(12.0)).bg(c(ground())).shadow(vec![ring(line_control())]).px(px(S2)).py(px(S2))
}

/// Text in one of Grok Bot's type scale steps.
pub(super) fn text(t: (f32, f32, FontWeight), tone: u32) -> Div {
    div().text_size(px(t.0)).line_height(px(t.1)).font_weight(t.2).text_color(c(tone))
}
