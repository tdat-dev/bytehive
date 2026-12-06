//! Per-agent Kanban board store (`kanban.json`), anti-micro-task discipline guard,
//! mandatory review lifecycle transitions (`Ready -> Doing -> InReview -> Done`),
//! and automatic TTL pruning so specialist boards never accumulate clutter.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::org::person_by_id;
use super::roles::write_new;
use super::types::{Company, FOUNDER_ID, Rank};

pub const KANBAN_FILE: &str = "kanban.json";
pub const MAX_OPEN_TASKS_PER_AGENT: usize = 6;
pub const MIN_TITLE_CHARS: usize = 8;
pub const DEFAULT_DONE_TTL_HOURS: u64 = 24;
pub const DEFAULT_STALE_TTL_HOURS: u64 = 72;
const HOUR_MS: u64 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatus {
    Ready,
    Doing,
    InReview,
    Done,
}

impl TaskStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Doing => "Doing",
            Self::InReview => "In Review",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskAction {
    Start,
    #[serde(alias = "submit-review")]
    SubmitReview,
    Approve,
    Reject,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTask {
    pub id: String,
    pub assignee_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    pub title: String,
    pub deliverable: String,
    pub scope: String,
    pub status: TaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_note: Option<String>,
    pub created_by: String,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<u64>,
    #[serde(default = "default_ttl_hours")]
    pub ttl_hours: u64,
}

fn default_ttl_hours() -> u64 {
    DEFAULT_DONE_TTL_HOURS
}

pub struct CreateTaskInput<'a> {
    pub assignee_id: &'a str,
    pub floor: Option<String>,
    pub title: &'a str,
    pub deliverable: &'a str,
    pub scope: &'a str,
    pub reviewer_id: Option<String>,
    pub created_by: &'a str,
    pub now_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransitionOutcome {
    Started { task: AgentTask },
    SubmittedForReview { task: AgentTask, reviewer_id: Option<String> },
    Approved { task: AgentTask },
    Rejected { task: AgentTask, assignee_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KanbanDisk {
    #[serde(default = "default_next_id")]
    next_id: u64,
    #[serde(default)]
    tasks: Vec<AgentTask>,
}

fn default_next_id() -> u64 {
    1
}

pub fn kanban_path(root: &Path) -> PathBuf {
    root.join(KANBAN_FILE)
}

/// Auto-selects the best independent reviewer for `assignee_id`:
/// QA on same floor -> Lead on same floor -> Founder (CEO).
pub fn pick_reviewer(company: &Company, assignee_id: &str) -> Option<String> {
    let floor = person_by_id(company, assignee_id).and_then(|p| p.floor.as_deref());
    if let Some(qa) = company.people.iter().find(|p| {
        p.id != assignee_id
            && p.role.eq_ignore_ascii_case("qa")
            && floor.is_none_or(|f| p.floor.as_deref() == Some(f))
    }) {
        return Some(qa.id.clone());
    }
    if let Some(lead) = company.people.iter().find(|p| {
        p.id != assignee_id
            && p.rank == Rank::Lead
            && floor.is_none_or(|f| p.floor.as_deref() == Some(f))
    }) {
        return Some(lead.id.clone());
    }
    if assignee_id != FOUNDER_ID && person_by_id(company, FOUNDER_ID).is_some() {
        return Some(FOUNDER_ID.to_string());
    }
    None
}

fn can_operate_task(company: &Company, actor_id: &str, task: &AgentTask) -> bool {
    if actor_id == "owner" || actor_id == FOUNDER_ID || actor_id == task.assignee_id {
        return true;
    }
    person_by_id(company, actor_id).is_some_and(|p| p.rank == Rank::Lead)
}

fn can_review(company: &Company, actor_id: &str, task: &AgentTask) -> bool {
    if actor_id == "owner" || actor_id == FOUNDER_ID {
        return true;
    }
    if actor_id == task.assignee_id {
        return false;
    }
    if task.reviewer_id.as_deref() == Some(actor_id) {
        return true;
    }
    person_by_id(company, actor_id).is_some_and(|p| p.rank == Rank::Lead || p.role.eq_ignore_ascii_case("qa"))
}

/// Cohesive per-agent Kanban store with discipline guards, review enforcement, and TTL pruning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentKanbanStore {
    next_id: u64,
    tasks: Vec<AgentTask>,
}

impl Default for AgentKanbanStore {
    fn default() -> Self {
        Self { next_id: 1, tasks: Vec::new() }
    }
}

impl AgentKanbanStore {
    pub fn load(root: &Path) -> Self {
        let raw = match fs::read_to_string(kanban_path(root)) {
            Ok(s) => s,
            Err(_) => return Self::default(),
        };
        let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        match serde_json::from_str::<KanbanDisk>(clean) {
            Ok(disk) => {
                let max_num = disk
                    .tasks
                    .iter()
                    .filter_map(|t| t.id.strip_prefix("T-").and_then(|s| s.parse::<u64>().ok()))
                    .max()
                    .unwrap_or(0);
                Self { next_id: disk.next_id.max(max_num + 1), tasks: disk.tasks }
            }
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, root: &Path) -> io::Result<()> {
        fs::create_dir_all(root)?;
        let disk = KanbanDisk { next_id: self.next_id, tasks: self.tasks.clone() };
        let json = serde_json::to_string_pretty(&disk)?;
        write_new(&kanban_path(root), &json)
    }

    pub fn clear(&mut self) {
        self.next_id = 1;
        self.tasks.clear();
    }

    pub fn all(&self) -> &[AgentTask] {
        &self.tasks
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn for_assignee(&self, assignee_id: &str) -> Vec<&AgentTask> {
        self.tasks.iter().filter(|t| t.assignee_id == assignee_id).collect()
    }

    pub fn open_count(&self, assignee_id: &str) -> usize {
        self.tasks.iter().filter(|t| t.assignee_id == assignee_id && t.status != TaskStatus::Done).count()
    }

    /// Validates company-grade work item rules (no random micro-tasks) and appends a Ready task.
    pub fn create(&mut self, input: CreateTaskInput<'_>) -> Result<AgentTask, String> {
        let title = input.title.trim();
        if title.chars().count() < MIN_TITLE_CHARS {
            return Err(format!(
                "Task title must be at least {MIN_TITLE_CHARS} characters — avoid random micro-tasks; create a complete company-grade work item."
            ));
        }
        let deliverable = input.deliverable.trim();
        if deliverable.is_empty() {
            return Err("Deliverable is required — every Kanban task must specify a concrete file, artifact, or verifiable outcome.".into());
        }
        let scope = input.scope.trim();
        if scope.is_empty() {
            return Err("Scope is required — specify the module, feature, or bounded area of work.".into());
        }
        if input.reviewer_id.as_deref() == Some(input.assignee_id) {
            return Err("Reviewer must be independent from the task assignee.".into());
        }
        let title_lower = title.to_lowercase();
        if self.tasks.iter().any(|t| {
            t.assignee_id == input.assignee_id
                && t.status != TaskStatus::Done
                && t.title.to_lowercase() == title_lower
        }) {
            return Err(format!("An active task titled \"{title}\" already exists on this board."));
        }
        let open = self.open_count(input.assignee_id);
        if open >= MAX_OPEN_TASKS_PER_AGENT {
            return Err(format!(
                "Open task cap reached ({open}/{MAX_OPEN_TASKS_PER_AGENT}). Complete or consolidate existing company-grade work items before creating new ones."
            ));
        }
        let id = format!("T-{:04}", self.next_id);
        self.next_id += 1;
        let task = AgentTask {
            id,
            assignee_id: input.assignee_id.to_string(),
            floor: input.floor,
            title: title.to_string(),
            deliverable: deliverable.to_string(),
            scope: scope.to_string(),
            status: TaskStatus::Ready,
            reviewer_id: input.reviewer_id,
            review_note: None,
            created_by: input.created_by.to_string(),
            created_at: input.now_ms,
            updated_at: input.now_ms,
            completed_at: None,
            ttl_hours: DEFAULT_DONE_TTL_HOURS,
        };
        self.tasks.push(task.clone());
        Ok(task)
    }

    /// Enforces mandatory `Ready -> Doing -> InReview -> Done` / `InReview -> Doing` lifecycle.
    pub fn transition(
        &mut self,
        company: &Company,
        task_id: &str,
        actor_id: &str,
        action: TaskAction,
        note: Option<&str>,
        artifact: Option<&str>,
        now_ms: u64,
    ) -> Result<TransitionOutcome, String> {
        let idx = self
            .tasks
            .iter()
            .position(|t| t.id.eq_ignore_ascii_case(task_id))
            .ok_or_else(|| format!("Task {task_id} not found."))?;
        let task = &mut self.tasks[idx];
        let clean_note = note.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let clean_art = artifact.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);

        match action {
            TaskAction::Start => {
                if !can_operate_task(company, actor_id, task) {
                    return Err("Only the assigned specialist, floor Lead, CEO, or Owner can start this task.".into());
                }
                if task.status != TaskStatus::Ready {
                    return Err(format!("Task {} is {} and cannot be started (must be Ready).", task.id, task.status.label()));
                }
                task.status = TaskStatus::Doing;
                task.updated_at = now_ms;
                Ok(TransitionOutcome::Started { task: task.clone() })
            }
            TaskAction::SubmitReview => {
                if !can_operate_task(company, actor_id, task) {
                    return Err("Only the assigned specialist, floor Lead, CEO, or Owner can submit this task for review.".into());
                }
                if task.status != TaskStatus::Doing {
                    return Err(format!(
                        "Task {} must be Doing before submitting for review (currently {}).",
                        task.id,
                        task.status.label()
                    ));
                }
                if task.reviewer_id.is_none() || task.reviewer_id.as_deref() == Some(task.assignee_id.as_str()) {
                    task.reviewer_id = pick_reviewer(company, &task.assignee_id);
                }
                if let Some(art) = clean_art {
                    task.deliverable = art;
                }
                if let Some(n) = clean_note {
                    task.review_note = Some(n);
                }
                task.status = TaskStatus::InReview;
                task.updated_at = now_ms;
                Ok(TransitionOutcome::SubmittedForReview { reviewer_id: task.reviewer_id.clone(), task: task.clone() })
            }
            TaskAction::Approve => {
                if task.status != TaskStatus::InReview {
                    return Err(format!(
                        "Task {} cannot jump directly to Done (currently {}). Submit for review first.",
                        task.id,
                        task.status.label()
                    ));
                }
                if actor_id == task.assignee_id && actor_id != "owner" && actor_id != FOUNDER_ID {
                    return Err("Specialists cannot self-approve their own tasks. Wait for QA, Lead, CEO, or Owner approval.".into());
                }
                if !can_review(company, actor_id, task) {
                    return Err("Only QA, floor Lead, CEO, assigned reviewer, or Owner can approve In Review tasks.".into());
                }
                task.status = TaskStatus::Done;
                task.updated_at = now_ms;
                task.completed_at = Some(now_ms);
                if let Some(n) = clean_note {
                    task.review_note = Some(n);
                }
                Ok(TransitionOutcome::Approved { task: task.clone() })
            }
            TaskAction::Reject => {
                if task.status != TaskStatus::InReview {
                    return Err(format!("Task {} is {} (only In Review tasks can be returned).", task.id, task.status.label()));
                }
                if actor_id == task.assignee_id && actor_id != "owner" && actor_id != FOUNDER_ID {
                    return Err("Specialists cannot self-review their own tasks. Wait for QA, Lead, CEO, or Owner review.".into());
                }
                if !can_review(company, actor_id, task) {
                    return Err("Only QA, floor Lead, CEO, assigned reviewer, or Owner can return In Review tasks.".into());
                }
                task.status = TaskStatus::Doing;
                task.updated_at = now_ms;
                task.review_note = Some(clean_note.unwrap_or_else(|| "Changes requested.".into()));
                Ok(TransitionOutcome::Rejected { assignee_id: task.assignee_id.clone(), task: task.clone() })
            }
        }
    }

    pub fn delete(&mut self, task_id: &str) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|t| !t.id.eq_ignore_ascii_case(task_id));
        self.tasks.len() != before
    }

    /// Removes `Done` tasks past their `ttl_hours` (default 24h) and untouched `Ready`/`Doing`
    /// tasks past `DEFAULT_STALE_TTL_HOURS` (72h). Returns how many tasks were pruned.
    pub fn prune_expired(&mut self, now_ms: u64) -> usize {
        let before = self.tasks.len();
        let stale_ms = DEFAULT_STALE_TTL_HOURS * HOUR_MS;
        self.tasks.retain(|t| match t.status {
            TaskStatus::Done => {
                let done_at = t.completed_at.unwrap_or(t.updated_at);
                let ttl_ms = t.ttl_hours.max(1).saturating_mul(HOUR_MS);
                now_ms.saturating_sub(done_at) < ttl_ms
            }
            TaskStatus::Ready | TaskStatus::Doing => now_ms.saturating_sub(t.updated_at) < stale_ms,
            TaskStatus::InReview => true,
        });
        before - self.tasks.len()
    }
}

#[cfg(test)]
#[path = "kanban_tests.rs"]
mod tests;
