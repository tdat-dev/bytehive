//! Dynamic Custom Group Channel (`ch-<slug>`) creation modal, channel room view,
//! and inline header Manage popover (rename, edit members, archive, delete).

use std::collections::{BTreeMap, HashSet};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;

use crate::company::channels::ChannelDef;
use crate::company::chat::ChatRoom;
use crate::company::types::Rank;

use super::look::*;
use super::model::OfficeModel;
use super::state::CenterView;
use super::*;

#[derive(Default)]
pub(in crate::inbox) struct ChannelModalState {
    pub create_open: bool,
    pub name_input: Option<Entity<InputState>>,
    pub topic_input: Option<Entity<InputState>>,
    pub selected_members: HashSet<String>,
    pub error: Option<String>,
    pub manage_open: bool,
    pub manage_channel_id: Option<String>,
    pub edit_name: Option<Entity<InputState>>,
    pub edit_topic: Option<Entity<InputState>>,
}

impl Inbox {
    pub(super) fn co_open_create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.channel_modal.name_input.is_none() {
            let name_in = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. design-review, backend-ops"));
            let topic_in = cx.new(|cx| InputState::new(window, cx).placeholder("Optional topic or goal"));
            self.company.channel_modal.name_input = Some(name_in);
            self.company.channel_modal.topic_input = Some(topic_in);
        }
        if let Some(n) = self.company.channel_modal.name_input.clone() {
            n.update(cx, |i, cx| {
                i.set_value("", window, cx);
                i.focus(window, cx);
            });
        }
        if let Some(t) = self.company.channel_modal.topic_input.clone() {
            t.update(cx, |i, cx| i.set_value("", window, cx));
        }
        let members = self
            .company_snapshot(cx)
            .model
            .map(|m| m.everyone().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        self.company.channel_modal.selected_members = members;
        self.company.channel_modal.error = None;
        self.company.channel_modal.create_open = true;
        self.company.channel_modal.manage_open = false;
        cx.notify();
    }

    pub(super) fn co_submit_create_channel(&mut self, cx: &mut Context<Self>) {
        let name = self.company.channel_modal.name_input.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let topic = self.company.channel_modal.topic_input.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let mut members: Vec<String> = self.company.channel_modal.selected_members.iter().cloned().collect();
        members.sort();
        if members.is_empty() {
            self.company.channel_modal.error = Some("Pick at least one member for the channel.".into());
            cx.notify();
            return;
        }
        let floor = self.co_current_floor_from_engine().map(|(id, _)| id);
        let res = self.co_engine(cx, |e, host| e.create_channel(host, &name, &topic, floor, members));
        match res {
            Some(Ok(ch)) => {
                self.company.channel_modal.create_open = false;
                self.company.channel_modal.error = None;
                self.company.solo_mode = false;
                self.company.composer_mode = super::state::ComposerMode::Chat;
                self.co_set_center(CenterView::Channel(ch.id), cx);
                self.toast(format!("Created #{}.", ch.name), cx);
            }
            Some(Err(why)) => {
                self.company.channel_modal.error = Some(why);
                cx.notify();
            }
            None => {}
        }
    }

    fn co_toggle_manage_channel(&mut self, ch: &ChannelDef, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.channel_modal.manage_open && self.company.channel_modal.manage_channel_id.as_deref() == Some(&ch.id) {
            self.company.channel_modal.manage_open = false;
            cx.notify();
            return;
        }
        if self.company.channel_modal.edit_name.is_none() {
            let n = cx.new(|cx| InputState::new(window, cx).placeholder("Channel name"));
            let t = cx.new(|cx| InputState::new(window, cx).placeholder("Channel topic"));
            self.company.channel_modal.edit_name = Some(n);
            self.company.channel_modal.edit_topic = Some(t);
        }
        if let Some(n) = self.company.channel_modal.edit_name.clone() {
            n.update(cx, |i, cx| i.set_value(ch.name.clone(), window, cx));
        }
        if let Some(t) = self.company.channel_modal.edit_topic.clone() {
            t.update(cx, |i, cx| i.set_value(ch.topic.clone(), window, cx));
        }
        self.company.channel_modal.manage_channel_id = Some(ch.id.clone());
        self.company.channel_modal.manage_open = true;
        self.company.channel_modal.error = None;
        cx.notify();
    }

    /// Renders the fullscreen "+ New Channel" creation modal overlay.
    pub(super) fn co_channel_create_modal(&self, m: &OfficeModel, cx: &mut Context<Self>) -> Option<Div> {
        if !self.company.channel_modal.create_open {
            return None;
        }
        let name_in = self.company.channel_modal.name_input.as_ref()?;
        let topic_in = self.company.channel_modal.topic_input.as_ref()?;
        let mut checklist = div().flex().flex_wrap().gap(px(6.0));
        for p in m.everyone() {
            let pid = p.id.clone();
            let label = if p.rank == Rank::Founder { "CEO".to_string() } else { format!("{} ({})", p.name, p.title) };
            let checked = self.company.channel_modal.selected_members.contains(&pid);
            checklist = checklist.child(
                div()
                    .id(SharedString::from(format!("co-ch-pick-{pid}")))
                    .cursor_pointer()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded_full()
                    .bg(if checked { c(work()).opacity(0.20) } else { white_at(0.06) })
                    .when(checked, |d| d.shadow(vec![ring(c(work()).opacity(0.5))]))
                    .hover(|h| h.bg(white_at(0.12)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.company.channel_modal.selected_members.remove(&pid) {
                            this.company.channel_modal.selected_members.insert(pid.clone());
                        }
                        cx.notify();
                    }))
                    .child(text(META, if checked { work() } else { ink2() }).child(if checked { format!("✓ {label}") } else { label })),
            );
        }
        let err = self.company.channel_modal.error.clone();
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(hsla(0.0, 0.0, 0.0, 0.62))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.company.channel_modal.create_open = false;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .w(px(460.0))
                        .p(px(18.0))
                        .rounded(px(16.0))
                        .bg(c(raised()))
                        .shadow(vec![ring(line_control()), lift()])
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(text(TITLE, ink()).child("Create Group Channel"))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(text(META, ink3()).child("Channel name"))
                                .child(div().px(px(10.0)).py(px(5.0)).rounded(px(8.0)).bg(c(ground())).shadow(vec![ring(line_control())]).child(Input::new(name_in).appearance(false))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(text(META, ink3()).child("Topic (optional)"))
                                .child(div().px(px(10.0)).py(px(5.0)).rounded(px(8.0)).bg(c(ground())).shadow(vec![ring(line_control())]).child(Input::new(topic_in).appearance(false))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(text(META, ink3()).child("Members (@mentions & @channel stay scoped to these agents)"))
                                .child(checklist),
                        )
                        .children(err.map(|e| div().px(px(10.0)).py(px(6.0)).rounded(px(8.0)).bg(danger_soft()).child(text(META, danger()).child(e))))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .pt(px(4.0))
                                .child(button("co-ch-cancel", "Cancel", Btn::Secondary, false, false).on_click(cx.listener(|this, _, _, cx| {
                                    this.company.channel_modal.create_open = false;
                                    cx.notify();
                                })))
                                .child(button("co-ch-create-go", "Create Channel", Btn::Primary, false, false).on_click(cx.listener(|this, _, _, cx| {
                                    this.co_submit_create_channel(cx);
                                }))),
                        ),
                ),
        )
    }

    /// Renders a custom `ch-<slug>` channel room with header management popover, search, pins & member-scoped feed.
    pub(super) fn co_channel_room(
        &self,
        ch: &ChannelDef,
        m: &OfficeModel,
        rooms: &BTreeMap<String, ChatRoom>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let room_id = ch.id.clone();
        let room = rooms.get(&room_id);
        let msgs = room.map(|r| r.messages.as_slice()).unwrap_or(&[]);
        let pin_count = room.map(|r| r.active_key_points().len()).unwrap_or(0);
        let manage_open = self.company.channel_modal.manage_open && self.company.channel_modal.manage_channel_id.as_deref() == Some(&room_id);
        let ch_click = ch.clone();
        let subtitle = if ch.topic.is_empty() {
            format!("{} members · Custom Channel", ch.members.len())
        } else {
            format!("{} · {} members", ch.topic, ch.members.len())
        };

        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(S2))
            .h(px(52.0))
            .px(px(S4))
            .border_b_1()
            .border_color(line())
            .bg(c(ground()))
            .child(div().w_0().flex_1().min_w_0())
            .child(
                div()
                    .id("co-ch-island")
                    .flex_none()
                    .cursor_pointer()
                    .px(px(14.0))
                    .py(px(5.0))
                    .rounded_full()
                    .hover(|h| h.bg(white_at(0.06)))
                    .on_click(cx.listener(move |this, _, window, cx| this.co_toggle_manage_channel(&ch_click, window, cx)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("#{}", ch.name)))
                    .child(text(META, ink3()).truncate().child(subtitle)),
            )
            .child(
                div()
                    .w_0()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .when(pin_count > 0, |d| {
                        d.child(button("co-ch-pins", format!("Pins ({pin_count})"), if !self.company.pins_hidden { Btn::Primary } else { Btn::Secondary }, true, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.company.pins_hidden = !this.company.pins_hidden;
                                cx.notify();
                            }),
                        ))
                    })
                    .child({
                        let ch_m = ch.clone();
                        button("co-ch-manage", if manage_open { "Done" } else { "Manage" }, if manage_open { Btn::Primary } else { Btn::Secondary }, true, false)
                            .on_click(cx.listener(move |this, _, window, cx| this.co_toggle_manage_channel(&ch_m, window, cx)))
                    }),
            );

        let pins_strip = self.co_key_points_strip(&room_id, room, cx);
        let search_bar = self.co_search_bar(&room_id, msgs, cx);
        let mut items: Vec<Div> = Vec::new();
        if manage_open {
            items.push(self.co_channel_manage_card(ch, m, cx));
        }
        if msgs.is_empty() {
            items.push(
                div()
                    .w_full()
                    .py(px(52.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(text(PAGE, ink()).child(format!("#{}", ch.name)))
                    .child(text(BODY, ink3()).child("Custom channel · @mentions and @channel wake only selected members.")),
            );
        } else {
            self.co_push_timeline(&room_id, msgs, m, &mut items, cx);
        }
        for person in m.everyone().filter(|p| ch.members.iter().any(|id| id == &p.id)) {
            if let Some(live) = self.co_live_agent_bubble(person, &room_id, cx) {
                items.push(live);
            }
        }
        let feed = self.co_wrap_chat_feed("co-custom-ch-scroll", &room_id, msgs.len(), items, 4.0, cx);
        div().flex_1().min_h_0().flex().flex_col().child(header).children(pins_strip).children(search_bar).child(feed).into_any_element()
    }

    fn co_channel_manage_card(&self, ch: &ChannelDef, m: &OfficeModel, cx: &mut Context<Self>) -> Div {
        let mut members_row = div().flex().flex_wrap().gap(px(6.0));
        for p in m.everyone() {
            let pid = p.id.clone();
            let cid = ch.id.clone();
            let cur_members = ch.members.clone();
            let in_ch = cur_members.iter().any(|id| id == &pid);
            let label = if p.rank == Rank::Founder { "CEO".to_string() } else { p.name.clone() };
            members_row = members_row.child(
                div()
                    .id(SharedString::from(format!("co-chm-{}-{pid}", ch.id)))
                    .cursor_pointer()
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(if in_ch { c(work()).opacity(0.20) } else { white_at(0.06) })
                    .hover(|h| h.bg(white_at(0.12)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut next = cur_members.clone();
                        if in_ch {
                            next.retain(|x| x != &pid);
                        } else {
                            next.push(pid.clone());
                        }
                        if next.is_empty() {
                            return;
                        }
                        let _ = this.co_engine(cx, |e, host| e.update_channel_members(host, &cid, next));
                        cx.notify();
                    }))
                    .child(text(META, if in_ch { work() } else { ink2() }).child(if in_ch { format!("✓ {label}") } else { format!("+ {label}") })),
            );
        }
        let cid_save = ch.id.clone();
        let cid_arch = ch.id.clone();
        let cid_del = ch.id.clone();
        let mut box_card = card().p(px(12.0)).bg(c(raised())).gap(px(8.0)).child(text(META, ink3()).font_weight(FontWeight::SEMIBOLD).child("CHANNEL SETTINGS"));
        if let (Some(n_in), Some(t_in)) = (&self.company.channel_modal.edit_name, &self.company.channel_modal.edit_topic) {
            box_card = box_card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().flex_1().px(px(8.0)).py(px(4.0)).rounded(px(8.0)).bg(c(ground())).child(Input::new(n_in).appearance(false)))
                    .child(div().flex_1().px(px(8.0)).py(px(4.0)).rounded(px(8.0)).bg(c(ground())).child(Input::new(t_in).appearance(false)))
                    .child(button("co-ch-save-meta", "Save", Btn::Primary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        let name = this.company.channel_modal.edit_name.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
                        let topic = this.company.channel_modal.edit_topic.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
                        match this.co_engine(cx, |e, host| e.rename_channel(host, &cid_save, &name, Some(&topic))) {
                            Some(Ok(_)) => this.company.channel_modal.error = None,
                            Some(Err(why)) => this.company.channel_modal.error = Some(why),
                            None => {}
                        }
                        cx.notify();
                    }))),
            );
        }
        let err = self.company.channel_modal.error.clone();
        box_card
            .children(err.map(|e| div().px(px(8.0)).py(px(4.0)).rounded(px(6.0)).bg(danger_soft()).child(text(META, danger()).child(e))))
            .child(members_row)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(button("co-ch-archive", "Archive", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this.co_engine(cx, |e, host| e.archive_channel(host, &cid_arch, true));
                        this.company.channel_modal.manage_open = false;
                        this.co_set_center(CenterView::Hq, cx);
                    })))
                    .child(button("co-ch-delete", "Delete", Btn::Danger, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this.co_engine(cx, |e, host| e.delete_channel(host, &cid_del));
                        this.company.channel_modal.manage_open = false;
                        this.co_set_center(CenterView::Hq, cx);
                    }))),
            )
    }
}
