//! Persistent global Owner Profile Memory (`~/.bytehive/owner-profile.json`).
//!
//! Stores durable, concise traits about the human owner across projects and months
//! (communication style, engineering habits, product principles, preferences).
//! Enforces strict caps (<= 30 traits, <= 240 chars each), secret filtering,
//! deduplication, `supersedes` replacement, atomic disk persistence, and a
//! <= 2048-byte prompt formatter injected once at agent session startup.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::store::{missing, parse_owned, write_whole};

pub const PROFILE_VERSION: u8 = 1;
pub const MAX_TRAITS: usize = 30;
pub const MAX_TRAIT_CHARS: usize = 240;
pub const MAX_PROMPT_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TraitCategory {
    Style,
    Communication,
    Engineering,
    Product,
    Preference,
    Principle,
}

impl TraitCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Style => "style",
            Self::Communication => "communication",
            Self::Engineering => "engineering",
            Self::Product => "product",
            Self::Preference => "preference",
            Self::Principle => "principle",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerTrait {
    pub id: String,
    pub category: TraitCategory,
    pub text: String,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerProfile {
    #[serde(default = "profile_version")]
    pub version: u8,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub traits: Vec<OwnerTrait>,
}

fn profile_version() -> u8 {
    PROFILE_VERSION
}

impl Default for OwnerProfile {
    fn default() -> Self {
        Self { version: PROFILE_VERSION, updated_at: 0, traits: Vec::new() }
    }
}

/// Canonical path under a given home directory: `<home>/.bytehive/owner-profile.json`.
pub fn profile_path_in(home: &Path) -> PathBuf {
    home.join(".bytehive").join("owner-profile.json")
}

/// Default global path for the current OS user (`USERPROFILE` or `HOME`).
pub fn default_profile_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(profile_path_in(Path::new(&home)))
}

fn norm_text(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches(['.', ' '])
        .to_string()
}

fn clean_trait_text(raw: &str) -> Result<String, String> {
    let single = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.is_empty() {
        return Err("Owner profile trait text must not be empty.".into());
    }
    if single.chars().count() > MAX_TRAIT_CHARS {
        return Err(format!("Keep owner profile traits under {MAX_TRAIT_CHARS} characters."));
    }
    if crate::memory::looks_secret(&single) {
        return Err("That looks like a secret, key, token, or password. Owner profile never stores secrets.".into());
    }
    Ok(single)
}

fn parse_id_num(id: &str) -> Option<u64> {
    id.strip_prefix("op")?.parse::<u64>().ok()
}

fn next_trait_id(traits: &[OwnerTrait]) -> String {
    let max_n = traits
        .iter()
        .flat_map(|t| [parse_id_num(&t.id), t.supersedes.as_deref().and_then(parse_id_num)])
        .flatten()
        .max()
        .unwrap_or(0);
    format!("op{}", max_n + 1)
}

impl OwnerProfile {
    /// Parses JSON forgivingly (BOM-safe); drops blank or secret-bearing entries on load.
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.trim().is_empty() {
            return Ok(Self::default());
        }
        let mut parsed: Self = parse_owned(raw).map_err(|_| "owner-profile.json is not valid JSON.".to_string())?;
        parsed.version = PROFILE_VERSION;
        let mut clean: Vec<OwnerTrait> = Vec::new();
        for mut item in parsed.traits {
            let Ok(text) = clean_trait_text(&item.text) else { continue };
            if clean.iter().any(|existing| norm_text(&existing.text) == norm_text(&text)) {
                continue;
            }
            if item.id.trim().is_empty() {
                item.id = next_trait_id(&clean);
            }
            item.text = text;
            clean.push(item);
            if clean.len() >= MAX_TRAITS {
                break;
            }
        }
        parsed.traits = clean;
        Ok(parsed)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn serialize(&self) -> String {
        serde_json::to_string_pretty(self).expect("owner profile serializes") + "\n"
    }

    /// Loads `path`, returning an empty profile when missing.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(raw) => Self::parse(&raw),
            Err(e) if missing(&e) => Ok(Self::default()),
            Err(e) => Err(format!("Could not read owner-profile.json: {e}")),
        }
    }

    /// Atomically persists the profile via sibling `.tmp` + rename.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let dir = path.parent().ok_or_else(|| "Invalid owner profile path.".to_string())?;
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("owner-profile.json");
        let tmp = format!("{name}.{}.tmp", std::process::id());
        write_whole(dir, &tmp, name, &self.serialize()).map_err(|e| format!("Could not save owner-profile.json: {e}"))
    }

    /// Adds, deduplicates, or supersedes a durable owner trait while enforcing caps and secret filtering.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn upsert(
        &mut self,
        category: TraitCategory,
        text: &str,
        by: &str,
        now: u64,
        replaces_id: Option<&str>,
    ) -> Result<OwnerTrait, String> {
        let clean = clean_trait_text(text)?;
        let norm_new = norm_text(&clean);
        let replace_key = replaces_id.map(str::trim).filter(|s| !s.is_empty());

        if let Some(rid) = replace_key {
            let Some(pos) = self.traits.iter().position(|t| t.id.eq_ignore_ascii_case(rid)) else {
                return Err(format!("No owner profile trait \"{rid}\" found to replace."));
            };
            let old_id = self.traits[pos].id.clone();
            // If another trait already carries the exact normalized text, keep that one and drop the superseded slot.
            if let Some(dup_idx) = self.traits.iter().position(|t| t.id != old_id && norm_text(&t.text) == norm_new) {
                self.traits.remove(pos);
                let adj = if dup_idx > pos { dup_idx - 1 } else { dup_idx };
                self.traits[adj].category = category;
                self.traits[adj].updated_at = now;
                self.traits[adj].by = by.to_string();
                self.traits[adj].supersedes = Some(old_id);
                self.updated_at = now;
                return Ok(self.traits[adj].clone());
            }
            let id = next_trait_id(&self.traits);
            let entry = OwnerTrait {
                id,
                category,
                text: clean,
                updated_at: now,
                by: by.to_string(),
                supersedes: Some(old_id),
            };
            self.traits[pos] = entry.clone();
            self.updated_at = now;
            return Ok(entry);
        }

        if let Some(existing) = self.traits.iter_mut().find(|t| norm_text(&t.text) == norm_new) {
            existing.category = category;
            existing.updated_at = now;
            existing.by = by.to_string();
            self.updated_at = now;
            return Ok(existing.clone());
        }

        if self.traits.len() >= MAX_TRAITS {
            return Err(format!(
                "Owner profile is full ({MAX_TRAITS} traits). Pass replacesId to supersede an outdated trait."
            ));
        }

        let entry = OwnerTrait {
            id: next_trait_id(&self.traits),
            category,
            text: clean,
            updated_at: now,
            by: by.to_string(),
            supersedes: None,
        };
        self.traits.push(entry.clone());
        self.updated_at = now;
        Ok(entry)
    }

    /// Formats active traits into a compact prompt section strictly capped at `MAX_PROMPT_BYTES` (2048 bytes).
    pub fn format_for_prompt(&self) -> Option<String> {
        if self.traits.is_empty() {
            return None;
        }
        let header = "Owner profile (lasting preferences across projects; apply directly without re-asking):\n";
        let mut out = String::from(header);
        let mut added = 0usize;
        for t in &self.traits {
            let line = format!("- [{}|{}] {}\n", t.id, t.category.as_str(), t.text);
            if out.len() + line.len() > MAX_PROMPT_BYTES {
                break;
            }
            out.push_str(&line);
            added += 1;
        }
        if added == 0 {
            return None;
        }
        Some(out.trim_end().to_string())
    }
}

/// Appends the formatted Owner Profile from `path` onto `prompt` when non-empty.
pub fn append_owner_profile(prompt: &mut String, path: &Path) {
    if let Ok(profile) = OwnerProfile::load(path)
        && let Some(block) = profile.format_for_prompt()
    {
        prompt.push_str("\n\n");
        prompt.push_str(&block);
    }
}

#[cfg(test)]
#[path = "owner_profile_tests.rs"]
mod tests;
