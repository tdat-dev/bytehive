//! Runs the company (engine.ts): keeps the lock, reads requests, applies the
//! rules, starts people, types messages into their terminals. Every decision
//! lives in reduce.rs and watch.rs; every outside effect goes through Host.
//! Calls come one at a time through `&mut self`, which is the TS queue.

use super::alerts::{Alert, Standing};
use super::host::{Host, Loaded, Op};
use super::lock::{self, EngineLock, LOCK_STALE_MS, LockMove, LockRead};
use super::reduce::State;
use super::requests::Drain;
use super::store::{self, job_file_alert};
use super::types::{Company, Job, RoleDef};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[path = "engine_air.rs"]
pub mod air;
#[path = "engine_channels.rs"]
mod channel_ops;
#[path = "engine_chat.rs"]
mod chat_ops;
#[path = "engine_kanban.rs"]
mod kanban_ops;
#[path = "engine_ops.rs"]
mod ops;
#[path = "engine_owner.rs"]
mod owner;
#[path = "engine_people.rs"]
mod people;
#[path = "engine_roles.rs"]
mod role_ops;
#[path = "engine_watch.rs"]
mod watching;

pub use people::Pending;
pub(crate) use owner::change_board_with;

#[cfg(test)]
#[path = "engine_chat_tests.rs"]
mod chat_tests;
#[cfg(test)]
#[path = "engine_fake.rs"]
pub(crate) mod fake;
#[cfg(test)]
#[path = "engine_floor_tests.rs"]
mod floor_tests;
#[cfg(test)]
#[path = "engine_harness.rs"]
pub(in crate::company) mod harness;
#[cfg(test)]
#[path = "engine_lock_tests.rs"]
mod lock_tests;
#[cfg(test)]
#[path = "engine_ops_tests.rs"]
mod ops_tests;
#[cfg(test)]
#[path = "engine_people_tests.rs"]
mod people_tests;
#[cfg(test)]
#[path = "engine_restore_tests.rs"]
mod restore_tests;
#[cfg(test)]
#[path = "engine_stop_tests.rs"]
mod stop_tests;
#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "engine_timing_tests.rs"]
mod timing_tests;
#[cfg(test)]
#[path = "engine_watch_tests.rs"]
mod watch_tests;

const REQUESTS: &str = "requests.jsonl";
pub(crate) const WATCH_MS: i64 = 30_000;
pub(crate) const NO_PROJECT: &str = "Open a project first.";
pub(crate) const FOUNDER_WAITS: &str = "founder-no-project";
const ELSEWHERE: &str = "The Company is running in another ByteHive window.";

/// A Job's cards on the boards: how many are done, of how many.
pub type JobCards = (u32, u32);

/// What the Company surface shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompanyView {
    /// None while another app runs the company, or it could not be loaded.
    pub company: Option<Company>,
    pub jobs: Vec<Job>,
    pub roles: Vec<RoleDef>,
    /// The standing alerts and the watch's, what Needs you takes.
    pub alerts: Vec<Alert>,
    /// Job id to its cards (done, total) on the boards the watch read; a Job with
    /// no card on any board is absent.
    pub job_cards: BTreeMap<String, JobCards>,
    /// Another running ByteHive holds the lock.
    pub locked_by_other: bool,
    /// Why the company could not be loaded.
    pub error: Option<String>,
    /// Each floor's board (To do, Doing, Done), by floor id; and messages in the air.
    pub boards: BTreeMap<String, air::BoardCounts>,
    pub flights: Vec<air::Flight>,
    /// Live Mission DAG pipelines and team feeds, keyed by job id.
    pub missions: BTreeMap<String, super::mission::MissionState>,
    /// Persistent low-token group & direct chat rooms, keyed by room id.
    pub rooms: BTreeMap<String, super::chat::ChatRoom>,
    /// User-created dynamic group channels (`ch-<slug>`), persisted in `channels.json`.
    pub channels: Vec<super::channels::ChannelDef>,
    /// Per-agent Kanban tasks persisted in `kanban.json`.
    pub kanban: Vec<super::kanban::AgentTask>,
    /// Strictly room-scoped active turn map (`person_id -> room_id`) so typing/live activity never leaks across rooms.
    pub active_rooms: BTreeMap<String, String>,
}

pub struct Engine {
    root: PathBuf,
    /// This app runs the company: only then is there a state, and only then is
    /// anything read or written.
    holding: bool,
    /// Another running app does, as far as the lock says.
    elsewhere: bool,
    /// When the last heartbeat ran, and when this app last woke or saw its clock jump.
    last_beat: i64,
    awake_since: i64,
    last_watch: i64,
    state: Option<State>,
    load_error: Option<String>,
    standing: Standing,
    /// What the last watch raised.
    alerts: Vec<Alert>,
    nudges: HashMap<String, u32>,
    /// When each watched card went quiet, by list and id.
    quiet: HashMap<String, i64>,
    requests: Drain,
    /// Folders whose git has been told about .bytehive/ in this run, lowercased.
    excluded: HashSet<String>,
    /// Messages waiting for their person to reach the prompt.
    outbox: Vec<Pending>,
    /// Each floor's last good tally of cards by Job, by floor id.
    floor_cards: HashMap<String, BTreeMap<String, JobCards>>,
    /// Messages in the air and each floor's board counts, for the 3D office.
    air: air::Air,
    /// What the last Node check said; None until it has said anything.
    node: Option<Result<(), String>>,
    /// Slow work under way off the UI thread.
    ops: Vec<ops::Running>,
    /// Mission DAG pipelines keyed by job id.
    pub(crate) missions: BTreeMap<String, super::mission::MissionState>,
    /// Persistent group & direct chat rooms keyed by room id.
    pub(crate) rooms: BTreeMap<String, super::chat::ChatRoom>,
    /// Dynamic custom group channels persisted in `<company_root>/channels.json`.
    pub(crate) channels: super::channels::ChannelBook,
    /// Per-agent Kanban board persisted in `<company_root>/kanban.json`.
    pub(crate) kanban: super::kanban::AgentKanbanStore,
    /// Room where each agent's currently active turn was triggered (`person_id -> (room_id, since_ms)`).
    pub(crate) active_rooms: HashMap<String, (String, i64)>,
    /// Zero-daemon catch-up episodic memory consolidation scheduler (0 idle threads).
    pub(crate) consolidation: super::memory_consolidation::ConsolidationScheduler,
    /// Goes up on every change the screen should follow.
    pub changes: u64,
    /// What was handed to someone, typed at once (false) or waiting (true).
    #[cfg(test)]
    pub said: Vec<(String, String, bool)>,
}

/// Two spellings of one folder.
pub(crate) fn same_folder(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

impl Engine {
    /// Take charge of the company at `root` when nobody else runs it. Either way
    /// the heartbeat goes on in `tick`, and takes over when the lock frees.
    pub fn start(root: &Path, host: &mut dyn Host) -> Engine {
        let now = host.now_ms();
        let mut e = Engine {
            root: root.to_path_buf(),
            holding: false,
            elsewhere: false,
            last_beat: now,
            awake_since: 0,
            last_watch: now,
            state: None,
            load_error: None,
            standing: Standing::default(),
            alerts: Vec::new(),
            nudges: HashMap::new(),
            quiet: HashMap::new(),
            requests: Drain::default(),
            excluded: HashSet::new(),
            outbox: Vec::new(),
            floor_cards: HashMap::new(),
            air: air::Air::default(),
            node: None,
            ops: Vec::new(),
            missions: BTreeMap::new(),
            rooms: BTreeMap::new(),
            channels: super::channels::ChannelBook::default(),
            kanban: super::kanban::AgentKanbanStore::default(),
            active_rooms: HashMap::new(),
            consolidation: super::memory_consolidation::ConsolidationScheduler::default(),
            changes: 0,
            #[cfg(test)]
            said: Vec::new(),
        };
        let _ = std::fs::create_dir_all(root);
        e.heartbeat(host);
        e
    }

    pub(crate) fn changed(&mut self) {
        self.changes += 1;
    }

    /// Every 1.5 s: keep the lock, read and carry out requests, type what waits,
    /// and every 30 s watch the work.
    pub fn tick(&mut self, host: &mut dyn Host) {
        self.heartbeat(host);
        if !self.holding {
            return;
        }
        self.take_done(host);
        if self.state.is_none() {
            return;
        }
        self.read_requests(host);
        self.send_waiting(host);
        self.prune_idle_active_rooms(host);
        self.prune_expired_kanban(host);
        let now = host.now_ms();
        self.consolidation.maybe_spawn(&self.root, now);
        // A clock moved back would hold the watch off for as long as it moved.
        if now < self.last_watch {
            self.last_watch = now;
        }
        if now - self.last_watch >= WATCH_MS {
            self.last_watch = now;
            self.watch(host);
        }
        self.take_done(host);
    }

    /// Who runs the company.
    fn heartbeat(&mut self, host: &mut dyn Host) {
        let read = lock::read(&self.root);
        let now = host.now_ms();
        let me = host.pid();
        // A beat comes every 1.5 s: a gap this long, either way, is a sleep or a moved clock.
        if now.saturating_sub(self.last_beat).unsigned_abs() >= LOCK_STALE_MS as u64 {
            self.awake_since = now;
        }
        self.last_beat = now;
        let silent = match read {
            LockRead::Held(l) if lock::lock_silent(&l, me, now) => Some(l),
            _ => None,
        };
        // A lock with no real pid (lock::NO_PID) belongs to no process: process_alive says no.
        let alive = silent.is_some_and(|l| host.process_alive(l.pid));
        match lock::lock_move(&read, me, now, alive, self.awake_since) {
            LockMove::Skip => {}
            LockMove::StayOut => {
                let news = !self.elsewhere;
                self.elsewhere = true;
                if self.holding {
                    self.step_down();
                } else if news {
                    self.changed();
                }
            }
            moved => {
                let _ = lock::write(&self.root, &EngineLock { pid: u64::from(me), at: now });
                // Two apps can write it at the same moment: the one whose lock stayed runs.
                if !lock::won(&lock::read(&self.root), me) {
                    self.elsewhere = true;
                    if self.holding {
                        self.step_down();
                    }
                    return;
                }
                self.elsewhere = false;
                if moved == LockMove::TakeOver {
                    let pid = silent.map_or(0, |l| l.pid);
                    self.standing.raise(
                        "lock-takeover",
                        &format!("Another ByteHive app (process {pid}) stopped answering for 10 minutes, so this one took over the Company. If that app is still open, close it: the people it started are still running, next to the ones started here."),
                        None,
                    );
                }
                if !self.holding {
                    self.holding = true;
                    self.load(host);
                }
            }
        }
    }

    /// Another app holds the lock: let go of everything, the files are its now.
    fn step_down(&mut self) {
        self.holding = false;
        self.state = None;
        self.alerts.clear();
        self.nudges.clear();
        self.quiet.clear();
        self.outbox.clear();
        self.floor_cards.clear();
        self.air.clear();
        self.missions.clear();
        self.rooms.clear();
        self.channels.clear();
        self.kanban.clear();
        self.active_rooms.clear();
        self.consolidation.reset();
        self.requests.reset();
        self.changed();
    }

    /// Load the company and take charge of it, off the UI thread (`loaded`).
    fn load(&mut self, host: &mut dyn Host) {
        self.load_error = None;
        self.begin(host, Op::Load { root: self.root.clone() }, "load".into(), "Loading the company".into());
    }

    /// The company is read. Nothing loaded means nothing writes: a file that
    /// could not be read stays as it is for you to mend.
    pub(crate) fn loaded(&mut self, host: &mut dyn Host, read: Result<Loaded, String>) {
        if !self.holding || self.state.is_some() {
            return;
        }
        let l = match read {
            Ok(l) => l,
            Err(e) => {
                host.log(&format!("the company could not be loaded: {e}"));
                self.load_error = Some(e);
                self.changed();
                return;
            }
        };
        for name in &l.unreadable {
            let (key, text) = job_file_alert(name);
            self.standing.raise(&key, &text, None);
        }
        self.state = Some(State { company: l.company, jobs: l.jobs, roles: l.roles });
        self.missions = super::mission::load_all_missions(&self.root);
        self.channels = super::channels::ChannelBook::load(&self.root);
        self.kanban = super::kanban::AgentKanbanStore::load(&self.root);
        let now_u64 = host.now_ms().max(0) as u64;
        if self.kanban.prune_expired(now_u64) > 0 {
            let _ = self.kanban.save(&self.root);
        }
        // Every member's MCP server runs on Node: asked once, off the UI thread.
        self.begin(host, Op::NodeCheck, "node".into(), "Checking Node.js".into());
        self.sync_floors(host);
        let (floor_dirs, floor_ids): (Vec<String>, Vec<String>) = self
            .state
            .as_ref()
            .map(|s| {
                (
                    s.company.floors.iter().map(|f| f.dir.clone()).collect(),
                    s.company.floors.iter().map(|f| f.id.clone()).collect(),
                )
            })
            .unwrap_or_default();
        self.rooms = super::chat::load_rooms_with_fallback(&self.root, &floor_dirs, &floor_ids);
        if self.state.as_ref().is_some_and(|s| !s.jobs.is_empty()) {
            self.exclude_floors(host);
        }
        if let Some(s) = &self.state {
            if let Err(e) = store::save_company(&self.root, &s.company) {
                host.log(&format!("the company could not be saved: {e:#}"));
            }
        }
        // A seat restarts on the files it was given: after an update those are old laws.
        let people = self.state.as_ref().map(|s| s.company.people.clone()).unwrap_or_default();
        self.refresh_files(host, &people, false);
        self.consolidation.arm_startup(host.now_ms());
        self.changed();
    }

    /// Save, and carry on if the disk says no: what a request asked for must still happen.
    pub(crate) fn try_persist(&mut self, host: &mut dyn Host, jobs: &[Job]) {
        if let Err(e) = self.persist(jobs) {
            host.log(&format!("the company could not be saved: {e}"));
        }
    }

    pub(crate) fn persist(&mut self, jobs: &[Job]) -> Result<(), String> {
        self.changed(); // the screen follows memory, saved or not
        let Some(s) = &self.state else { return Ok(()) };
        store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
        for j in jobs {
            store::save_job(&self.root, j).map_err(|e| format!("{e:#}"))?;
        }
        Ok(())
    }

    /// Read and carry out whatever has come in.
    fn read_requests(&mut self, host: &mut dyn Host) {
        let lines = self.requests.lines(&self.root.join(REQUESTS));
        for line in lines {
            // These lines are read only once: one that breaks something never costs the rest.
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.apply_line(host, &line)));
            if ran.is_err() {
                host.log(&format!("a request went wrong and was skipped: {line}"));
            }
        }
    }

    pub fn alerts(&self) -> Vec<Alert> {
        self.standing.list().iter().chain(self.alerts.iter()).cloned().collect()
    }

    pub fn dismiss(&mut self, key: &str) {
        if self.standing.clear(key) {
            self.changed();
        }
    }

    /// Why the company could not be loaded, when it could not (the view carries it too).
    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// The company as this app holds it; None beside another app.
    #[cfg(test)]
    pub fn state(&self) -> Option<&State> {
        self.state.as_ref()
    }

    #[cfg(test)]
    pub fn state_mut(&mut self) -> &mut State {
        self.state.as_mut().expect("the company is loaded")
    }

    /// A floor someone from the company works on: an open project with nobody
    /// on it is still just your project. For the Conductor, which does not ask yet.
    #[allow(dead_code)]
    pub fn is_company_floor(&self, dir: &str) -> bool {
        let Some(s) = &self.state else { return false };
        s.company.floors.iter().find(|f| same_folder(&f.dir, dir)).is_some_and(|f| s.company.people.iter().any(|p| p.floor.as_deref() == Some(&f.id)))
    }

    /// Ok while this app runs the company; else why an owner action did nothing.
    pub(crate) fn running(&self) -> Result<(), String> {
        if self.state.is_some() {
            return Ok(());
        }
        if self.elsewhere {
            return Err(ELSEWHERE.into());
        }
        Err(self.load_error.clone().unwrap_or_else(|| "The Company is still loading.".into()))
    }

    /// Saves a Role Pack together with its `skills/<slug>/SKILL.md` files (pruning deleted skills)
    /// and refreshes every specialist holding that role.
    pub fn save_role_pack_with_skills(
        &mut self,
        host: &mut dyn Host,
        role: RoleDef,
        skills: &[super::role_factory::RoleSkillDraft],
    ) -> Result<(), String> {
        self.running()?;
        let persisted = super::role_factory::RolePackFactory::save_role_pack_with_skills(&self.root, &role, skills)
            .map_err(|e| format!("Role {} could not be saved: {e}", role.id))?;
        let affected: Vec<super::types::Person> = if let Some(s) = &mut self.state {
            if let Some(existing) = s.roles.iter_mut().find(|r| r.id == persisted.id) {
                *existing = persisted.clone();
            } else {
                s.roles.push(persisted.clone());
                s.roles.sort_by(|a, b| a.id.cmp(&b.id));
            }
            for p in &mut s.company.people {
                if p.role == persisted.id {
                    super::role_factory::RolePackFactory::sync_person_to_role(
                        p,
                        Some(&persisted.cli),
                        None,
                        None,
                        persisted.model.as_deref(),
                        persisted.effort.as_deref(),
                    );
                }
            }
            let _ = store::save_company(&self.root, &s.company);
            s.company.people.iter().filter(|p| p.role == persisted.id).cloned().collect()
        } else {
            Vec::new()
        };
        self.refresh_files(host, &affected, false);
        self.changed();
        Ok(())
    }

    /// Loads editable `SKILL.md` drafts for `role` from disk (falling back to shipped skills).
    pub fn load_role_skills(&self, role: &RoleDef) -> Vec<super::role_factory::RoleSkillDraft> {
        super::role_factory::RolePackFactory::load_skill_drafts(&self.root, role)
    }

    /// Switches the AI CLI for a single team member (CEO or specialist), sanitizes stale
    /// incompatible model/effort overrides, and persists company.json.
    pub fn set_person_cli(&mut self, host: &mut dyn Host, person_id: &str, cli: &str) -> Result<(), String> {
        self.running()?;
        let preset = crate::presets::preset(cli).ok_or_else(|| format!("Unknown AI engine: {cli}"))?;
        let chosen = preset.id.to_string();
        let (person, updated_role) = {
            let Some(s) = &mut self.state else { return Ok(()) };
            let Some(p_idx) = s.company.people.iter().position(|p| p.id == person_id) else {
                return Err(format!("Team member {person_id} not found."));
            };
            let role_id = s.company.people[p_idx].role.clone();
            let is_founder = s.company.people[p_idx].rank == super::types::Rank::Founder;
            let (role_m, role_e) = s
                .roles
                .iter()
                .find(|r| r.id == role_id)
                .map(|r| (r.model.clone(), r.effort.clone()))
                .unwrap_or((None, None));
            let (eff_m, eff_e) = super::models::CliModelCatalog::effective(
                s.company.people[p_idx].model.as_deref(),
                s.company.people[p_idx].effort.as_deref(),
                role_m.as_deref(),
                role_e.as_deref(),
            );
            let (clean_model, clean_effort) = super::models::CliModelCatalog::sanitize_for_cli(
                &chosen,
                eff_m.as_deref(),
                eff_e.as_deref(),
            );
            let p = &mut s.company.people[p_idx];
            p.cli = chosen.clone();
            if is_founder {
                p.model = clean_model.clone();
                p.effort = clean_effort.clone();
            } else {
                p.model = super::models::CliModelCatalog::persist_override(clean_model.clone(), role_m.as_deref());
                p.effort = super::models::CliModelCatalog::persist_override(clean_effort.clone(), role_e.as_deref());
            }
            p.session = None;
            let p_clone = p.clone();
            let mut role_to_save = None;
            if is_founder
                && let Some(r) = s.roles.iter_mut().find(|r| r.id == role_id)
            {
                r.cli = chosen;
                r.model = clean_model;
                r.effort = clean_effort;
                role_to_save = Some(r.clone());
            }
            store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
            (p_clone, role_to_save)
        };
        if let Some(r) = updated_role {
            let _ = super::roles::save_one(&self.root, &r);
        }
        self.refresh_files(host, &[person], false);
        self.changed();
        Ok(())
    }

    /// Updates a single team member's model and/or reasoning effort for their active CLI and persists company.json.
    pub fn set_person_model_effort(
        &mut self,
        host: &mut dyn Host,
        person_id: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> Result<(), String> {
        self.running()?;
        let (person, updated_role) = {
            let Some(s) = &mut self.state else { return Ok(()) };
            let Some(p_idx) = s.company.people.iter().position(|p| p.id == person_id) else {
                return Err(format!("Team member {person_id} not found."));
            };
            let role_id = s.company.people[p_idx].role.clone();
            let is_founder = s.company.people[p_idx].rank == super::types::Rank::Founder;
            let (role_m, role_e) = s
                .roles
                .iter()
                .find(|r| r.id == role_id)
                .map(|r| (r.model.clone(), r.effort.clone()))
                .unwrap_or((None, None));
            let (clean_model, clean_effort) = super::models::CliModelCatalog::sanitize_for_cli(
                &s.company.people[p_idx].cli,
                model,
                effort,
            );
            let p = &mut s.company.people[p_idx];
            if is_founder {
                p.model = clean_model.clone();
                p.effort = clean_effort.clone();
            } else {
                p.model = super::models::CliModelCatalog::persist_override(clean_model.clone(), role_m.as_deref());
                p.effort = super::models::CliModelCatalog::persist_override(clean_effort.clone(), role_e.as_deref());
            }
            let p_clone = p.clone();
            let mut role_to_save = None;
            if is_founder
                && let Some(r) = s.roles.iter_mut().find(|r| r.id == role_id)
            {
                r.model = clean_model;
                r.effort = clean_effort;
                role_to_save = Some(r.clone());
            }
            store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
            (p_clone, role_to_save)
        };
        if let Some(r) = updated_role {
            let _ = super::roles::save_one(&self.root, &r);
        }
        self.refresh_files(host, &[person], false);
        self.changed();
        Ok(())
    }

    /// Applies one AI CLI (and optional model/effort) across the entire team (CEO, all specialists, and all Role Packs).
    pub fn set_team_ai_config(
        &mut self,
        host: &mut dyn Host,
        cli: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> Result<(), String> {
        self.running()?;
        let preset = crate::presets::preset(cli).ok_or_else(|| format!("Unknown AI engine: {cli}"))?;
        let chosen = preset.id.to_string();
        let (clean_model, clean_effort) = super::models::CliModelCatalog::sanitize_for_cli(&chosen, model, effort);
        let (people, roles) = {
            let Some(s) = &mut self.state else { return Ok(()) };
            for p in &mut s.company.people {
                if p.cli != chosen {
                    p.cli = chosen.clone();
                    p.session = None;
                }
                p.model = clean_model.clone();
                p.effort = clean_effort.clone();
            }
            for r in &mut s.roles {
                r.cli = chosen.clone();
                r.model = clean_model.clone();
                r.effort = clean_effort.clone();
            }
            store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
            (s.company.people.clone(), s.roles.clone())
        };
        for r in &roles {
            let _ = super::roles::save_one(&self.root, r);
        }
        self.refresh_files(host, &people, false);
        self.changed();
        Ok(())
    }

    /// Applies one AI CLI across the entire team (clearing incompatible model/effort overrides).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn set_team_ai(&mut self, host: &mut dyn Host, cli: &str) -> Result<(), String> {
        self.set_team_ai_config(host, cli, None, None)
    }

    /// Connects a project folder as a Company floor immediately.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn connect_project(&mut self, host: &mut dyn Host, dir: &str) -> Result<String, String> {
        self.running()?;
        let dir = dir.trim();
        if dir.is_empty() {
            return Err("Pick a valid project folder.".into());
        }
        let id = {
            let Some(s) = &mut self.state else { return Err("Company not loaded.".into()) };
            if let Some(existing) = s.company.floors.iter().find(|f| same_folder(&f.dir, dir)) {
                existing.id.clone()
            } else {
                let taken: Vec<String> = s.company.floors.iter().map(|f| f.id.clone()).collect();
                let name = crate::fleet::project_of(dir);
                let fid = super::org::floor_id(&name, &taken);
                s.company.floors.push(super::types::Floor { id: fid.clone(), dir: dir.to_string(), name, extra: serde_json::Map::new() });
                store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
                fid
            }
        };
        self.keep_out_of_git(host, dir);
        self.changed();
        Ok(id)
    }

    /// Directly hires a specialist onto the chosen (or first) floor with the user's chosen AI CLI.
    pub fn hire_specialist(&mut self, host: &mut dyn Host, role_id: &str, cli: &str, target_floor: Option<&str>) -> Result<String, String> {
        self.running()?;
        self.sync_floors(host);
        let preset = crate::presets::preset(cli).ok_or_else(|| format!("Unknown AI engine: {cli}"))?;
        let chosen = preset.id.to_string();
        let seats = host.seat_names();
        let person = {
            let Some(s) = &mut self.state else { return Err("Company not loaded.".into()) };
            let Some(role) = s.roles.iter().find(|r| r.id == role_id).cloned() else {
                return Err(format!("Unknown role {role_id}."));
            };
            if role.rank == super::types::Rank::Founder {
                return Err("The team already has a CEO.".into());
            }
            let floor_id = target_floor
                .and_then(|tf| s.company.floors.iter().find(|f| f.id == tf).map(|f| f.id.clone()))
                .or_else(|| s.company.floors.first().map(|f| f.id.clone()))
                .ok_or_else(|| "Connect a project folder first before adding specialists.".to_string())?;
            let taken: Vec<String> = s.company.people.iter().map(|p| p.name.clone()).chain(seats.iter().cloned()).collect();
            let name = owner::name_for_new(&role.title, &taken);
            let id = format!("p{}", crate::board::uid(""));
            let (role_model, role_effort) = super::models::CliModelCatalog::sanitize_for_cli(
                &chosen,
                role.model.as_deref(),
                role.effort.as_deref(),
            );
            let person = super::types::Person {
                id: id.clone(),
                name,
                role: role.id.clone(),
                rank: role.rank.clone(),
                floor: Some(floor_id),
                boss: Some(super::types::FOUNDER_ID.into()),
                cli: chosen,
                model: role_model,
                effort: role_effort,
                look: role.look.clone(),
                session: None,
                worktree: None,
                branch: None,
                extra: serde_json::Map::new(),
            };
            s.company.people.push(person.clone());
            store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
            person
        };
        self.refresh_files(host, std::slice::from_ref(&person), false);
        self.changed();
        Ok(person.id)
    }

    /// Hires a preset squad of specialist roles onto the chosen (or first) floor, skipping roles already on that floor.
    pub fn hire_squad(&mut self, host: &mut dyn Host, role_ids: &[&str], cli: &str, target_floor: Option<&str>) -> Result<Vec<String>, String> {
        self.running()?;
        self.sync_floors(host);
        let preset = crate::presets::preset(cli).ok_or_else(|| format!("Unknown AI engine: {cli}"))?;
        let chosen = preset.id.to_string();
        let seats = host.seat_names();
        let hired = {
            let Some(s) = &mut self.state else { return Err("Company not loaded.".into()) };
            let floor_id = target_floor
                .and_then(|tf| s.company.floors.iter().find(|f| f.id == tf).map(|f| f.id.clone()))
                .or_else(|| s.company.floors.first().map(|f| f.id.clone()))
                .ok_or_else(|| "Connect a project folder first before assembling a squad.".to_string())?;
            let mut added = Vec::new();
            for &role_id in role_ids {
                if s.company.people.iter().any(|p| p.role == role_id && p.floor.as_deref() == Some(&floor_id)) {
                    continue;
                }
                let Some(role) = s.roles.iter().find(|r| r.id == role_id).cloned() else { continue };
                if role.rank == super::types::Rank::Founder {
                    continue;
                }
                let taken: Vec<String> = s.company.people.iter().map(|p| p.name.clone()).chain(seats.iter().cloned()).collect();
                let name = owner::name_for_new(&role.title, &taken);
                let id = format!("p{}", crate::board::uid(""));
                let (role_model, role_effort) = super::models::CliModelCatalog::sanitize_for_cli(
                    &chosen,
                    role.model.as_deref(),
                    role.effort.as_deref(),
                );
                let person = super::types::Person {
                    id: id.clone(),
                    name,
                    role: role.id.clone(),
                    rank: role.rank.clone(),
                    floor: Some(floor_id.clone()),
                    boss: Some(super::types::FOUNDER_ID.into()),
                    cli: chosen.clone(),
                    model: role_model,
                    effort: role_effort,
                    look: role.look.clone(),
                    session: None,
                    worktree: None,
                    branch: None,
                    extra: serde_json::Map::new(),
                };
                s.company.people.push(person.clone());
                added.push(person);
            }
            if !added.is_empty() {
                store::save_company(&self.root, &s.company).map_err(|e| format!("{e:#}"))?;
            }
            added
        };
        if !hired.is_empty() {
            self.refresh_files(host, &hired, false);
            self.changed();
        }
        Ok(hired.into_iter().map(|p| p.id).collect())
    }

    /// Reads the shared Team Brain markdown file (product context, conventions, rules).
    pub fn team_brain(&self) -> String {
        std::fs::read_to_string(self.root.join(super::launch::TEAM_BRAIN_FILE)).unwrap_or_default()
    }

    /// Saves the shared Team Brain markdown file and refreshes every teammate's prompt.
    pub fn save_team_brain(&mut self, host: &mut dyn Host, content: &str) -> Result<(), String> {
        self.running()?;
        let path = self.root.join(super::launch::TEAM_BRAIN_FILE);
        super::roles::write_new(&path, content).map_err(|e| format!("Team Brain could not be saved: {e}"))?;
        let people = self.state.as_ref().map(|s| s.company.people.clone()).unwrap_or_default();
        self.refresh_files(host, &people, false);
        self.changed();
        Ok(())
    }

    pub(crate) fn set_active_room(&mut self, person_id: impl Into<String>, room_id: impl Into<String>, now_ms: i64) {
        self.active_rooms.insert(person_id.into(), (room_id.into(), now_ms));
    }

    pub(crate) fn clear_active_room(&mut self, person_id: &str) {
        if self.active_rooms.remove(person_id).is_some() {
            self.changed();
        }
    }

    fn prune_idle_active_rooms(&mut self, host: &dyn Host) {
        const GRACE_MS: i64 = 3_000;
        let now = host.now_ms();
        let mut removed = false;
        self.active_rooms.retain(|pid, (_, since)| {
            if self.outbox.iter().any(|p| p.person == *pid) {
                return true;
            }
            let keep = host.seat(pid).is_some_and(|s| {
                s.running && (!s.at_prompt || now.saturating_sub(*since) < GRACE_MS)
            });
            if !keep {
                removed = true;
            }
            keep
        });
        if removed {
            self.changed();
        }
    }

    pub fn view(&self) -> CompanyView {
        let alerts = self.alerts();
        let mut job_cards: BTreeMap<String, JobCards> = BTreeMap::new();
        for floor in self.floor_cards.values() {
            for (job, (done, total)) in floor {
                let t = job_cards.entry(job.clone()).or_default();
                t.0 += done;
                t.1 += total;
            }
        }
        let base = CompanyView {
            alerts,
            job_cards,
            boards: self.air.boards(),
            flights: self.air.flights(),
            missions: self.missions.clone(),
            rooms: self.rooms.clone(),
            channels: self.channels.all().to_vec(),
            kanban: self.kanban.all().to_vec(),
            active_rooms: self.active_rooms.iter().map(|(k, (r, _))| (k.clone(), r.clone())).collect(),
            locked_by_other: self.elsewhere,
            error: self.load_error.clone(),
            ..CompanyView::default()
        };
        let Some(s) = &self.state else { return base };
        CompanyView { company: Some(s.company.clone()), jobs: s.jobs.clone(), roles: s.roles.clone(), ..base }
    }
}
