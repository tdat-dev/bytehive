use super::*;
use crate::company::types::{Company, Floor, Look, Person, Rank};
use serde_json::Map;

fn sample_company() -> Company {
    let mut c = Company::empty();
    c.floors.push(Floor { id: "app".into(), dir: "D:\\app".into(), name: "app".into(), extra: Map::new() });
    for (id, name, role, rank) in [
        ("p-dev", "Nam", "developer", Rank::Staff),
        ("p-qa", "An", "qa", Rank::Staff),
        ("p-lead", "Hai", "lead", Rank::Lead),
    ] {
        c.people.push(Person {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            rank,
            floor: Some("app".into()),
            boss: Some(FOUNDER_ID.into()),
            cli: "agy".into(),
            model: None,
            effort: None,
            look: Look::default(),
            session: None,
            worktree: None,
            branch: None,
            extra: Map::new(),
        });
    }
    c
}

#[test]
fn discipline_guard_rejects_micro_tasks_duplicates_and_wip_overflow() {
    let mut store = AgentKanbanStore::default();
    let now = 1_000_000u64;

    // Short micro-task title rejected
    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "fix it",
            deliverable: "a.rs",
            scope: "core",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: now,
        })
        .is_err());

    // Missing deliverable rejected
    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Implement auth middleware",
            deliverable: "   ",
            scope: "auth",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: now,
        })
        .is_err());

    // Missing scope rejected
    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Implement auth middleware",
            deliverable: "src/auth.rs",
            scope: "",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: now,
        })
        .is_err());

    // Valid company-grade task succeeds & dedup blocks identical active title
    let t1 = store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Implement auth middleware",
            deliverable: "src/auth.rs",
            scope: "backend/auth",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: now,
        })
        .unwrap();
    assert_eq!(t1.id, "T-0001");
    assert_eq!(t1.status, TaskStatus::Ready);

    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "implement auth middleware",
            deliverable: "src/auth.rs",
            scope: "backend/auth",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: now,
        })
        .is_err());

    // Enforce MAX_OPEN_TASKS_PER_AGENT (6) WIP cap
    for i in 2..=MAX_OPEN_TASKS_PER_AGENT {
        store
            .create(CreateTaskInput {
                assignee_id: "p-dev",
                floor: Some("app".into()),
                title: &format!("Company work item number {i}"),
                deliverable: &format!("src/m{i}.rs"),
                scope: "core",
                reviewer_id: None,
                created_by: "p-dev",
                now_ms: now,
            })
            .unwrap();
    }
    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Seventh task exceeds cap",
            deliverable: "src/m7.rs",
            scope: "core",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: now,
        })
        .is_err());
}

#[test]
fn lifecycle_enforces_review_blocks_self_approval_and_handles_reject_roundtrip() {
    let company = sample_company();
    let mut store = AgentKanbanStore::default();
    let t = store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Build per-agent Kanban board",
            deliverable: "native/src/company/kanban.rs",
            scope: "company/kanban",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: 100,
        })
        .unwrap();

    // Cannot jump Ready -> Done or Ready -> InReview
    assert!(store.transition(&company, &t.id, "p-qa", TaskAction::Approve, None, None, 110).is_err());
    assert!(store.transition(&company, &t.id, "p-dev", TaskAction::SubmitReview, None, None, 110).is_err());

    // Ready -> Doing
    let started = store.transition(&company, &t.id, "p-dev", TaskAction::Start, None, None, 120).unwrap();
    assert!(matches!(started, TransitionOutcome::Started { .. }));

    // Cannot jump Doing -> Done directly
    assert!(store.transition(&company, &t.id, "p-dev", TaskAction::Approve, None, None, 130).is_err());

    // Doing -> InReview auto-selects floor QA (`p-qa`)
    let submitted = store
        .transition(&company, &t.id, "p-dev", TaskAction::SubmitReview, Some("856 tests pass"), None, 140)
        .unwrap();
    match submitted {
        TransitionOutcome::SubmittedForReview { reviewer_id, task } => {
            assert_eq!(reviewer_id.as_deref(), Some("p-qa"));
            assert_eq!(task.status, TaskStatus::InReview);
        }
        other => panic!("unexpected: {other:?}"),
    }

    // Specialist CANNOT self-approve
    assert!(store.transition(&company, &t.id, "p-dev", TaskAction::Approve, None, None, 150).is_err());

    // QA rejects -> returns to Doing with review_note
    let rejected = store
        .transition(&company, &t.id, "p-qa", TaskAction::Reject, Some("Fix edge case"), None, 160)
        .unwrap();
    match rejected {
        TransitionOutcome::Rejected { assignee_id, task } => {
            assert_eq!(assignee_id, "p-dev");
            assert_eq!(task.status, TaskStatus::Doing);
            assert_eq!(task.review_note.as_deref(), Some("Fix edge case"));
        }
        other => panic!("unexpected: {other:?}"),
    }

    // Re-submit & QA approves -> Done with completed_at
    store.transition(&company, &t.id, "p-dev", TaskAction::SubmitReview, None, None, 170).unwrap();
    let approved = store.transition(&company, &t.id, "p-qa", TaskAction::Approve, Some("LGTM"), None, 180).unwrap();
    match approved {
        TransitionOutcome::Approved { task } => {
            assert_eq!(task.status, TaskStatus::Done);
            assert_eq!(task.completed_at, Some(180));
        }
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn ttl_pruning_and_disk_persistence_roundtrip() {
    let company = sample_company();
    let tmp = tempfile::tempdir().unwrap();
    let mut store = AgentKanbanStore::default();
    let t0 = 1_000_000_000u64;

    let done_task = store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Ship Phase 2B backend",
            deliverable: "kanban.rs",
            scope: "company",
            reviewer_id: None,
            created_by: "owner",
            now_ms: t0,
        })
        .unwrap();
    store.transition(&company, &done_task.id, "p-dev", TaskAction::Start, None, None, t0 + 10).unwrap();
    store.transition(&company, &done_task.id, "p-dev", TaskAction::SubmitReview, None, None, t0 + 20).unwrap();
    store.transition(&company, &done_task.id, "p-qa", TaskAction::Approve, None, None, t0 + 30).unwrap();

    let stale_ready = store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Stale untouched task item",
            deliverable: "old.rs",
            scope: "legacy",
            reviewer_id: None,
            created_by: "owner",
            now_ms: t0,
        })
        .unwrap();
    let review_task = store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Awaiting review task item",
            deliverable: "rev.rs",
            scope: "core",
            reviewer_id: None,
            created_by: "owner",
            now_ms: t0,
        })
        .unwrap();
    store.transition(&company, &review_task.id, "p-dev", TaskAction::Start, None, None, t0 + 10).unwrap();
    store.transition(&company, &review_task.id, "p-dev", TaskAction::SubmitReview, None, None, t0 + 20).unwrap();

    store.save(tmp.path()).unwrap();
    let mut loaded = AgentKanbanStore::load(tmp.path());
    assert_eq!(loaded.all().len(), 3);

    // At +25h: Done task pruned (>24h), Ready (<72h) & InReview remain
    assert_eq!(loaded.prune_expired(t0 + 25 * 3_600_000), 1);
    assert!(loaded.for_assignee("p-dev").iter().all(|t| t.id != done_task.id));
    assert!(loaded.for_assignee("p-dev").iter().any(|t| t.id == stale_ready.id));

    // At +73h: stale Ready pruned (>72h), InReview stays until reviewed
    assert_eq!(loaded.prune_expired(t0 + 73 * 3_600_000), 1);
    assert_eq!(loaded.all().len(), 1);
    assert_eq!(loaded.all()[0].id, review_task.id);
}

#[test]
fn ownership_self_reviewer_and_vietnamese_unicode_dedup_are_enforced() {
    let company = sample_company();
    let mut store = AgentKanbanStore::default();

    // Self-reviewer rejected on create
    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Đánh giá hiệu năng API",
            deliverable: "docs/perf.md",
            scope: "api",
            reviewer_id: Some("p-dev".into()),
            created_by: "p-dev",
            now_ms: 100,
        })
        .is_err());

    let t = store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "Đánh giá hiệu năng API",
            deliverable: "docs/perf.md",
            scope: "api",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: 100,
        })
        .unwrap();

    // Vietnamese Unicode case-insensitive dedup blocks duplicate active title
    assert!(store
        .create(CreateTaskInput {
            assignee_id: "p-dev",
            floor: Some("app".into()),
            title: "đánh giá hiệu năng api",
            deliverable: "docs/perf.md",
            scope: "api",
            reviewer_id: None,
            created_by: "p-dev",
            now_ms: 101,
        })
        .is_err());

    // Another staff specialist (`p-qa`) cannot Start or SubmitReview on `p-dev`'s task
    assert!(store.transition(&company, &t.id, "p-qa", TaskAction::Start, None, None, 110).is_err());
    store.transition(&company, &t.id, "p-dev", TaskAction::Start, None, None, 115).unwrap();
    assert!(store.transition(&company, &t.id, "p-qa", TaskAction::SubmitReview, Some("hijack"), None, 120).is_err());
    store.transition(&company, &t.id, "p-dev", TaskAction::SubmitReview, None, None, 125).unwrap();

    // Assignee cannot self-approve OR self-reject their own InReview task
    assert!(store.transition(&company, &t.id, "p-dev", TaskAction::Approve, None, None, 130).is_err());
    assert!(store.transition(&company, &t.id, "p-dev", TaskAction::Reject, Some("self"), None, 130).is_err());
}
