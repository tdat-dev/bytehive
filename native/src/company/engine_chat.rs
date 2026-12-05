//! Engine integration for persistent Group Chat rooms, lossless Key Points,
//! delta-cursor delivery, and project floor management.

use super::super::chat::{
    ChatRoom, HQ_ROOM, KeyPointKind, MAX_AUTO_TURNS, dm_room_id, mission_room_id, parse_mentions, persist_room_everywhere, project_room_id,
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
            let (title, floor) = room_meta(company, room_id, active_floor);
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

        let targets: Vec<String> = if let Some(pid) = room_key.strip_prefix("dm-") {
            vec![pid.to_string()]
        } else {
            let explicit = resolve_wake_targets(&company, "owner", effective_floor.as_deref(), &[], clean);
            if explicit.is_empty() {
                vec![FOUNDER_ID.to_string()]
            } else {
                explicit
            }
        };

        let proj_tag = project_tag_for(&company, effective_floor.as_deref());
        let mut effects: Vec<Effect> = Vec::new();
        {
            let room = self.ensure_room_mut(&company, room_key, effective_floor.as_deref());
            room.auto_turns = 0;
            room.paused_loop = false;
            room.append(ts, "owner", "You", "owner", kind, clean, mentions, None, pin);
            for tid in &targets {
                if let Some(delta) = room.take_delta_for(tid, proj_tag.as_deref()) {
                    effects.push(Effect::Deliver { person_id: tid.clone(), text: delta });
                }
            }
            let appended = room.messages.last().cloned();
            let snapshot = room.clone();
            persist_room_everywhere(&self.root, &company, &snapshot, appended.as_ref());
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

    /// Handles `CompanyRequest::RoomPost` coming from an agent's `room_post` MCP tool.
    /// Zero-broadcast: wakes ONLY explicitly notified / `@mentioned` teammates, capped by `MAX_AUTO_TURNS`.
    pub(crate) fn apply_room_post(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        let CompanyRequest::RoomPost { ts, from, room, text, notify, pin_kind, pin_text, resolve_pin, artifact } = req else {
            return;
        };
        let Some(company) = self.state.as_ref().map(|s| s.company.clone()) else { return };
        let Some(sender) = person_by_id(&company, from).cloned() else { return };
        let room_key = if room.trim().is_empty() { HQ_ROOM } else { room.trim() };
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

        let effective_floor = room_key
            .strip_prefix("proj-")
            .map(str::to_string)
            .or_else(|| sender.floor.clone());
        let proj_tag = project_tag_for(&company, effective_floor.as_deref());
        let targets = resolve_wake_targets(&company, &sender.id, effective_floor.as_deref(), notify, text);
        let now = host.now_ms();

        let mut effects: Vec<Effect> = Vec::new();
        {
            let r = self.ensure_room_mut(&company, room_key, effective_floor.as_deref());
            if let Some(rp) = resolve_pin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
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
        for e in &effects {
            if let Effect::Deliver { person_id, .. } = e {
                self.air.sent(*ts, &sender.id, person_id, now);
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

    /// Handles `CompanyRequest::HireStaff` from the CEO's `team_hire` MCP tool.
    /// Creates and saves any new custom Role Pack under `<root>/roles/<id>/`, adds the
    /// specialist permanently to `<root>/company.json`, refreshes their prompt files,
    /// and posts a concise confirmation banner into the active room.
    pub(crate) fn apply_hire_staff(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        let CompanyRequest::HireStaff { ts, from, role, name, title, department, prompt, cli, floor, room } = req else {
            return;
        };
        let is_founder = self
            .state
            .as_ref()
            .and_then(|s| person_by_id(&s.company, from))
            .is_some_and(|p| p.rank == Rank::Founder);
        if !is_founder {
            return;
        }
        let clean_role: String = role
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        if clean_role.is_empty() || clean_role == FOUNDER_ID {
            return;
        }

        self.sync_floors(host);
        let seats = host.seat_names();
        let palette = ["#60a5fa", "#34d399", "#a78bfa", "#fb7185", "#38bdf8", "#f472b6", "#facc15"];

        let outcome: Option<(super::super::types::Person, String, String)> = {
            let Some(s) = &mut self.state else { return };
            let ceo_cli = s
                .company
                .people
                .iter()
                .find(|p| p.rank == Rank::Founder)
                .map(|p| p.cli.clone())
                .unwrap_or_else(|| "claude".into());
            let chosen_cli = cli
                .as_deref()
                .and_then(|c| crate::presets::preset(c).map(|p| p.id.to_string()))
                .unwrap_or(ceo_cli);

            // Create & persist a custom Role Pack if this role id does not exist yet.
            let role_def = if let Some(existing) = s.roles.iter().find(|r| r.id == clean_role).cloned() {
                if existing.rank == Rank::Founder {
                    return;
                }
                existing
            } else {
                let pretty_title = title
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        clean_role
                            .split(['-', '_'])
                            .filter(|w| !w.is_empty())
                            .map(|w| {
                                let mut ch = w.chars();
                                match ch.next() {
                                    Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                                    None => String::new(),
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    });
                let dept = department
                    .as_deref()
                    .map(str::trim)
                    .filter(|d| !d.is_empty())
                    .unwrap_or("Specialists")
                    .to_string();
                let role_prompt = prompt
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("You are a {pretty_title} in the {dept} department. Execute tasks assigned by the owner or CEO carefully, verify your work, and report concisely via room_post."));
                let shirt = palette[s.roles.len() % palette.len()].to_string();
                let new_role = super::super::types::RoleDef {
                    id: clean_role.clone(),
                    title: pretty_title,
                    department: dept,
                    rank: Rank::Staff,
                    cli: chosen_cli.clone(),
                    deny_tools: Vec::new(),
                    look: super::super::types::Look {
                        shirt,
                        hair: "#2a2e3a".into(),
                        prop: "none".into(),
                        edited: None,
                        extra: serde_json::Map::new(),
                    },
                    prompt: role_prompt,
                    skills: Vec::new(),
                    mcp_servers: Vec::new(),
                    writable_paths: Vec::new(),
                    handoff_template: None,
                    memory: None,
                };
                if let Err(e) = super::super::roles::save_one(&self.root, &new_role) {
                    host.log(&format!("role {clean_role} could not be saved: {e}"));
                }
                s.roles.push(new_role.clone());
                s.roles.sort_by(|a, b| a.id.cmp(&b.id));
                new_role
            };

            let floor_id = floor
                .as_deref()
                .and_then(|tf| s.company.floors.iter().find(|f| f.id == tf).map(|f| f.id.clone()))
                .or_else(|| s.company.floors.first().map(|f| f.id.clone()));
            let Some(floor_id) = floor_id else {
                host.log("team_hire ignored: no project folder connected yet.");
                return;
            };

            let taken: Vec<String> = s.company.people.iter().map(|p| p.name.clone()).chain(seats.iter().cloned()).collect();
            let chosen_name = name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty() && !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
                .map(str::to_string)
                .unwrap_or_else(|| super::owner::name_for_new(&role_def.title, &taken));

            let person = super::super::types::Person {
                id: format!("p{}", crate::board::uid("")),
                name: chosen_name,
                role: role_def.id.clone(),
                rank: role_def.rank.clone(),
                floor: Some(floor_id.clone()),
                boss: Some(FOUNDER_ID.into()),
                cli: chosen_cli.clone(),
                look: role_def.look.clone(),
                session: None,
                worktree: None,
                branch: None,
                extra: serde_json::Map::new(),
            };
            s.company.people.push(person.clone());
            if let Err(e) = store::save_company(&self.root, &s.company) {
                host.log(&format!("company.json could not be saved after team_hire: {e:#}"));
            }
            Some((person, role_def.title, floor_id))
        };

        if let Some((person, role_title, floor_id)) = outcome {
            self.refresh_files(host, std::slice::from_ref(&person), false);
            let target_room = room.as_deref().map(str::trim).filter(|r| !r.is_empty()).unwrap_or(HQ_ROOM);
            let ai_name = crate::presets::preset(&person.cli).map(|p| p.label).unwrap_or(&person.cli);
            self.mirror_to_room(
                target_room,
                Some(&floor_id),
                *ts,
                "system",
                "ByteHive",
                "system",
                "system",
                &format!("CEO hired {} ({role_title} · {ai_name}) and saved to this project's team.", person.name),
                None,
                None,
            );
            self.changed();
        }
    }

    /// Persists a message in a Quick Ask (1-Agent) chat room (`solo-<seat_id>`) so 1-Agent
    /// conversations also reopen after restarting the app.
    pub fn append_solo_message(&mut self, host: &mut dyn Host, seat_id: &str, from_id: &str, from_name: &str, text: &str) -> bool {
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

    pub(crate) fn room_for_floor(floor_id: &str) -> String {
        project_room_id(floor_id)
    }

    #[allow(dead_code)]
    pub(crate) fn room_for_dm(person_id: &str) -> String {
        dm_room_id(person_id)
    }
}
