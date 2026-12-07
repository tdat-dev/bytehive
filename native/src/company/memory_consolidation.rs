//! Zero-Daemon Catch-Up Episodic Memory Consolidation.
//!
//! Runs strictly as a short-lived one-shot background thread at `THREAD_PRIORITY_BELOW_NORMAL`
//! on Windows (0 MB idle RAM, zero resident daemon):
//! - Once shortly after Engine load (catches up anything missed before PC shutdown).
//! - Whenever >= 12 new room messages accumulate and >= 5 minutes elapsed since last run.
//!
//! Reads bounded chunks (<= 200 msgs/room/pass) from `<company_root>/rooms/*.jsonl`
//! (falling back to `.json` hot messages), writes digests to `<company_root>/memory/episodes.jsonl`,
//! saves `<company_root>/memory/consolidation-state.json` atomically, and exits.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::chat::{ChatMessage, ChatRoom, rooms_dir};
use super::memory_digest::{
    EPISODE_VERSION, MAX_EPISODES, build_episode, episode_version, load_episodes, memory_dir, prune_episodes_to, save_episodes,
};
use super::store::{missing, parse_owned, write_whole};

#[cfg(test)]
pub use super::memory_digest::{Episode, MAX_SUMMARY_CHARS};

pub const CHUNK_LIMIT: usize = 200;
pub const TRIGGER_MIN_NEW_MESSAGES: u32 = 12;
pub const TRIGGER_COOLDOWN_MS: i64 = 5 * 60 * 1000;
pub const STARTUP_DELAY_MS: i64 = 2_500;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomCheckpoint {
    pub last_seq: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsolidationState {
    #[serde(default = "episode_version")]
    pub version: u8,
    #[serde(default)]
    pub last_run_ms: u64,
    #[serde(default)]
    pub rooms: BTreeMap<String, RoomCheckpoint>,
}

impl Default for ConsolidationState {
    fn default() -> Self {
        Self { version: EPISODE_VERSION, last_run_ms: 0, rooms: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsolidationReport {
    pub rooms_processed: usize,
    pub messages_processed: usize,
    pub episodes_added: usize,
    pub episodes_pruned: usize,
}

pub fn state_path(root: &Path) -> PathBuf {
    memory_dir(root).join("consolidation-state.json")
}

pub fn load_state(root: &Path) -> ConsolidationState {
    match fs::read_to_string(state_path(root)) {
        Ok(raw) => parse_owned::<ConsolidationState>(&raw).unwrap_or_default(),
        Err(e) if missing(&e) => ConsolidationState::default(),
        Err(_) => ConsolidationState::default(),
    }
}

pub fn save_state(root: &Path, state: &ConsolidationState) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())? + "\n";
    let tmp = format!("consolidation-state.{}.tmp", std::process::id());
    write_whole(&memory_dir(root), &tmp, "consolidation-state.json", &json).map_err(|e| e.to_string())
}

fn discover_room_stems(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(rooms_dir(root)) else { return Vec::new() };
    let mut stems = BTreeSet::new();
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str());
        if matches!(ext, Some("jsonl" | "json"))
            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
            && !stem.is_empty()
        {
            stems.insert(stem.to_string());
        }
    }
    stems.into_iter().collect()
}

fn read_room_chunk(root: &Path, stem: &str, after_seq: u64, limit: usize) -> (Vec<ChatMessage>, Option<ChatRoom>) {
    let dir = rooms_dir(root);
    let room_json = fs::read_to_string(dir.join(format!("{stem}.json")))
        .ok()
        .and_then(|raw| parse_owned::<ChatRoom>(&raw).ok());

    let mut msgs: Vec<ChatMessage> = Vec::new();
    if let Ok(raw) = fs::read_to_string(dir.join(format!("{stem}.jsonl"))) {
        for line in raw.trim_start_matches('\u{feff}').lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(m) = serde_json::from_str::<ChatMessage>(trimmed)
                && m.seq > after_seq
            {
                msgs.push(m);
            }
        }
    }
    if msgs.is_empty()
        && let Some(room) = &room_json
    {
        msgs = room.messages.iter().filter(|m| m.seq > after_seq).cloned().collect();
    }
    msgs.sort_by_key(|m| m.seq);
    msgs.dedup_by_key(|m| m.seq);
    msgs.truncate(limit);
    (msgs, room_json)
}

/// Executes one bounded, crash-safe catch-up consolidation pass on `root`.
pub fn run_pass(root: &Path, now_ms: u64) -> Result<ConsolidationReport, String> {
    let mut state = load_state(root);
    let mut episodes = load_episodes(root);
    let mut report = ConsolidationReport::default();

    for stem in discover_room_stems(root) {
        let last_seq = state.rooms.get(&stem).map(|c| c.last_seq).unwrap_or(0);
        let (chunk, room_json) = read_room_chunk(root, &stem, last_seq, CHUNK_LIMIT);
        if chunk.is_empty() {
            continue;
        }
        let ep = build_episode(&stem, &chunk, room_json.as_ref(), now_ms);
        let new_last = ep.seq_range[1];
        if !episodes.iter().any(|existing| existing.id == ep.id) {
            episodes.push(ep);
            report.episodes_added += 1;
        }
        report.rooms_processed += 1;
        report.messages_processed += chunk.len();
        state.rooms.insert(stem, RoomCheckpoint { last_seq: new_last, updated_at: now_ms });
    }

    report.episodes_pruned = prune_episodes_to(&mut episodes, now_ms, MAX_EPISODES);
    if report.episodes_added > 0 || report.episodes_pruned > 0 {
        save_episodes(root, &episodes)?;
    }
    if report.rooms_processed > 0 || state.last_run_ms == 0 {
        state.last_run_ms = now_ms;
        save_state(root, &state)?;
    }
    Ok(report)
}

#[cfg(windows)]
fn lower_thread_priority() {
    unsafe {
        let handle = windows_sys::Win32::System::Threading::GetCurrentThread();
        windows_sys::Win32::System::Threading::SetThreadPriority(
            handle,
            windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL,
        );
    }
}

#[cfg(not(windows))]
fn lower_thread_priority() {}

struct ClearInFlight(Arc<AtomicBool>);
impl Drop for ClearInFlight {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Zero-daemon scheduler owned by `Engine`: 0 idle threads, spawns a one-shot
/// below-normal priority thread only on startup catch-up or message threshold + cooldown.
#[derive(Default)]
pub struct ConsolidationScheduler {
    in_flight: Arc<AtomicBool>,
    startup_armed_at: Option<i64>,
    pending_messages: u32,
    last_spawn_ms: i64,
}

impl ConsolidationScheduler {
    pub fn arm_startup(&mut self, now_ms: i64) {
        self.startup_armed_at = Some(now_ms);
    }

    pub fn note_message(&mut self) {
        self.pending_messages = self.pending_messages.saturating_add(1);
    }

    pub fn reset(&mut self) {
        self.startup_armed_at = None;
        self.pending_messages = 0;
        self.last_spawn_ms = 0;
    }

    /// Evaluates trigger rules and spawns a one-shot low-priority thread when due.
    pub fn maybe_spawn(&mut self, root: &Path, now_ms: i64) -> bool {
        if cfg!(test) || self.in_flight.load(Ordering::Acquire) {
            return false;
        }
        let startup_due = self.startup_armed_at.is_some_and(|t| now_ms.saturating_sub(t) >= STARTUP_DELAY_MS);
        let batch_due = self.pending_messages >= TRIGGER_MIN_NEW_MESSAGES
            && (self.last_spawn_ms == 0 || now_ms.saturating_sub(self.last_spawn_ms) >= TRIGGER_COOLDOWN_MS);
        if !startup_due && !batch_due {
            return false;
        }
        if self.in_flight.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return false;
        }
        self.startup_armed_at = None;
        self.pending_messages = 0;
        self.last_spawn_ms = now_ms;

        let flag = self.in_flight.clone();
        let root_buf = root.to_path_buf();
        let ts = now_ms.max(0) as u64;
        if std::thread::Builder::new()
            .name("bytehive-mem-consolidate".into())
            .spawn(move || {
                let _guard = ClearInFlight(flag);
                lower_thread_priority();
                let _ = run_pass(&root_buf, ts);
            })
            .is_err()
        {
            self.in_flight.store(false, Ordering::Release);
            return false;
        }
        true
    }
}

#[cfg(test)]
#[path = "memory_consolidation_tests.rs"]
mod tests;
