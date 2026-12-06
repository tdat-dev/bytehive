//! Engine integration for per-agent Kanban boards: Owner CRUD, MCP request handling,
//! automatic reviewer/assignee wake routing (never leaking into #team-hq), and TTL pruning.

use super::super::chat::dm_room_id;
use super::super::host::Host;
use super::super::kanban::{AgentTask, CreateTaskInput, TaskAction, TransitionOutcome};
use super::super::org::person_by_id;
use super::super::reduce::Effect;
use super::super::types::{Company, CompanyRequest, FOUNDER_ID, Rank};
use super::Engine;

fn resolve_person_ref(company: &Company, raw: &str) -> Option<String> {
    let token = raw.trim().trim_start_matches('@');
    if token.is_empty() {
        return None;
    }
    if token.eq_ignore_ascii_case("ceo") || token.eq_ignore_ascii_case(FOUNDER_ID) {
        return Some(FOUNDER_ID.to_string());
    }
    company
        .people
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(token) || p.name.eq_ignore_ascii_case(token) || p.role.eq_ignore_ascii_case(token))
        .map(|p| p.id.clone())
}

impl Engine {
    /// Automatically prunes expired Done and stale Ready/Doing tasks; saves only when changed.
    pub(crate) fn prune_expired_kanban(&mut self, host: &mut dyn Host) {
        if self.state.is_none() {
            return;
        }
        let now = host.now_ms().max(0) as u64;
        if self.kanban.prune_expired(now) > 0 {
            if let Err(e) = self.kanban.save(&self.root) {
                host.log(&format!("kanban.json could not be saved after prune: {e}"));
            }
            self.changed();
        }
    }

    /// Owner creates a company-grade task directly on a specialist's Kanban board.
    pub fn owner_create_task(
        &mut self,
        host: &mut dyn Host,
        assignee_id: &str,
        title: &str,
        deliverable: &str,
        scope: &str,
        reviewer_id: Option<String>,
    ) -> Result<AgentTask, String> {
        self.running()?;
        let company = self.state.as_ref().map(|s| s.company.clone()).ok_or_else(|| "Company not loaded.".to_string())?;
        let person = person_by_id(&company, assignee_id).ok_or_else(|| format!("Person {assignee_id} not found."))?;
        let now = host.now_ms().max(0) as u64;
        let task = self.kanban.create(CreateTaskInput {
            assignee_id: &person.id,
            floor: person.floor.clone(),
            title,
            deliverable,
            scope,
            reviewer_id,
            created_by: "owner",
            now_ms: now,
        })?;
        self.kanban.save(&self.root).map_err(|e| format!("kanban.json could not be saved: {e}"))?;
        self.changed();
        Ok(task)
    }

    /// Owner transitions a task (`Start`, `SubmitReview`, `Approve`, `Reject`) and wakes reviewer/assignee.
    pub fn owner_transition_task(
        &mut self,
        host: &mut dyn Host,
        task_id: &str,
        action: TaskAction,
        note: Option<&str>,
    ) -> Result<AgentTask, String> {
        self.running()?;
        let company = self.state.as_ref().map(|s| s.company.clone()).ok_or_else(|| "Company not loaded.".to_string())?;
        let now = host.now_ms().max(0) as u64;
        let outcome = self.kanban.transition(&company, task_id, "owner", action, note, None, now)?;
        self.kanban.save(&self.root).map_err(|e| format!("kanban.json could not be saved: {e}"))?;
        let task = self.route_kanban_outcome(host, &company, "owner", "You", now, outcome);
        self.changed();
        Ok(task)
    }

    /// Owner deletes a task from a specialist's Kanban board.
    pub fn owner_delete_task(&mut self, _host: &mut dyn Host, task_id: &str) -> Result<bool, String> {
        self.running()?;
        let removed = self.kanban.delete(task_id);
        if removed {
            self.kanban.save(&self.root).map_err(|e| format!("kanban.json could not be saved: {e}"))?;
            self.changed();
        }
        Ok(removed)
    }

    /// Handles `CompanyRequest::TaskCreate` queued by an agent via `task_create` MCP tool.
    pub(crate) fn apply_task_create(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        let CompanyRequest::TaskCreate { ts, from, assignee, title, deliverable, scope, reviewer } = req else {
            return;
        };
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else { return };
        let Some(sender) = person_by_id(&company, from).cloned() else { return };
        let target_id = match assignee.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => match resolve_person_ref(&company, raw) {
                Some(pid) => pid,
                None => {
                    self.deliver(host, &sender.id, &format!("[Kanban] Unknown assignee \"{raw}\"."));
                    return;
                }
            },
            None => sender.id.clone(),
        };
        if target_id != sender.id && sender.rank == Rank::Staff {
            self.deliver(host, &sender.id, "[Kanban] Only CEO or Lead can create tasks on another teammate's board.");
            return;
        }
        let floor = person_by_id(&company, &target_id).and_then(|p| p.floor.clone());
        let rev_id = reviewer.as_deref().and_then(|r| resolve_person_ref(&company, r));
        let now = (*ts).max(host.now_ms().max(0) as u64);
        match self.kanban.create(CreateTaskInput {
            assignee_id: &target_id,
            floor,
            title,
            deliverable,
            scope,
            reviewer_id: rev_id,
            created_by: &sender.id,
            now_ms: now,
        }) {
            Ok(_) => {
                if let Err(e) = self.kanban.save(&self.root) {
                    host.log(&format!("kanban.json could not be saved: {e}"));
                }
                self.changed();
            }
            Err(why) => {
                self.deliver(host, &sender.id, &format!("[Kanban] Task rejected: {why}"));
            }
        }
    }

    /// Handles `CompanyRequest::TaskTransition` queued by an agent via `task_transition` MCP tool.
    pub(crate) fn apply_task_transition(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        let CompanyRequest::TaskTransition { ts, from, task_id, action, note, artifact } = req else {
            return;
        };
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else { return };
        let Some(sender) = person_by_id(&company, from).cloned() else { return };
        let now = (*ts).max(host.now_ms().max(0) as u64);
        let display = if sender.rank == Rank::Founder { "CEO" } else { sender.name.as_str() };
        match self.kanban.transition(&company, task_id, &sender.id, *action, note.as_deref(), artifact.as_deref(), now) {
            Ok(outcome) => {
                if let Err(e) = self.kanban.save(&self.root) {
                    host.log(&format!("kanban.json could not be saved: {e}"));
                }
                self.route_kanban_outcome(host, &company, &sender.id, display, now, outcome);
                self.changed();
            }
            Err(why) => {
                self.deliver(host, &sender.id, &format!("[Kanban] Transition rejected: {why}"));
            }
        }
    }

    /// Mirrors review transitions into the target's DM room (never `#team-hq`) and wakes the reviewer/assignee.
    fn route_kanban_outcome(
        &mut self,
        host: &mut dyn Host,
        company: &Company,
        actor_id: &str,
        actor_name: &str,
        ts: u64,
        outcome: TransitionOutcome,
    ) -> AgentTask {
        let mut effects: Vec<Effect> = Vec::new();
        let task = match outcome {
            TransitionOutcome::Started { task } => task,
            TransitionOutcome::SubmittedForReview { task, reviewer_id } => {
                if let Some(rev_id) = reviewer_id
                    && rev_id != actor_id
                {
                    let assignee_name = person_by_id(company, &task.assignee_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(&task.assignee_id);
                    let note_part = task
                        .review_note
                        .as_deref()
                        .map(|n| format!(" Note: {n}"))
                        .unwrap_or_default();
                    let msg = format!(
                        "[Kanban Review Needed · {}] {} submitted \"{}\" (deliverable: {}, scope: {}).{} Inspect and call task_transition(taskId=\"{}\", action=\"approve\"|\"reject\").",
                        task.id, assignee_name, task.title, task.deliverable, task.scope, note_part, task.id
                    );
                    let dm = dm_room_id(&rev_id);
                    self.mirror_to_room(&dm, task.floor.as_deref(), ts, actor_id, actor_name, "kanban", "handoff", &msg, Some(task.deliverable.clone()), None);
                    effects.push(Effect::Deliver { person_id: rev_id, text: msg });
                }
                task
            }
            TransitionOutcome::Approved { task } => {
                let dm = dm_room_id(&task.assignee_id);
                let msg = format!("[Kanban Approved · {}] \"{}\" approved by {}.", task.id, task.title, actor_name);
                self.mirror_to_room(&dm, task.floor.as_deref(), ts, actor_id, actor_name, "kanban", "verdict", &msg, None, None);
                task
            }
            TransitionOutcome::Rejected { task, assignee_id } => {
                let reason = task.review_note.as_deref().unwrap_or("Changes requested.");
                let msg = format!(
                    "[Kanban Changes Requested · {}] {} returned \"{}\": {} Fix and call task_transition(taskId=\"{}\", action=\"submit_review\").",
                    task.id, actor_name, task.title, reason, task.id
                );
                let dm = dm_room_id(&assignee_id);
                self.mirror_to_room(&dm, task.floor.as_deref(), ts, actor_id, actor_name, "kanban", "verdict", &msg, None, None);
                if assignee_id != actor_id {
                    effects.push(Effect::Deliver { person_id: assignee_id, text: msg });
                }
                task
            }
        };
        if !effects.is_empty() {
            self.run(host, effects);
        }
        task
    }
}
