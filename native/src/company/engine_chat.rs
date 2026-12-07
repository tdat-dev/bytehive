//! Engine integration for persistent Group Chat rooms, lossless Key Points,
//! delta-cursor delivery, and project floor management.

use super::super::chat::{
    ChatRoom, HQ_ROOM, KeyPointKind, MAX_AUTO_TURNS, dm_room_id, mission_room_id, parse_mentions, persist_room_everywhere,
    resolve_wake_targets,
};
use super::super::host::Host;
use super::super::org::person_by_id;
use super::super::reduce::Effect;
use super::super::store;
use super::super::types::{Company, CompanyRequest, FOUNDER_ID, Rank};
use super::Engine;

fn room_meta(company: &Company, room_id: &str, active_floor: Option<&str>) -> (String, Option<String>) {
    if room_id == HQ_ROOM {
        return ("#team-hq".into(), None);
    }
    if let Some(fid) = room_id.strip_prefix("proj-") {
        let name = company.floors.iter().find(|f| f.id == fid).map(|f| f.name.as_str()).unwrap_or(fid);
        return (format!("#{name}"), Some(fid.to_string()));
    }
    if let Some(jid) = room_id.strip_prefix("mission-") {
        return (format!("#{jid}"), active_floor.map(str::to_string));
    }
    if let Some(pid) = room_id.strip_prefix("dm-") {
        let p = person_by_id(company, pid);
        let name = p.map(|x| x.name.as_str()).unwrap_or(pid);
        let fl = p.and_then(|x| x.floor.clone());
        return (format!("@{name}"), fl);
    }
    (format!("#{room_id}"), active_floor.map(str::to_string))
}

fn project_tag_for(company: &Company, floor_id: Option<&str>) -> Option<String> {
    let fid = floor_id?;
    let fl = company.floors.iter().find(|f| f.id == fid)?;
    Some(format!("{} (floor: {}, dir: {})", fl.name, fl.id, fl.dir))
}

impl Engine {
    /// Ensures `room_id` exists in `self.rooms` and returns a mutable reference to it.
    pub(crate) fn ensure_room_mut(&mut self, company: &Company, room_id: &str, active_floor: Option<&str>) -> &mut ChatRoom {
        if !self.rooms.contains_key(room_id) {
            let (title, floor) = if let Some(ch) = self.channels.get(room_id) {
                (format!("#{}", ch.name), ch.floor.clone().or_else(|| active_floor.map(str::to_string)))
            } else {
                room_meta(company, room_id, active_floor)
            };
            self.rooms.insert(room_id.to_string(), ChatRoom::new(room_id, title, floor));
        }
        self.rooms.get_mut(room_id).expect("room just inserted")
    }

    /// Removes a project floor from the company when no specialist is currently assigned to it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn remove_floor(&mut self, _host: &mut dyn Host, floor_id: &str) -> Result<(), String> {
        self.running()?;
        let Some(s) = &mut self.state else { return Err("Company not loaded.".into()) };
        if s.company.people.iter().any(|p| p.floor.as_deref() == Some(floor_id)) {
            return Err("Cannot disconnect a project that still has specialists assigned to it.".into());
        }
        let before = s.company.floors.len();
        s.company.floors.retain(|f| f.id != floor_id);
        if s.company.floors.len() == before {
            return Err(format!("Project floor {floor_id} not found."));
        }
        store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
        self.changed();
        Ok(())
    }

    /// Owner posts a chat message directly into a room (`#team-hq`, `#proj-<id>`, `#mission-<id>`, or `dm-<id>`).
    /// Wakes ONLY explicitly `@mentioned` teammates (or the DM target / CEO by default),
    /// delivering strictly the unread delta + lossless pinned key points.
    pub fn post_owner_chat(
        &mut self,
        host: &mut dyn Host,
        room_id: &str,
        active_floor: Option<&str>,
        text: &str,
        pin_kind: Option<KeyPointKind>,
    ) -> Result<(), String> {
        self.running()?;
        let clean = text.trim();
        if clean.is_empty() {
            return Ok(());
        }
        self.sync_floors(host);
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return Ok(());
        };
        let ts = host.now_ms().max(0) as u64;
        let room_key = if room_id.trim().is_empty() { HQ_ROOM } else { room_id.trim() };
        let mentions = parse_mentions(clean);
        let pin = pin_kind.map(|k| (k, clean.to_string()));
        let kind = if pin_kind.is_some() { "decision" } else { "owner" };

        let effective_floor = room_key
            .strip_prefix("proj-")
            .map(str::to_string)
            .or_else(|| active_floor.map(str::to_string));

        let channel_members: Option<Vec<String>> = self.channels.members_of(room_key).map(|m| m.to_vec());
        let targets: Vec<String> = if let Some(pid) = room_key.strip_prefix("dm-") {
            vec![pid.to_string()]
        } else {
            let explicit = resolve_wake_targets(&company, "owner", effective_floor.as_deref(), None, channel_members.as_deref(), clean);
            if !explicit.is_empty() {
                explicit
            } else if let Some(members) = &channel_members {
                if members.iter().any(|m| m == FOUNDER_ID) {
                    vec![FOUNDER_ID.to_string()]
                } else {
                    members.clone()
                }
            } else {
                vec![FOUNDER_ID.to_string()]
            }
        };

        let proj_tag = project_tag_for(&company, effective_floor.as_deref());
        let now_i64 = host.now_ms();
        let mut effects: Vec<Effect> = Vec::new();
        {
            let room = self.ensure_room_mut(&company, room_key, effective_floor.as_deref());
            room.auto_turns = 0;
            room.paused_loop = false;
            room.append(ts, "owner", "You", "owner", kind, clean, mentions, None, pin);
            room.enforce_pin_cap();
            for tid in &targets {
                if let Some(delta) = room.take_delta_for(tid, proj_tag.as_deref()) {
                    effects.push(Effect::Deliver { person_id: tid.clone(), text: delta });
                }
            }
            let appended = room.messages.last().cloned();
            let snapshot = room.clone();
            persist_room_everywhere(&self.root, &company, &snapshot, appended.as_ref());
        }
        self.consolidation.note_message();
        for e in &effects {
            if let Effect::Deliver { person_id, .. } = e {
                self.set_active_room(person_id.clone(), room_key, now_i64);
            }
        }
        self.changed();
        self.run(host, effects);
        Ok(())
    }

    /// Pins an existing room message into the lossless Key Points ledger.
    pub fn pin_room_message(&mut self, _host: &mut dyn Host, room_id: &str, seq: u64, kind: KeyPointKind) -> Result<String, String> {
        self.running()?;
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return Err("Company not loaded.".into());
        };
        let Some(room) = self.rooms.get_mut(room_id) else {
            return Err(format!("Room {room_id} not found."));
        };
        let Some(pin_id) = room.pin_message(seq, kind) else {
            return Err(format!("Message #{seq} not found."));
        };
        let snapshot = room.clone();
        persist_room_everywhere(&self.root, &company, &snapshot, None);
        self.changed();
        Ok(pin_id)
    }

    /// Resolves an open KeyPoint (e.g. a question `Q1`) in a room.
    pub fn resolve_room_pin(&mut self, _host: &mut dyn Host, room_id: &str, pin_id: &str) -> Result<(), String> {
        self.running()?;
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return Err("Company not loaded.".into());
        };
        let Some(room) = self.rooms.get_mut(room_id) else {
            return Err(format!("Room {room_id} not found."));
        };
        if !room.resolve_key_point(pin_id, "You") {
            return Err(format!("Pin {pin_id} not found or already resolved."));
        }
        let snapshot = room.clone();
        persist_room_everywhere(&self.root, &company, &snapshot, None);
        self.changed();
        Ok(())
    }

    /// Resolves every active KeyPoint in `room_id` ("Unpin all").
    pub fn resolve_all_room_pins(&mut self, _host: &mut dyn Host, room_id: &str) -> Result<usize, String> {
        self.running()?;
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return Err("Company not loaded.".into());
        };
        let Some(room) = self.rooms.get_mut(room_id) else {
            return Err(format!("Room {room_id} not found."));
        };
        let cleared = room.resolve_all_key_points("You");
        if cleared > 0 {
            let snapshot = room.clone();
            persist_room_everywhere(&self.root, &company, &snapshot, None);
            self.changed();
        }
        Ok(cleared)
    }

    /// Deletes an Owner message from `room_id` and persists the updated room JSON.
    pub fn delete_owner_message(&mut self, _host: &mut dyn Host, room_id: &str, seq: u64) -> Result<bool, String> {
        self.running()?;
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return Err("Company not loaded.".into());
        };
        let Some(room) = self.rooms.get_mut(room_id) else {
            return Err(format!("Room {room_id} not found."));
        };
        if !room.delete_owner_message(seq) {
            return Ok(false);
        }
        let snapshot = room.clone();
        persist_room_everywhere(&self.root, &company, &snapshot, None);
        self.changed();
        Ok(true)
    }

    /// Handles `CompanyRequest::RoomPost` coming from an agent's `room_post` MCP tool.
    /// Zero-broadcast: wakes ONLY explicitly notified / `@mentioned` teammates, capped by `MAX_AUTO_TURNS`.
    /// When `text` is empty and `resolve_pin`/`resolve_pins` are provided, clears pins silently without creating a bubble.
    pub(crate) fn apply_room_post(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        let CompanyRequest::RoomPost { ts, from, room, text, notify, pin_kind, pin_text, resolve_pin, resolve_pins, artifact } = req else {
            return;
        };
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else { return };
        let Some(sender) = person_by_id(&company, from).cloned() else { return };
        let room_key = if room.trim().is_empty() { HQ_ROOM } else { room.trim() };
        let effective_floor = room_key
            .strip_prefix("proj-")
            .map(str::to_string)
            .or_else(|| sender.floor.clone());

        let mut to_resolve: Vec<&str> = Vec::new();
        if let Some(rp) = resolve_pin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            to_resolve.push(rp);
        }
        for rp in resolve_pins {
            let clean = rp.trim();
            if !clean.is_empty() && !to_resolve.contains(&clean) {
                to_resolve.push(clean);
            }
        }

        // Silent pin-clearing: empty text with resolvePin(s) resolves ledger entries without posting a noisy bubble.
        if text.trim().is_empty() {
            if !to_resolve.is_empty() {
                let r = self.ensure_room_mut(&company, room_key, effective_floor.as_deref());
                let mut any = false;
                for rp in &to_resolve {
                    if r.resolve_key_point(rp, &sender.name) {
                        any = true;
                    }
                }
                if any {
                    let snapshot = r.clone();
                    persist_room_everywhere(&self.root, &company, &snapshot, None);
                    self.changed();
                }
            }
            return;
        }

        let parsed_pin = pin_kind.as_deref().and_then(KeyPointKind::parse).map(|k| {
            let body = pin_text.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(text.trim());
            (k, body.to_string())
        });
        let mentions = parse_mentions(text);
        let msg_kind = if parsed_pin.is_some() {
            "decision"
        } else if sender.rank == Rank::Founder {
            "ceo"
        } else {
            "specialist"
        };

        let proj_tag = project_tag_for(&company, effective_floor.as_deref());
        // Strictly scope wakes: private 1-1 DMs (`dm-<pid>`) may only ever wake `<pid>`,
        // and custom group channels (`ch-*`) may only ever wake their explicit `members`.
        let allowed_members: Option<Vec<String>> = if let Some(dm_pid) = room_key.strip_prefix("dm-") {
            Some(vec![dm_pid.to_string()])
        } else {
            self.channels.members_of(room_key).map(|m| m.to_vec())
        };
        let targets = resolve_wake_targets(&company, &sender.id, effective_floor.as_deref(), notify.as_deref(), allowed_members.as_deref(), text);
        let now = host.now_ms();

        let mut effects: Vec<Effect> = Vec::new();
        {
            let r = self.ensure_room_mut(&company, room_key, effective_floor.as_deref());
            for rp in &to_resolve {
                r.resolve_key_point(rp, &sender.name);
            }
            if sender.rank == Rank::Founder {
                r.auto_turns = 0;
                r.paused_loop = false;
            }
            let display_name = if sender.rank == Rank::Founder { "CEO".to_string() } else { sender.name.clone() };
            r.append(
                *ts,
                sender.id.clone(),
                display_name,
                sender.role.clone(),
                msg_kind,
                text.trim().to_string(),
                mentions,
                artifact.clone(),
                parsed_pin,
            );
            r.enforce_pin_cap();
            if let Some(act) = host.seat_activity(&sender.id)
                && let Some(last) = r.messages.last_mut()
            {
                last.activity = Some(act);
            }

            if !targets.is_empty() {
                if sender.rank != Rank::Founder && r.auto_turns >= MAX_AUTO_TURNS {
                    if !r.paused_loop {
                        r.paused_loop = true;
                        r.append(
                            *ts,
                            "system",
                            "ByteHive",
                            "system",
                            "system",
                            format!("Paused autonomous peer replies after {MAX_AUTO_TURNS} turns to save tokens. Waiting for Owner or CEO."),
                            vec![],
                            None,
                            None,
                        );
                        if let Some(delta) = r.take_delta_for(FOUNDER_ID, proj_tag.as_deref()) {
                            effects.push(Effect::Deliver { person_id: FOUNDER_ID.into(), text: delta });
                        }
                    }
                } else {
                    if sender.rank != Rank::Founder {
                        r.auto_turns += 1;
                    }
                    for tid in &targets {
                        if let Some(delta) = r.take_delta_for(tid, proj_tag.as_deref()) {
                            effects.push(Effect::Deliver { person_id: tid.clone(), text: delta });
                        }
                    }
                }
            }
            let appended = r.messages.last().cloned();
            let snapshot = r.clone();
            persist_room_everywhere(&self.root, &company, &snapshot, appended.as_ref());
        }
        self.consolidation.note_message();
        self.clear_active_room(&sender.id);
        for e in &effects {
            if let Effect::Deliver { person_id, .. } = e {
                self.air.sent(*ts, &sender.id, person_id, now);
                self.set_active_room(person_id.clone(), room_key, now);
            }
        }
        self.changed();
        self.run(host, effects);
    }

    /// Mirrors a system/mission/fleet event into a chat room without triggering extra agent wakes.
    pub(crate) fn mirror_to_room(
        &mut self,
        room_id: &str,
        active_floor: Option<&str>,
        ts: u64,
        from_id: &str,
        from_name: &str,
        role: &str,
        kind: &str,
        text: &str,
        artifact: Option<String>,
        pin: Option<(KeyPointKind, String)>,
    ) {
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else { return };
        let clean = text.trim();
        if clean.is_empty() {
            return;
        }
        let r = self.ensure_room_mut(&company, room_id, active_floor);
        r.append(ts, from_id, from_name, role, kind, clean, parse_mentions(clean), artifact, pin);
        let appended = r.messages.last().cloned();
        let snapshot = r.clone();
        persist_room_everywhere(&self.root, &company, &snapshot, appended.as_ref());
        self.changed();
    }

    /// Re-wakes the target agent(s) for an existing owner message without duplicating the bubble.
    pub fn retry_owner_message(
        &mut self,
        host: &mut dyn Host,
        room_id: &str,
        seq: u64,
        active_floor: Option<&str>,
    ) -> Result<(), String> {
        self.running()?;
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return Err("Company not loaded.".into());
        };
        let room_key = if room_id.trim().is_empty() { HQ_ROOM } else { room_id.trim() };
        let effective_floor = room_key
            .strip_prefix("proj-")
            .map(str::to_string)
            .or_else(|| active_floor.map(str::to_string));
        let proj_tag = project_tag_for(&company, effective_floor.as_deref());

        let channel_members: Option<Vec<String>> = self.channels.members_of(room_key).map(|m| m.to_vec());
        let mut effects: Vec<Effect> = Vec::new();
        {
            let Some(room) = self.rooms.get_mut(room_key) else {
                return Err(format!("Room {room_key} not found."));
            };
            let Some(text) = room.messages.iter().find(|m| m.seq == seq).map(|m| m.text.clone()) else {
                return Err(format!("Message #{seq} not found."));
            };
            let targets: Vec<String> = if let Some(pid) = room_key.strip_prefix("dm-") {
                vec![pid.to_string()]
            } else {
                let explicit = resolve_wake_targets(&company, "owner", effective_floor.as_deref(), None, channel_members.as_deref(), &text);
                if !explicit.is_empty() {
                    explicit
                } else if let Some(members) = &channel_members {
                    if members.iter().any(|m| m == FOUNDER_ID) {
                        vec![FOUNDER_ID.to_string()]
                    } else {
                        members.clone()
                    }
                } else {
                    vec![FOUNDER_ID.to_string()]
                }
            };
            room.auto_turns = 0;
            room.paused_loop = false;
            for tid in &targets {
                room.cursors.insert(tid.clone(), seq.saturating_sub(1));
                if let Some(delta) = room.take_delta_for(tid, proj_tag.as_deref()) {
                    effects.push(Effect::Deliver { person_id: tid.clone(), text: delta });
                }
            }
        }
        let now_i64 = host.now_ms();
        for e in &effects {
            if let Effect::Deliver { person_id, .. } = e {
                self.set_active_room(person_id.clone(), room_key, now_i64);
            }
        }
        self.changed();
        self.run(host, effects);
        Ok(())
    }

    /// Persists a message in a Quick Ask (1-Agent) chat room (`solo-<seat_id>`) so 1-Agent
    /// conversations also reopen after restarting the app.
    pub fn append_solo_message(&mut self, host: &mut dyn Host, seat_id: &str, from_id: &str, from_name: &str, text: &str) -> bool {
        self.append_solo_message_with_activity(host, seat_id, from_id, from_name, text, None)
    }

    /// Same as `append_solo_message`, attaching optional persisted `MessageActivity`.
    pub fn append_solo_message_with_activity(
        &mut self,
        host: &mut dyn Host,
        seat_id: &str,
        from_id: &str,
        from_name: &str,
        text: &str,
        activity: Option<super::super::activity::MessageActivity>,
    ) -> bool {
        if self.state.is_none() {
            return false;
        }
        let clean = text.trim();
        if clean.is_empty() {
            return false;
        }
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else {
            return false;
        };
        let room_key = format!("solo-{seat_id}");
        let floor = company.floors.first().map(|f| f.id.clone());
        let ts = host.now_ms().max(0) as u64;
        let kind = if from_id == "owner" { "owner" } else { "specialist" };
        let r = self.ensure_room_mut(&company, &room_key, floor.as_deref());
        if r.messages.last().is_some_and(|m| m.from_id == from_id && m.text.trim() == clean) {
            return false;
        }
        r.append(ts, from_id, from_name, kind, kind, clean, vec![], None, None);
        if let Some(act) = activity
            && let Some(last) = r.messages.last_mut()
        {
            last.activity = Some(act);
        }
        let appended = r.messages.last().cloned();
        let snapshot = r.clone();
        persist_room_everywhere(&self.root, &company, &snapshot, appended.as_ref());
        self.changed();
        true
    }

    /// Helper for naming standard rooms consistently.
    pub(crate) fn room_for_mission(job_id: &str) -> String {
        mission_room_id(job_id)
    }

    #[allow(dead_code)]
    pub(crate) fn room_for_dm(person_id: &str) -> String {
        dm_room_id(person_id)
    }
}
