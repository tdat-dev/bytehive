//! Deterministic episodic memory digest builder, forgetting-curve pruning, and
//! atomic JSONL storage (`<company_root>/memory/episodes.jsonl`).

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::chat::{ChatMessage, ChatRoom};
use super::store::write_whole;

pub const EPISODE_VERSION: u8 = 1;
pub const MAX_SUMMARY_CHARS: usize = 320;
pub const MAX_EPISODES: usize = 240;
const HALF_LIFE_DAYS: f64 = 30.0;
const MS_PER_DAY: f64 = 86_400_000.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    #[serde(default = "episode_version")]
    pub version: u8,
    pub id: String,
    pub date: String,
    pub room: String,
    pub seq_range: [u64; 2],
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub last_ts: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_points: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owner_directives: Vec<String>,
    pub importance: u8,
    pub summary: String,
}

pub(crate) fn episode_version() -> u8 {
    EPISODE_VERSION
}

pub fn memory_dir(root: &Path) -> PathBuf {
    root.join("memory")
}

pub fn episodes_path(root: &Path) -> PathBuf {
    memory_dir(root).join("episodes.jsonl")
}

pub fn load_episodes(root: &Path) -> Vec<Episode> {
    let Ok(raw) = fs::read_to_string(episodes_path(root)) else { return Vec::new() };
    raw.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            (!trimmed.is_empty()).then(|| serde_json::from_str::<Episode>(trimmed).ok()).flatten()
        })
        .collect()
}

pub fn save_episodes(root: &Path, episodes: &[Episode]) -> Result<(), String> {
    let mut out = String::new();
    for ep in episodes {
        out.push_str(&serde_json::to_string(ep).map_err(|e| e.to_string())?);
        out.push('\n');
    }
    let tmp = format!("episodes.{}.tmp", std::process::id());
    write_whole(&memory_dir(root), &tmp, "episodes.jsonl", &out).map_err(|e| e.to_string())
}

fn compact_line(raw: &str, max_chars: usize) -> String {
    let single = raw
        .replace(['\u{2014}', '\u{2013}'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if single.chars().count() <= max_chars {
        return single;
    }
    let cut: String = single.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{}...", cut.trim_end())
}

fn is_stopword(w: &str) -> bool {
    matches!(
        w,
        "the" | "and" | "for" | "with" | "that" | "this" | "from" | "are" | "was" | "were" | "have" | "has"
            | "had" | "not" | "but" | "you" | "your" | "our" | "all" | "can" | "will" | "just" | "into" | "out"
            | "about" | "when" | "what" | "where" | "which" | "then" | "than" | "also" | "only" | "each" | "more"
            | "done" | "ok" | "yes" | "please" | "thanks" | "cua" | "cho" | "voi" | "khong" | "nhung"
            | "duoc" | "trong" | "nay" | "khi" | "neu" | "thi" | "nhu" | "cac" | "mot" | "van" | "minh" | "ban"
    )
}

fn extract_topics(msgs: &[ChatMessage]) -> Vec<String> {
    let mut freq: HashMap<String, usize> = HashMap::new();
    for m in msgs {
        if crate::memory::looks_secret(&m.text) {
            continue;
        }
        for tok in m.text.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_') {
            let low = tok.trim_matches(['-', '_']).to_lowercase();
            if low.chars().count() < 3 || low.chars().all(|c| c.is_ascii_digit()) || is_stopword(&low) {
                continue;
            }
            *freq.entry(low).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(String, usize)> = freq.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.into_iter().take(5).map(|(k, _)| k).collect()
}

fn looks_like_decision(m: &ChatMessage) -> bool {
    if m.kind == "decision" || m.pin_id.is_some() {
        return true;
    }
    let low = m.text.to_lowercase();
    ["decided", "decision", "agreed", "approved", "shipped", "verdict pass", "must ", "rule:", "chot ", "quyet dinh"]
        .iter()
        .any(|k| low.contains(k))
}

fn format_utc_date(ts_ms: u64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ts_ms as i64)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

pub(crate) fn build_episode(room: &str, chunk: &[ChatMessage], room_json: Option<&ChatRoom>, now_ms: u64) -> Episode {
    let seq_start = chunk.first().map(|m| m.seq).unwrap_or(0);
    let seq_end = chunk.last().map(|m| m.seq).unwrap_or(seq_start);
    let last_ts = chunk.iter().map(|m| m.ts).max().unwrap_or(now_ms);
    let date = format_utc_date(if last_ts > 0 { last_ts } else { now_ms });
    let topics = extract_topics(chunk);

    let mut decisions = Vec::new();
    let mut owner_directives = Vec::new();
    let mut has_milestone = chunk.len() >= 15;
    for m in chunk {
        if crate::memory::looks_secret(&m.text) {
            continue;
        }
        if m.artifact.is_some() || matches!(m.kind.as_str(), "verdict" | "handoff") {
            has_milestone = true;
        }
        if (m.from_id == "owner" || m.role == "owner") && owner_directives.len() < 4 {
            let line = compact_line(&m.text, 120);
            if !line.is_empty() && !owner_directives.contains(&line) {
                owner_directives.push(line);
            }
        }
        if looks_like_decision(m) && decisions.len() < 4 {
            let line = compact_line(&m.text, 120);
            if !line.is_empty() && !decisions.contains(&line) {
                decisions.push(line);
            }
        }
    }

    let mut pinned_points = Vec::new();
    if let Some(rj) = room_json {
        for kp in &rj.key_points {
            if kp.seq >= seq_start && kp.seq <= seq_end && !crate::memory::looks_secret(&kp.text) && pinned_points.len() < 4 {
                pinned_points.push(format!("[{}] {}", kp.id, compact_line(&kp.text, 110)));
            }
        }
    }

    let mut importance: u8 = 1;
    if !owner_directives.is_empty() {
        importance += 1;
    }
    if !decisions.is_empty() || !pinned_points.is_empty() {
        importance += 1;
    }
    if has_milestone {
        importance += 1;
    }
    if !pinned_points.is_empty() && (!owner_directives.is_empty() || !decisions.is_empty()) {
        importance += 1;
    }
    importance = importance.clamp(1, 5);

    let mut parts: Vec<String> = Vec::new();
    if let Some(p) = pinned_points.first() {
        parts.push(format!("Pinned: {p}"));
    }
    if let Some(d) = decisions.first() {
        parts.push(format!("Decision: {d}"));
    }
    if let Some(o) = owner_directives.first() {
        parts.push(format!("Owner: {o}"));
    }
    if parts.is_empty() {
        if let Some(first) = chunk.iter().find(|m| !crate::memory::looks_secret(&m.text)) {
            parts.push(format!("{}: {}", first.from_name, compact_line(&first.text, 140)));
        }
        if !topics.is_empty() {
            parts.push(format!("Topics: {}", topics.join(", ")));
        }
    }
    let summary = compact_line(&format!("{date} #{room} (seq {seq_start}-{seq_end}): {}", parts.join("; ")), MAX_SUMMARY_CHARS);

    Episode {
        version: EPISODE_VERSION,
        id: format!("ep-{room}-{seq_start}-{seq_end}"),
        date,
        room: room.to_string(),
        seq_range: [seq_start, seq_end],
        created_at: now_ms,
        last_ts,
        topics,
        decisions,
        pinned_points,
        owner_directives,
        importance,
        summary,
    }
}

/// Forgetting-curve pruning: preserves high-importance decisions/milestones (`importance >= 4`)
/// and drops lowest-retention low-importance casual chatter past `max_keep`.
/// Raw `rooms/*.jsonl` archives on disk are never modified.
pub fn prune_episodes_to(episodes: &mut Vec<Episode>, now_ms: u64, max_keep: usize) -> usize {
    if episodes.len() <= max_keep {
        return 0;
    }
    let before = episodes.len();
    let retention = |ep: &Episode| -> f64 {
        let ts = if ep.last_ts > 0 { ep.last_ts } else { ep.created_at };
        let age_days = if now_ms > ts { (now_ms - ts) as f64 / MS_PER_DAY } else { 0.0 };
        let decay = 0.5_f64.powf(age_days / HALF_LIFE_DAYS);
        let floor = if ep.importance >= 4 { 0.65 } else { 0.10 };
        let tier_bonus = if ep.importance >= 4 { 10.0 } else { 0.0 };
        tier_bonus + (ep.importance as f64) * (floor + (1.0 - floor) * decay)
    };
    let mut indexed: Vec<(usize, f64, u64)> = episodes
        .iter()
        .enumerate()
        .map(|(i, ep)| (i, retention(ep), ep.last_ts.max(ep.created_at)))
        .collect();
    indexed.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.2.cmp(&a.2)));
    let keep: BTreeSet<usize> = indexed.into_iter().take(max_keep).map(|(i, _, _)| i).collect();
    let mut kept = Vec::with_capacity(keep.len());
    for (i, ep) in episodes.drain(..).enumerate() {
        if keep.contains(&i) {
            kept.push(ep);
        }
    }
    *episodes = kept;
    before.saturating_sub(episodes.len())
}
