//! Per-project Isolated Team Switcher:
//! - Far-left vertical Project Rail (Slack/Discord workspace switcher): each project
//!   folder gets its own completely isolated Team (CEO, specialists, Team Brain,
//!   Role Packs, Chat rooms, and Missions).
//! - Compact single-project header inside the Team Sidebar showing ONLY the active project.

use super::chat_header::HEADER_H;
use super::look::*;
use super::model::{OfficeFloor, OfficeModel, OfficeState};
use super::workspace::person_initials;
use super::*;

const RAIL_TILE_PALETTE: [u32; 7] = [0x1680f3, 0x10ab61, 0x8351e4, 0xee620d, 0xe52f8b, 0x10a693, 0xe72e3b];

fn project_accent(name: &str) -> u32 {
    let mut h: usize = 5381;
    for b in name.bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as usize);
    }
    RAIL_TILE_PALETTE[h % RAIL_TILE_PALETTE.len()]
}

impl Inbox {
    /// Each project's isolated Engine owns only its own single floor.
    pub(super) fn co_active_floor<'a>(&self, m: &'a OfficeModel) -> Option<&'a OfficeFloor> {
        m.floors.first()
    }

    /// Far-left slim vertical Project Switcher Rail (`48px`): 1 tile = 1 isolated Project Team.
    /// Top inset (`10px`) centers the first `32px` tile at `y = 26px`, optically aligned with the
    /// `52px` sidebar workspace header and `52px` room header beside it.
    pub(super) fn co_project_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let active_dir = self.co_active_dir();
        let mut rail = div()
            .id("co-project-rail")
            .flex_none()
            .w(px(PROJECT_RAIL_W))
            .pt(px(10.0))
            .pb(px(12.0))
            .bg(c(rail_bg()))
            .border_r_1()
            .border_color(line())
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .overflow_y_scroll();

        for (idx, dir) in self.company.project_list.iter().enumerate() {
            let name = crate::fleet::project_of(dir);
            let accent = project_accent(&name);
            let init = person_initials(&name, false);
            let selected = active_dir.as_deref().is_some_and(|cur| crate::presets::same_folder(cur, dir));
            let working = self.co_project_working_count(dir, cx);
            let dir_click = dir.clone();
            let tip_text = if working > 0 {
                format!("{name} ({dir}) - {working} working")
            } else {
                format!("{name} ({dir})")
            };

            rail = rail.child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(selected, |wrap| {
                        wrap.child(
                            div()
                                .absolute()
                                .left_0()
                                .w(px(3.0))
                                .h(px(20.0))
                                .rounded_r(px(3.0))
                                .bg(c(ink())),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("co-prail-{idx}")))
                            .relative()
                            .size(px(32.0))
                            .rounded(px(if selected { 10.0 } else { 16.0 }))
                            .bg(c(accent))
                            .opacity(if selected { 1.0 } else { 0.76 })
                            .when(selected, |d| d.shadow(vec![ring(hsla(0.0, 0.0, 1.0, 0.20))]))
                            .cursor_pointer()
                            .when(!selected, |d| d.hover(|h| h.opacity(1.0).rounded(px(11.0))))
                            .tooltip(tip(tip_text))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_switch_project(dir_click.clone(), cx)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(0xffffff))
                            .child(init)
                            .when(working > 0, |tile| {
                                tile.child(
                                    div()
                                        .absolute()
                                        .top(px(-2.0))
                                        .right(px(-2.0))
                                        .size(px(9.0))
                                        .rounded_full()
                                        .bg(c(work()))
                                        .shadow(vec![ring(c(rail_bg()))]),
                                )
                            }),
                    ),
            );
        }

        if !self.company.project_list.is_empty() {
            rail = rail.child(div().flex_none().w(px(20.0)).h(px(1.0)).my(px(2.0)).bg(line_control()));
        }

        rail = rail.child(
            div()
                .id("co-prail-add")
                .size(px(32.0))
                .rounded_full()
                .bg(white_at(0.06))
                .shadow(vec![ring(line_control())])
                .cursor_pointer()
                .hover(|h| h.rounded(px(10.0)).bg(white_at(0.12)))
                .tooltip(tip("Open another project folder (gets its own isolated Team)"))
                .on_click(cx.listener(|this, _, window, cx| this.co_pick_project(window, cx)))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("plus", 15.0, c(ink2()))),
        );

        rail.into_any_element()
    }

    /// Top-of-sidebar Workspace Switcher (`52px` header row aligned with the room header hairline)
    /// with a downward-opening dropdown to switch, close, or open isolated project teams.
    pub(super) fn co_project_switcher(&self, m: &OfficeModel, cx: &mut Context<Self>) -> Div {
        let active_dir = self.co_active_dir();
        let proj_title = active_dir.as_deref().map(crate::fleet::project_of).unwrap_or_else(|| "Select project".into());
        let specialists_count: usize = m.floors.iter().map(|f| f.people.len()).sum();
        let working_people = m.floors.iter().flat_map(|f| f.people.iter()).filter(|p| p.state == OfficeState::Working).count()
            + usize::from(m.founder.as_ref().is_some_and(|f| f.state == OfficeState::Working));

        let sub = if active_dir.is_none() {
            "No project open".to_string()
        } else if working_people > 0 {
            format!("{specialists_count} specialists · {working_people} working")
        } else {
            format!("{specialists_count} specialists · Isolated team")
        };

        let open = self.company.project_menu;
        let trigger = div()
            .id("co-proj-switch-btn")
            .w_full()
            .min_w_0()
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(9.0))
            .when(open, |d| d.bg(white_at(0.08)))
            .when(!open, |d| d.hover(|h| h.bg(white_at(0.06))))
            .tooltip(tip("Switch or manage isolated project teams"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.company.project_menu = !this.company.project_menu;
                this.company.ai_picker = None;
                this.company.room_menu = false;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().flex_none().size(px(6.5)).rounded_full().bg(c(if working_people > 0 { work() } else { ink3() })))
                            .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(proj_title)),
                    )
                    .child(text(META, ink3()).truncate().child(sub)),
            )
            .child(
                div()
                    .flex_none()
                    .size(px(22.0))
                    .rounded(px(6.0))
                    .bg(if open { white_at(0.09) } else { white_at(0.04) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(if open { "chevron-up" } else { "chevron-down" }, 12.5, c(ink2()))),
            );

        let mut wrap = div()
            .flex_none()
            .w_full()
            .when(open, |d| d.border_b_1().border_color(line()))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(HEADER_H))
                    .px(px(12.0))
                    .when(!open, |d| d.border_b_1().border_color(line()))
                    .flex()
                    .items_center()
                    .child(trigger),
            );

        if open {
            let mut list = div().flex().flex_col().gap(px(3.0));
            for (idx, dir) in self.company.project_list.iter().enumerate() {
                let name = crate::fleet::project_of(dir);
                let accent = project_accent(&name);
                let is_cur = active_dir.as_deref().is_some_and(|cur| crate::presets::same_folder(cur, dir));
                let dir_click = dir.clone();
                let dir_rm = dir.clone();
                let working = self.co_project_working_count(dir, cx);
                list = list.child(
                    div()
                        .id(SharedString::from(format!("co-proj-item-{idx}")))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .when(is_cur, |d| d.bg(white_at(0.09)).shadow(vec![ring(line_control())]))
                        .when(!is_cur, |d| d.hover(|h| h.bg(white_at(0.06))))
                        .on_click(cx.listener(move |this, _, _, cx| this.co_switch_project(dir_click.clone(), cx)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().flex_none().size(px(8.0)).rounded_full().bg(c(accent)))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(text(ROW, if is_cur { ink() } else { ink2() }).truncate().child(name))
                                        .child(text(META, ink3()).truncate().child(dir.clone())),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .when(is_cur, |d| d.child(icon("check", 12.0, c(work()))))
                                .when(working > 0, |d| d.child(div().size(px(6.5)).rounded_full().bg(c(work()))))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("co-proj-rm-{idx}")))
                                        .cursor_pointer()
                                        .size(px(20.0))
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .tooltip(tip("Close project from rail (keeps saved team data on disk)"))
                                        .hover(|h| h.bg(danger_soft()))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                        .on_click(cx.listener(move |this, _, _, cx| this.co_close_project(&dir_rm, cx)))
                                        .child(icon("x", 11.5, c(ink3()))),
                                ),
                        ),
                );
            }
            if self.company.project_list.is_empty() {
                list = list.child(text(META, ink3()).px(px(6.0)).child("No projects open yet."));
            }
            wrap = wrap.child(
                div()
                    .px(px(12.0))
                    .pb(px(10.0))
                    .child(
                        card()
                            .p(px(S2))
                            .bg(c(raised()))
                            .shadow(vec![ring(line_control()), lift()])
                            .gap(px(6.0))
                            .child(text(META, ink3()).font_weight(FontWeight::MEDIUM).px(px(4.0)).child("Switch project team"))
                            .child(div().id("co-proj-list").max_h(px(210.0)).overflow_y_scroll().child(list))
                            .child(
                                div()
                                    .pt(px(4.0))
                                    .border_t_1()
                                    .border_color(line())
                                    .child(
                                        button("co-pick-project", "+ Open Project Folder", Btn::Primary, true, false)
                                            .w_full()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.company.project_menu = false;
                                                this.co_pick_project(window, cx);
                                            })),
                                    ),
                            ),
                    ),
            );
        }

        wrap
    }
}
