use super::*;
use crate::company::types::{Company, Floor, Look, Person, Rank};
use serde_json::Map;

fn test_company() -> Company {
    let mut c = Company::empty();
    c.floors.push(Floor { id: "app".into(), dir: "D:\\app".into(), name: "app".into(), extra: Map::new() });
    c.floors.push(Floor { id: "web".into(), dir: "D:\\web".into(), name: "web".into(), extra: Map::new() });
    for (id, name, role, floor) in [
        ("p-ana", "Ana", "developer", "app"),
        ("p-bob", "Bob", "designer", "app"),
        ("p-cid", "Cid", "qa", "web"),
    ] {
        c.people.push(Person {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            rank: Rank::Staff,
            floor: Some(floor.into()),
            boss: Some(FOUNDER_ID.into()),
            cli: "claude".into(),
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
fn warm_delta_only_delivers_unread_messages_and_advances_cursor() {
    let mut room = ChatRoom::new("proj-app", "#app", Some("app".into()));
    room.append(1, "owner", "You", "owner", "owner", "First message", vec![], None, None);
    room.append(2, "p-ana", "Ana", "developer", "specialist", "Got it", vec![], None, None);
    // Ana's cursor is already at seq 2 after posting.
    assert_eq!(room.cursors.get("p-ana").copied(), Some(2));
    assert!(room.take_delta_for("p-ana", Some("app")).is_none());

    room.append(
        3,
        "p-bob",
        "Bob",
        "designer",
        "specialist",
        "Let's lock header height to 56px",
        vec!["ana".into()],
        Some("docs/ui.md".into()),
        Some((KeyPointKind::Decision, "Header height locked to 56px".into())),
    );
    let delta = room.take_delta_for("p-ana", Some("app")).expect("delta expected");
    assert!(delta.contains("delta (1 new)"));
    assert!(delta.contains("[D1] (Decision): Header height locked to 56px"));
    assert!(delta.contains("#3 Bob [D1]: Let's lock header height to 56px"));
    assert!(!delta.contains("First message"), "warm delta must not reload old history");

    // Second call with no new messages returns None (zero redundant context).
    assert!(room.take_delta_for("p-ana", Some("app")).is_none());
}

#[test]
fn cold_start_compacts_old_chatter_without_losing_pinned_key_points() {
    let mut room = ChatRoom::new(HQ_ROOM, "#team-hq", None);
    room.append(
        1,
        "owner",
        "You",
        "owner",
        "owner",
        "Use SQLite WAL mode for local persistence",
        vec![],
        None,
        Some((KeyPointKind::Constraint, "SQLite WAL mode required".into())),
    );
    room.append(
        2,
        "p-ana",
        "Ana",
        "developer",
        "specialist",
        "Open question: should we support dark mode only?",
        vec![],
        None,
        Some((KeyPointKind::Question, "Support dark mode only?".into())),
    );
    // Add 15 casual chatter messages after the pinned items.
    for i in 3..=17 {
        room.append(i, "p-bob", "Bob", "designer", "specialist", format!("chatter message {i}"), vec![], None, None);
    }

    // Cid joins cold (cursor == 0): must receive ALL pinned key points + only last COMPACT_RECENT messages.
    let digest = room.take_delta_for("p-cid", None).expect("digest expected");
    assert!(digest.contains("Pinned key points (do not lose):"));
    assert!(digest.contains("[C1] (Constraint) You: SQLite WAL mode required"));
    assert!(digest.contains("[Q1] (Question) Ana: Support dark mode only?"));
    assert!(digest.contains("earlier messages compacted; key points preserved above"));
    assert!(digest.contains("chatter message 17"));
    assert!(digest.contains("chatter message 12"));
    assert!(!digest.contains("chatter message 5"), "old chatter should be compacted away");

    // Resolve Q1 and verify it disappears from future cold digests.
    assert!(room.resolve_key_point("Q1", "You"));
    room.append(18, "owner", "You", "owner", "owner", "Yes dark mode only", vec![], None, Some((KeyPointKind::Decision, "Dark mode only".into())));
    let digest2 = room.take_delta_for("p-new-hire", None).unwrap();
    assert!(!digest2.contains("[Q1]"));
    assert!(digest2.contains("[D1] (Decision) You: Dark mode only"));
    assert!(digest2.contains("[C1] (Constraint) You: SQLite WAL mode required"));
}

#[test]
fn selective_wake_only_targets_mentioned_or_notified_teammates() {
    let c = test_company();
    // Plain FYI with omitted notify & no mentions wakes nobody (0 tokens).
    let none = resolve_wake_targets(&c, "p-ana", Some("app"), None, None, "Updated spacing tokens.");
    assert!(none.is_empty());

    // Explicit empty notify `[]` (silent FYI) MUST NOT wake agents mentioned in prose!
    let silent = resolve_wake_targets(&c, "p-ana", Some("app"), Some(&[]), None, "FYI @Bob and @CEO, status logged.");
    assert!(silent.is_empty(), "explicit notify:[] must suppress prose @mention wakes");

    // Omitted notify (`None`) wakes prose @mentions.
    let bob = resolve_wake_targets(&c, "p-ana", Some("app"), None, None, "Hey @Bob, check the navbar");
    assert_eq!(bob, vec!["p-bob".to_string()]);

    // Explicit non-empty notify wakes strictly the notified list (ignoring extra prose @mentions).
    let explicit_only = resolve_wake_targets(&c, "p-ana", Some("app"), Some(&["designer".into(), "Ana".into()]), None, "@CEO FYI");
    assert_eq!(explicit_only, vec!["p-bob".to_string()]);

    // @team wakes CEO + all specialists on the active floor (excluding sender and other floors).
    let team = resolve_wake_targets(&c, "owner", Some("app"), None, None, "@team standup check");
    assert!(team.contains(&"founder".to_string()) && team.contains(&"p-ana".to_string()) && team.contains(&"p-bob".to_string()));
    assert!(!team.contains(&"p-cid".to_string()), "other floor specialist must not be woken");

    // Custom channel `allowed_members` strictly scopes @channel/@team and @name wakes to channel members.
    let ch_members = vec!["p-ana".to_string(), "p-bob".to_string()];
    let ch_wake = resolve_wake_targets(&c, "owner", Some("app"), None, Some(&ch_members), "@channel review");
    assert_eq!(ch_wake, vec!["p-ana".to_string(), "p-bob".to_string()]);
    let outside = resolve_wake_targets(&c, "owner", Some("app"), None, Some(&ch_members), "@Cid @CEO ping");
    assert!(outside.is_empty(), "non-members must never be woken inside a custom channel");
}

#[test]
fn pin_existing_message_and_roundtrip_disk_storage() {
    let tmp = tempfile::tempdir().unwrap();
    let mut room = ChatRoom::new("proj-app", "#app", Some("app".into()));
    let (seq, _) = room.append(10, "p-ana", "Ana", "developer", "specialist", "API lives at /v2/sync", vec![], Some("src/api.rs".into()), None);
    let pin = room.pin_message(seq, KeyPointKind::Artifact).unwrap();
    assert_eq!(pin, "A1");
    save_room(tmp.path(), &room, room.messages.last()).unwrap();

    let loaded = load_all_rooms(tmp.path());
    let got = loaded.get("proj-app").expect("room should reload");
    assert_eq!(got.key_points.len(), 1);
    assert_eq!(got.key_points[0].id, "A1");
    assert_eq!(got.messages[0].pin_id.as_deref(), Some("A1"));
    assert!(rooms_dir(tmp.path()).join("proj-app.jsonl").is_file());
}

#[test]
fn load_rooms_with_fallback_restores_from_project_mirror_and_legacy_root() {
    let base = tempfile::tempdir().unwrap();
    let project_dir = base.path().join("my-app");
    fs::create_dir_all(&project_dir).unwrap();
    let isolated_root = base.path().join("company").join("projects").join("my-app-12345678");
    fs::create_dir_all(&isolated_root).unwrap();

    // 1. Legacy shared company root has #team-hq history.
    let legacy_base = base.path().join("company");
    let mut hq = ChatRoom::new(HQ_ROOM, "#team-hq", None);
    hq.append(10, "owner", "You", "owner", "owner", "Old HQ chat before isolation", vec![], None, None);
    save_room(&legacy_base, &hq, hq.messages.last()).unwrap();

    // 2. Project's own `.bytehive/rooms/` mirror has a DM conversation.
    let mut dm = ChatRoom::new("dm-p-ana", "@Ana", Some("app".into()));
    dm.append(20, "owner", "You", "owner", "owner", "Ana, please wire the API", vec![], None, None);
    dm.append(21, "p-ana", "Ana", "developer", "specialist", "Done, wired /v2/sync", vec![], None, None);
    save_room(&project_dir.join(".bytehive"), &dm, dm.messages.last()).unwrap();

    // Opening isolated_root automatically picks up the mirror DM room.
    let loaded = load_rooms_with_fallback(&isolated_root, &[project_dir.to_string_lossy().to_string()], &["app".into()]);
    assert_eq!(loaded.get("dm-p-ana").map(|r| r.messages.len()), Some(2));

    // And when a brand-new isolated root has no mirror rooms, it seeds legacy HQ room cleanly.
    let fresh_root = base.path().join("company").join("projects").join("other-87654321");
    fs::create_dir_all(&fresh_root).unwrap();
    let seeded = load_rooms_with_fallback(&fresh_root, &[], &[]);
    assert_eq!(seeded.get(HQ_ROOM).map(|r| r.messages[0].text.as_str()), Some("Old HQ chat before isolation"));
}

#[test]
fn delete_owner_message_and_resolve_all_pins_persist_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let mut room = ChatRoom::new("proj-app", "#app", Some("app".into()));
    let (seq1, pin1) = room.append(10, "owner", "You", "owner", "decision", "Ship v1", vec![], None, Some((KeyPointKind::Decision, "Ship v1".into())));
    let (seq2, _) = room.append(11, "p-nam", "Nam", "developer", "specialist", "On it", vec![], None, Some((KeyPointKind::Constraint, "Keep <350 LOC".into())));
    assert_eq!(pin1.as_deref(), Some("D1"));
    assert_eq!(room.active_key_points().len(), 2);

    // Non-owner message cannot be deleted by delete_owner_message
    assert!(!room.delete_owner_message(seq2));
    // Owner message deletes cleanly and resolves its linked pin D1
    assert!(room.delete_owner_message(seq1));
    assert_eq!(room.messages.len(), 1);
    assert_eq!(room.active_key_points().len(), 1);

    // Unpin all resolves remaining active pins
    assert_eq!(room.resolve_all_key_points("You"), 1);
    assert!(room.active_key_points().is_empty());

    save_room(tmp.path(), &room, None).unwrap();
    let reloaded = load_all_rooms(tmp.path());
    let got = reloaded.get("proj-app").unwrap();
    assert_eq!(got.messages.len(), 1);
    assert!(got.active_key_points().is_empty());
}

#[test]
fn room_post_serde_accepts_resolve_pins_alias_and_distinguishes_notify() {
    use crate::company::types::CompanyRequest;
    let raw = r#"{"type":"room-post","ts":42,"from":"founder","room":"team-hq","text":"","resolvePins":["C1","D2"]}"#;
    let parsed: CompanyRequest = serde_json::from_str(raw).expect("RoomPost with resolvePins should parse");
    match parsed {
        CompanyRequest::RoomPost { text, notify, resolve_pins, .. } => {
            assert!(text.is_empty());
            assert_eq!(notify, None);
            assert_eq!(resolve_pins, vec!["C1".to_string(), "D2".to_string()]);
        }
        other => panic!("unexpected variant: {other:?}"),
    }
    let raw_silent = r#"{"type":"room-post","ts":43,"from":"p-nam","room":"ch-design","text":"FYI @CEO","notify":[]}"#;
    let silent: CompanyRequest = serde_json::from_str(raw_silent).expect("RoomPost with empty notify should parse");
    match silent {
        CompanyRequest::RoomPost { notify, .. } => assert_eq!(notify, Some(vec![])),
        other => panic!("unexpected variant: {other:?}"),
    }
}
