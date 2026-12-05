//! The Company's slow work, off the UI thread: Node's version, git's exclude
//! file, Claude's folder question, a hire's worktree. Each piece runs on a
//! thread of its own and leaves its result in one queue for the app; the next
//! tick takes it in through `Host::done`. A seat whose folder is ready starts
//! then, on the UI thread, as a terminal must.

use super::host::{Done, Loaded, Op};
use crate::fleet::Fleet;
use gpui_kit::App;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// git's exclude file is one per repo, and floors share repos: one at a time.
static EXCLUDING: Mutex<()> = Mutex::new(());

/// One board change at a time, so two changes to one board never cross.
static BOARDS: Mutex<()> = Mutex::new(());

/// Per-project background queues so multiple isolated Project Teams never mix Done/Ready events.
static BACKS: OnceLock<Mutex<HashMap<PathBuf, Back>>> = OnceLock::new();

/// A seat to make ready before it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prepare {
    pub company_root: PathBuf,
    pub seat: String,
    pub person: String,
    pub name: String,
    /// The folder its CLI will run in, or the project its worktree comes from.
    pub dir: String,
    pub claude: bool,
    /// Make it a worktree of its own first.
    pub worktree: bool,
}

/// A seat ready to start.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ready {
    pub seat: String,
    pub person: String,
    pub trust: Result<(), String>,
    /// Its new worktree and branch, or why it works in the project folder.
    pub worktree: Option<Result<(String, String), String>>,
}

#[derive(Default)]
pub(crate) struct Back {
    pub done: Vec<Done>,
    pub ready: Vec<Ready>,
}

fn backs() -> std::sync::MutexGuard<'static, HashMap<PathBuf, Back>> {
    BACKS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|p| p.into_inner())
}

/// Run one piece of slow work, blocking. Off the UI thread only.
pub(crate) fn run_op(op: Op) -> Done {
    match op {
        Op::NodeCheck => Done::Node(super::server::node_check()),
        Op::Exclude { dir } => {
            let _one = EXCLUDING.lock().unwrap_or_else(|p| p.into_inner());
            let result = crate::gitexclude::keep_out(&dir);
            Done::Excluded { dir, result }
        }
        Op::Load { root } => Done::Loaded(load(&root)),
        Op::Files { root, people, roles, company, report } => {
            let failed = match super::server::mcp_server() {
                Some(mcp) => super::launch::refresh_files(&root, &people, &roles, &company, &mcp),
                None => people.iter().map(|p| format!("{}'s files were not written: the app's MCP server is missing.", p.name)).collect(),
            };
            Done::Files { failed, report }
        }
        Op::SaveRoles { root, roles } => Done::RolesSaved(super::roles::save(&root, &roles)),
        Op::ChangeBoard { floor, dir, change } => {
            let _one = BOARDS.lock().unwrap_or_else(|p| p.into_inner());
            let result = super::engine::change_board_with(
                &mut || crate::board::read(&dir).map_err(|e| match e {
                    crate::board::ReadError::Corrupt(why) | crate::board::ReadError::Unreadable(why) => why,
                }),
                &mut |b, seen| super::fleet_host::write_board_file(&dir, b, seen),
                &change,
            );
            Done::BoardChanged { floor, change, result }
        }
        Op::ReadBoards { floors } => {
            let read = floors
                .into_iter()
                .map(|(id, dir)| {
                    let board = crate::board::read(&dir).map(|b| b.map(|(b, _)| b)).map_err(|e| format!("{e:?}"));
                    (id, board)
                })
                .collect();
            Done::BoardsRead(read)
        }
    }
}

/// Seed the roles, then read the roles, the company and its Jobs.
fn load(root: &std::path::Path) -> Result<Loaded, String> {
    super::roles::seed(root).map_err(|e| format!("the roles could not be written: {e}"))?;
    let roles = super::roles::load(root).map_err(|e| format!("the roles could not be read: {e}"))?;
    let company = super::store::load_company(root).map_err(|e| format!("{e:#}"))?;
    let (jobs, unreadable) = super::store::load_jobs(root).map_err(|e| format!("{e:#}"))?;
    Ok(Loaded { company, jobs, unreadable, roles })
}

/// Make the worktree first, settle Claude's folder trust on the resolved run folder,
/// and write the person's per-CLI launch files into that exact run folder. Blocking.
pub(crate) fn prepare(p: &Prepare) -> Ready {
    let worktree = p.worktree.then(|| {
        let root = agent_core::git::repo_root(std::path::Path::new(&p.dir)).ok_or_else(|| "the project is not a git repo".to_string())?;
        let branch = crate::worktree::branch_name(&p.name, &p.seat);
        crate::worktree::add(&root, &branch).map(|path| (path, branch))
    });
    let run_dir = match &worktree {
        Some(Ok((path, _))) => path.as_str(),
        _ => p.dir.as_str(),
    };
    let trust = if p.claude { super::trust::trust_folder(run_dir) } else { Ok(()) };
    // The company read and the person's files written for the ACTUAL run_dir (including new worktree).
    super::seat::prepare(&p.seat, &p.person, &p.company_root, run_dir);
    Ready { seat: p.seat.clone(), person: p.person.clone(), trust, worktree }
}

/// Run slow work on a thread of its own; its result waits for the next tick.
pub(crate) fn begin(root: &Path, op: Op) {
    let key = root.to_path_buf();
    std::thread::spawn(move || {
        let done = run_op(op);
        backs().entry(key).or_default().done.push(done);
    });
}

/// Make a seat's folder ready on a thread of its own; the next tick starts it.
pub(crate) fn make_ready(root: &Path, p: Prepare) {
    let key = root.to_path_buf();
    std::thread::spawn(move || {
        let ready = prepare(&p);
        backs().entry(key).or_default().ready.push(ready);
    });
}

/// Start a seat whose folder is ready, then hand over everything finished for this project root.
pub(crate) fn take(root: &Path, fleet: &mut Fleet, cx: &mut App) -> Vec<Done> {
    let (next, mut done) = {
        let mut map = backs();
        let entry = map.entry(root.to_path_buf()).or_default();
        (one_ready(&mut entry.ready), std::mem::take(&mut entry.done))
    };
    let started: Vec<Done> = next.into_iter().map(|r| start_ready(fleet, cx, r)).collect();
    done.extend(started);
    done
}

/// The first seat waiting to start, leaving the rest in order.
fn one_ready(queue: &mut Vec<Ready>) -> Option<Ready> {
    (!queue.is_empty()).then(|| queue.remove(0))
}

/// Start a seat whose folder is ready, on the UI thread.
fn start_ready(fleet: &mut Fleet, cx: &mut App, r: Ready) -> Done {
    let Some(index) = fleet.seats.iter().position(|s| s.spec.id == r.seat) else {
        return Done::Started { person: r.person, trust: r.trust, start: Err("its seat was closed before it started".into()) };
    };
    match r.worktree {
        Some(Ok((path, branch))) => {
            let spec = &mut fleet.seats[index].spec;
            spec.worktree = Some(path);
            spec.branch = Some(branch);
        }
        // It works in the project folder, as a launch outside a repo does.
        Some(Err(why)) => eprintln!("[bytehive] {} has no worktree and works in the project folder: {why}", fleet.seats[index].spec.name),
        None => {}
    }
    let start = fleet.start(index, cx).map_err(|e| e.to_string());
    Done::Started { person: r.person, trust: r.trust, start }
}

#[cfg(test)]
#[path = "drive_tests.rs"]
mod tests;
