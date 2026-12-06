//! Structured agent thinking & execution step model + CLI terminal activity parser.
//!
//! - `mod.rs`: domain structs (`ActivityPhase`, `StepKind`, `StepStatus`, `ActivityStep`,
//!   `MessageActivity`, `LiveAgentActivity`)
//! - `parser.rs`: live CLI terminal screen parser (`agy`, `claude`, `codex`, `opencode`)

mod parser;

use serde::{Deserialize, Serialize};

pub use parser::parse_live_activity;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActivityPhase {
    Thinking,
    Reading,
    Editing,
    Running,
    CallingTool,
    #[default]
    Working,
}

impl ActivityPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Thinking => "Thinking",
            Self::Reading => "Exploring files",
            Self::Editing => "Editing files",
            Self::Running => "Running command",
            Self::CallingTool => "Calling tools",
            Self::Working => "Working",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepKind {
    Read,
    Edit,
    Command,
    McpTool,
    Checklist,
}

impl StepKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Read => "READ",
            Self::Edit => "EDIT",
            Self::Command => "CMD",
            Self::McpTool => "MCP",
            Self::Checklist => "STEP",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepStatus {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityStep {
    pub kind: StepKind,
    pub label: String,
    pub status: StepStatus,
}

/// Persisted reasoning + tool-step summary attached to completed agent/CEO/solo messages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageActivity {
    #[serde(default)]
    pub duration_secs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ActivityStep>,
    #[serde(default)]
    pub files_touched: u32,
    #[serde(default)]
    pub tools_used: u32,
}

impl MessageActivity {
    /// Compact collapsed accordion header, e.g. `"Thought 18s · 6 steps (3 files, 2 tools)"`.
    pub fn summary_label(&self) -> String {
        let mut parts = Vec::new();
        if self.duration_secs > 0 {
            parts.push(format!("Thought {}", format_elapsed(self.duration_secs)));
        } else {
            parts.push("Activity".into());
        }
        if !self.steps.is_empty() {
            let n = self.steps.len();
            let step_word = if n == 1 { "step" } else { "steps" };
            let mut details = Vec::new();
            if self.files_touched > 0 {
                details.push(format!("{} {}", self.files_touched, if self.files_touched == 1 { "file" } else { "files" }));
            }
            if self.tools_used > 0 {
                details.push(format!("{} {}", self.tools_used, if self.tools_used == 1 { "tool" } else { "tools" }));
            }
            if details.is_empty() {
                parts.push(format!("{n} {step_word}"));
            } else {
                parts.push(format!("{n} {step_word} ({})", details.join(", ")));
            }
        }
        parts.join(" · ")
    }
}

/// Live parsed execution state for an actively working agent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveAgentActivity {
    pub phase: ActivityPhase,
    pub elapsed_secs: u64,
    pub thinking_preview: Option<String>,
    pub steps: Vec<ActivityStep>,
}

impl LiveAgentActivity {
    /// Converts a live snapshot into a persisted `MessageActivity` (marking remaining running steps Done).
    pub fn to_persisted(&self) -> Option<MessageActivity> {
        if self.steps.is_empty() && self.thinking_preview.is_none() && self.elapsed_secs == 0 {
            return None;
        }
        let steps: Vec<ActivityStep> = self
            .steps
            .iter()
            .map(|s| ActivityStep {
                kind: s.kind,
                label: s.label.clone(),
                status: if s.status == StepStatus::Running { StepStatus::Done } else { s.status },
            })
            .collect();
        let files_touched = steps.iter().filter(|s| matches!(s.kind, StepKind::Read | StepKind::Edit)).count() as u32;
        let tools_used = steps.iter().filter(|s| matches!(s.kind, StepKind::Command | StepKind::McpTool)).count() as u32;
        Some(MessageActivity {
            duration_secs: self.elapsed_secs,
            thinking_summary: self.thinking_preview.clone(),
            steps,
            files_touched,
            tools_used,
        })
    }
}

pub fn format_elapsed(secs: u64) -> String {
    if secs < 60 { format!("{secs}s") } else { format!("{}m {:02}s", secs / 60, secs % 60) }
}
