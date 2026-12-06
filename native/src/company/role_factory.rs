//! CEO Role-Pack Factory: production quality gate, skill-slug safety validation,
//! RoleDef manufacturing, and atomic persistence of `roles/<id>/skills/<slug>/SKILL.md`.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::models::CliModelCatalog;
use super::org::valid_role_id;
use super::roles::{self, write_new};
use super::types::{FOUNDER_ID, Look, Rank, RoleDef};

/// Minimum prompt character count for a production-grade manufactured Role Pack.
pub const MIN_PROMPT_CHARS: usize = 320;
/// Minimum handoff template length for concrete deliverables & handoff contracts.
pub const MIN_HANDOFF_CHARS: usize = 16;
/// Minimum SKILL.md content length so empty stub skills are rejected.
pub const MIN_SKILL_CHARS: usize = 24;

/// A single skill file (`roles/<role>/skills/<name>/SKILL.md`) drafted for a Role Pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleSkillDraft {
    pub name: String,
    pub content: String,
}

/// Live readiness report for a Role Pack's SOP prompt and handoff contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleQualityReport {
    pub strong: bool,
    pub score: u8,
    pub prompt_chars: usize,
    pub has_handoff: bool,
    pub missing_pillars: Vec<String>,
}

/// Borrowed input bundle validated and manufactured by `RolePackFactory`.
pub struct RolePackDraft<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub department: &'a str,
    pub cli: &'a str,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub prompt: &'a str,
    pub handoff_template: Option<&'a str>,
    pub memory: Option<&'a str>,
    pub skills: &'a [RoleSkillDraft],
    pub mcp_servers: &'a [String],
    pub writable_paths: &'a [String],
    pub deny_tools: &'a [String],
}

/// Lenient deserializer for `NewRole.skills`: accepts structured `{ name, content }` objects
/// and safely skips malformed non-object entries (such as legacy string arrays in tests).
pub fn deserialize_skill_drafts<'de, D>(deserializer: D) -> Result<Vec<RoleSkillDraft>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<Vec<serde_json::Value>>::deserialize(deserializer)?.unwrap_or_default();
    let mut out = Vec::new();
    for item in raw {
        if let Ok(draft) = serde_json::from_value::<RoleSkillDraft>(item) {
            out.push(draft);
        }
    }
    Ok(out)
}

/// Validates Role Pack quality, structure, and path safety for skills.
pub struct RolePackValidator;

impl RolePackValidator {
    /// Strict slug check for `roles/<id>/skills/<slug>/SKILL.md`:
    /// 2..=40 lowercase ASCII letters/digits/dashes, starting with a letter, ending alphanumeric,
    /// blocking `..`, `/`, `\`, Windows reserved names, and whitespace.
    pub fn valid_skill_slug(slug: &str) -> bool {
        let b = slug.as_bytes();
        if !(2..=40).contains(&b.len()) {
            return false;
        }
        if !b[0].is_ascii_lowercase() || !(b[b.len() - 1].is_ascii_lowercase() || b[b.len() - 1].is_ascii_digit()) {
            return false;
        }
        if slug.contains("--") || !b.iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-') {
            return false;
        }
        let device = matches!(slug, "con" | "prn" | "aux" | "nul")
            || (b.len() == 4 && (slug.starts_with("com") || slug.starts_with("lpt")) && (b'1'..=b'9').contains(&b[3]));
        !device
    }

    /// Evaluates a Role Pack's prompt and handoff template against the 4 core harness pillars.
    pub fn evaluate_quality(prompt: &str, handoff_template: Option<&str>) -> RoleQualityReport {
        let trimmed = prompt.trim();
        let lower = trimmed.to_lowercase();
        let prompt_chars = trimmed.chars().count();
        let has_handoff = handoff_template.is_some_and(|h| h.trim().chars().count() >= MIN_HANDOFF_CHARS);

        let pillars: [(&str, &[&str]); 4] = [
            (
                "Mission & Domain Mastery",
                &["mission", "domain", "mastery", "objective", "expertise", "ownership", "mandate", "you are a", "you are the", "sứ mệnh", "chuyên môn"],
            ),
            (
                "Step-by-Step SOP & Frameworks",
                &["sop", "step-by-step", "operating procedure", "workflow", "framework", "methodology", "playbook", "process", "quy trình"],
            ),
            (
                "Hard Guardrails & Anti-Patterns",
                &["guardrail", "anti-pattern", "anti pattern", "never ", "must not", "do not ", "forbidden", "prohibited", "hard rule", "constraint", "boundary", "tuyệt đối không"],
            ),
            (
                "Quality Bar & Verification Rubric",
                &["quality", "verification", "rubric", "self-check", "self check", "checklist", "acceptance", "definition of done", "verify", "audit", "evidence", "tiêu chuẩn", "kiểm chứng"],
            ),
        ];

        let has_numbered_steps = lower.contains("1.") && lower.contains("2.");
        let mut missing = Vec::new();
        for (idx, (label, needles)) in pillars.iter().enumerate() {
            let hit = needles.iter().any(|k| lower.contains(k)) || (idx == 1 && has_numbered_steps);
            if !hit {
                missing.push((*label).to_string());
            }
        }
        let score = (4 - missing.len()) as u8;
        let strong = score == 4 && prompt_chars >= MIN_PROMPT_CHARS && has_handoff;
        RoleQualityReport { strong, score, prompt_chars, has_handoff, missing_pillars: missing }
    }

    /// Enforces production depth & safety on manufactured or upgraded Role Packs.
    pub fn validate_new_role_pack(draft: &RolePackDraft<'_>) -> Result<RoleQualityReport, Vec<String>> {
        let mut errors = Vec::new();
        let id = draft.id.trim();
        if id == FOUNDER_ID {
            errors.push("Role founder refused: the company has one.".into());
        } else if !valid_role_id(id) {
            errors.push(format!(
                "Role {id} refused: an id is 2 to 31 lowercase letters, digits or dashes, starting with a letter, and not a Windows device name."
            ));
        }
        if draft.title.trim().is_empty() {
            errors.push(format!("Role {id} has no title."));
        }
        if draft.department.trim().is_empty() {
            errors.push(format!("Role {id} has no department."));
        }

        let report = Self::evaluate_quality(draft.prompt, draft.handoff_template);
        if report.prompt_chars == 0 {
            errors.push(format!("Role {id} has no prompt."));
        } else {
            if report.prompt_chars < MIN_PROMPT_CHARS {
                errors.push(format!(
                    "Role {id} prompt is too short ({} chars; need at least {MIN_PROMPT_CHARS} chars for a production Role Pack).",
                    report.prompt_chars
                ));
            }
            if !report.missing_pillars.is_empty() {
                errors.push(format!(
                    "Role {id} prompt is missing required harness pillars: {}. Include clear sections for Mission & Domain Mastery, Step-by-Step SOP & Frameworks, Hard Guardrails & Anti-Patterns, and Quality Bar & Verification Rubric.",
                    report.missing_pillars.join(", ")
                ));
            }
        }
        if !report.has_handoff {
            errors.push(format!(
                "Role {id} requires a non-empty handoffTemplate (>= {MIN_HANDOFF_CHARS} chars) defining deliverables and handoff contract."
            ));
        }

        let mut seen_skills = HashSet::new();
        for skill in draft.skills {
            let slug = skill.name.trim();
            if !Self::valid_skill_slug(slug) {
                errors.push(format!(
                    "Role {id} skill '{slug}' refused: skill slug must be 2..=40 lowercase letters, digits, or single dashes starting with a letter (no paths or Windows device names)."
                ));
            } else if !seen_skills.insert(slug.to_string()) {
                errors.push(format!("Role {id} lists duplicate skill '{slug}'."));
            }
            if skill.content.trim().chars().count() < MIN_SKILL_CHARS {
                errors.push(format!(
                    "Role {id} skill '{slug}' content is too short (need at least {MIN_SKILL_CHARS} chars of actionable SKILL.md guidance)."
                ));
            }
        }

        if errors.is_empty() { Ok(report) } else { Err(errors) }
    }
}

/// Manufactures and atomically persists deep Role Packs + `skills/<slug>/SKILL.md` files.
pub struct RolePackFactory;

impl RolePackFactory {
    /// Builds a clean `RoleDef` from a validated `RolePackDraft`, forcing Staff rank for new roles,
    /// validating CLI presets, and sanitizing model/effort.
    pub fn build_role_def(draft: &RolePackDraft<'_>, existing: Option<&RoleDef>, look_index: usize) -> RoleDef {
        let palette = ["#60a5fa", "#34d399", "#a78bfa", "#fb7185", "#38bdf8", "#f472b6", "#facc15"];
        let cli = crate::presets::preset(draft.cli)
            .map(|p| p.id.to_string())
            .unwrap_or_else(|| existing.map(|r| r.cli.clone()).unwrap_or_else(|| "claude".into()));
        let (model, effort) = CliModelCatalog::sanitize_for_cli(&cli, draft.model, draft.effort);
        let skills: Vec<String> = draft
            .skills
            .iter()
            .map(|s| s.name.trim().to_string())
            .filter(|s| RolePackValidator::valid_skill_slug(s))
            .collect();
        let clean_vec = |items: &[String]| -> Vec<String> {
            items.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
        };
        let look = existing.map(|r| r.look.clone()).unwrap_or(Look {
            shirt: palette[look_index % palette.len()].into(),
            hair: "#2a2e3a".into(),
            prop: "laptop".into(),
            edited: None,
            extra: serde_json::Map::new(),
        });
        RoleDef {
            id: draft.id.trim().to_string(),
            title: draft.title.trim().to_string(),
            department: draft.department.trim().to_string(),
            rank: existing.map(|r| r.rank.clone()).unwrap_or(Rank::Staff),
            cli,
            model,
            effort,
            deny_tools: clean_vec(draft.deny_tools),
            look,
            prompt: draft.prompt.trim().to_string(),
            skills,
            mcp_servers: clean_vec(draft.mcp_servers),
            writable_paths: clean_vec(draft.writable_paths),
            handoff_template: draft.handoff_template.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            memory: draft.memory.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
        }
    }

    /// Loads a role's current `SKILL.md` files into editable `RoleSkillDraft` records.
    pub fn load_skill_drafts(root: &Path, role: &RoleDef) -> Vec<RoleSkillDraft> {
        roles::role_skills(root, role)
            .into_iter()
            .map(|s| RoleSkillDraft { name: s.name, content: s.text })
            .collect()
    }

    /// Persists `role.json`, `prompt.md`, optional `memory.md`, and every `skills/<slug>/SKILL.md`,
    /// removing deleted skill folders cleanly so stale skills never linger.
    pub fn save_role_pack_with_skills(root: &Path, role: &RoleDef, skills: &[RoleSkillDraft]) -> io::Result<RoleDef> {
        let mut clean_slugs = Vec::new();
        for s in skills {
            let slug = s.name.trim();
            if !RolePackValidator::valid_skill_slug(slug) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("invalid skill slug: {slug}")));
            }
            if !clean_slugs.iter().any(|x: &String| x == slug) {
                clean_slugs.push(slug.to_string());
            }
        }
        let mut persisted = role.clone();
        persisted.skills = clean_slugs.clone();
        roles::save_one(root, &persisted)?;

        let skills_root = root.join("roles").join(&persisted.id).join("skills");
        for s in skills {
            let slug = s.name.trim();
            write_new(&skills_root.join(slug).join("SKILL.md"), s.content.trim())?;
        }
        if let Ok(entries) = fs::read_dir(&skills_root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !clean_slugs.iter().any(|keep| keep == &name) {
                    let path = entry.path();
                    if path.is_dir() {
                        let _ = fs::remove_dir_all(&path);
                    } else {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
        Ok(persisted)
    }

    /// Synchronizes a specialist's CLI, session, and model/effort after a Role Pack update.
    /// Clears `p.session` on CLI switch, preserves `None` inheritance of Role Pack defaults,
    /// and sanitizes incompatible per-person overrides cleanly.
    pub fn sync_person_to_role(
        p: &mut super::types::Person,
        new_cli: Option<&str>,
        req_model: Option<&str>,
        req_effort: Option<&str>,
        role_model: Option<&str>,
        role_effort: Option<&str>,
    ) {
        if let Some(cli) = new_cli
            && !p.cli.eq_ignore_ascii_case(cli)
        {
            p.cli = cli.to_string();
            p.session = None;
        }
        let next = |cur: &Option<String>, req: Option<&str>, rdef: Option<&str>, is_model: bool| -> Option<String> {
            let san = |v: Option<&str>| {
                if is_model { CliModelCatalog::sanitize_for_cli(&p.cli, v, None).0 } else { CliModelCatalog::sanitize_for_cli(&p.cli, None, v).1 }
            };
            if let Some(explicit) = req {
                return CliModelCatalog::persist_override(san(Some(explicit)), rdef);
            }
            match cur.as_deref() {
                None => None,
                Some(s) if s.trim().eq_ignore_ascii_case("default") => CliModelCatalog::persist_override(None, rdef),
                Some(s) => san(Some(s)),
            }
        };
        p.model = next(&p.model, req_model, role_model, true);
        p.effort = next(&p.effort, req_effort, role_effort, false);
    }
}

#[cfg(test)]
#[path = "role_factory_tests.rs"]
pub(crate) mod tests;
