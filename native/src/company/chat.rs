//! Persistent Group Chat Rooms with Lossless Key-Points Ledger & Delta Cursors.
//!
//! Design goals:
//! - Every team (company-wide `#team-hq`, per-project `#proj-<floor>`, per-mission `#mission-<job>`,
//!   and 1-1 DMs `dm-<person>`) shares a persistent chat room on disk under
//!   `<company_root>/rooms/<room_id>.json` (and full audit log `.jsonl`).
//! - Zero context bloat: each agent keeps a monotonic read cursor (`cursors[person_id]`).
//!   When woken or reading, they receive ONLY the unread delta since their cursor.
//! - Zero lost ideas: decisions, constraints, artifacts, and open questions are explicitly
//!   pinned in `key_points` (`D1`, `C1`, `A1`, `Q1`). When a cold/restarted agent joins or
//!   history exceeds the hot window, older chatter compacts away while 100% of active
//!   key points stay verbatim alongside the latest messages.
//! - Zero broadcast token burn: posting wakes ONLY explicitly `@mentioned` / `notify`
//!   teammates, bounded by an anti-loop autonomous turn budget (`MAX_AUTO_TURNS`).

use super::roles::write_new;
use super::types::{Company, FOUNDER_ID, Person};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Hot message window kept in room.json (full archive lives in <room>.jsonl).
pub const MAX_HOT_MESSAGES: usize = 200;
/// Recent verbatim messages included when compacting a cold start or huge backlog.
pub const COMPACT_RECENT: usize = 6;
/// If unread messages exceed this threshold, send lossless key points + last COMPACT_RECENT.
pub const DELTA_COMPACT_THRESHOLD: usize = 8;
/// Max consecutive autonomous agent-to-agent wakes before requiring Owner/CEO input.
pub const MAX_AUTO_TURNS: u32 = 6;
/// Hard cap on active pinned KeyPoints in `#team-hq`.
pub const MAX_ACTIVE_PINS_HQ: usize = 3;
/// Hard cap on active pinned KeyPoints in project, mission, channel, and DM rooms.
pub const MAX_ACTIVE_PINS_ROOM: usize = 5;
/// Maximum character length for a single-line pinned KeyPoint summary.
pub const MAX_PIN_TEXT_CHARS: usize = 160;

pub const HQ_ROOM: &str = "team-hq";

/// Collapses newlines and excess whitespace into a single line and truncates cleanly
/// at a UTF-8 char boundary with `…` when longer than `MAX_PIN_TEXT_CHARS`.
pub fn normalize_pin_text(raw: &str) -> String {
    let single: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= MAX_PIN_TEXT_CHARS {
        return single;
    }
    let prefix: String = single.chars().take(MAX_PIN_TEXT_CHARS.saturating_sub(1)).collect();
    format!("{}…", prefix.trim_end())
}

pub fn project_room_id(floor_id: &str) -> String {
    format!("proj-{floor_id}")
}

pub fn mission_room_id(job_id: &str) -> String {
    format!("mission-{job_id}")
}

pub fn dm_room_id(person_id: &str) -> String {
    format!("dm-{person_id}")
}

/// Returns true when `room_id` is a 1-1 Direct Message (`dm-<person_id>`).
pub fn is_dm_room(room_id: &str) -> bool {
    room_id.starts_with("dm-")
}

/// Returns true when `msg` should be visible in `room_id`.
/// Legacy Kanban lifecycle logs (`role == "kanban"`) stay hidden from 1-1 DMs so DMs remain clean chats.
pub fn is_dm_visible(room_id: &str, msg: &ChatMessage) -> bool {
    !(is_dm_room(room_id) && msg.role == "kanban")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyPointKind {
    Decision,
    Constraint,
    Artifact,
    Question,
}

impl KeyPointKind {
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Decision => "D",
            Self::Constraint => "C",
            Self::Artifact => "A",
            Self::Question => "Q",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Decision => "Decision",
            Self::Constraint => "Constraint",
            Self::Artifact => "Artifact",
            Self::Question => "Question",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "decision" | "d" => Some(Self::Decision),
            "constraint" | "spec" | "rule" | "c" => Some(Self::Constraint),
            "artifact" | "file" | "path" | "a" => Some(Self::Artifact),
            "question" | "blocker" | "open" | "q" => Some(Self::Question),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPoint {
    pub id: String,
    pub kind: KeyPointKind,
    pub text: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub seq: u64,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub seq: u64,
    pub ts: u64,
    pub from_id: String,
    pub from_name: String,
    pub role: String,
    /// "owner" | "ceo" | "specialist" | "handoff" | "verdict" | "decision" | "system"
    pub kind: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<crate::company::activity::MessageActivity>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRoom {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_id: Option<String>,
    #[serde(default = "first_seq")]
    pub next_seq: u64,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub key_points: Vec<KeyPoint>,
    /// Last message sequence already delivered to each person_id.
    #[serde(default)]
    pub cursors: BTreeMap<String, u64>,
    /// Consecutive autonomous agent-to-agent wakes since last Owner/CEO input.
    #[serde(default)]
    pub auto_turns: u32,
    #[serde(default)]
    pub paused_loop: bool,
}

fn first_seq() -> u64 {
    1
}

impl ChatRoom {
    pub fn new(id: impl Into<String>, title: impl Into<String>, floor_id: Option<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            floor_id,
            next_seq: 1,
            messages: Vec::new(),
            key_points: Vec::new(),
            cursors: BTreeMap::new(),
            auto_turns: 0,
            paused_loop: false,
        }
    }

    pub fn is_dm(&self) -> bool {
        is_dm_room(&self.id)
    }

    /// Iterates messages visible in this room, hiding legacy `role == "kanban"` entries in 1-1 DMs.
    pub fn visible_iter(&self) -> impl DoubleEndedIterator<Item = &ChatMessage> + '_ {
        let is_dm = self.is_dm();
        self.messages.iter().filter(move |m| !(is_dm && m.role == "kanban"))
    }

    /// Owned slice of visible messages in this room (hiding legacy `role == "kanban"` entries in 1-1 DMs).
    pub fn visible_messages(&self) -> Vec<ChatMessage> {
        self.visible_iter().cloned().collect()
    }

    pub fn latest_seq(&self) -> u64 {
        self.messages.last().map(|m| m.seq).unwrap_or(0)
    }

    pub fn active_key_points(&self) -> Vec<&KeyPoint> {
        self.key_points.iter().filter(|k| !k.resolved).collect()
    }

    /// Maximum active pinned KeyPoints permitted in this room (`3` in `#team-hq`, `5` elsewhere).
    pub fn max_active_pins(&self) -> usize {
        if self.id == HQ_ROOM { MAX_ACTIVE_PINS_HQ } else { MAX_ACTIVE_PINS_ROOM }
    }

    /// Auto-resolves oldest active pins exceeding `keep`, returning how many were resolved.
    fn evict_oldest_active_pins(&mut self, keep: usize) -> usize {
        let active = self.key_points.iter().filter(|k| !k.resolved).count();
        let excess = active.saturating_sub(keep);
        if excess == 0 {
            return 0;
        }
        let mut evicted = 0usize;
        for kp in &mut self.key_points {
            if !kp.resolved {
                kp.resolved = true;
                kp.resolved_by = Some("auto-cap".into());
                evicted += 1;
                if evicted == excess {
                    break;
                }
            }
        }
        evicted
    }

    /// Enforces `max_active_pins()` by auto-resolving the oldest active pins exceeding the cap.
    /// Returns how many pins were auto-resolved.
    pub fn enforce_pin_cap(&mut self) -> usize {
        self.evict_oldest_active_pins(self.max_active_pins())
    }

    /// Appends a message to the room, optionally pinning a lossless KeyPoint.
    /// Returns `(seq, optional_pin_id)`.
    pub fn append(
        &mut self,
        ts: u64,
        from_id: impl Into<String>,
        from_name: impl Into<String>,
        role: impl Into<String>,
        kind: impl Into<String>,
        text: impl Into<String>,
        mentions: Vec<String>,
        artifact: Option<String>,
        pin: Option<(KeyPointKind, String)>,
    ) -> (u64, Option<String>) {
        let seq = self.next_seq;
        self.next_seq += 1;
        let from_id = from_id.into();
        let from_name = from_name.into();
        let text = text.into();

        let pin_id = pin.map(|(pk, ptext)| {
            let clean = if ptext.trim().is_empty() { text.clone() } else { ptext.trim().to_string() };
            let refs = artifact.iter().cloned().collect();
            self.add_key_point(pk, clean, from_name.clone(), refs, seq)
        });

        let msg = ChatMessage {
            seq,
            ts,
            from_id: from_id.clone(),
            from_name,
            role: role.into(),
            kind: kind.into(),
            text,
            mentions,
            artifact,
            pin_id: pin_id.clone(),
            activity: None,
        };
        self.messages.push(msg);
        if self.messages.len() > MAX_HOT_MESSAGES {
            let drain = self.messages.len() - MAX_HOT_MESSAGES;
            self.messages.drain(0..drain);
        }
        // Sender has already seen everything up to their own message.
        if from_id != "owner" && from_id != "system" {
            self.cursors.insert(from_id, seq);
        }
        (seq, pin_id)
    }

    /// Adds a lossless KeyPoint to the room ledger and returns its stable id (e.g. "D1").
    ///
    /// Normalizes newlines/whitespace to a single line clamped to `MAX_PIN_TEXT_CHARS`,
    /// deduplicates against active pins (case-insensitive), and auto-resolves the oldest
    /// active pin(s) when adding would exceed `max_active_pins()`.
    pub fn add_key_point(&mut self, kind: KeyPointKind, text: String, author: String, refs: Vec<String>, seq: u64) -> String {
        let normalized = normalize_pin_text(&text);
        let norm_lower = normalized.to_lowercase();
        if let Some(existing) = self
            .key_points
            .iter()
            .find(|k| !k.resolved && normalize_pin_text(&k.text).to_lowercase() == norm_lower)
        {
            return existing.id.clone();
        }
        self.evict_oldest_active_pins(self.max_active_pins().saturating_sub(1));
        let count = self.key_points.iter().filter(|k| k.kind == kind).count() + 1;
        let id = format!("{}{count}", kind.prefix());
        self.key_points.push(KeyPoint {
            id: id.clone(),
            kind,
            text: normalized,
            author,
            refs,
            seq,
            resolved: false,
            resolved_by: None,
        });
        id
    }

    /// Pins an existing message by sequence number into the lossless ledger.
    pub fn pin_message(&mut self, seq: u64, kind: KeyPointKind) -> Option<String> {
        let idx = self.messages.iter().position(|m| m.seq == seq)?;
        if let Some(existing) = &self.messages[idx].pin_id {
            return Some(existing.clone());
        }
        let text = self.messages[idx].text.clone();
        let author = self.messages[idx].from_name.clone();
        let refs = self.messages[idx].artifact.iter().cloned().collect();
        let id = self.add_key_point(kind, text, author, refs, seq);
        self.messages[idx].pin_id = Some(id.clone());
        Some(id)
    }

    /// Marks a KeyPoint (e.g. an open question "Q1") as resolved.
    pub fn resolve_key_point(&mut self, pin_id: &str, by: &str) -> bool {
        let Some(kp) = self.key_points.iter_mut().find(|k| k.id.eq_ignore_ascii_case(pin_id)) else {
            return false;
        };
        if kp.resolved {
            return false;
        }
        kp.resolved = true;
        kp.resolved_by = Some(by.to_string());
        true
    }

    /// Marks every currently unresolved KeyPoint in the room as resolved. Returns how many changed.
    pub fn resolve_all_key_points(&mut self, by: &str) -> usize {
        let mut count = 0usize;
        for kp in &mut self.key_points {
            if !kp.resolved {
                kp.resolved = true;
                kp.resolved_by = Some(by.to_string());
                count += 1;
            }
        }
        count
    }

    /// Deletes an Owner-authored message by sequence number and resolves its linked pin if any.
    pub fn delete_owner_message(&mut self, seq: u64) -> bool {
        let Some(idx) = self.messages.iter().position(|m| m.seq == seq && m.from_id == "owner") else {
            return false;
        };
        let removed = self.messages.remove(idx);
        if let Some(pid) = removed.pin_id {
            self.resolve_key_point(&pid, "You");
        }
        true
    }

    /// Builds a compact, token-efficient delta payload for `person_id` and advances their cursor.
    ///
    /// - Warm agent (`cursor > 0` and <= `DELTA_COMPACT_THRESHOLD` unread): sends ONLY unread
    ///   messages and newly pinned key points since `cursor`.
    /// - Cold/restarted agent (`cursor == 0`) or large backlog (> `DELTA_COMPACT_THRESHOLD`):
    ///   sends 100% of active KeyPoints verbatim + only the last `COMPACT_RECENT` messages.
    pub fn take_delta_for(&mut self, person_id: &str, project_tag: Option<&str>) -> Option<String> {
        let latest = self.latest_seq();
        if latest == 0 {
            return None;
        }
        let cursor = self.cursors.get(person_id).copied().unwrap_or(0);
        let unread: Vec<&ChatMessage> = self.visible_iter().filter(|m| m.seq > cursor).collect();
        if unread.is_empty() {
            return None;
        }

        let mut lines: Vec<String> = Vec::new();
        let proj = project_tag.map(|p| format!(" | Project: {p}")).unwrap_or_default();
        let cold_or_big = cursor == 0 || unread.len() > DELTA_COMPACT_THRESHOLD;

        if cold_or_big {
            lines.push(format!("[Room #{} digest{proj}]", self.id));
            let active = self.active_key_points();
            if !active.is_empty() {
                lines.push("Pinned key points (do not lose):".into());
                for kp in active {
                    let refs = if kp.refs.is_empty() { String::new() } else { format!(" [{}]", kp.refs.join(", ")) };
                    lines.push(format!("- [{}] ({}) {}: {}{refs}", kp.id, kp.kind.label(), kp.author, kp.text));
                }
            }
            let skip = unread.len().saturating_sub(COMPACT_RECENT);
            if skip > 0 {
                lines.push(format!("({skip} earlier messages compacted; key points preserved above)"));
            }
            lines.push("Recent messages:".into());
            for m in unread.iter().skip(skip) {
                lines.push(format_msg_line(m));
            }
        } else {
            lines.push(format!("[Room #{} delta ({} new){proj}]", self.id, unread.len()));
            let new_pins: Vec<&KeyPoint> = self.key_points.iter().filter(|k| !k.resolved && k.seq > cursor).collect();
            if !new_pins.is_empty() {
                for kp in new_pins {
                    lines.push(format!("- Pinned [{}] ({}): {}", kp.id, kp.kind.label(), kp.text));
                }
            }
            for m in &unread {
                lines.push(format_msg_line(m));
            }
        }

        let active_pins = self.active_key_points().len();
        let pin_cap = self.max_active_pins();
        if self.is_dm() {
            lines.push(format!(
                "Private 1-1 DM: reply naturally in the owner's language via room_post(room=\"{}\", text=..., notify=[]). Pins ({active_pins}/{pin_cap}): only pin critical constraints/blockers (<=160 chars single line); clear finished pins with resolvePin/resolvePins.",
                self.id
            ));
        } else {
            lines.push(format!(
                "Reply concisely via room_post(room=\"{}\", text=..., notify=[...]). Pins ({active_pins}/{pin_cap}): only pin critical constraints/blockers (<=160 chars single line); clear finished pins with resolvePin/resolvePins.",
                self.id
            ));
        }

        self.cursors.insert(person_id.to_string(), latest);
        Some(lines.join("\n"))
    }
}

fn format_msg_line(m: &ChatMessage) -> String {
    let pin = m.pin_id.as_deref().map(|p| format!(" [{p}]")).unwrap_or_default();
    let art = m.artifact.as_deref().map(|a| format!(" (file: {a})")).unwrap_or_default();
    format!("#{seq} {name}{pin}: {text}{art}", seq = m.seq, name = m.from_name, text = m.text)
}

/// Extracts unique `@name` tokens from free text (lowercase, stripped of trailing punctuation).
pub fn parse_mentions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split_whitespace() {
        let Some(rest) = raw.strip_prefix('@') else { continue };
        let clean = rest.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_');
        if clean.is_empty() {
            continue;
        }
        let low = clean.to_ascii_lowercase();
        if !out.contains(&low) {
            out.push(low);
        }
    }
    out
}

/// Resolves target person IDs to wake from explicit `notify` or prose `@mentions`.
/// Rules:
/// - `notify = Some(&[])` (explicit silent FYI): wakes NOBODY, even if prose mentions `@Name`.
/// - `notify = Some(list)` (non-empty): wakes strictly the names/roles in `list`.
/// - `notify = None` (omitted): wakes from prose `@mentions` (including `@channel`/`@team`/`@all`).
/// - When `allowed_members = Some(members)` (custom `ch-*` channels), all wakes are strictly scoped to `members`.
pub fn resolve_wake_targets(
    company: &Company,
    sender_id: &str,
    floor_id: Option<&str>,
    notify: Option<&[String]>,
    allowed_members: Option<&[String]>,
    text: &str,
) -> Vec<String> {
    let names: Vec<String> = match notify {
        Some([]) => return Vec::new(),
        Some(list) => list
            .iter()
            .map(|s| s.trim().trim_start_matches('@').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
        None => parse_mentions(text),
    };
    let in_scope = |pid: &str| allowed_members.is_none_or(|m| m.iter().any(|x| x == pid));
    let mut ids: Vec<String> = Vec::new();
    for token in names {
        if token == "ceo" || token == FOUNDER_ID {
            if sender_id != FOUNDER_ID && in_scope(FOUNDER_ID) && !ids.contains(&FOUNDER_ID.to_string()) {
                ids.push(FOUNDER_ID.to_string());
            }
            continue;
        }
        if token == "team" || token == "all" || token == "channel" {
            for p in &company.people {
                if p.id == sender_id || !in_scope(&p.id) {
                    continue;
                }
                let on_floor = allowed_members.is_some()
                    || p.rank == super::types::Rank::Founder
                    || floor_id.is_none_or(|f| p.floor.as_deref() == Some(f));
                if on_floor && !ids.contains(&p.id) {
                    ids.push(p.id.clone());
                }
            }
            continue;
        }
        // Match by person id, name, or role (preferring active floor first).
        let matched: Option<&Person> = company
            .people
            .iter()
            .filter(|p| p.id != sender_id && in_scope(&p.id))
            .find(|p| {
                floor_id.is_none_or(|f| p.floor.as_deref() == Some(f))
                    && (p.id.eq_ignore_ascii_case(&token) || p.name.eq_ignore_ascii_case(&token) || p.role.eq_ignore_ascii_case(&token))
            })
            .or_else(|| {
                company
                    .people
                    .iter()
                    .filter(|p| p.id != sender_id && in_scope(&p.id))
                    .find(|p| p.id.eq_ignore_ascii_case(&token) || p.name.eq_ignore_ascii_case(&token) || p.role.eq_ignore_ascii_case(&token))
            });
        if let Some(p) = matched
            && !ids.contains(&p.id)
        {
            ids.push(p.id.clone());
        }
    }
    ids
}

/// Sanitizes a room id for safe filename usage.
pub fn safe_room_file(room_id: &str) -> String {
    let clean: String = room_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if clean.is_empty() { HQ_ROOM.into() } else { clean }
}

pub fn rooms_dir(base: &Path) -> PathBuf {
    base.join("rooms")
}

pub fn save_room(base: &Path, room: &ChatRoom, appended: Option<&ChatMessage>) -> io::Result<()> {
    let dir = rooms_dir(base);
    fs::create_dir_all(&dir)?;
    let stem = safe_room_file(&room.id);
    let json = serde_json::to_string_pretty(room)?;
    write_new(&dir.join(format!("{stem}.json")), &json)?;
    if let Some(msg) = appended {
        let line = serde_json::to_string(msg)?;
        let mut f = OpenOptions::new().create(true).append(true).open(dir.join(format!("{stem}.jsonl")))?;
        writeln!(f, "{line}")?;
    }
    Ok(())
}

/// Persists the room under `<company_root>/rooms/` and mirrors it into the relevant floor(s)'
/// `.bytehive/rooms/` (only when the floor folder actually exists on disk) so MCP tools and
/// `news.mjs` hooks read live state with zero IPC overhead.
pub fn persist_room_everywhere(root: &Path, company: &Company, room: &ChatRoom, appended: Option<&ChatMessage>) {
    let _ = save_room(root, room, appended);
    let mirror = |dir: &str| {
        let p = Path::new(dir);
        if p.is_dir() {
            let _ = save_room(&p.join(".bytehive"), room, appended);
        }
    };
    if let Some(fid) = &room.floor_id {
        if let Some(fl) = company.floors.iter().find(|f| &f.id == fid) {
            mirror(&fl.dir);
        }
    } else {
        for fl in &company.floors {
            mirror(&fl.dir);
        }
    }
}

fn load_rooms_from(root: &Path, persist_pruned: bool) -> BTreeMap<String, ChatRoom> {
    let mut out = BTreeMap::new();
    let Ok(entries) = fs::read_dir(rooms_dir(root)) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else { continue };
        if let Ok(mut room) = serde_json::from_str::<ChatRoom>(raw.trim_start_matches('\u{feff}')) {
            if room.enforce_pin_cap() > 0 && persist_pruned {
                let _ = save_room(root, &room, None);
            }
            out.insert(room.id.clone(), room);
        }
    }
    out
}

pub fn load_all_rooms(root: &Path) -> BTreeMap<String, ChatRoom> {
    load_rooms_from(root, true)
}

/// Loads all persisted chat rooms for an isolated project root, merging any newer rooms
/// mirrored inside `<floor_dir>/.bytehive/rooms/` and seeding from legacy `<base>/rooms/`
/// on first open after upgrading to per-project isolation.
pub fn load_rooms_with_fallback(root: &Path, floor_dirs: &[String], floor_ids: &[String]) -> BTreeMap<String, ChatRoom> {
    let mut out = load_all_rooms(root);
    let mut dirty: Vec<String> = Vec::new();

    for dir in floor_dirs {
        let mirror = Path::new(dir).join(".bytehive");
        for (id, mut room) in load_all_rooms(&mirror) {
            room.enforce_pin_cap();
            let take = match out.get(&id) {
                None => true,
                Some(cur) => room.latest_seq() > cur.latest_seq() || room.messages.len() > cur.messages.len(),
            };
            if take {
                out.insert(id.clone(), room);
                dirty.push(id);
            }
        }
    }

    // One-time safe seed from legacy shared `<base>/rooms/` if this isolated project root has no chats yet.
    if out.is_empty()
        && let Some(projects_dir) = root.parent()
        && projects_dir.file_name().and_then(|s| s.to_str()) == Some("projects")
        && let Some(legacy_base) = projects_dir.parent()
    {
        for (id, mut room) in load_rooms_from(legacy_base, false) {
            let matches_project = id == HQ_ROOM
                || room.floor_id.as_deref().is_some_and(|fid| floor_ids.iter().any(|x| x == fid));
            if matches_project && !room.messages.is_empty() {
                room.enforce_pin_cap();
                out.insert(id.clone(), room);
                dirty.push(id);
            }
        }
    }

    for (id, room) in &mut out {
        if room.enforce_pin_cap() > 0 && !dirty.contains(id) {
            dirty.push(id.clone());
        }
    }

    for id in dirty {
        if let Some(room) = out.get(&id) {
            let _ = save_room(root, room, None);
        }
    }
    out
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
