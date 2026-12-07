//! Owner-viewable per-agent Kanban board (`Ready | Doing | In Review | Done`)
//! mounted cleanly inside any specialist's room via the `Chat | Board (N)` header toggle.

use std::collections::HashSet;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;

use crate::company::kanban::{AgentTask, TaskAction, TaskStatus};
use crate::company::types::Rank;
use crate::fleet::now_ms;

use super::look::*;
use super::model::{OfficeModel, OfficePerson};
use super::*;

#[derive(Default)]
pub(in crate::inbox) struct KanbanUiState {
    pub board_open: HashSet<String>,
    pub creating_for: Option<String>,
    pub title_in: Option<Entity<InputState>>,
    pub deliv_in: Option<Entity<InputState>>,
    pub scope_in: Option<Entity<InputState>>,
    pub reject_task_id: Option<String>,
    pub reject_note_in: Option<Entity<InputState>>,
    pub error: Option<String>,
}

fn format_age_or_ttl(t: &AgentTask, now: u64) -> String {
    if t.status == TaskStatus::Done {
        let done_at = t.completed_at.unwrap_or(t.updated_at);
        let ttl_ms = t.ttl_hours.max(1).saturating_mul(3_600_000);
        let left_ms = done_at.saturating_add(ttl_ms).saturating_sub(now);
        let left_h = (left_ms + 3_599_999) / 3_600_000;
        return if left_h == 0 { "pruning soon".into() } else { format!("{left_h}h left") };
    }
    let mins = now.saturating_sub(t.updated_at) / 60_000;
    if mins < 1 {
        "just now".into()
    } else if mins < 60 {
        format!("{mins}m ago")
    } else {
        format!("{}h ago", mins / 60)
    }
}

fn col_tone(status: TaskStatus) -> u32 {
    match status {
        TaskStatus::Ready => ink2(),
        TaskStatus::Doing => work(),
        TaskStatus::InReview => honey(),
        TaskStatus::Done => review(),
    }
}

impl KanbanUiState {
    pub(super) fn clear_forms(&mut self) {
        self.creating_for = None;
        self.reject_task_id = None;
        self.error = None;
    }
}

impl Inbox {
    pub(super) fn co_is_board_open(&self, person_id: &str) -> bool {
        self.company.kanban_ui.board_open.contains(person_id)
    }

    pub(super) fn co_set_agent_board(&mut self, person_id: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.company.kanban_ui.board_open.insert(person_id.to_string());
            self.company.ai_picker = None;
            self.company.room_menu = false;
        } else {
            self.company.kanban_ui.board_open.remove(person_id);
        }
        self.company.kanban_ui.clear_forms();
        cx.notify();
    }

    fn co_toggle_new_task(&mut self, person_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.kanban_ui.creating_for.as_deref() == Some(person_id) {
            self.company.kanban_ui.creating_for = None;
            self.company.kanban_ui.error = None;
            cx.notify();
            return;
        }
        if self.company.kanban_ui.title_in.is_none() {
            self.company.kanban_ui.title_in = Some(cx.new(|cx| InputState::new(window, cx).placeholder("Company-grade task title (>= 8 chars)")));
            self.company.kanban_ui.deliv_in = Some(cx.new(|cx| InputState::new(window, cx).placeholder("Concrete deliverable (file, PR, report)")));
            self.company.kanban_ui.scope_in = Some(cx.new(|cx| InputState::new(window, cx).placeholder("Scope / module (e.g. native/company)")));
        }
        for inp in [&self.company.kanban_ui.title_in, &self.company.kanban_ui.deliv_in, &self.company.kanban_ui.scope_in] {
            if let Some(e) = inp.clone() {
                e.update(cx, |i, cx| i.set_value("", window, cx));
            }
        }
        if let Some(t) = self.company.kanban_ui.title_in.clone() {
            t.update(cx, |i, cx| i.focus(window, cx));
        }
        self.company.kanban_ui.creating_for = Some(person_id.to_string());
        self.company.kanban_ui.reject_task_id = None;
        self.company.kanban_ui.error = None;
        cx.notify();
    }

    fn co_submit_new_task(&mut self, person_id: &str, cx: &mut Context<Self>) {
        let title = self.company.kanban_ui.title_in.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let deliv = self.company.kanban_ui.deliv_in.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let scope = self.company.kanban_ui.scope_in.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        match self.co_engine(cx, |e, host| e.owner_create_task(host, person_id, &title, &deliv, &scope, None)) {
            Some(Ok(t)) => {
                self.company.kanban_ui.creating_for = None;
                self.company.kanban_ui.error = None;
                self.toast(format!("Created task {}.", t.id), cx);
            }
            Some(Err(why)) => self.company.kanban_ui.error = Some(why),
            None => {}
        }
        cx.notify();
    }

    fn co_start_reject_task(&mut self, task_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.company.kanban_ui.reject_task_id.as_deref() == Some(task_id) {
            self.company.kanban_ui.reject_task_id = None;
            cx.notify();
            return;
        }
        if self.company.kanban_ui.reject_note_in.is_none() {
            self.company.kanban_ui.reject_note_in = Some(cx.new(|cx| InputState::new(window, cx).placeholder("What needs fixing before approval?")));
        }
        if let Some(inp) = self.company.kanban_ui.reject_note_in.clone() {
            inp.update(cx, |i, cx| {
                i.set_value("", window, cx);
                i.focus(window, cx);
            });
        }
        self.company.kanban_ui.reject_task_id = Some(task_id.to_string());
        self.company.kanban_ui.error = None;
        cx.notify();
    }

    fn co_run_task_action(&mut self, task_id: &str, action: TaskAction, note: Option<String>, cx: &mut Context<Self>) {
        match self.co_engine(cx, |e, host| e.owner_transition_task(host, task_id, action, note.as_deref())) {
            Some(Ok(t)) => {
                self.company.kanban_ui.reject_task_id = None;
                self.company.kanban_ui.error = None;
                self.toast(format!("{} -> {}.", t.id, t.status.label()), cx);
            }
            Some(Err(why)) => self.company.kanban_ui.error = Some(why),
            None => {}
        }
        cx.notify();
    }

    fn co_delete_task(&mut self, task_id: &str, cx: &mut Context<Self>) {
        if let Some(Ok(true)) = self.co_engine(cx, |e, host| e.owner_delete_task(host, task_id)) {
            self.company.kanban_ui.error = None;
            self.toast(format!("Deleted {task_id}."), cx);
        }
        cx.notify();
    }

    /// Renders the 4-column Owner-viewable Kanban board for specialist `p`.
    pub(super) fn co_agent_kanban_board(
        &self,
        p: &OfficePerson,
        m: &OfficeModel,
        all_tasks: &[AgentTask],
        cx: &mut Context<Self>,
    ) -> Div {
        let mine: Vec<&AgentTask> = all_tasks.iter().filter(|t| t.assignee_id == p.id).collect();
        let open_n = mine.iter().filter(|t| t.status != TaskStatus::Done).count();
        let rev_n = mine.iter().filter(|t| t.status == TaskStatus::InReview).count();
        let creating = self.company.kanban_ui.creating_for.as_deref() == Some(p.id.as_str());
        let pid_new = p.id.clone();
        let pid_sub = p.id.clone();
        let now = now_ms();

        let toolbar = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .px(px(S4))
            .py(px(10.0))
            .border_b_1()
            .border_color(line())
            .bg(c(chrome()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(text(ROW, ink()).font_weight(FontWeight::SEMIBOLD).child(format!("{}'s Board", p.name)))
                    .child(text(META, ink3()).child(format!("{open_n}/6 open · {rev_n} in review · Done prunes after 24h"))),
            )
            .child(
                button("co-kb-new-btn", if creating { "Close" } else { "+ New Task" }, if creating { Btn::Secondary } else { Btn::Primary }, true, false)
                    .on_click(cx.listener(move |this, _, window, cx| this.co_toggle_new_task(&pid_new, window, cx))),
            );

        let create_form = creating.then(|| {
            let mut form = card()
                .mx(px(S4))
                .mt(px(10.0))
                .p(px(12.0))
                .bg(c(raised()))
                .gap(px(8.0))
                .child(text(META, ink3()).font_weight(FontWeight::SEMIBOLD).child("ASSIGN COMPANY-GRADE WORK ITEM"));
            if let (Some(ti), Some(di), Some(si)) = (&self.company.kanban_ui.title_in, &self.company.kanban_ui.deliv_in, &self.company.kanban_ui.scope_in) {
                form = form
                    .child(div().px(px(8.0)).py(px(4.0)).rounded(px(8.0)).bg(c(ground())).shadow(vec![ring(line_control())]).child(Input::new(ti).appearance(false)))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(div().flex_1().px(px(8.0)).py(px(4.0)).rounded(px(8.0)).bg(c(ground())).shadow(vec![ring(line_control())]).child(Input::new(di).appearance(false)))
                            .child(div().flex_1().px(px(8.0)).py(px(4.0)).rounded(px(8.0)).bg(c(ground())).shadow(vec![ring(line_control())]).child(Input::new(si).appearance(false))),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.0))
                            .child(button("co-kb-cancel", "Cancel", Btn::Secondary, true, false).on_click(cx.listener(|this, _, _, cx| {
                                this.company.kanban_ui.creating_for = None;
                                this.company.kanban_ui.error = None;
                                cx.notify();
                            })))
                            .child(button("co-kb-create-go", "Create Task", Btn::Primary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                                this.co_submit_new_task(&pid_sub, cx);
                            }))),
                    );
            }
            form
        });

        let err_bar = self.company.kanban_ui.error.clone().map(|e| {
            div().mx(px(S4)).mt(px(8.0)).px(px(10.0)).py(px(6.0)).rounded(px(8.0)).bg(danger_soft()).child(text(META, danger()).child(e))
        });

        let mut cols = div().id("co-kb-cols-scroll").flex().flex_1().min_w_0().min_h_0().overflow_x_scroll().gap(px(10.0)).p(px(S4));
        for status in [TaskStatus::Ready, TaskStatus::Doing, TaskStatus::InReview, TaskStatus::Done] {
            let items: Vec<&AgentTask> = mine.iter().copied().filter(|t| t.status == status).collect();
            let tone = col_tone(status);
            let mut list = div().id(SharedString::from(format!("co-kb-col-{}-{:?}", p.id, status))).flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(8.0));
            if items.is_empty() {
                list = list.child(div().py(px(18.0)).flex().justify_center().child(text(META, ink3()).child("No tasks")));
            } else {
                for task in &items {
                    list = list.child(self.co_kanban_card(task, m, now, cx));
                }
            }
            cols = cols.child(
                div().flex_1().min_w(px(160.0)).min_h_0().rounded(px(12.0)).bg(c(panel())).shadow(vec![ring(line())]).p(px(10.0)).flex().flex_col().gap(px(8.0))
                    .child(
                        div().flex().items_center().justify_between()
                            .child(div().flex().items_center().gap(px(6.0)).child(div().size(px(7.0)).rounded_full().bg(c(tone))).child(text(META, ink()).font_weight(FontWeight::SEMIBOLD).child(status.label())))
                            .child(div().px(px(6.0)).py(px(1.0)).rounded_full().bg(white_at(0.07)).child(text(META, ink3()).child(items.len().to_string()))),
                    )
                    .child(list),
            );
        }

        div().flex_1().min_h_0().flex().flex_col().child(toolbar).children(create_form).children(err_bar).child(cols)
    }

    fn co_kanban_card(&self, t: &AgentTask, m: &OfficeModel, now: u64, cx: &mut Context<Self>) -> Div {
        let tid = t.id.clone();
        let tid_del = tid.clone();
        let reviewer_label = t.reviewer_id.as_deref().map(|rid| {
            m.person(rid)
                .map(|p| if p.rank == Rank::Founder { "CEO".into() } else { p.name.clone() })
                .unwrap_or_else(|| rid.to_string())
        });
        let rejecting = self.company.kanban_ui.reject_task_id.as_deref() == Some(t.id.as_str());

        let mut actions = div().flex().flex_wrap().items_center().gap(px(5.0)).pt(px(4.0));
        match t.status {
            TaskStatus::Ready => {
                let id_go = tid.clone();
                actions = actions.child(button(SharedString::from(format!("co-kb-st-{tid}")), "Start", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                    this.co_run_task_action(&id_go, TaskAction::Start, None, cx);
                })));
            }
            TaskStatus::Doing => {
                let id_go = tid.clone();
                actions = actions.child(button(SharedString::from(format!("co-kb-sr-{tid}")), "Submit Review", Btn::Secondary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                    this.co_run_task_action(&id_go, TaskAction::SubmitReview, None, cx);
                })));
            }
            TaskStatus::InReview => {
                let id_ok = tid.clone();
                let id_rej = tid.clone();
                actions = actions
                    .child(button(SharedString::from(format!("co-kb-ap-{tid}")), "Approve", Btn::Primary, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        this.co_run_task_action(&id_ok, TaskAction::Approve, None, cx);
                    })))
                    .child(button(SharedString::from(format!("co-kb-rj-{tid}")), if rejecting { "Cancel" } else { "Request Changes" }, Btn::Secondary, true, false).on_click(cx.listener(move |this, _, window, cx| {
                        this.co_start_reject_task(&id_rej, window, cx);
                    })));
            }
            TaskStatus::Done => {}
        }

        let mut card_div = card()
            .p(px(10.0))
            .bg(c(raised()))
            .gap(px(5.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(div().px(px(5.0)).py(px(1.0)).rounded(px(5.0)).bg(white_at(0.07)).font_family("Geist Mono").child(text(META, ink2()).child(t.id.clone())))
                            .child(text(META, ink3()).child(format_age_or_ttl(t, now))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("co-kb-del-{tid}")))
                            .cursor_pointer()
                            .size(px(20.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|h| h.bg(danger_soft()))
                            .tooltip(tip("Delete task"))
                            .on_click(cx.listener(move |this, _, _, cx| this.co_delete_task(&tid_del, cx)))
                            .child(icon("x", 12.0, c(ink3()))),
                    ),
            )
            .child(text(ROW, ink()).font_weight(FontWeight::MEDIUM).child(t.title.clone()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .min_w_0()
                    .gap(px(4.0))
                    .child(div().min_w_0().max_w_full().px(px(6.0)).py(px(1.5)).rounded_full().bg(c(work()).opacity(0.14)).child(text(META, work()).truncate().child(t.deliverable.clone())))
                    .child(div().min_w_0().max_w_full().px(px(6.0)).py(px(1.5)).rounded_full().bg(white_at(0.06)).child(text(META, ink2()).truncate().child(t.scope.clone()))),
            )
            .when_some(reviewer_label, |d, rev| d.child(text(META, ink3()).child(format!("Reviewer: {rev}"))))
            .when_some(t.review_note.clone(), |d, note| {
                d.child(div().px(px(7.0)).py(px(4.0)).rounded(px(6.0)).bg(c(honey()).opacity(0.12)).child(text(META, honey()).child(note)))
            })
            .child(actions);

        if rejecting && let Some(rin) = &self.company.kanban_ui.reject_note_in {
            let id_send = tid.clone();
            card_div = card_div.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .pt(px(3.0))
                    .child(div().flex_1().px(px(6.0)).py(px(3.0)).rounded(px(6.0)).bg(c(ground())).child(Input::new(rin).appearance(false)))
                    .child(button(SharedString::from(format!("co-kb-rjs-{tid}")), "Send Back", Btn::Danger, true, false).on_click(cx.listener(move |this, _, _, cx| {
                        let note = this.company.kanban_ui.reject_note_in.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
                        this.co_run_task_action(&id_send, TaskAction::Reject, Some(note), cx);
                    }))),
            );
        }
        card_div
    }
}
