//! The Company page, dressed as the Inbox: the same top bar (Home, a headline,
//! the way back to the Inbox), the floors in one panel with the job box at its
//! foot, the rail in another beside it, and the Inbox's dock below. A short or
//! narrow window gives the box its own row under the rail, which then scrolls
//! as one.

use super::look::*;
use super::state::{RightPanel, TeamTab};
use super::*;

/// How much of the job box's reach the picture moves over for (shell.ts JOB_BOX_SHARE).
const JOB_BOX_SHARE: f32 = 0.38;

impl Inbox {
    pub(in crate::inbox) fn company_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.co_sync_theme(cx);
        self.co_ensure_projects();
        self.company.doc_order.set(0);
        let chat_focus = self.company.chat_focus.get_or_insert_with(|| cx.focus_handle()).clone();
        if !self.company.key_interceptor_installed {
            self.company.key_interceptor_installed = true;
            let weak = cx.entity().downgrade();
            let sub = cx.intercept_keystrokes(move |ev: &KeystrokeEvent, window, cx| {
                let handled = weak.update(cx, |this, cx| this.co_intercept_keystroke(ev, window, cx)).unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            });
            self.company.subs.push(sub);
        }
        if self.company.ask.is_none() {
            let ask = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10).submit_on_enter(true));
            let sub = cx.subscribe_in(&ask, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { secondary: false, shift: false } => this.co_submit_composer(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
            self.company.subs.push(sub);
            self.company.ask = Some(ask);
        }
        let snap = self.company_snapshot(cx);
        let size = window.viewport_size();
        let narrow = size.width < px(1000.0);
        let short = size.height < px(640.0);
        let compact = narrow || short;
        let rail_w = if narrow { RAIL_W_NARROW } else { RAIL_W };
        let first_floor = snap.model.as_ref().and_then(|m| m.floors.first().map(|f| f.name.clone()));
        self.co_hint(first_floor.as_deref(), window, cx);
        let key = (size, snap.model.as_ref().map_or(0, |m| m.needs.len()));
        if self.company.laid_out != key {
            self.company.laid_out = key;
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }

        let (missions, roles, rooms, channels, kanban) = self
            .co_active_engine()
            .map(|e| {
                let v = e.view();
                (v.missions, v.roles, v.rooms, v.channels, v.kanban)
            })
            .unwrap_or_default();

        if self.company.page_tab == TeamTab::Workspace
            && let Some(active_rid) = self.co_active_room_id()
            && let Some(latest) = rooms.get(&active_rid).map(|r| r.latest_seq())
        {
            self.co_mark_room_seen(&active_rid, latest);
        }

        // A confirm or a menu for a job that has gone goes with it.
        if let Some(m) = &snap.model {
            let gone = |id: &Option<String>| id.as_ref().is_some_and(|id| !m.jobs.iter().any(|j| &j.id == id));
            if gone(&self.company.confirm) {
                self.company.confirm = None;
            }
            if gone(&self.company.menu) {
                self.company.menu = None;
            }
        }
        let confirm = snap.model.as_ref().and_then(|m| self.co_confirm(m, cx));
        let needs = snap.model.as_ref().map_or(0, |m| m.needs.len());
        let tab = self.company.page_tab;
        let office3d = tab == TeamTab::Office3d && (crate::office3d::view::demo_wanted() || (snap.model.is_some() && office::office3d_on()));
        let at_floor = match (&self.company.level3d, &snap.model) {
            (crate::office3d::layout::Level::Floor(id), Some(m)) if office3d => m.floors.iter().find(|f| &f.id == id).map(|f| f.name.clone()),
            _ => None,
        };

        let has_project = self.co_active_dir().is_some();
        let tab_body: AnyElement = if !has_project && self.company.demo.is_none() {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .p(px(S6))
                .bg(c(ground()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(S3))
                .child(text(PAGE, ink()).child("One Project, One Dedicated Team"))
                .child(text(LEAD, ink2()).child("Open a project folder to start its own Grok Bot-style team chat and roster."))
                .child(button("co-empty-open-proj", "+ Open Project Folder", Btn::Primary, false, false).on_click(cx.listener(|this, _, window, cx| this.co_pick_project(window, cx))))
                .into_any_element()
        } else {
            match tab {
            TeamTab::Studio => self.co_studio(roles, window, cx),
            TeamTab::Brain => self.co_brain(window, cx),
            TeamTab::Workspace => {
                let left_and_center: AnyElement = match &snap.model {
                    Some(m) => self.co_workspace(m, &missions, &roles, &rooms, &channels, &kanban, compact, cx),
                    None => div()
                        .flex_1()
                        .min_w_0()
                        .bg(c(ground()))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(text(BODY, ink2()).child(snap.note.clone().unwrap_or_else(|| words::STARTING.into())))
                        .into_any_element(),
                };
                let inspecting = !matches!(self.company.right_panel, RightPanel::Decisions);
                // Grok Bot Info Pane (`320px`, closed by default).
                let show_right = inspecting || self.company.right_open || needs > 0;
                let mut row = div().flex().flex_1().min_w_0().min_h_0().child(left_and_center);
                if show_right {
                    let right_tabs = div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .h(px(52.0))
                        .px(px(S3))
                        .border_b_1()
                        .border_color(line())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(button("co-rt-dec", if needs > 0 { format!("Decisions ({needs})") } else { "Details".into() }, if !inspecting { Btn::Primary } else { Btn::Secondary }, true, false).on_click(cx.listener(|this, _, _, cx| {
                                    this.company.right_panel = RightPanel::Decisions;
                                    cx.notify();
                                })))
                                .when(inspecting, |r| r.child(button("co-rt-ins", "Inspector", Btn::Primary, true, false))),
                        )
                        .child(
                            div()
                                .id("co-rt-hide")
                                .cursor_pointer()
                                .size(px(26.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|h| h.bg(white_at(0.08)))
                                .tooltip(tip("Close Info Pane"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.right_open = false;
                                    this.company.right_panel = RightPanel::Decisions;
                                    cx.notify();
                                }))
                                .child(icon("x", 13.5, c(ink2()))),
                        );
                    let mut side = div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(rail_w))
                        .min_h_0()
                        .bg(c(chrome()))
                        .border_l_1()
                        .border_color(line())
                        .overflow_hidden()
                        .child(right_tabs);
                    if inspecting
                        && let Some(m) = &snap.model
                    {
                        side = side.child(self.co_inspector(m, cx));
                    } else {
                        let rail = self.co_rail(&snap, compact, cx).p(px(S4)).flex_1().min_h_0();
                        if compact {
                            let below = self.co_rail_below(cx);
                            side = side
                                .child(
                                    div()
                                        .id("co-rail-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .track_scroll(&self.company.rail_scroll)
                                        .on_scroll(cx.listener(|_, _, window, cx| {
                                            cx.notify();
                                            cx.on_next_frame(window, |_, _, cx| cx.notify());
                                        }))
                                        .child(rail),
                                )
                                .children(below);
                        } else {
                            side = side.child(rail.overflow_hidden());
                        }
                    }
                    row = row.child(side);
                }
                row.into_any_element()
            }
            TeamTab::Office3d => {
                let floors = match &snap.model {
                    _ if crate::office3d::spike::wanted() => div()
                        .relative()
                        .size_full()
                        .child(crate::office3d::spike::view())
                        .child(text(META, ink2()).absolute().top(px(S3)).left(px(S4)).child(crate::office3d::spike::line()))
                        .into_any_element(),
                    _ if crate::office3d::view::demo_wanted() => div()
                        .relative()
                        .size_full()
                        .child(crate::office3d::view::demo())
                        .child(text(META, ink2()).absolute().top(px(S3)).left(px(S4)).child(crate::office3d::view::line()))
                        .into_any_element(),
                    Some(m) if office3d => self.co_office3d(m, window, cx),
                    Some(m) => self.co_floors(m, cx),
                    None => text(BODY, ink2()).p(px(S4)).child(snap.note.clone().unwrap_or_else(|| words::STARTING.into())).into_any_element(),
                };
                let job_box = self.co_job_box(snap.model.as_ref(), compact, cx);
                let panel = || div().flex().flex_col().min_h_0().my(px(S3)).rounded(px(R_PANEL)).bg(c(panel())).shadow(vec![ring(line())]).overflow_hidden();
                let mut stage = panel().relative().flex_1().min_w_0().ml(px(12.0)).child(div().flex_1().min_h_0().child(floors));
                let mut side = panel().flex_none().w(px(rail_w)).mx(px(16.0));
                let rail = self.co_rail(&snap, compact, cx).p(px(S4)).flex_1().min_h_0();
                if compact {
                    let below = self.co_rail_below(cx);
                    side = side.child(div().id("co-rail-scroll").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.company.rail_scroll).child(rail)).children(below);
                    if let Some(b) = job_box {
                        side = side.child(div().flex_none().px(px(S4)).py(px(S3)).border_t_1().border_color(line()).child(b));
                    }
                } else {
                    side = side.child(rail.overflow_hidden());
                    if let Some(b) = job_box {
                        let w = (size.width.as_f32() * 0.32).clamp(300.0, 460.0);
                        let card = div().w(px(w)).p(px(S4)).rounded(px(R_CARD)).bg(c(raised())).shadow(vec![ring(line()), lift()]).child(b);
                        if office3d {
                            crate::office3d::view::set_clear(((S4 + w) * JOB_BOX_SHARE) as f64);
                            stage = stage.child(div().absolute().left(px(S4)).bottom(px(S4)).occlude().child(card));
                        } else {
                            stage = stage.child(div().flex_none().px(px(S4)).pb(px(S4)).child(card));
                        }
                    } else if office3d {
                        crate::office3d::view::set_clear(0.0);
                    }
                }
                div().flex().flex_1().min_h_0().child(stage).child(side).into_any_element()
            }
            }
        };
        let main_row = div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(self.co_project_rail(cx))
            .child(tab_body)
            .into_any_element();

        let chat_menu = self.co_chat_context_menu(window, cx);
        let lightbox = self.co_lightbox_modal(cx);
        let channel_modal = snap.model.as_ref().and_then(|m| self.co_channel_create_modal(m, cx));
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(ground()))
            .text_color(c(ink()))
            .font_family("Geist")
            .track_focus(&chat_focus)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.co_stage_paths(paths.paths(), Some(window), cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.company.menu.take().is_some() || this.company.chat_menu.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(gpui_kit::base::TextSelectionLayer)
            .child(self.co_bar(needs, at_floor, cx))
            .child(main_row)
            .children(confirm)
            .children(chat_menu)
            .children(lightbox)
            .children(channel_modal)
            .into_any_element()
    }

    /// At a person's desk, the crumb back: Company › their name.
    pub(in crate::inbox) fn co_crumb(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.company.desk.as_deref()?;
        let seat = self.fleet.focused_seat().filter(|s| s.spec.person.as_deref() == Some(id))?;
        let back = button("co-crumb", words::COMPANY, Btn::Secondary, false, false)
            .occlude()
            .tooltip(tip(words::BACK_TIP))
            .on_click(cx.listener(|this, _, window, cx| this.open_company(window, cx)));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S1))
                .ml(px(S3))
                .child(back)
                .child(icon("chevron-right", 12.5, c(ink3())))
                .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(seat.spec.name.clone()))
                .into_any_element(),
        )
    }

    /// Minimal Grok-style top bar: sidebar toggle + project title | clean centered tabs | Theme + Details.
    fn co_bar(&self, needs: usize, at_floor: Option<String>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                .px(px(12.0))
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
        let proj_label = self
            .co_active_dir()
            .as_deref()
            .map(crate::fleet::project_of)
            .unwrap_or_else(|| "ByteHive".into());

        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(44.0))
            .pl(px(12.0))
            .pr(px(144.0))
            .bg(c(chrome()))
            .border_b_1()
            .border_color(line())
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .w_0()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(active_tab == TeamTab::Workspace, |d| {
                        d.child(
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
                        )
                    })
                    .child(match at_floor {
                        Some(name) => div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .child(
                                div()
                                    .id("co-building")
                                    .occlude()
                                    .flex_none()
                                    .cursor_pointer()
                                    .text_size(px(14.0))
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
                            .gap(px(6.0))
                            .min_w_0()
                            .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).truncate().child(proj_label)),
                    }),
            )
            .child(
                div()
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
                    .child(tab_pill("co-tab-3d", "3D", TeamTab::Office3d)),
            )
            .child(
                div()
                    .w_0()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("co-toggle-theme")
                            .occlude()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .h(px(28.0))
                            .px(px(10.0))
                            .rounded_full()
                            .bg(white_at(0.06))
                            .hover(|h| h.bg(white_at(0.12)))
                            .tooltip(tip(if dark { "Switch to Grok Bot Light Mode" } else { "Switch to Grok Bot Dark Mode" }))
                            .on_click(cx.listener(|this, _, _, cx| this.co_toggle_dark_mode(cx)))
                            .child(text(META, ink2()).child(if dark { "Dark" } else { "Light" })),
                    )
                    .when(active_tab == TeamTab::Workspace, |d| {
                        d.child(
                            div()
                                .id("co-bar-decisions")
                                .occlude()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .h(px(28.0))
                                .px(px(11.0))
                                .rounded_full()
                                .bg(if needs > 0 {
                                    c(honey()).opacity(0.16)
                                } else if right_on {
                                    white_at(0.11)
                                } else {
                                    white_at(0.06)
                                })
                                .hover(|h| h.bg(white_at(0.12)))
                                .tooltip(tip("Toggle Info & Decisions pane"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.company.right_open = !this.company.right_open;
                                    if !this.company.right_open {
                                        this.company.right_panel = RightPanel::Decisions;
                                    }
                                    cx.notify();
                                }))
                                .when(needs > 0, |pill| pill.child(div().size(px(6.5)).rounded_full().bg(c(honey()))))
                                .child(text(META, if needs > 0 { honey() } else { ink2() }).child(if needs > 0 { format!("{needs} pending") } else { "Details".into() })),
                        )
                    }),
            )
            .child(div().absolute().top_0().right_0().child(if dark { chrome::window_buttons() } else { chrome::window_buttons_light() }))
    }
}
