//! Per-CLI verified model catalog, reasoning/effort levels, launch-flag builder,
//! and cross-CLI sanitization. Every emitted flag is verified against real CLI
//! `--help` output so ByteHive never passes an unknown flag that breaks spawn.

use std::path::{Path, PathBuf};

/// One selectable model entry for a specific CLI engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    pub id: String,
    pub label: String,
}

/// One selectable reasoning/effort level supported by a CLI engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffortChoice {
    pub id: &'static str,
    pub label: &'static str,
}

const FULL_EFFORTS: &[EffortChoice] = &[
    EffortChoice { id: "low", label: "Low" },
    EffortChoice { id: "medium", label: "Medium" },
    EffortChoice { id: "high", label: "High" },
    EffortChoice { id: "xhigh", label: "XHigh" },
    EffortChoice { id: "max", label: "Max" },
];

const CODEX_EFFORTS: &[EffortChoice] = &[
    EffortChoice { id: "low", label: "Low" },
    EffortChoice { id: "medium", label: "Medium" },
    EffortChoice { id: "high", label: "High" },
    EffortChoice { id: "xhigh", label: "XHigh" },
];

/// Cohesive catalog & flag policy for every supported AI CLI engine.
pub struct CliModelCatalog;

impl CliModelCatalog {
    /// Normalizes any preset id, program name, or alias (e.g. `antigravity` -> `agy`, `cursor-agent` -> `cursor`).
    pub fn canonical_cli(cli: &str) -> String {
        let trimmed = cli.trim();
        crate::presets::preset(trimmed)
            .map(|p| p.id.to_string())
            .unwrap_or_else(|| trimmed.to_ascii_lowercase())
    }

    /// Rejects whitespace and shell/command metacharacters so unsafe IDs never persist, render, or spawn.
    pub fn is_safe_model_id(model: &str) -> bool {
        !model.is_empty() && !model.chars().any(|c| c.is_whitespace() || "\"'%^&|<>!;`$()".contains(c))
    }

    /// Trims whitespace and maps empty string or `"default"` to `None`.
    pub fn normalize_opt(value: Option<&str>) -> Option<String> {
        let s = value?.trim();
        (!s.is_empty() && !s.eq_ignore_ascii_case("default")).then(|| s.to_string())
    }

    fn resolve_layer(person: Option<&str>, role: Option<&str>) -> Option<String> {
        if person.is_some_and(|v| v.trim().eq_ignore_ascii_case("default")) {
            return None;
        }
        Self::normalize_opt(person).or_else(|| Self::normalize_opt(role))
    }

    /// Resolves effective `(model, effort)`: explicit `"default"` on person overrides role default to `None`;
    /// `None` inherits the role default; otherwise falls back to CLI native default (`None`).
    pub fn effective(
        person_model: Option<&str>,
        person_effort: Option<&str>,
        role_model: Option<&str>,
        role_effort: Option<&str>,
    ) -> (Option<String>, Option<String>) {
        (
            Self::resolve_layer(person_model, role_model),
            Self::resolve_layer(person_effort, role_effort),
        )
    }

    /// Persists a per-person override field: writes `"default"` sentinel when explicitly clearing to CLI default
    /// while the person's Role Pack holds a non-empty default, so `effective()` does not fall back to the role.
    pub fn persist_override(clean: Option<String>, role_default: Option<&str>) -> Option<String> {
        if clean.is_some() {
            clean
        } else if Self::normalize_opt(role_default).is_some() {
            Some("default".into())
        } else {
            None
        }
    }

    /// Supported effort/reasoning levels strictly matching what each CLI actually accepts.
    pub fn effort_choices(cli: &str) -> &'static [EffortChoice] {
        match Self::canonical_cli(cli).as_str() {
            "claude" | "agy" => FULL_EFFORTS,
            "codex" => CODEX_EFFORTS,
            _ => &[],
        }
    }

    /// Distinct model choices for `cli`, starting with `"default"` and dynamically merging
    /// locally configured models (`opencode.json`, `~/.codex/config.toml`) outside unit tests.
    pub fn model_choices(cli: &str) -> Vec<ModelChoice> {
        let mut out = Self::static_models(cli);
        if !cfg!(test) {
            match Self::canonical_cli(cli).as_str() {
                "opencode" => if let Some(p) = default_opencode_config_path() { Self::merge_choices(&mut out, load_opencode_models(&p)); },
                "codex" => if let Some(p) = default_codex_config_path() { Self::merge_choices(&mut out, load_codex_models(&p)); },
                _ => {}
            }
        }
        out
    }

    fn static_models(cli: &str) -> Vec<ModelChoice> {
        let pairs: &[(&str, &str)] = match Self::canonical_cli(cli).as_str() {
            "claude" => &[("default", "Default (CLI)"), ("opus", "Claude Opus"), ("sonnet", "Claude Sonnet"), ("haiku", "Claude Haiku"), ("fable", "Claude Fable")],
            "codex" => &[("default", "Default (CLI)"), ("gpt-5.4", "GPT-5.4"), ("gpt-5.3-codex", "GPT-5.3 Codex"), ("gpt-5.2-codex", "GPT-5.2 Codex"), ("o3", "o3")],
            "agy" => &[
                ("default", "Default (CLI)"),
                ("gemini-4-neon-high", "Gemini 4 Neon"),
                ("gemini-4-carbon-high", "Gemini 4 Carbon"),
                ("gemini-4-hydrogen-high", "Gemini 4 Hydrogen"),
                ("gemini-pro-orchestrator-argon", "Orchestrator Argon"),
                ("claude-opus-5-5-high", "Claude Opus 5.5"),
                ("claude-sonnet-5-5-high", "Claude Sonnet 5.5"),
            ],
            "opencode" => &[("default", "Default (CLI)"), ("anthropic/claude-sonnet-4-5", "Anthropic · Sonnet 4.5"), ("openai/gpt-5.2", "OpenAI · GPT-5.2"), ("google/gemini-2.5-pro", "Google · Gemini 2.5 Pro")],
            "cursor" => &[("default", "Default (CLI)"), ("sonnet-4-thinking", "Sonnet 4 Thinking"), ("gpt-5", "GPT-5"), ("opus-4", "Opus 4")],
            "gemini" => &[("default", "Default (CLI)"), ("gemini-2.5-pro", "Gemini 2.5 Pro"), ("gemini-2.5-flash", "Gemini 2.5 Flash")],
            "copilot" => &[("default", "Default (CLI)"), ("claude-sonnet-4.5", "Claude Sonnet 4.5"), ("gpt-5", "GPT-5")],
            "qwen" => &[("default", "Default (CLI)"), ("qwen3-coder-plus", "Qwen3 Coder Plus"), ("qwen3-max", "Qwen3 Max")],
            "aider" => &[("default", "Default (CLI)"), ("sonnet", "Claude Sonnet"), ("o3", "o3")],
            _ => &[("default", "Default (CLI)")],
        };
        pairs.iter().map(|(id, label)| ModelChoice { id: (*id).into(), label: (*label).into() }).collect()
    }

    fn merge_choices(base: &mut Vec<ModelChoice>, extras: Vec<ModelChoice>) {
        let mut insert_at = usize::from(base.first().is_some_and(|c| c.id == "default"));
        for item in extras {
            if !base.iter().any(|existing| existing.id.eq_ignore_ascii_case(&item.id)) {
                base.insert(insert_at, item);
                insert_at += 1;
            }
        }
    }

    /// Clears stale model/effort values incompatible with `target_cli`, preserving valid custom model IDs.
    pub fn sanitize_for_cli(target_cli: &str, model: Option<&str>, effort: Option<&str>) -> (Option<String>, Option<String>) {
        let canon = Self::canonical_cli(target_cli);
        let clean_effort = Self::normalize_opt(effort)
            .and_then(|e| Self::effort_choices(&canon).iter().find(|c| c.id.eq_ignore_ascii_case(&e)).map(|c| c.id.to_string()));
        let clean_model = Self::normalize_opt(model).filter(|m| Self::model_compatible(&canon, m));
        (clean_model, clean_effort)
    }

    fn model_compatible(canon_cli: &str, model: &str) -> bool {
        if !Self::is_safe_model_id(model) {
            return false;
        }
        let lower = model.to_ascii_lowercase();
        if Self::static_models(canon_cli).iter().any(|c| c.id != "default" && c.id.eq_ignore_ascii_case(model)) {
            return true;
        }
        let is_claude_alias = matches!(lower.as_str(), "opus" | "sonnet" | "haiku" | "fable");
        let is_o_series = matches!(lower.as_str(), "o1" | "o3" | "o4" | "o3-mini" | "o4-mini");
        match canon_cli {
            "claude" => !lower.contains('/') && !lower.starts_with("gpt-") && !lower.starts_with("gemini-") && !lower.starts_with("qwen") && !is_o_series,
            "codex" => !lower.contains('/') && !lower.starts_with("claude") && !lower.starts_with("gemini-") && !lower.starts_with("qwen") && !is_claude_alias,
            "agy" => !lower.contains('/') && !lower.starts_with("gpt-") && !lower.starts_with("qwen") && !is_claude_alias && !is_o_series,
            "opencode" => lower.contains('/'),
            "gemini" => !lower.contains('/') && !lower.starts_with("claude") && !lower.starts_with("gpt-") && !lower.starts_with("qwen") && !is_claude_alias && !is_o_series,
            "cursor" | "copilot" | "qwen" | "aider" => !lower.contains('/'),
            _ => false,
        }
    }

    /// Builds verified CLI launch flags for `(cli, model, effort)`.
    /// Unknown CLIs and top-level `opencode` (configured via `OPENCODE_CONFIG_DIR/opencode.json`) emit empty args.
    pub fn launch_model_args(cli: &str, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
        let canon = Self::canonical_cli(cli);
        let (model, effort) = Self::sanitize_for_cli(&canon, model, effort);
        let mut args = Vec::new();
        match canon.as_str() {
            "claude" | "agy" => {
                if let Some(m) = model { args.extend(["--model".into(), m]); }
                if let Some(e) = effort { args.extend(["--effort".into(), e]); }
            }
            "codex" => {
                if let Some(m) = model { args.extend(["--model".into(), m]); }
                if let Some(e) = effort { args.extend(["-c".into(), format!("model_reasoning_effort='{e}'")]); }
            }
            "cursor" | "gemini" | "copilot" | "qwen" | "aider" => {
                if let Some(m) = model { args.extend(["--model".into(), m]); }
            }
            _ => {}
        }
        args
    }

    /// Formats a compact header/composer badge like `"Antigravity · Gemini 4 Neon · High"` or `"Codex"`.
    pub fn format_engine_badge(cli: &str, model: Option<&str>, effort: Option<&str>) -> String {
        let (model, effort) = Self::sanitize_for_cli(cli, model, effort);
        let mut parts = vec![short_engine_name(cli).to_string()];
        if let Some(m) = model {
            parts.push(short_model_label(cli, &m));
        }
        if let Some(e) = effort {
            let lbl = Self::effort_choices(cli).iter().find(|c| c.id.eq_ignore_ascii_case(&e)).map(|c| c.label);
            parts.push(lbl.unwrap_or(&e).to_string());
        }
        parts.join(" · ")
    }
}

fn short_engine_name(cli: &str) -> &str {
    match CliModelCatalog::canonical_cli(cli).as_str() {
        "claude" => "Claude",
        "codex" => "Codex",
        "agy" => "Antigravity",
        "opencode" => "OpenCode",
        "gemini" => "Gemini",
        "cursor" => "Cursor",
        "copilot" => "Copilot",
        "qwen" => "Qwen",
        "aider" => "Aider",
        "goose" => "Goose",
        _ => cli,
    }
}

fn short_model_label(cli: &str, model_id: &str) -> String {
    if let Some(found) = CliModelCatalog::static_models(cli).into_iter().find(|c| c.id.eq_ignore_ascii_case(model_id)) {
        return found.label.strip_prefix("Claude ").unwrap_or(&found.label).to_string();
    }
    let tail = model_id.rsplit('/').next().unwrap_or(model_id);
    if tail.chars().count() > 18 { format!("{}…", tail.chars().take(17).collect::<String>()) } else { tail.to_string() }
}

/// Parses locally configured OpenCode models from an `opencode.json` file.
pub fn load_opencode_models(path: &Path) -> Vec<ModelChoice> {
    let Ok(raw) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')) else { return Vec::new() };
    let mut out: Vec<ModelChoice> = Vec::new();
    let mut push = |id: String, label: String| {
        let id = id.trim().to_string();
        if !id.is_empty() && !out.iter().any(|c| c.id.eq_ignore_ascii_case(&id)) {
            out.push(ModelChoice { id, label });
        }
    };
    if let Some(m) = val.get("model").and_then(|v| v.as_str()) {
        push(m.to_string(), format!("{} (configured)", m.rsplit('/').next().unwrap_or(m)));
    }
    if let Some(m) = val.get("small_model").and_then(|v| v.as_str()) {
        push(m.to_string(), format!("{} (small)", m.rsplit('/').next().unwrap_or(m)));
    }
    if let Some(providers) = val.get("provider").and_then(|v| v.as_object()) {
        for (prov, cfg) in providers {
            let Some(models) = cfg.get("models").and_then(|v| v.as_object()) else { continue };
            for (mid, mcfg) in models {
                let name = mcfg.get("name").and_then(|v| v.as_str()).unwrap_or(mid);
                push(format!("{prov}/{mid}"), format!("{prov} · {name}"));
            }
        }
    }
    out
}

/// Parses the active `model = "..."` line from a Codex `config.toml` file.
pub fn load_codex_models(path: &Path) -> Vec<ModelChoice> {
    let Ok(raw) = std::fs::read_to_string(path) else { return Vec::new() };
    for line in raw.trim_start_matches('\u{feff}').lines() {
        let t = line.trim();
        if t.starts_with('[') { break; }
        if let Some(val) = t.strip_prefix("model").and_then(|r| r.trim_start().strip_prefix('=')) {
            let id = val.trim().trim_matches('"').trim_matches('\'').trim();
            if !id.is_empty() {
                return vec![ModelChoice { id: id.to_string(), label: format!("{id} (config)") }];
            }
        }
    }
    Vec::new()
}

fn default_opencode_config_path() -> Option<PathBuf> {
    Some(crate::harness::opencode::owners_dir()?.join("opencode.json"))
}

fn default_codex_config_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex").join("config.toml"))
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
