//! People: starting them on what they had, typing messages in when they are
//! ready for them, ending a turn (engine.ts ensurePerson, deliver, interrupt).

use super::super::host::{Host, Op, Restore};
use super::super::org::person_by_id;
use super::super::reduce::{Effect, Seen, note_person, typeable};
use super::super::requests::{self, not_understood};
use super::super::types::{CompanyRequest, FOUNDER_ID, Person, Rank};
use super::{Engine, FOUNDER_WAITS, NO_PROJECT};

/// How long a new CLI gets to reach its prompt.
const BOOT_MS: i64 = 8000;
/// How long a message waits for an input box a screen never shows: typing anyway
/// beats losing it.
const PROMPT_WAIT_MS: i64 = 2 * 60_000;
/// How long a message waits on a question that nobody answers.
const GIVE_UP_MS: i64 = 15 * 60_000;
/// How soon a terminal echoes a key back. Output later than this is the agent's own.
const ECHO_MS: i64 = 500;
/// Output this recent means a turn is going on (supervise's WORKING_MS).
const WORKING_MS: i64 = supervise::task_state::WORKING_MS as i64;

/// Minimum gap between automatic survey-skip keypresses so we never spam a terminal.
const SURVEY_DISMISS_MS: i64 = 2000;

/// A message waiting for its person to be ready (deliverTask in spawnmodal.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub person: String,
    pub text: String,
    /// Not before then.
    start: i64,
    /// A question was on screen: when it went away, None while it is still there.
    answered: Option<Option<i64>>,
    /// When a feedback survey skip key was last sent for this queued message.
    last_dismiss: Option<i64>,
}

impl Engine {
    /// The folder a Founder with no seat starts in: the active project's, else
    /// the first open project with one.
    pub(crate) fn founder_dir(&self, host: &dyn Host) -> Option<String> {
        let active = host.active_project().map(|p| p.dir);
        let open: Vec<Option<String>> = host.projects().into_iter().map(|p| p.dir).collect();
        let open: Vec<Option<&str>> = open.iter().map(|d| d.as_deref()).collect();
        super::super::launch::founder_folder(active.as_ref().map(|d| d.as_deref()), &open)
    }

    /// Write down what every seat runs on, so closing one loses nothing. Gives back whether anything moved.
    pub(crate) fn remember(&mut self, host: &dyn Host) -> bool {
        let Some(before) = self.state.clone() else { return false };
        let mut s = before.clone();
        for p in &before.company.people {
            if let Some(seat) = host.seat(&p.id) {
                s = note_person(&s, &p.id, &Seen { session: seat.session, worktree: seat.worktree, branch: seat.branch });
            }
        }
        let moved = s != before;
        self.state = Some(s);
        moved
    }

    /// A person comes back on the conversation and branch they had. What is gone
    /// can't be: they start without it, and the owner hears they start blank. A
    /// conversation belongs to its folder, so it goes with a worktree.
    fn check_restore(&mut self, host: &dyn Host, p: &Person, dir: &str) -> Restore {
        let mut r = Restore { session: p.session.clone(), worktree: p.worktree.clone(), branch: p.branch.clone() };
        let mut gone = Vec::new();
        let mut commits = String::new();
        if r.worktree.as_deref().is_some_and(|w| !host.folder_exists(w)) {
            gone.push("worktree");
            if let Some(b) = &r.branch {
                commits = format!(" Anything they committed is on branch {b}.");
            }
            r.worktree = None;
            r.branch = None;
        }
        if let Some(session) = r.session.clone() {
            if !host.session_exists(r.worktree.as_deref().unwrap_or(dir), &session) {
                // The Founder moves with the owner's projects, and the Job files carry its work.
                if p.rank != Rank::Founder {
                    gone.push("conversation");
                }
                r.session = None;
            }
        }
        if !gone.is_empty() {
            let text = format!("{}'s {} could not be found, so they start blank.{commits}", p.name, gone.join(" and "));
            self.standing.raise(&format!("lost-{}", p.id), &text, Some(&p.id));
        }
        r
    }

    /// Start someone who has no seat yet, on what they had.
    pub(crate) fn ensure_person(&mut self, host: &mut dyn Host, p: &Person) -> Result<(), String> {
        let Some(s) = &self.state else { return Ok(()) };
        if host.seat(&p.id).is_some() {
            return Ok(());
        }
        let founder = p.rank == Rank::Founder;
        let role = s.roles.iter().find(|r| r.id == p.role).cloned().ok_or_else(|| format!("no role {}", p.role))?;
        let floor_dir = s.company.floors.iter().find(|f| Some(&f.id) == p.floor.as_ref()).map(|f| f.dir.clone());
        let company = s.company.clone();
        let dir = if founder { self.founder_dir(host) } else { floor_dir };
        let dir = dir.ok_or_else(|| if founder { NO_PROJECT.to_string() } else { format!("no floor {}", p.floor.as_deref().unwrap_or("")) })?;
        if founder {
            self.keep_out_of_git(host, &dir);
        }
        let failed = host.write_person_files(&self.root, p, &role, &company);
        if let Some(first) = failed.first() {
            return Err(first.clone());
        }
        let restore = self.check_restore(host, p, &dir);
        host.spawn_person(&self.root, p, &role, &dir, &restore)?;
        self.track(host, super::ops::start_key(&p.id), format!("Starting {}", p.name));
        if founder && self.standing.clear(FOUNDER_WAITS) {
            self.changed();
        }
        if self.remember(host) {
            self.try_persist(host, &[]);
        }
        Ok(())
    }

    /// Type into a person's terminal, starting or waking them first. A CLI that
    /// only just started isn't at its prompt yet, and a question on screen would
    /// take the message's Enter as its answer: such a message waits.
    pub(crate) fn deliver(&mut self, host: &mut dyn Host, person: &str, text: &str) {
        // Whatever reaches a terminal is text: a control key in it would be a keypress.
        let text = &typeable(text);
        let Some(p) = self.state.as_ref().and_then(|s| person_by_id(&s.company, person)).cloned() else { return };
        // Starting them would fail, and take the rest of this round's effects with it.
        if p.rank == Rank::Founder && host.seat(&p.id).is_none() && self.founder_dir(host).is_none() {
            self.standing.raise(FOUNDER_WAITS, "No project is open, so a message for the Founder was not delivered. Open a project: the Founder starts there with its next job and sees the open work.", None);
            self.changed();
            return;
        }
        if let Err(e) = self.ensure_person(host, &p) {
            host.log(&format!("{} could not be started: {e}", p.name));
        }
        let Some(seat) = host.seat(&p.id) else { return };
        let now = host.now_ms();
        let mut running = seat.running;
        let mut spawned_at = seat.spawned_at;
        if !seat.running && !seat.spawning {
            host.restart(&p.id);
            self.track(host, super::ops::start_key(&p.id), format!("Starting {}", p.name));
            let after = host.seat(&p.id).unwrap_or_default();
            running = after.running;
            spawned_at = after.spawned_at;
        }
        let left = if running { BOOT_MS - (now - spawned_at.unwrap_or(0)) } else { BOOT_MS };
        let ready = left <= 0 && !seat.asking && !seat.survey && seat.at_prompt;
        #[cfg(test)]
        self.said.push((p.id.clone(), text.to_string(), !ready));
        if ready {
            host.type_message(&p.id, text);
        } else {
            let mut last_dismiss = None;
            if seat.survey {
                host.dismiss_survey(&p.id);
                last_dismiss = Some(now);
            }
            self.outbox.push(Pending { person: p.id, text: text.to_string(), start: now + left.max(0), answered: None, last_dismiss });
        }
    }

    /// Type each waiting message whose person is ready for it.
    pub(crate) fn send_waiting(&mut self, host: &mut dyn Host) {
        let now = host.now_ms();
        let mut keep = Vec::new();
        for mut m in std::mem::take(&mut self.outbox) {
            if now < m.start {
                keep.push(m);
                continue;
            }
            let Some(seat) = host.seat(&m.person) else {
                host.log(&format!("A message for {} was not delivered: they have no seat any more.", m.person));
                continue;
            };
            if !seat.running {
                // Still starting: it waits, as long as a question would.
                if seat.spawning && now - m.start <= GIVE_UP_MS {
                    keep.push(m);
                } else {
                    host.log(&format!("A message for {} was not delivered: they did not start.", m.person));
                }
                continue;
            }
            if seat.survey {
                if m.last_dismiss.is_none_or(|t| now - t >= SURVEY_DISMISS_MS) {
                    host.dismiss_survey(&m.person);
                    m.last_dismiss = Some(now);
                }
                if now - m.start <= GIVE_UP_MS {
                    keep.push(m);
                } else {
                    host.log(&format!("A message for {} was not delivered: feedback survey stayed on screen.", m.person));
                }
                continue;
            }
            if seat.asking {
                m.answered = Some(None);
                // Never answer it for them.
                if now - m.start <= GIVE_UP_MS {
                    keep.push(m);
                } else {
                    host.log(&format!("A message for {} was not delivered: a question stayed on their screen.", m.person));
                }
                continue;
            }
            if let Some(at) = m.answered {
                let at = at.unwrap_or(now);
                m.answered = Some(Some(at));
                if now - at < BOOT_MS {
                    keep.push(m);
                    continue;
                }
            }
            // A resume can take half a minute with hooks and MCP servers starting.
            if !seat.at_prompt && now - m.start < PROMPT_WAIT_MS {
                keep.push(m);
                continue;
            }
            host.type_message(&m.person, &m.text);
        }
        self.outbox = keep;
    }

    /// What waits to be typed, oldest first.
    #[cfg(test)]
    pub fn waiting(&self) -> &[Pending] {
        &self.outbox
    }

    pub(crate) fn run(&mut self, host: &mut dyn Host, effects: Vec<Effect>) {
        for e in effects {
            match e {
                Effect::Owner { key, text } => {
                    self.standing.raise(&key, &text, None);
                    self.changed();
                }
                Effect::Deliver { person_id, text } => self.deliver(host, &person_id, &text),
            }
        }
    }

    /// One line of requests.jsonl. One that can't be read is logged, and its
    /// sender, when the line names one, is told: nothing is dropped without a word.
    pub(crate) fn apply_line(&mut self, host: &mut dyn Host, line: &str) {
        let Some(s) = &self.state else { return };
        let req = match requests::parse(line) {
            Ok(r) => r,
            Err(bad) => {
                host.log(&format!("a request was not understood ({}): {line}", bad.why));
                let sender = bad.from.as_deref().and_then(|f| person_by_id(&s.company, f)).map(|p| p.id.clone());
                if let Some(to) = sender {
                    self.deliver(host, &to, &not_understood(&bad));
                }
                return;
            }
        };
        if matches!(req, CompanyRequest::RoomPost { .. }) {
            self.apply_room_post(host, &req);
            return;
        }
        if matches!(req, CompanyRequest::HireStaff { .. }) {
            self.apply_hire_staff(host, &req);
            return;
        }
        if matches!(req, CompanyRequest::TaskCreate { .. }) {
            self.apply_task_create(host, &req);
            return;
        }
        if matches!(req, CompanyRequest::TaskTransition { .. }) {
            self.apply_task_transition(host, &req);
            return;
        }
        if matches!(
            req,
            CompanyRequest::TeamPost { .. } | CompanyRequest::StageSubmit { .. } | CompanyRequest::StageVerdict { .. }
        ) {
            self.apply_mission_request(host, &req);
            return;
        }
        let r = super::super::reduce::apply_request(s, &req);
        // What is handed to someone other than its sender flies to them (engine.ts).
        let (ts, from) = match &req {
            CompanyRequest::Message { ts, from, .. }
            | CompanyRequest::Plan { ts, from, .. }
            | CompanyRequest::JobDone { ts, from, .. }
            | CompanyRequest::TeamPost { ts, from, .. }
            | CompanyRequest::StageSubmit { ts, from, .. }
            | CompanyRequest::StageVerdict { ts, from, .. }
            | CompanyRequest::RoomPost { ts, from, .. }
            | CompanyRequest::HireStaff { ts, from, .. }
            | CompanyRequest::TaskCreate { ts, from, .. }
            | CompanyRequest::TaskTransition { ts, from, .. } => (*ts, from.clone()),
        };
        let now = host.now_ms();
        for e in &r.effects {
            if let Effect::Deliver { person_id, .. } = e {
                self.air.sent(ts, &from, person_id, now);
            }
        }
        if &r.state != s {
            // Only the Jobs it changed: an idle Job's file is left as it is.
            let jobs: Vec<_> = r.state.jobs.iter().filter(|j| !s.jobs.contains(j)).cloned().collect();
            self.state = Some(r.state);
            self.try_persist(host, &jobs);
        }
        // Mirror CEO job_finish summaries into chat rooms. Internal `fleet_send` (CompanyRequest::Message)
        // stays strictly terminal-to-terminal and never leaks into #team-hq or project chat rooms.
        if let Some(company) = self.state.as_ref().map(|st| st.company.clone())
            && let Some(sender) = person_by_id(&company, &from).cloned()
            && let CompanyRequest::JobDone { job, summary, .. } = &req
        {
            let display = if sender.rank == Rank::Founder { "CEO" } else { sender.name.as_str() };
            let mroom = Self::room_for_mission(job);
            self.mirror_to_room(&mroom, None, ts, &sender.id, display, &sender.role, "ceo", summary, None, None);
            self.mirror_to_room(
                super::super::chat::HQ_ROOM,
                None,
                ts,
                &sender.id,
                display,
                &sender.role,
                "ceo",
                &format!("[{job}] {summary}"),
                None,
                None,
            );
        }
        self.run(host, r.effects);
    }

    /// End a person's turn, if they are in one. Quiet means they are at a prompt,
    /// where an Esc would only clear what the owner typed; so does output that is
    /// just the echo of that typing. On a question, Esc is its no.
    pub(crate) fn interrupt(&mut self, host: &mut dyn Host, person: &str) {
        let Some(seat) = host.seat(person) else { return };
        if !seat.running || seat.asking {
            return;
        }
        let fresh = host.now_ms() - seat.last_output_at <= WORKING_MS;
        if fresh && seat.last_output_at > seat.last_input_at + ECHO_MS {
            host.interrupt(person);
        }
    }

    /// The owner types to someone. Their word goes straight through. For the
    /// desk's message box, which the Company page does not have yet.
    #[allow(dead_code)]
    pub fn message_person(&mut self, host: &mut dyn Host, id: &str, text: &str) {
        let words = typeable(text);
        let words = words.trim();
        if self.state.is_some() && !words.is_empty() {
            self.deliver(host, id, &format!("[From the owner] {words}"));
        }
    }

    /// Start someone who has no running seat, on the conversation and branch they had.
    pub fn wake_person(&mut self, host: &mut dyn Host, id: &str) -> Result<(), String> {
        let Some(p) = self.state.as_ref().and_then(|s| person_by_id(&s.company, id)).cloned() else { return Ok(()) };
        self.ensure_person(host, &p)?;
        if host.seat(id).is_some_and(|s| !s.running && !s.spawning) {
            host.restart(id);
            self.track(host, super::ops::start_key(id), format!("Starting {}", p.name));
        }
        Ok(())
    }

    /// A seat restarts on the files it was given: write these people's again, off
    /// the UI thread. `report`: what could not be written goes to the Founder.
    pub(crate) fn refresh_files(&mut self, host: &mut dyn Host, people: &[Person], report: bool) {
        let Some(s) = &self.state else { return };
        if people.is_empty() {
            return;
        }
        let op = Op::Files { root: self.root.clone(), people: people.to_vec(), roles: s.roles.clone(), company: s.company.clone(), report };
        let key = format!("files-{}", people.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(","));
        self.begin(host, op, key, "Writing the people's files".into());
    }
    /// Applies TeamPost, StageSubmit, or StageVerdict to a Mission pipeline and
    /// automatically wakes the QA reviewer, downstream specialists, or CEO.
    fn apply_mission_request(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        use super::super::mission::{SubmitOutcome, VerdictOutcome, apply_post, apply_submit, apply_verdict, persist_everywhere};
        let Some((company, max_returns)) = self.state.as_ref().map(|s| (s.company.clone(), s.company.limits.max_returns)) else {
            return;
        };
        let mut effects: Vec<Effect> = Vec::new();
        let mut mission_room: Option<String> = None;
        match req {
            CompanyRequest::TeamPost { ts, from, job, stage, text, artifact } => {
                let Some(sender) = person_by_id(&company, from).cloned() else { return };
                let Some(m) = self.missions.get_mut(job) else { return };
                apply_post(m, &sender, stage.clone(), text.clone(), artifact.clone(), *ts);
                persist_everywhere(&self.root, &company, m);
                let mroom = Self::room_for_mission(job);
                self.mirror_to_room(&mroom, sender.floor.as_deref(), *ts, &sender.id, &sender.name, &sender.role, if sender.rank == Rank::Founder { "ceo" } else { "specialist" }, text, artifact.clone(), None);
                self.changed();
            }
            CompanyRequest::StageSubmit { ts, from, job, stage, handoff, artifact } => {
                let Some(sender) = person_by_id(&company, from).cloned() else { return };
                let Some(m) = self.missions.get_mut(job) else { return };
                let outcome = apply_submit(m, &sender, stage, handoff.clone(), artifact.clone(), *ts);
                persist_everywhere(&self.root, &company, m);
                let mroom = Self::room_for_mission(job);
                mission_room = Some(mroom.clone());
                self.clear_active_room(&sender.id);
                let pin = artifact.as_ref().map(|a| (super::super::chat::KeyPointKind::Artifact, format!("Stage #{stage}: {a}")));
                self.mirror_to_room(&mroom, sender.floor.as_deref(), *ts, &sender.id, &sender.name, &sender.role, "handoff", &format!("[#{stage}] {handoff}"), artifact.clone(), pin);
                self.changed();
                match outcome {
                    SubmitOutcome::UnknownStage => {
                        effects.push(Effect::Deliver { person_id: sender.id.clone(), text: format!("Unknown stage {stage} in mission {job}. Check mission_status.") });
                    }
                    SubmitOutcome::NeedsReview { reviewer_id, stage_id, stage_title, submitter_name, handoff, artifact } => {
                        let art = artifact.as_deref().map(|a| format!(" Artifact: {a}.")).unwrap_or_default();
                        effects.push(Effect::Deliver {
                            person_id: reviewer_id,
                            text: format!(
                                "[Mission {job} · Review Needed] {submitter_name} submitted stage \"{stage_title}\" ({stage_id}).{art} Handoff: {handoff} Inspect the work and call stage_verdict."
                            ),
                        });
                    }
                    SubmitOutcome::Advanced { unblocked, all_done } => {
                        for w in unblocked {
                            let text = format_stage_wake(job, &w);
                            effects.push(Effect::Deliver { person_id: w.person_id, text });
                        }
                        if all_done {
                            effects.push(Effect::Deliver {
                                person_id: FOUNDER_ID.into(),
                                text: format!("[Mission {job}] Every stage is done. Check mission_status and call job_finish with a summary for the owner."),
                            });
                        }
                    }
                }
            }
            CompanyRequest::StageVerdict { ts, from, job, stage, pass, notes } => {
                let Some(sender) = person_by_id(&company, from).cloned() else { return };
                let Some(m) = self.missions.get_mut(job) else { return };
                let outcome = apply_verdict(m, &sender, stage, *pass, notes.clone(), max_returns, *ts);
                persist_everywhere(&self.root, &company, m);
                let mroom = Self::room_for_mission(job);
                mission_room = Some(mroom.clone());
                self.clear_active_room(&sender.id);
                let label = if *pass { "PASS" } else { "CHANGES REQUESTED" };
                self.mirror_to_room(&mroom, sender.floor.as_deref(), *ts, &sender.id, &sender.name, &sender.role, "verdict", &format!("[#{stage} {label}] {notes}"), None, None);
                self.changed();
                match outcome {
                    VerdictOutcome::UnknownStage => {
                        effects.push(Effect::Deliver { person_id: sender.id.clone(), text: format!("Unknown stage {stage} in mission {job}. Check mission_status.") });
                    }
                    VerdictOutcome::Passed { unblocked, all_done } => {
                        for w in unblocked {
                            let text = format_stage_wake(job, &w);
                            effects.push(Effect::Deliver { person_id: w.person_id, text });
                        }
                        if all_done {
                            effects.push(Effect::Deliver {
                                person_id: FOUNDER_ID.into(),
                                text: format!("[Mission {job}] Final QA passed and all stages are complete. Check mission_status and call job_finish for the owner."),
                            });
                        }
                    }
                    VerdictOutcome::Returned { owner_id, stage_id, stage_title, returns, notes } => {
                        if let Some(pid) = owner_id {
                            effects.push(Effect::Deliver {
                                person_id: pid,
                                text: format!(
                                    "[Mission {job} · QA Returned #{returns}] Stage \"{stage_title}\" ({stage_id}) needs fixes: {notes}. Fix and call stage_submit again."
                                ),
                            });
                        }
                    }
                    VerdictOutcome::Escalated { stage_id, stage_title, returns, notes } => {
                        effects.push(Effect::Owner {
                            key: format!("stage-blocked-{job}-{stage_id}"),
                            text: format!("Mission {job}: stage \"{stage_title}\" was returned {returns} times and is blocked ({notes})."),
                        });
                        effects.push(Effect::Deliver {
                            person_id: FOUNDER_ID.into(),
                            text: format!("[Mission {job} · Escalated] Stage \"{stage_title}\" ({stage_id}) failed review {returns} times: {notes}. Coordinate with the owner."),
                        });
                    }
                }
            }
            _ => {}
        }
        if let Some(mroom) = mission_room {
            let now_i64 = host.now_ms();
            for e in &effects {
                if let Effect::Deliver { person_id, .. } = e {
                    self.set_active_room(person_id.clone(), mroom.clone(), now_i64);
                }
            }
        }
        self.run(host, effects);
    }
}

pub(crate) fn format_stage_wake(job_id: &str, w: &super::super::mission::WakeStage) -> String {
    let inputs = if w.input_artifacts.is_empty() { String::new() } else { format!(" Read inputs: {}.", w.input_artifacts.join(", ")) };
    let out = w.output_artifact.as_deref().map(|a| format!(" Write deliverable to: {a}.")).unwrap_or_default();
    let handoff = w.upstream_handoff.as_deref().map(|h| format!(" Upstream handoff: {h}")).unwrap_or_default();
    format!("[Mission {job_id} · Stage {}] You are up for \"{}\".{inputs}{out}{handoff} Call stage_submit when done.", w.stage_id, w.title)
}

/// The Founder's id, for the owner actions that always start with it.
pub(crate) const FOUNDER: &str = FOUNDER_ID;
