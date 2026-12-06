//! Multi-project Team Engine host (1 project folder = 1 isolated Company Engine).
//! Each project gets its own storage root (`<base>/projects/<slug>-<hash>/`),
//! its own CEO, its own specialists, its own Team Brain, its own Chat rooms,
//! and its own Missions. Every opened project ticks concurrently in the background
//! without ever mixing folders or teams.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::company::engine::Engine;
use crate::company::fleet_host::{FleetHost, Outbound, fresh_tokens};
use crate::company::host::{Host, Project};
use crate::company::store;

use super::model::{Pane, office_model, with_air};
use super::*;

/// The engine's heartbeat: the lock, requests, and what waits to be typed.
const BEAT_MS: u64 = 1500;
/// How often what each person has used is read again, off the UI thread.
const FRESH_MS: u64 = 30_000;
/// How long after its last output a terminal counts as printing.
const PRINTING_MS: u64 = 2500;
/// How long a failure stays on the page.
const FAILURE_MS: u64 = 6_000;

impl Inbox {
    /// Only this single project folder, so this Engine's `sync_floors` never mixes
    /// other projects into this team's `company.json`.
    pub(super) fn co_projects_for(dir: &str) -> (Vec<Project>, Option<Project>) {
        let p = Project { name: crate::fleet::project_of(dir), dir: Some(dir.to_string()) };
        (vec![p.clone()], Some(p))
    }

    pub(super) fn co_root_for(&self, dir: &str) -> Option<PathBuf> {
        Some(store::project_root(&store::root()?, dir))
    }

    pub(super) fn co_active_dir(&self) -> Option<String> {
        self.company.active_project.clone()
    }

    pub(super) fn co_active_key(&self) -> Option<String> {
        self.co_active_dir().map(|d| store::project_key(&d))
    }

    pub(super) fn co_active_root(&self) -> Option<PathBuf> {
        self.co_active_dir().and_then(|d| self.co_root_for(&d))
    }

    pub(super) fn co_active_engine(&self) -> Option<&Engine> {
        let key = self.co_active_key()?;
        self.company.engines.get(&key)
    }

    pub(super) fn co_active_engine_mut(&mut self) -> Option<&mut Engine> {
        let key = self.co_active_key()?;
        self.company.engines.get_mut(&key)
    }

    /// Starts the isolated Engine for `dir` if it has not been started yet.
    pub(super) fn co_ensure_engine_for(&mut self, dir: &str, cx: &mut Context<Self>) {
        let key = store::project_key(dir);
        if self.company.engines.contains_key(&key) {
            return;
        }
        let Some(root) = self.co_root_for(dir) else { return };
        let (projects, active) = Self::co_projects_for(dir);
        let empty_fresh = HashMap::new();
        let empty_act = HashMap::new();
        let empty_started = HashMap::new();
        let Inbox { company, fleet, .. } = self;
        let fresh = company.fresh.get(&key).unwrap_or(&empty_fresh);
        let mut host = FleetHost { company_root: root.clone(), fleet, cx, projects, active, fresh, activities: &empty_act, turn_started: &empty_started, out: Outbound::default() };
        let engine = Engine::start(&root, &mut host);
        let out = std::mem::take(&mut host.out);
        company.boot = true;
        company.engine_dirs.insert(key.clone(), dir.to_string());
        company.engines.insert(key, engine);
        self.co_carry_out(out, cx);
    }

    /// Run `f` on the active project's isolated Engine with a FleetHost scoped strictly to that project.
    pub(in crate::inbox) fn co_engine<R>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Engine, &mut dyn Host) -> R) -> Option<R> {
        let dir = self.co_active_dir()?;
        self.co_ensure_engine_for(&dir, cx);
        let key = store::project_key(&dir);
        let root = self.co_root_for(&dir)?;
        let (projects, active) = Self::co_projects_for(&dir);
        let empty_fresh = HashMap::new();
        let activities = self.company.activity_tracker.borrow().snapshot_persisted_map(now_ms());
        let turn_started = self.company.activity_tracker.borrow().snapshot_started_map();
        let Inbox { company, fleet, .. } = self;
        let engine = company.engines.get_mut(&key)?;
        let fresh = company.fresh.get(&key).unwrap_or(&empty_fresh);
        let mut host = FleetHost { company_root: root, fleet, cx, projects, active, fresh, activities: &activities, turn_started: &turn_started, out: Outbound::default() };
        let r = f(engine, &mut host);
        let out = std::mem::take(&mut host.out);
        self.co_carry_out(out, cx);
        Some(r)
    }

    /// Messages go to the typer, which waits for a quiet prompt. A new hire's
    /// worktree and folder trust are made by the engine's own threads (drive.rs).
    fn co_carry_out(&mut self, out: Outbound, cx: &mut Context<Self>) {
        let now = now_ms();
        for (id, text) in out.typed {
            if let Some(pid) = self.fleet.seats.iter().find(|s| s.spec.id == id).and_then(|s| s.spec.person.clone()) {
                self.company.activity_tracker.borrow_mut().mark_started(&pid, now);
            }
            self.queue_message(id, text, cx);
        }
    }

    /// From the Inbox's timer: ensure the active project's engine is running, then beat every
    /// opened project's isolated engine every 1.5 s so background teams keep shipping cleanly.
    pub(in crate::inbox) fn company_tick(&mut self, cx: &mut Context<Self>) {
        let now = now_ms();
        if super::demo::wanted() {
            if self.company.demo.is_none() {
                self.company.demo = Some(super::demo::Demo::new());
                self.company.land = true;
                cx.notify();
            }
            return;
        }
        self.co_ensure_projects();
        self.co_read_fresh(now, cx);
        if !self.company.open {
            crate::office3d::view::release_if_away();
        }
        // A failure is said, then goes: the next try says its own.
        let co = &mut self.company;
        if (co.failure.is_some() || co.box_failure.is_some()) && now.saturating_sub(co.failed_at) > FAILURE_MS {
            co.failure = None;
            co.box_failure = None;
            cx.notify();
        }
        // Fast-boot the active project's isolated Engine immediately on launch so saved chats appear without waiting 1.5s.
        if let Some(dir) = self.co_active_dir() {
            let active_key = store::project_key(&dir);
            if !self.company.engines.contains_key(&active_key) {
                self.co_ensure_engine_for(&dir, cx);
                cx.notify();
            }
        }
        let active_loading = self
            .co_active_engine()
            .is_some_and(|e| e.view().company.is_none() && !e.view().locked_by_other && e.view().error.is_none());

        // Auto-capture completed agent terminal replies into persisted room logs on every beat.
        self.co_capture_finished_replies(cx);

        // Keep typing indicator dots visibly animated whenever any teammate in the active project is working.
        let any_working = self
            .co_active_dir()
            .is_some_and(|d| self.co_project_working_count(&d, cx) > 0);
        if self.company.open && any_working {
            cx.notify();
        }

        if !active_loading && now.saturating_sub(self.company.ticked) < BEAT_MS {
            return;
        }
        self.company.ticked = now;
        let active_key = self.co_active_key();
        let before = active_key.as_deref().and_then(|k| self.company.engines.get(k)).map(|e| e.changes);
        let keys: Vec<(String, String)> = self
            .company
            .engines
            .keys()
            .filter_map(|k| self.company.engine_dirs.get(k).map(|d| (k.clone(), d.clone())))
            .collect();
        // Observe every working team seat BEFORE engine.tick so apply_room_post captures rich steps + duration.
        let mut idle_people: Vec<String> = Vec::new();
        for seat in &self.fleet.seats {
            let Some(pid) = &seat.spec.person else { continue };
            if seat.state(cx) == crate::inbox::State::Working {
                let screen = seat.terminal.as_ref().map(|t| t.read(cx).screen_text()).unwrap_or_default();
                self.company.activity_tracker.borrow_mut().observe_working(pid, &screen, &seat.spec.cli, now);
            } else {
                idle_people.push(pid.clone());
            }
        }
        let activities = self.company.activity_tracker.borrow().snapshot_persisted_map(now);
        let turn_started = self.company.activity_tracker.borrow().snapshot_started_map();

        let Some(base) = store::root() else { return };
        let mut all_out = Vec::new();
        for (key, dir) in keys {
            let root = store::project_root(&base, &dir);
            let (projects, active) = Self::co_projects_for(&dir);
            let empty_fresh = HashMap::new();
            let Inbox { company, fleet, .. } = self;
            let Some(engine) = company.engines.get_mut(&key) else { continue };
            let fresh = company.fresh.get(&key).unwrap_or(&empty_fresh);
            let mut host = FleetHost { company_root: root, fleet, cx, projects, active, fresh, activities: &activities, turn_started: &turn_started, out: Outbound::default() };
            engine.tick(&mut host);
            all_out.extend(host.out.typed);
        }
        for pid in idle_people {
            self.company.activity_tracker.borrow_mut().clear_idle(&pid);
        }
        if !all_out.is_empty() {
            self.co_carry_out(Outbound { typed: all_out, isolate: Vec::new() }, cx);
        }
        let after = active_key.as_deref().and_then(|k| self.company.engines.get(k)).map(|e| e.changes);
        if self.company.open && after != before {
            cx.notify();
        }
    }

    /// Persists Quick Ask (1-Agent Solo) finished replies into `rooms/solo-<seat_id>.json`.
    /// Team members (CEO & Specialists) post clean structured messages via `room_post` MCP,
    /// so we intentionally never scrape raw CLI banners/prompts/tool traces into Team chat rooms.
    fn co_capture_finished_replies(&mut self, cx: &mut Context<Self>) {
        use super::workspace::{ai_label, clean_agent_output};

        let Some(base) = store::root() else { return };
        let mut captures: Vec<(String, String, String, String, String, Option<crate::company::activity::MessageActivity>)> = Vec::new();
        let mut finished_keys: Vec<String> = Vec::new();
        let mut started_keys: Vec<String> = Vec::new();

        for seat in &self.fleet.seats {
            if seat.spec.person.is_some() {
                continue;
            }
            let working = seat.state(cx) == crate::inbox::State::Working;
            let matched = self
                .company
                .engine_dirs
                .iter()
                .find(|(_, dir)| crate::presets::same_folder(&seat.spec.cwd, dir));
            let Some((pkey, dir)) = matched else { continue };
            let track = format!("{pkey}:solo:{}", seat.spec.id);
            if working {
                started_keys.push(track);
            } else if self.company.was_working.contains(&track) {
                finished_keys.push(track.clone());
                let Some(term) = &seat.terminal else { continue };
                let screen = term.read(cx).screen_text();
                let lines = clean_agent_output(&screen, 14);
                if lines.is_empty() {
                    continue;
                }
                let reply = lines.join("\n");
                if self.company.last_captured.get(&track).is_some_and(|prev| prev == &reply) {
                    continue;
                }
                let solo_key = format!("solo:{}", seat.spec.id);
                let act = self
                    .company
                    .activity_tracker
                    .borrow_mut()
                    .finish(&solo_key)
                    .or_else(|| crate::company::activity::parse_live_activity(&screen, &seat.spec.cli, 0).to_persisted());
                let name = ai_label(&seat.spec.cli);
                captures.push((pkey.clone(), dir.clone(), format!("{}|{}", seat.spec.id, name), reply, track, act));
            }
        }

        for k in started_keys {
            self.company.was_working.insert(k);
        }
        for k in finished_keys {
            self.company.was_working.remove(&k);
        }

        let mut changed = false;
        for (pkey, dir, target, reply, track, act) in captures {
            let root = store::project_root(&base, &dir);
            let (projects, active) = Self::co_projects_for(&dir);
            let empty_fresh = HashMap::new();
            let empty_act = HashMap::new();
            let empty_started = HashMap::new();
            let Inbox { company, fleet, .. } = self;
            let Some(engine) = company.engines.get_mut(&pkey) else { continue };
            let fresh = company.fresh.get(&pkey).unwrap_or(&empty_fresh);
            let mut host = FleetHost { company_root: root, fleet, cx, projects, active, fresh, activities: &empty_act, turn_started: &empty_started, out: Outbound::default() };
            let (seat_id, name) = target.split_once('|').unwrap_or((&target, "Agent"));
            if engine.append_solo_message_with_activity(&mut host, seat_id, "agent", name, &reply, act) {
                company.last_captured.insert(track, reply);
                changed = true;
            }
        }
        if changed && self.company.open {
            cx.notify();
        }
    }

    /// What each person has used so far, read off the UI thread every 30 s, keyed per project.
    fn co_read_fresh(&mut self, now: u64, cx: &mut Context<Self>) {
        if self.company.fresh_busy || now.saturating_sub(self.company.fresh_at) < FRESH_MS || self.company.engines.is_empty() {
            return;
        }
        let asks: Vec<(String, String, String, String, Option<String>, u64)> = self
            .fleet
            .seats
            .iter()
            .filter_map(|s| {
                let id = s.spec.person.clone()?;
                let pkey = store::project_key(&s.spec.cwd);
                let dir = s.spec.worktree.clone().unwrap_or_else(|| s.spec.cwd.clone());
                Some((pkey, id, s.spec.cli.clone(), dir, s.spec.session_id.clone(), s.spec.started_ms))
            })
            .collect();
        if asks.is_empty() {
            return;
        }
        self.company.fresh_busy = true;
        self.company.fresh_at = now;
        let read = cx.background_spawn(async move {
            asks.into_iter()
                .map(|(pkey, id, cli, dir, session, since)| (pkey, id, fresh_tokens(&cli, &dir, session.as_deref(), since)))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let fresh = read.await;
            let _ = this.update(cx, |this, _| {
                this.company.fresh_busy = false;
                for (pkey, id, val) in fresh {
                    this.company.fresh.entry(pkey).or_default().insert(id, val);
                }
            });
        })
        .detach();
    }

    /// Once a frame: land on the Company after the engine first read the company.
    pub(in crate::inbox) fn company_land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.co_boot();
        if std::mem::take(&mut self.company.land) && !self.company.touched && !self.dialog_up() && self.sessions.is_none() {
            self.open_company(window, cx);
        }
    }

    /// At boot, once the engine has read the company (officeBoot): land on the
    /// Company when a Job is still going or something waits, unless the owner has
    /// already pressed a key or clicked, or another window runs the company.
    fn co_boot(&mut self) {
        if !self.company.boot {
            return;
        }
        if self.company.touched {
            self.company.boot = false;
            return;
        }
        let Some(engine) = self.co_active_engine() else { return };
        let view = engine.view();
        if view.company.is_none() && !view.locked_by_other && view.error.is_none() {
            return; // still loading
        }
        self.company.boot = false;
        self.company.land = view.company.is_some() && (view.jobs.iter().any(|j| still_going(&j.status)) || !view.alerts.is_empty());
    }

    /// This frame's office for the currently selected project ONLY.
    pub(super) fn company_snapshot(&self, cx: &App) -> Snapshot {
        if let Some(d) = &self.company.demo {
            return Snapshot { model: Some(d.model()), note: None, error: None };
        }
        let Some(dir) = self.co_active_dir() else {
            return Snapshot { model: None, note: Some("Open a project folder to start its dedicated Team Workspace.".into()), error: None };
        };
        let Some(root) = self.co_root_for(&dir) else {
            return Snapshot { model: None, note: Some(words::STARTING.into()), error: None };
        };
        let root_str = root.to_string_lossy();
        let key = store::project_key(&dir);
        let Some(engine) = self.company.engines.get(&key) else {
            return Snapshot { model: None, note: Some(words::STARTING.into()), error: None };
        };
        let panes: Vec<Pane> = self
            .fleet
            .seats
            .iter()
            .filter_map(|s| {
                let id = s.spec.person.clone()?;
                let seat_root = s.spec.company_root.as_deref()?;
                if !crate::presets::same_folder(seat_root, &root_str) {
                    return None;
                }
                let printing = s.terminal.as_ref().is_some_and(|t| now_ms().saturating_sub(t.read(cx).last_output_ms()) < PRINTING_MS);
                Some(Pane { person_id: id, status: s.status(cx), doing: s.spec.title.clone(), nothing_to_merge: s.changes.empty == Some(true), printing })
            })
            .collect();
        let mut cache = self.company.view.borrow_mut();
        if cache.as_ref().is_some_and(|(k, n, _)| k != &key || *n != engine.changes) {
            *cache = None;
        }
        let (_, _, view) = cache.get_or_insert_with(|| (key.clone(), engine.changes, engine.view()));
        let Some(company) = &view.company else {
            let note = view.locked_by_other.then(|| words::LOCKED.to_string());
            return Snapshot { model: None, note: note.or_else(|| view.error.is_none().then(|| words::STARTING.into())), error: view.error.clone() };
        };
        // Someone who never gave a job keeps a quiet rail.
        let alerts = if view.jobs.is_empty() { Vec::new() } else { view.alerts.clone() };
        let open = vec![dir];
        let model = super::model::with_active_rooms(
            with_air(office_model(company, &view.jobs, &alerts, &panes, &view.roles, &view.job_cards, &open), &view.boards, &view.flights),
            &view.active_rooms,
        );
        Snapshot { model: Some(model), note: None, error: view.error.clone() }
    }
}

/// A Job still going: not finished, stopped or turned down.
pub(super) fn still_going(status: &crate::company::types::JobStatus) -> bool {
    use crate::company::types::JobStatus;
    !matches!(status, JobStatus::Done | JobStatus::Stopped | JobStatus::Rejected)
}
