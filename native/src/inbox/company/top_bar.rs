//! Edge-anchored Team Workspace top bar (`co_bar`):
//! - Left cluster: `48px` rail-aligned sidebar toggle (in Chat), optional project breadcrumb
//!   when the sidebar is hidden or in non-Chat tabs, and `Chat | Team | Brain | 3D` mode tabs.
//! - Center: calm, unobstructed window drag region.
//! - Right cluster: Theme (`Dark`/`Light`) + `Details` toggle flush before Windows caption buttons.

use super::look::*;
use super::state::{RightPanel, TeamTab};
use super::*;

/// Shows the active project breadcrumb in the top bar only when the sidebar workspace header
/// is not visible (`sidebar_hidden` or non-Chat tabs), avoiding duplicated project titles.
pub(super) fn show_top_bar_project_crumb(active_tab: TeamTab, sidebar_hidden: bool) -> bool {
    active_tab != TeamTab::Workspace || sidebar_hidden
}

impl Inbox {
    /// Edge-anchored top bar with `.occlude()` on every interactive control so the center
    /// drag region remains clean while clicks never turn into accidental window drags.
    pub(super) fn co_bar(&self, needs: usize, at_floor: Option<String>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let active_tab = self.company.page_tab;
        let sidebar_hidden = self.company.sidebar_hidden;
        let dark = is_dark();
        let right_on = self.company.right_open || needs > 0 || !matches!(self.company.right_panel, RightPanel::Decisions);
        let tab_pill = |id: &'static str, label: &'static str, target: TeamTab| {
            let on = active_tab == target;
            div()
                .id(id)
                .occlude()
                .cursor_pointer()
                .flex()
                .items_center()
                .h(px(28.0))
                .px(px(11.0))
                .rounded_full()
                .text_size(px(12.5))
                .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(c(if on { ink() } else { ink3() }))
                .when(on, |d| d.bg(white_at(0.11)))
                .when(!on, |d| d.hover(|h| h.bg(white_at(0.05)).text_color(c(ink2()))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.company.page_tab = target;
                    cx.notify();
                }))
                .child(label)
        };
        let hairline = || div().flex_none().w(px(1.0)).h(px(16.0)).bg(line_control());
        let proj_label = self
            .co_active_dir()
            .as_deref()
            .map(crate::fleet::project_of)
            .unwrap_or_else(|| "ByteHive".into());

        let tabs = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded_full()
            .bg(white_at(0.06))
            .child(tab_pill("co-tab-ws", "Chat", TeamTab::Workspace))
            .child(tab_pill("co-tab-studio", "Team", TeamTab::Studio))
            .child(tab_pill("co-tab-brain", "Brain", TeamTab::Brain))
            .child(tab_pill("co-tab-3d", "3D", TeamTab::Office3d));

        let mut left = div().flex_none().min_w_0().h_full().flex().items_center();
        if active_tab == TeamTab::Workspace {
            left = left
                .child(
                    div()
                        .flex_none()
                        .w(px(PROJECT_RAIL_W))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .id("co-toggle-sidebar")
                                .occlude()
                                .cursor_pointer()
                                .size(px(28.0))
                                .rounded(px(8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(if sidebar_hidden { white_at(0.08) } else { white_at(0.0) })
                                .hover(|h| h.bg(white_at(0.08)))
                                .tooltip(tip(if sidebar_hidden { "Show sidebar" } else { "Collapse sidebar" }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.sidebar_hidden = !this.company.sidebar_hidden;
                                    cx.notify();
                                }))
                                .child(icon("panel-left", 14.5, c(if sidebar_hidden { ink() } else { ink2() }))),
                        ),
                )
                .child(hairline())
                .child(div().w(px(12.0)).flex_none());
        } else {
            left = left.pl(px(14.0));
        }

        if show_top_bar_project_crumb(active_tab, sidebar_hidden) {
            let crumb = match at_floor {
                Some(name) => div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .max_w(px(200.0))
                    .child(
                        div()
                            .id("co-building")
                            .occlude()
                            .flex_none()
                            .cursor_pointer()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(ink2()))
                            .hover(|d| d.text_color(c(ink())))
                            .tooltip(tip("Back to the building (Esc)"))
                            .on_click(cx.listener(|this, _, _, cx| this.co_level(crate::office3d::layout::Level::Building, cx)))
                            .child(words::COMPANY),
                    )
                    .child(div().flex_none().px(px(5.0)).flex().items_center().child(icon("chevron-right", 12.0, c(ink3()))))
                    .child(text(ROW, ink()).truncate().child(name)),
                None => div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .max_w(px(160.0))
                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(proj_label)),
            };
            left = left.child(crumb).child(div().px(px(10.0)).flex().items_center().child(hairline()));
        }
        left = left.child(tabs);

        let right = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(4.0))
            .child(
                div()
                    .id("co-toggle-theme")
                    .group("co-tb-theme")
                    .occlude()
                    .cursor_pointer()
                    .size(px(28.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|h| h.bg(white_at(0.08)))
                    .tooltip(tip(if dark { "Switch to Light mode" } else { "Switch to Dark mode" }))
                    .on_click(cx.listener(|this, _, _, cx| this.co_toggle_dark_mode(cx)))
                    .child(
                        svg()
                            .path(if dark { "icons/sun.svg" } else { "icons/moon.svg" })
                            .size(px(14.5))
                            .flex_none()
                            .text_color(c(ink2()))
                            .group_hover("co-tb-theme", |s| s.text_color(c(ink()))),
                    ),
            )
            .when(active_tab == TeamTab::Workspace, |d| {
                let details_tip = if needs > 0 {
                    format!("Toggle Details ({needs} pending)")
                } else {
                    "Toggle Details".to_string()
                };
                d.child(
                    div()
                        .id("co-bar-decisions")
                        .group("co-tb-details")
                        .occlude()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(28.0))
                        .when(needs == 0, |b| b.w(px(28.0)))
                        .when(needs > 0, |b| b.px(px(8.0)).gap(px(5.0)))
                        .rounded(px(8.0))
                        .bg(if needs > 0 {
                            c(honey()).opacity(0.14)
                        } else if right_on {
                            white_at(0.09)
                        } else {
                            white_at(0.0)
                        })
                        .hover(|h| h.bg(if needs > 0 { c(honey()).opacity(0.22) } else { white_at(0.08) }))
                        .tooltip(tip(details_tip))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.company.right_open = !this.company.right_open;
                            if !this.company.right_open {
                                this.company.right_panel = RightPanel::Decisions;
                            }
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path("icons/panel-right.svg")
                                .size(px(14.5))
                                .flex_none()
                                .text_color(c(if needs > 0 { honey() } else if right_on { ink() } else { ink2() }))
                                .group_hover("co-tb-details", |s| s.text_color(c(if needs > 0 { honey() } else { ink() }))),
                        )
                        .when(needs > 0, |pill| {
                            pill.child(text(META, honey()).font_weight(FontWeight::SEMIBOLD).child(format!("{needs}")))
                        }),
                )
            });

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(44.0))
            .pr(px(148.0))
            .bg(c(chrome()))
            .border_b_1()
            .border_color(line())
            .window_control_area(WindowControlArea::Drag)
            .child(left)
            .child(div().flex_1().min_w(px(16.0)).h_full())
            .child(right)
            .child(div().absolute().top_0().right_0().child(if dark { chrome::window_buttons() } else { chrome::window_buttons_light() }))
    }
}

#[cfg(test)]
mod tests {
    use super::{TeamTab, show_top_bar_project_crumb};

    #[test]
    fn project_crumb_hides_only_when_chat_sidebar_is_open() {
        assert!(!show_top_bar_project_crumb(TeamTab::Workspace, false));
        assert!(show_top_bar_project_crumb(TeamTab::Workspace, true));
        assert!(show_top_bar_project_crumb(TeamTab::Studio, false));
        assert!(show_top_bar_project_crumb(TeamTab::Brain, false));
        assert!(show_top_bar_project_crumb(TeamTab::Office3d, false));
    }
}
