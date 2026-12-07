use super::*;
use crate::company::chat::{ChatRoom, KeyPointKind, save_room};

#[test]
fn consolidation_checkpoint_resumes_after_shutdown_and_chunks_at_200() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // Write 260 messages into rooms/team-hq.jsonl (simulating a long session before PC shutdown).
    let mut room = ChatRoom::new("team-hq", "#team-hq", None);
    let base_ts = 1_796_000_000_000u64;
    for i in 1..=260u64 {
        let from_id = if i == 5 || i == 220 { "owner" } else { "founder" };
        let from_name = if from_id == "owner" { "You" } else { "CEO" };
        let role = if from_id == "owner" { "owner" } else { "founder" };
        let text = match i {
            5 => "Owner directive: keep idle RAM at 0 MB for long-term memory.",
            10 => "Decision: ship Option A local catch-up consolidation with checkpoints.",
            220 => "Owner directive: add BM25 recall with 30-day forgetting curve.",
            _ => "Routine status update on workspace checks.",
        };
        let pin = (i == 10).then(|| (KeyPointKind::Decision, "Option A local catch-up".to_string()));
        room.append(base_ts + i * 1000, from_id, from_name, role, if i == 10 { "decision" } else { role }, text, vec![], None, pin);
        let msg = room.messages.last().cloned();
        save_room(root, &room, msg.as_ref()).unwrap();
    }

    // Pass 1: processes bounded chunk of 200 messages (seq 1..=200) and persists checkpoint.
    let r1 = run_pass(root, base_ts + 500_000).unwrap();
    assert_eq!(r1.rooms_processed, 1);
    assert_eq!(r1.messages_processed, CHUNK_LIMIT);
    assert_eq!(r1.episodes_added, 1);
    let st1 = load_state(root);
    assert_eq!(st1.rooms.get("team-hq").unwrap().last_seq, 200);

    // Simulated shutdown & restart: Pass 2 resumes strictly at seq 201..=260.
    let r2 = run_pass(root, base_ts + 600_000).unwrap();
    assert_eq!(r2.messages_processed, 60);
    assert_eq!(r2.episodes_added, 1);
    let st2 = load_state(root);
    assert_eq!(st2.rooms.get("team-hq").unwrap().last_seq, 260);

    // Pass 3 with no new messages is a clean no-op.
    let r3 = run_pass(root, base_ts + 700_000).unwrap();
    assert_eq!(r3.messages_processed, 0);
    assert_eq!(r3.episodes_added, 0);

    let eps = load_episodes(root);
    assert_eq!(eps.len(), 2);
    assert_eq!(eps[0].seq_range, [1, 200]);
    assert_eq!(eps[1].seq_range, [201, 260]);
    assert!(eps[0].importance >= 4);
    assert!(eps[0].summary.chars().count() <= MAX_SUMMARY_CHARS);
    assert!(!eps[0].summary.contains('\u{2014}'));
    assert!(!eps[0].owner_directives.is_empty());
    assert!(!eps[0].decisions.is_empty());
    assert!(!eps[0].pinned_points.is_empty());
}

#[test]
fn consolidation_falls_back_to_room_json_and_prunes_low_importance_chatter() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // Room with .json only (no .jsonl file).
    let mut room = ChatRoom::new("proj-app", "#app", Some("app".into()));
    room.append(1_796_100_000_000, "owner", "You", "owner", "owner", "Keep release builds lean.", vec![], None, None);
    save_room(root, &room, None).unwrap();
    assert!(!rooms_dir(root).join("proj-app.jsonl").exists());

    let r = run_pass(root, 1_796_100_010_000).unwrap();
    assert_eq!(r.messages_processed, 1);
    assert_eq!(r.episodes_added, 1);

    // Forgetting-curve pruning keeps high-importance old milestones while dropping casual chatter.
    let now = 1_800_000_000_000u64;
    let day = 86_400_000u64;
    let mut eps = vec![
        Episode {
            version: 1,
            id: "old-milestone".into(),
            date: "2026-08-01".into(),
            room: "team-hq".into(),
            seq_range: [1, 10],
            created_at: now - 120 * day,
            last_ts: now - 120 * day,
            topics: vec!["architecture".into()],
            decisions: vec!["Zero daemon memory".into()],
            pinned_points: vec!["[D1] Local catch-up".into()],
            owner_directives: vec!["Keep RAM at 0 MB".into()],
            importance: 5,
            summary: "Old major milestone".into(),
        },
        Episode {
            version: 1,
            id: "old-chatter".into(),
            date: "2026-09-01".into(),
            room: "team-hq".into(),
            seq_range: [11, 12],
            created_at: now - 90 * day,
            last_ts: now - 90 * day,
            topics: vec!["ping".into()],
            decisions: vec![],
            pinned_points: vec![],
            owner_directives: vec![],
            importance: 1,
            summary: "Casual old ping".into(),
        },
        Episode {
            version: 1,
            id: "fresh-chatter".into(),
            date: "2026-12-06".into(),
            room: "team-hq".into(),
            seq_range: [13, 15],
            created_at: now - day,
            last_ts: now - day,
            topics: vec!["check".into()],
            decisions: vec![],
            pinned_points: vec![],
            owner_directives: vec![],
            importance: 2,
            summary: "Recent check-in".into(),
        },
    ];
    let pruned = prune_episodes_to(&mut eps, now, 2);
    assert_eq!(pruned, 1);
    let ids: Vec<&str> = eps.iter().map(|e| e.id.as_str()).collect();
    assert!(ids.contains(&"old-milestone"), "high-importance old milestone must survive pruning");
    assert!(ids.contains(&"fresh-chatter"));
    assert!(!ids.contains(&"old-chatter"), "stale low-importance chatter should be pruned first");
}
