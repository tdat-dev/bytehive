use super::*;
use crate::company::types::{Floor, JobStatus, Look, Rank};
use serde_json::Map;

fn demo_company() -> Company {
    let mut c = Company::empty();
    c.floors.push(Floor { id: "app".into(), dir: "D:\\app".into(), name: "App".into(), extra: Map::new() });
    let mk = |id: &str, name: &str, role: &str| Person {
        id: id.into(),
        name: name.into(),
        role: role.into(),
        rank: Rank::Staff,
        floor: Some("app".into()),
        boss: Some(FOUNDER_ID.into()),
        cli: "claude".into(),
        model: None,
        effort: None,
        look: Look::default(),
        session: None,
        worktree: None,
        branch: None,
        extra: Map::new(),
    };
    c.people.extend([mk("p1", "Ana", "researcher"), mk("p2", "Bob", "developer"), mk("p3", "Cid", "qa")]);
    c
}

fn demo_plan() -> JobPlan {
    JobPlan {
        summary: "Research, build, and QA the feature".into(),
        cards: vec![],
        stages: vec![
            PlanStage {
                id: "research".into(),
                floor: "app".into(),
                title: "Research constraints".into(),
                role: "researcher".into(),
                desc: "Inspect repo".into(),
                depends_on: vec![],
                input_artifacts: vec![],
                output_artifact: Some(".bytehive/missions/J-0001/artifacts/research.md".into()),
                reviewer_role: None,
                assignee: None,
                extra: Map::new(),
            },
            PlanStage {
                id: "build".into(),
                floor: "app".into(),
                title: "Implement feature".into(),
                role: "developer".into(),
                desc: "Write code".into(),
                depends_on: vec!["research".into()],
                input_artifacts: vec![".bytehive/missions/J-0001/artifacts/research.md".into()],
                output_artifact: Some(".bytehive/missions/J-0001/artifacts/build.md".into()),
                reviewer_role: Some("qa".into()),
                assignee: None,
                extra: Map::new(),
            },
        ],
        hires: vec![],
        token_cap: Some(1_000_000),
        new_roles: None,
        reuse: None,
        extra: Map::new(),
    }
}

fn demo_job() -> Job {
    Job {
        id: "J-0001".into(),
        title: "Build landing".into(),
        ask: "Build landing".into(),
        status: JobStatus::Running,
        plan: None,
        token_cap: 1_000_000,
        tokens_used: 0,
        token_base: BTreeMap::new(),
        people: vec!["p1".into(), "p2".into(), "p3".into()],
        summary: None,
        created_at: 100,
        extra: Map::new(),
    }
}

#[test]
fn pipeline_advances_through_handoff_qa_rejection_retry_and_pass() {
    let c = demo_company();
    let mut m = from_plan(&demo_job(), &demo_plan(), &c, 100);
    assert_eq!(m.stages[0].status, StageStatus::Active);
    assert_eq!(m.stages[1].status, StageStatus::Waiting);
    let init = initial_wakes(&m);
    assert_eq!(init.len(), 1);
    assert_eq!(init[0].person_id, "p1");

    // Researcher submits -> no reviewer -> unlocks Developer immediately.
    let ana = person_by_id(&c, "p1").unwrap();
    let out = apply_submit(&mut m, ana, "research", "Findings ready".into(), None, 200);
    match out {
        SubmitOutcome::Advanced { unblocked, all_done } => {
            assert!(!all_done);
            assert_eq!(unblocked.len(), 1);
            assert_eq!(unblocked[0].person_id, "p2");
            assert_eq!(unblocked[0].upstream_handoff.as_deref(), Some("Findings ready"));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(m.stages[0].status, StageStatus::Done);
    assert_eq!(m.stages[1].status, StageStatus::Active);

    // Developer submits -> reviewer is QA (p3) -> stage enters InReview.
    let bob = person_by_id(&c, "p2").unwrap();
    let out = apply_submit(&mut m, bob, "build", "Implemented feature".into(), None, 300);
    match out {
        SubmitOutcome::NeedsReview { reviewer_id, .. } => assert_eq!(reviewer_id, "p3"),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(m.stages[1].status, StageStatus::InReview);

    // QA rejects once -> returned to Bob.
    let cid = person_by_id(&c, "p3").unwrap();
    let v1 = apply_verdict(&mut m, cid, "build", false, "Empty input panics".into(), 3, 400);
    match v1 {
        VerdictOutcome::Returned { owner_id, returns, .. } => {
            assert_eq!(owner_id.as_deref(), Some("p2"));
            assert_eq!(returns, 1);
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(m.stages[1].status, StageStatus::ChangesRequested);

    // Bob resubmits and QA passes -> all_done = true.
    let _ = apply_submit(&mut m, bob, "build", "Fixed empty input".into(), None, 500);
    let v2 = apply_verdict(&mut m, cid, "build", true, "All tests pass".into(), 3, 600);
    assert_eq!(v2, VerdictOutcome::Passed { unblocked: vec![], all_done: true });
    assert_eq!(m.stages[1].status, StageStatus::Done);
}

#[test]
fn qa_escalates_when_returns_hit_limit() {
    let c = demo_company();
    let mut m = from_plan(&demo_job(), &demo_plan(), &c, 100);
    let ana = person_by_id(&c, "p1").unwrap();
    let bob = person_by_id(&c, "p2").unwrap();
    let cid = person_by_id(&c, "p3").unwrap();
    let _ = apply_submit(&mut m, ana, "research", "done".into(), None, 200);
    let _ = apply_submit(&mut m, bob, "build", "v1".into(), None, 300);
    let _ = apply_verdict(&mut m, cid, "build", false, "bug 1".into(), 2, 400);
    let v2 = apply_verdict(&mut m, cid, "build", false, "bug 2".into(), 2, 500);
    assert!(matches!(v2, VerdictOutcome::Escalated { returns: 2, .. }));
    assert_eq!(m.stages[1].status, StageStatus::Blocked);
}

#[test]
fn save_and_load_mission_round_trips_files() {
    let tmp = tempfile::tempdir().unwrap();
    let c = demo_company();
    let mut m = from_plan(&demo_job(), &demo_plan(), &c, 100);
    let ana = person_by_id(&c, "p1").unwrap();
    let _ = apply_submit(&mut m, ana, "research", "Research handoff text".into(), None, 200);
    let dir = mission_dir(tmp.path(), &m.job_id);
    save_mission(&dir, &m).unwrap();
    let loaded = load_mission(&dir).unwrap();
    assert_eq!(loaded, m);
    assert!(dir.join("brief.md").exists());
    assert!(dir.join("thread.jsonl").exists());
    assert_eq!(fs::read_to_string(dir.join("handoffs/research.md")).unwrap(), "Research handoff text");
}
