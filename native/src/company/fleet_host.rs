//! The engine's Host over the native app: people are fleet seats with
//! `spec.person` set, boards are `.bytehive/board.json`, person files come from
//! launch.rs. Slow work (a seat's folder, git, Node) runs off the UI thread
//! through drive.rs. Typing a message takes several frames, so it is handed
//! back in `Outbound` for the Inbox's typer.

use super::drive::{self, Prepare};
use super::host::{BoardStamp, BoardWrite, Done, Host, Op, Project, Restore, SeatView};
use super::types::{Company, FOUNDER_ID, Person, Rank, RoleDef};
use crate::board::{self, Board};
use crate::fleet::{Fleet, Seat, now_ms};
use gpui_kit::App;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use supervise::ask::parse_ask;

/// What the Inbox does once the engine's tick is over.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outbound {
    /// (seat id, text): type it through the Inbox's typer.
    pub typed: Vec<(String, String)>,
    /// Always empty now: drive.rs makes a hire's worktree off the UI thread and
    /// starts the seat itself. Kept until the Inbox stops reading it.
    pub isolate: Vec<(String, String)>,
}

pub struct FleetHost<'a> {
    /// Isolated company root this engine owns (so two projects' CEOs/staff never collide).
    pub company_root: std::path::PathBuf,
    pub fleet: &'a mut Fleet,
    pub cx: &'a mut App,
    /// Only this project's floor (1 project = 1 isolated team).
    pub projects: Vec<Project>,
    pub active: Option<Project>,
    /// Fresh tokens by person id, read off the UI thread (fresh_tokens). A
    /// person missing here has not been read yet.
    pub fresh: &'a HashMap<String, Option<u64>>,
    /// Cached per-person `MessageActivity` snapshots accumulated during active turns.
    pub activities: &'a HashMap<String, super::activity::MessageActivity>,
    /// Per-person turn start timestamps (ms) recorded on prompt delivery / working transition.
    pub turn_started: &'a HashMap<String, u64>,
    pub out: Outbound,
}

pub use super::prompt_ready::{at_prompt, is_feedback_survey, survey_skip_key};
#[cfg(test)]
pub use super::prompt_ready::composer_drawn;

/// What each seat's screen said, by seat id, and when its terminal last printed.
/// Tuple: `(seat_id, printed_ms, asking, at_prompt, survey)`.
static SCREENS: Mutex<Vec<(String, u64, bool, bool, bool)>> = Mutex::new(Vec::new());

/// Whether a seat asks something, is at its prompt, or shows a dismissible feedback survey.
/// The screen is read only when the terminal printed since the last look.
fn screen_facts(seat: &str, printed: u64, read: impl FnOnce() -> (String, String)) -> (bool, bool, bool) {
    let mut seen = SCREENS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(&(_, at, asking, ready, survey)) = seen.iter().find(|(id, ..)| id == seat) {
        if at == printed {
            return (asking, ready, survey);
        }
    }
    let (screen, cli) = read();
    let survey = is_feedback_survey(&screen);
    let asking = !survey && parse_ask(&screen).is_some();
    let ready = !survey && at_prompt(&cli, &screen);
    let facts = (asking, ready, survey);
    seen.retain(|(id, ..)| id != seat);
    seen.push((seat.to_string(), printed, facts.0, facts.1, facts.2));
    facts
}

/// What a person has used in fresh tokens: input, output and cache writes, not
/// cache reads (agentcost.ts `fresh`). Blocking: run it off the UI thread.
pub fn fresh_tokens(cli: &str, dir: &str, session: Option<&str>, since_ms: u64) -> Option<u64> {
    match cli {
        "claude" => {
            let rows = agent_core::usage::claude_session_usage(dir, session?);
            let fresh: u64 = rows.iter().map(|r| r.input_tokens + r.output_tokens + r.cache_creation).sum();
            (fresh > 0).then_some(fresh)
        }
        "codex" => agent_core::usage::codex_usage(dir, since_ms.saturating_sub(5000)).and_then(|r| r.tokens),
        "opencode" => agent_core::usage::opencode_usage(dir, since_ms.saturating_sub(5000)).and_then(|r| r.tokens),
        _ => None,
    }
}

/// Whether a process runs. One that can't be asked counts as alive, as
/// processAlive's catch did: staying out costs less than starting everyone twice.
/// Only a pid Windows calls invalid is dead; NO_PID never reaches here (not a u32).
pub fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a handle opened here is closed here, and nothing else is touched.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        let mut code = 0u32;
        let asked = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        !asked || code == STILL_ACTIVE as u32
    }
}

/// Write a board unless an agent wrote it since `seen` (changeBoard's Conflict).
pub fn write_board_file(dir: &str, board: &Board, seen: BoardStamp) -> Result<(), BoardWrite> {
    if seen.is_some() && board::mtime(dir) != seen {
        return Err(BoardWrite::Conflict);
    }
    board::save(dir, board).map_err(BoardWrite::Failed)?;
    board::write_mirror(dir, board);
    Ok(())
}

impl FleetHost<'_> {
    /// Make a seat's folder ready off the UI thread; it starts on a later tick.
    fn prepare(&mut self, p: Prepare) {
        drive::make_ready(&self.company_root, p);
    }

    fn owns_seat(&self, s: &Seat, person: &str) -> bool {
        if s.spec.person.as_deref() != Some(person) {
            return false;
        }
        let mine = self.company_root.to_string_lossy();
        match s.spec.company_root.as_deref() {
            Some(r) => crate::presets::same_folder(r, &mine),
            None => false,
        }
    }

    fn seat_of(&self, person: &str) -> Option<&Seat> {
        self.fleet.seats.iter().rev().find(|s| self.owns_seat(s, person))
    }

    fn index_of(&self, person: &str) -> Option<usize> {
        self.fleet.seats.iter().rposition(|s| self.owns_seat(s, person))
    }
}

impl Host for FleetHost<'_> {
    fn now_ms(&self) -> i64 {
        now_ms() as i64
    }

    fn pid(&self) -> u32 {
        std::process::id()
    }

    fn process_alive(&self, pid: u64) -> bool {
        u32::try_from(pid).is_ok_and(pid_alive)
    }

    fn projects(&self) -> Vec<Project> {
        self.projects.clone()
    }

    fn active_project(&self) -> Option<Project> {
        self.active.clone()
    }

    fn seat(&self, person: &str) -> Option<SeatView> {
        let s = self.seat_of(person)?;
        let mut v = SeatView {
            spawning: s.preparing,
            spawned_at: Some(s.spec.started_ms as i64),
            session: s.spec.session_id.clone(),
            worktree: s.spec.worktree.clone(),
            branch: s.spec.branch.clone(),
            run_dir: Some(s.spec.run_dir().to_string()),
            fresh_tokens: self.fresh.get(person).copied(),
            ..SeatView::default()
        };
        if let Some(t) = s.terminal.as_ref().map(|t| t.read(self.cx)) {
            v.running = t.exit_code().is_none();
            v.last_output_at = t.last_output_ms() as i64;
            v.last_input_at = t.last_input_ms() as i64;
            (v.asking, v.at_prompt, v.survey) = screen_facts(&s.spec.id, t.last_output_ms(), || (t.screen_text(), s.spec.cli.clone()));
            if let Some(code) = t.exit_code().filter(|c| *c != 0) {
                v.error = Some(format!("its CLI ended with code {code}"));
            }
        }
        Some(v)
    }

    fn seat_names(&self) -> Vec<String> {
        self.fleet.seats.iter().map(|s| s.spec.name.clone()).collect()
    }

    fn seat_activity(&self, person: &str) -> Option<super::activity::MessageActivity> {
        if let Some(cached) = self.activities.get(person) {
            return Some(cached.clone());
        }
        let s = self.seat_of(person)?;
        let t = s.terminal.as_ref()?.read(self.cx);
        let since = self.turn_started.get(person).copied().filter(|&ms| ms > 0).unwrap_or_else(|| t.last_input_ms());
        let elapsed = if since > 0 { now_ms().saturating_sub(since) / 1000 } else { 0 };
        super::activity::parse_live_activity(&t.screen_text(), &s.spec.cli, elapsed).to_persisted()
    }


    /// Nothing to do here: a seat writes its person's files itself at every
    /// start (seat::for_seat), and a load or a rewire writes them off the UI
    /// thread (Op::Files).
    fn write_person_files(&mut self, _root: &Path, _person: &Person, _role: &RoleDef, _company: &Company) -> Vec<String> {
        Vec::new()
    }

    fn spawn_person(&mut self, root: &Path, person: &Person, role: &RoleDef, dir: &str, restore: &Restore) -> Result<(), String> {
        let preset = crate::presets::preset(&person.cli).ok_or_else(|| format!("unknown CLI {}", person.cli))?;
        let args = preset.skip_args.iter().map(|a| a.to_string()).collect();
        let index = self.fleet.reserve(preset.program, args, dir, Some(role.title.clone()), None);
        let spec = &mut self.fleet.seats[index].spec;
        spec.name = person.name.clone();
        spec.person = Some(person.id.clone());
        spec.company_root = Some(root.to_string_lossy().into_owned());
        spec.session_id = restore.session.clone();
        spec.worktree = restore.worktree.clone();
        spec.branch = restore.branch.clone();
        let run_dir = spec.run_dir().to_string();
        let seat = spec.id.clone();
        self.fleet.save();
        // Hired staff work in a worktree of their own; the Founder in the project.
        let worktree = person.rank != Rank::Founder && restore.worktree.is_none();
        self.prepare(Prepare { company_root: root.to_path_buf(), seat, person: person.id.clone(), name: person.name.clone(), dir: run_dir, claude: person.cli.eq_ignore_ascii_case("claude"), worktree });
        Ok(())
    }

    fn restart(&mut self, person: &str) {
        let Some(i) = self.index_of(person) else { return };
        let seat = &mut self.fleet.seats[i];
        seat.preparing = true;
        let worktree = needs_worktree(person, seat.spec.worktree.as_deref(), |w| Path::new(w).is_dir());
        if worktree {
            // Merged away or given back at Mark done: never the project folder, a fresh one from the base.
            seat.spec.worktree = None;
            seat.spec.branch = None;
            seat.spec.merged_into = None;
        }
        let p = Prepare {
            company_root: self.company_root.clone(),
            seat: seat.spec.id.clone(),
            person: person.to_string(),
            name: seat.spec.name.clone(),
            dir: seat.spec.run_dir().to_string(),
            claude: seat.spec.cli.eq_ignore_ascii_case("claude"),
            worktree,
        };
        self.prepare(p);
    }

    fn type_message(&mut self, person: &str, text: &str) {
        if let Some(s) = self.seat_of(person) {
            self.out.typed.push((s.spec.id.clone(), text.to_string()));
        }
    }

    fn interrupt(&mut self, person: &str) {
        if let Some(t) = self.seat_of(person).and_then(|s| s.terminal.clone()) {
            t.read(self.cx).write_raw(vec![0x1b]);
        }
    }

    fn dismiss_survey(&mut self, person: &str) {
        if let Some(t) = self.seat_of(person).and_then(|s| s.terminal.clone()) {
            let screen = t.read(self.cx).screen_text();
            if let Some(key) = survey_skip_key(&screen) {
                t.read(self.cx).write_raw(key.to_vec());
            }
        }
    }

    fn folder_exists(&self, dir: &str) -> bool {
        Path::new(dir).is_dir()
    }

    fn session_exists(&self, dir: &str, session: &str) -> bool {
        agent_core::claude::session_exists(dir, session)
    }



    fn begin(&mut self, op: Op) {
        drive::begin(&self.company_root, op);
    }

    fn done(&mut self) -> Vec<Done> {
        drive::take(&self.company_root, self.fleet, self.cx)
    }

    fn log(&mut self, line: &str) {
        eprintln!("[bytehive] {line}");
    }

}

/// Staff work in a worktree of their own: one that was merged away, given back
/// or deleted is made again before they start. The Founder works in the project.
pub(crate) fn needs_worktree(person: &str, worktree: Option<&str>, exists: impl Fn(&str) -> bool) -> bool {
    person != FOUNDER_ID && worktree.is_none_or(|w| !exists(w))
}

#[cfg(test)]
#[path = "fleet_host_tests.rs"]
mod tests;
