//! The office as plain data (model.ts officeModel): the rail, the jobs and the
//! floors read this and nothing else, so what they show cannot drift from the
//! company, and all of it can be tested. No 3D: no seats, papers or flights.

use crate::company::alerts::Alert;
use crate::company::needs::{NeedKind, NeedRow, Names, needs_you};
use crate::company::types::{Company, Job, JobStatus, Person, Rank, RoleDef};
use std::collections::BTreeMap;
use supervise::task_state::{TaskState, TaskStatus};

use crate::company::engine::air::{BoardCounts, Flight};

use super::looks::look_of;
use super::words::{RESUME_DETAIL, clip, going, resume_title, status_line};

/// Papers past three would only stack higher (model.ts MAX_PAPERS).
const MAX_PAPERS: usize = 3;

/// The one place a person's state comes from. Stopped covers no seat and a
/// merged agent: the chair is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OfficeState {
    Needs,
    Working,
    Review,
    Idle,
    Stopped,
}

pub(super) fn office_state(status: Option<&TaskStatus>) -> OfficeState {
    match status.map(|s| s.state) {
        Some(TaskState::Needs) => OfficeState::Needs,
        Some(TaskState::Working) => OfficeState::Working,
        Some(TaskState::Review) => OfficeState::Review,
        Some(TaskState::Idle) => OfficeState::Idle,
        _ => OfficeState::Stopped,
    }
}

/// A person's seat in the fleet, as the app sees it now.
#[derive(Clone, Debug)]
pub(super) struct Pane {
    pub person_id: String,
    pub status: TaskStatus,
    /// What their seat is on, its task's title.
    pub doing: Option<String>,
    /// Their branch holds nothing a merge would bring in: no commit ahead of the
    /// base and nothing uncommitted (a Lead who only hands out cards, a QA who reports).
    pub nothing_to_merge: bool,
    /// Their terminal put something out in the last moments: steam and bytes over the desk.
    pub printing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct OfficePerson {
    pub id: String,
    pub name: String,
    pub rank: Rank,
    pub title: String,
    pub state: OfficeState,
    pub doing: Option<String>,
    pub floor_id: Option<String>,
    /// Their seat is in the fleet: their desk can be opened.
    pub seated: bool,
    /// For the 3D office: the CLI they run, their look, their seat on the floor, a terminal printing.
    pub cli: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub shirt: String,
    pub hair: String,
    pub prop: String,
    pub seat: usize,
    pub printing: bool,
    /// Room id where this person's current active turn was triggered (only `Some` while Working).
    pub active_room: Option<String>,
}

impl OfficePerson {
    /// True strictly when this person is actively Working in `room_id`.
    pub(super) fn is_working_in_room(&self, room_id: &str) -> bool {
        self.state == OfficeState::Working && self.active_room.as_deref() == Some(room_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct OfficeFloor {
    pub id: String,
    pub name: String,
    pub dir: String,
    /// Its project is open in the app.
    pub open: bool,
    /// Open, with someone at a seat.
    pub lit: bool,
    pub people: Vec<OfficePerson>,
    /// People here someone is waiting on.
    pub needs: usize,
    /// For the 3D office: the Lead, the papers to review on their desk, the board's counts.
    pub lead: Option<String>,
    pub papers: usize,
    pub board: Option<(u32, u32, u32)>,
}

/// `cards` is how far along it is, from the boards: None until its cards are on one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct OfficeJob {
    pub id: String,
    pub title: String,
    pub status: JobStatus,
    pub label: &'static str,
    pub tokens_used: u64,
    pub token_cap: u64,
    pub cards: Option<(u32, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Counts {
    pub people: u64,
    pub working: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct OfficeModel {
    pub founder: Option<OfficePerson>,
    pub floors: Vec<OfficeFloor>,
    pub needs: Vec<NeedRow>,
    pub jobs: Vec<OfficeJob>,
    pub counts: Counts,
    /// Messages in the air, for the paper plane.
    pub flights: Vec<Flight>,
}

impl OfficeModel {
    pub(super) fn everyone(&self) -> impl Iterator<Item = &OfficePerson> {
        self.founder.iter().chain(self.floors.iter().flat_map(|f| f.people.iter()))
    }

    pub(super) fn person(&self, id: &str) -> Option<&OfficePerson> {
        self.everyone().find(|p| p.id == id)
    }

    /// A person's role, and their floor when they have one: "Developer, gcare".
    pub(super) fn role_of(&self, p: &OfficePerson) -> String {
        match p.floor_id.as_ref().and_then(|id| self.floors.iter().find(|f| &f.id == id)) {
            Some(f) => format!("{}, {}", p.title, f.name),
            None => p.title.clone(),
        }
    }
}

/// "data-analyst" as "Data Analyst", for a role no file names.
fn title_case(id: &str) -> String {
    id.split('-').filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

/// The Job a person is on. The Founder is on the one they plan, else the newest running;
/// anyone else on a running Job that counts them in.
fn job_for<'a>(jobs: &'a [Job], p: &Person) -> Option<&'a Job> {
    if p.rank == Rank::Founder {
        let planning = jobs.iter().find(|j| j.status == JobStatus::Planning);
        return planning.or_else(|| jobs.iter().rev().find(|j| j.status == JobStatus::Running));
    }
    jobs.iter().rev().find(|j| j.status == JobStatus::Running && j.people.contains(&p.id))
}

fn to_person(p: &Person, role: Option<&RoleDef>, pane: Option<&Pane>, jobs: &[Job], seat: usize) -> OfficePerson {
    let (shirt, hair, prop) = look_of(p, role);
    let title = role.map_or_else(|| title_case(&p.role), |r| r.title.clone());
    // A seat is named after its role, which the line already says: name the Job instead.
    let on_seat = pane.and_then(|x| x.doing.clone()).filter(|d| *d != title);
    let (eff_model, eff_effort) = crate::company::models::CliModelCatalog::effective(
        p.model.as_deref(),
        p.effort.as_deref(),
        role.and_then(|r| r.model.as_deref()),
        role.and_then(|r| r.effort.as_deref()),
    );
    OfficePerson {
        id: p.id.clone(),
        name: p.name.clone(),
        rank: p.rank.clone(),
        state: office_state(pane.map(|x| &x.status)),
        doing: job_for(jobs, p).map(|j| clip(&j.title)).or(on_seat),
        title,
        floor_id: p.floor.clone(),
        seated: pane.is_some(),
        cli: p.cli.clone(),
        model: eff_model,
        effort: eff_effort,
        shirt,
        hair,
        prop,
        seat,
        printing: pane.is_some_and(|x| x.printing),
        active_room: None,
    }
}

/// What a person is asking shows in Needs you: they run with skip permissions, so it is rare, and worth a line.
fn ask_row(p: &OfficePerson, status: &TaskStatus) -> NeedRow {
    NeedRow {
        key: format!("ask-{}", p.id),
        kind: NeedKind::Alert,
        job_id: None,
        person_id: Some(p.id.clone()),
        title: status_line(&p.name, status),
        detail: String::new(),
        standing: false,
        plan: None,
    }
}

/// `open_dirs`: the projects open in the app; a floor with nobody on it shows only while open.
pub(super) fn office_model(
    company: &Company,
    jobs: &[Job],
    alerts: &[Alert],
    panes: &[Pane],
    roles: &[RoleDef],
    job_cards: &BTreeMap<String, (u32, u32)>,
    open_dirs: &[String],
) -> OfficeModel {
    let role_of = |id: &str| roles.iter().find(|r| r.id == id);
    let pane_of = |id: &str| panes.iter().find(|p| p.person_id == id);
    let open = |dir: &str| open_dirs.iter().any(|d| crate::presets::same_folder(d, dir));

    let founder = company.people.iter().find(|p| p.rank == Rank::Founder).map(|p| to_person(p, role_of(&p.role), pane_of(&p.id), jobs, 0));
    let names = Names { floors: &company.floors, roles };
    // Someone with nothing to merge is as done as someone merged: the walk never
    // sends the owner to a Review that says there is nothing to review.
    let merged = |id: &str| pane_of(id).is_some_and(|p| p.status.state == TaskState::Merged || p.nothing_to_merge);
    let rows = needs_you(jobs, alerts, &names, merged);

    let floors: Vec<OfficeFloor> = company
        .floors
        .iter()
        .map(|f| {
            let here: Vec<&Person> = company.people.iter().filter(|p| p.floor.as_deref() == Some(f.id.as_str())).collect();
            // The Lead sits first.
            let seated = here.iter().filter(|p| p.rank == Rank::Lead).chain(here.iter().filter(|p| p.rank != Rank::Lead));
            let people: Vec<OfficePerson> = seated.enumerate().map(|(seat, p)| to_person(p, role_of(&p.role), pane_of(&p.id), jobs, seat)).collect();
            let mut wanted: Vec<&str> = people.iter().filter(|p| p.state == OfficeState::Needs).map(|p| p.id.as_str()).collect();
            for r in &rows {
                if let Some(id) = r.person_id.as_deref().filter(|id| people.iter().any(|p| p.id == *id)) {
                    wanted.push(id);
                }
            }
            wanted.sort_unstable();
            wanted.dedup();
            let open = open(&f.dir);
            let lit = open && people.iter().any(|p| p.state != OfficeState::Stopped);
            let lead = people.iter().find(|p| p.rank == Rank::Lead).map(|p| p.id.clone());
            let papers = people.iter().filter(|p| p.state == OfficeState::Review).count().min(MAX_PAPERS);
            OfficeFloor { id: f.id.clone(), name: f.name.clone(), dir: f.dir.clone(), open, lit, needs: wanted.len(), people, lead, papers, board: None }
        })
        .filter(|f| !f.people.is_empty() || f.open)
        .collect();

    let everyone: Vec<&OfficePerson> = founder.iter().chain(floors.iter().flat_map(|f| f.people.iter())).collect();
    let asks: Vec<NeedRow> = everyone
        .iter()
        .filter(|p| p.state == OfficeState::Needs)
        .filter_map(|p| pane_of(&p.id).map(|pane| ask_row(p, &pane.status)))
        .collect();
    // A Job still running with all its people stopped (ByteHive closed under them)
    // goes nowhere until they start again: say so, with the one button that does it.
    let stopped = |id: &String| pane_of(id).is_none_or(|p| office_state(Some(&p.status)) == OfficeState::Stopped);
    let resumes = jobs.iter().filter(|j| j.status == JobStatus::Running && !j.people.is_empty() && j.people.iter().all(stopped)).map(|j| NeedRow {
        key: format!("resume-{}", j.id),
        kind: NeedKind::Alert,
        job_id: Some(j.id.clone()),
        person_id: None,
        title: resume_title(&j.title),
        detail: RESUME_DETAIL.into(),
        standing: false,
        plan: None,
    });
    let asks: Vec<NeedRow> = asks.into_iter().chain(resumes).collect();
    // A person's question goes before the merges: it is waiting on an answer now.
    let at = rows.iter().position(|r| r.kind == NeedKind::Merge).unwrap_or(rows.len());
    let mut needs = rows[..at].to_vec();
    needs.extend(asks);
    needs.extend_from_slice(&rows[at..]);

    let counts = Counts { people: everyone.len() as u64, working: everyone.iter().filter(|p| p.state == OfficeState::Working).count() as u64 };
    let jobs = jobs
        .iter()
        .filter_map(|j| {
            let label = going(&j.status)?;
            Some(OfficeJob {
                id: j.id.clone(),
                title: j.title.clone(),
                status: j.status.clone(),
                label,
                tokens_used: j.tokens_used,
                token_cap: j.token_cap,
                cards: job_cards.get(&j.id).copied(),
            })
        })
        .collect();
    OfficeModel { founder, floors, needs, jobs, counts, flights: vec![] }
}

/// The boards and the messages in the air, which only the 3D office reads.
pub(super) fn with_air(mut m: OfficeModel, boards: &BTreeMap<String, BoardCounts>, flights: &[Flight]) -> OfficeModel {
    for f in &mut m.floors {
        f.board = boards.get(&f.id).copied();
    }
    m.flights = flights.to_vec();
    m
}

/// Attaches strictly room-scoped active turn attribution to Working people so DM/channel typing never leaks.
pub(super) fn with_active_rooms(mut m: OfficeModel, active_rooms: &BTreeMap<String, String>) -> OfficeModel {
    let apply = |p: &mut OfficePerson| {
        p.active_room = (p.state == OfficeState::Working)
            .then(|| active_rooms.get(&p.id).cloned())
            .flatten();
    };
    if let Some(f) = &mut m.founder {
        apply(f);
    }
    for fl in &mut m.floors {
        for p in &mut fl.people {
            apply(p);
        }
    }
    m
}

#[cfg(test)]
mod active_room_tests {
    use super::*;
    use crate::company::types::{Company, FOUNDER_ID, Floor, Look};
    use serde_json::Map;

    #[test]
    fn with_active_rooms_isolates_working_dm_from_channels_and_clears_idle() {
        let mut c = Company::empty();
        c.floors.push(Floor { id: "bytehive".into(), dir: "D:\\bh".into(), name: "bytehive".into(), extra: Map::new() });
        c.people.push(Person {
            id: FOUNDER_ID.into(), name: "CEO".into(), role: "founder".into(), rank: Rank::Founder,
            floor: None, boss: None, cli: "agy".into(), model: None, effort: None, look: Look::default(),
            session: None, worktree: None, branch: None, extra: Map::new(),
        });
        let panes = vec![Pane {
            person_id: FOUNDER_ID.into(),
            status: TaskStatus { state: TaskState::Working, ask: None, limit: None, blocked: None, spent: false, stuck: None, clash: None },
            doing: None,
            nothing_to_merge: false,
            printing: true,
        }];
        let active = BTreeMap::from([(FOUNDER_ID.to_string(), "dm-founder".to_string())]);
        let m = with_active_rooms(office_model(&c, &[], &[], &panes, &[], &BTreeMap::new(), &["D:\\bh".into()]), &active);
        let ceo = m.founder.as_ref().unwrap();
        assert!(ceo.is_working_in_room("dm-founder"));
        assert!(!ceo.is_working_in_room("team-hq"));
        assert!(!ceo.is_working_in_room("proj-bytehive"));

        let idle_panes = vec![Pane {
            person_id: FOUNDER_ID.into(),
            status: TaskStatus { state: TaskState::Idle, ask: None, limit: None, blocked: None, spent: false, stuck: None, clash: None },
            doing: None,
            nothing_to_merge: false,
            printing: false,
        }];
        let m_idle = with_active_rooms(office_model(&c, &[], &[], &idle_panes, &[], &BTreeMap::new(), &["D:\\bh".into()]), &active);
        assert_eq!(m_idle.founder.as_ref().unwrap().active_room, None);
    }
}
