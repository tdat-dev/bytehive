//! Mission DAG pipeline, team feed, and structured artifact handoffs.
//! Stored under `<company_root>/missions/<job_id>/` and mirrored into each
//! participating floor's `.bytehive/missions/<job_id>/` so agents and hooks
//! read the same live state.

use super::org::{person_by_id, person_by_name};
use super::roles::write_new;
use super::types::{Company, FOUNDER_ID, Job, JobPlan, Person, PlanStage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StageStatus {
    Waiting,
    Active,
    InReview,
    ChangesRequested,
    Done,
    Blocked,
}

impl StageStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Active => "Active",
            Self::InReview => "In Review",
            Self::ChangesRequested => "Revising",
            Self::Done => "Done",
            Self::Blocked => "Blocked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionStage {
    pub id: String,
    pub floor: String,
    pub title: String,
    pub role: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub input_artifacts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_artifact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_name: Option<String>,
    pub status: StageStatus,
    #[serde(default)]
    pub returns: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict_notes: Option<String>,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedEntry {
    pub ts: u64,
    pub from_id: String,
    pub from_name: String,
    pub role: String,
    /// "ceo" | "post" | "handoff" | "verdict"
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionState {
    pub job_id: String,
    pub title: String,
    pub summary: String,
    pub created_at: u64,
    pub stages: Vec<MissionStage>,
    #[serde(default)]
    pub feed: Vec<FeedEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeStage {
    pub stage_id: String,
    pub title: String,
    pub person_id: String,
    pub upstream_handoff: Option<String>,
    pub input_artifacts: Vec<String>,
    pub output_artifact: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubmitOutcome {
    UnknownStage,
    NeedsReview {
        reviewer_id: String,
        stage_id: String,
        stage_title: String,
        submitter_name: String,
        handoff: String,
        artifact: Option<String>,
    },
    Advanced {
        unblocked: Vec<WakeStage>,
        all_done: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerdictOutcome {
    UnknownStage,
    Passed {
        unblocked: Vec<WakeStage>,
        all_done: bool,
    },
    Returned {
        owner_id: Option<String>,
        stage_id: String,
        stage_title: String,
        returns: u32,
        notes: String,
    },
    Escalated {
        stage_id: String,
        stage_title: String,
        returns: u32,
        notes: String,
    },
}

fn find_specialist<'a>(c: &'a Company, floor: &str, role: &str, preferred_name: Option<&str>) -> Option<&'a Person> {
    if role == FOUNDER_ID || role.eq_ignore_ascii_case("ceo") {
        return person_by_id(c, FOUNDER_ID);
    }
    if let Some(name) = preferred_name.filter(|n| !n.trim().is_empty())
        && let Some(p) = person_by_name(c, name)
    {
        return Some(p);
    }
    c.people.iter().find(|p| p.floor.as_deref() == Some(floor) && p.role == role)
        .or_else(|| c.people.iter().find(|p| p.role == role))
}

fn build_stage(ps: &PlanStage, c: &Company, now: u64) -> MissionStage {
    let owner = find_specialist(c, &ps.floor, &ps.role, ps.assignee.as_deref());
    let reviewer = ps
        .reviewer_role
        .as_deref()
        .filter(|r| !r.trim().is_empty())
        .and_then(|r| find_specialist(c, &ps.floor, r, None));
    let status = if ps.depends_on.is_empty() { StageStatus::Active } else { StageStatus::Waiting };
    MissionStage {
        id: ps.id.clone(),
        floor: ps.floor.clone(),
        title: ps.title.clone(),
        role: ps.role.clone(),
        desc: ps.desc.clone(),
        depends_on: ps.depends_on.clone(),
        input_artifacts: ps.input_artifacts.clone(),
        output_artifact: ps.output_artifact.clone(),
        reviewer_role: ps.reviewer_role.clone(),
        assignee_id: owner.map(|p| p.id.clone()),
        assignee_name: owner.map(|p| p.name.clone()),
        reviewer_id: reviewer.map(|p| p.id.clone()),
        reviewer_name: reviewer.map(|p| p.name.clone()),
        status,
        returns: 0,
        handoff: None,
        verdict_notes: None,
        updated_at: now,
    }
}

/// Constructs a MissionState from an approved JobPlan containing stages.
pub fn from_plan(job: &Job, plan: &JobPlan, c: &Company, now: u64) -> MissionState {
    let stages: Vec<MissionStage> = plan.stages.iter().map(|ps| build_stage(ps, c, now)).collect();
    let ceo_name = person_by_id(c, FOUNDER_ID).map_or("CEO", |p| p.name.as_str()).to_string();
    let kickoff = FeedEntry {
        ts: now,
        from_id: FOUNDER_ID.into(),
        from_name: ceo_name,
        role: "founder".into(),
        kind: "ceo".into(),
        stage: None,
        text: format!("Mission approved: {}. {} stages queued.", plan.summary, stages.len()),
        artifact: None,
    };
    MissionState {
        job_id: job.id.clone(),
        title: job.title.clone(),
        summary: plan.summary.clone(),
        created_at: now,
        stages,
        feed: vec![kickoff],
    }
}

/// Root active stages to wake immediately after plan approval.
pub fn initial_wakes(m: &MissionState) -> Vec<WakeStage> {
    m.stages
        .iter()
        .filter(|s| s.status == StageStatus::Active)
        .filter_map(|s| {
            Some(WakeStage {
                stage_id: s.id.clone(),
                title: s.title.clone(),
                person_id: s.assignee_id.clone()?,
                upstream_handoff: None,
                input_artifacts: s.input_artifacts.clone(),
                output_artifact: s.output_artifact.clone(),
            })
        })
        .collect()
}

fn activate_unblocked(m: &mut MissionState, completed_handoff: Option<String>, now: u64) -> (Vec<WakeStage>, bool) {
    let done_ids: Vec<String> = m.stages.iter().filter(|s| s.status == StageStatus::Done).map(|s| s.id.clone()).collect();
    let mut wakes = Vec::new();
    for s in &mut m.stages {
        if s.status != StageStatus::Waiting {
            continue;
        }
        if s.depends_on.iter().all(|dep| done_ids.iter().any(|d| d == dep)) {
            s.status = StageStatus::Active;
            s.updated_at = now;
            if let Some(pid) = s.assignee_id.clone() {
                wakes.push(WakeStage {
                    stage_id: s.id.clone(),
                    title: s.title.clone(),
                    person_id: pid,
                    upstream_handoff: completed_handoff.clone(),
                    input_artifacts: s.input_artifacts.clone(),
                    output_artifact: s.output_artifact.clone(),
                });
            }
        }
    }
    let all_done = !m.stages.is_empty() && m.stages.iter().all(|s| s.status == StageStatus::Done);
    (wakes, all_done)
}

pub fn apply_post(m: &mut MissionState, from: &Person, stage: Option<String>, text: String, artifact: Option<String>, ts: u64) {
    m.feed.push(FeedEntry {
        ts,
        from_id: from.id.clone(),
        from_name: from.name.clone(),
        role: from.role.clone(),
        kind: if from.id == FOUNDER_ID { "ceo".into() } else { "post".into() },
        stage,
        text,
        artifact,
    });
}

pub fn apply_submit(m: &mut MissionState, from: &Person, stage_id: &str, handoff: String, artifact: Option<String>, ts: u64) -> SubmitOutcome {
    let Some(idx) = m.stages.iter().position(|s| s.id == stage_id) else {
        return SubmitOutcome::UnknownStage;
    };
    let final_artifact = artifact.or_else(|| m.stages[idx].output_artifact.clone());
    m.stages[idx].handoff = Some(handoff.clone());
    if final_artifact.is_some() {
        m.stages[idx].output_artifact = final_artifact.clone();
    }
    m.stages[idx].updated_at = ts;
    let stage_title = m.stages[idx].title.clone();
    let reviewer = m.stages[idx].reviewer_id.clone().filter(|r| r != &from.id);
    m.feed.push(FeedEntry {
        ts,
        from_id: from.id.clone(),
        from_name: from.name.clone(),
        role: from.role.clone(),
        kind: "handoff".into(),
        stage: Some(stage_id.to_string()),
        text: handoff.clone(),
        artifact: final_artifact.clone(),
    });
    if let Some(reviewer_id) = reviewer {
        m.stages[idx].status = StageStatus::InReview;
        return SubmitOutcome::NeedsReview {
            reviewer_id,
            stage_id: stage_id.to_string(),
            stage_title,
            submitter_name: from.name.clone(),
            handoff,
            artifact: final_artifact,
        };
    }
    m.stages[idx].status = StageStatus::Done;
    let (unblocked, all_done) = activate_unblocked(m, Some(handoff), ts);
    SubmitOutcome::Advanced { unblocked, all_done }
}

pub fn apply_verdict(m: &mut MissionState, from: &Person, stage_id: &str, pass: bool, notes: String, max_returns: u32, ts: u64) -> VerdictOutcome {
    let Some(idx) = m.stages.iter().position(|s| s.id == stage_id) else {
        return VerdictOutcome::UnknownStage;
    };
    m.stages[idx].verdict_notes = Some(notes.clone());
    m.stages[idx].updated_at = ts;
    let stage_title = m.stages[idx].title.clone();
    let owner_id = m.stages[idx].assignee_id.clone();
    let handoff = m.stages[idx].handoff.clone();
    let artifact = m.stages[idx].output_artifact.clone();
    m.feed.push(FeedEntry {
        ts,
        from_id: from.id.clone(),
        from_name: from.name.clone(),
        role: from.role.clone(),
        kind: "verdict".into(),
        stage: Some(stage_id.to_string()),
        text: format!("{}: {notes}", if pass { "PASS" } else { "CHANGES REQUESTED" }),
        artifact,
    });
    if pass {
        m.stages[idx].status = StageStatus::Done;
        let (unblocked, all_done) = activate_unblocked(m, handoff, ts);
        return VerdictOutcome::Passed { unblocked, all_done };
    }
    m.stages[idx].returns += 1;
    let returns = m.stages[idx].returns;
    if returns >= max_returns.max(1) {
        m.stages[idx].status = StageStatus::Blocked;
        return VerdictOutcome::Escalated { stage_id: stage_id.to_string(), stage_title, returns, notes };
    }
    m.stages[idx].status = StageStatus::ChangesRequested;
    VerdictOutcome::Returned { owner_id, stage_id: stage_id.to_string(), stage_title, returns, notes }
}

/// Directory storing one Mission under `<base>/missions/<job_id>`.
pub fn mission_dir(base: &Path, job_id: &str) -> PathBuf {
    base.join("missions").join(job_id)
}

/// Saves mission.json, brief.md, thread.jsonl, and per-stage handoffs.
pub fn save_mission(dir: &Path, m: &MissionState) -> io::Result<()> {
    let json = serde_json::to_string_pretty(m)?;
    write_new(&dir.join("mission.json"), &json)?;
    let brief = format!("# Mission {}: {}\n\n{}\n", m.job_id, m.title, m.summary);
    write_new(&dir.join("brief.md"), &brief)?;
    let thread = m.feed.iter().filter_map(|e| serde_json::to_string(e).ok()).collect::<Vec<_>>().join("\n");
    write_new(&dir.join("thread.jsonl"), &if thread.is_empty() { String::new() } else { format!("{thread}\n") })?;
    for s in &m.stages {
        if let Some(h) = &s.handoff {
            write_new(&dir.join("handoffs").join(format!("{}.md", s.id)), h)?;
        }
    }
    Ok(())
}

pub fn load_mission(dir: &Path) -> Option<MissionState> {
    let raw = fs::read_to_string(dir.join("mission.json")).ok()?;
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()
}

pub fn load_all_missions(root: &Path) -> BTreeMap<String, MissionState> {
    let mut out = BTreeMap::new();
    let Ok(entries) = fs::read_dir(root.join("missions")) else { return out };
    for e in entries.flatten() {
        if let Some(m) = load_mission(&e.path()) {
            out.insert(m.job_id.clone(), m);
        }
    }
    out
}

/// Mirrors a mission into every floor's `.bytehive/missions/<job_id>` so project-local
/// agents and news.mjs hooks always see live stage handoffs and feed updates.
pub fn persist_everywhere(root: &Path, c: &Company, m: &MissionState) {
    let _ = save_mission(&mission_dir(root, &m.job_id), m);
    let mut seen = Vec::new();
    for s in &m.stages {
        if seen.contains(&s.floor) {
            continue;
        }
        seen.push(s.floor.clone());
        if let Some(fl) = c.floors.iter().find(|f| f.id == s.floor) {
            let _ = save_mission(&mission_dir(&Path::new(&fl.dir).join(".bytehive"), &m.job_id), m);
        }
    }
}

#[cfg(test)]
#[path = "mission_tests.rs"]
mod tests;
