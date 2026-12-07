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

#[test]
fn pin_cap_fifo_auto_eviction_hq_vs_other_rooms() {
    let mut hq = ChatRoom::new(HQ_ROOM, "#team-hq", None);
    assert_eq!(hq.max_active_pins(), MAX_ACTIVE_PINS_HQ);
    assert_eq!(hq.max_active_pins(), 3);

    for i in 1..=5u64 {
        hq.append(i, "founder", "CEO", "founder", "decision", format!("msg {i}"), vec![], None, Some((KeyPointKind::Decision, format!("Constraint #{i}"))));
    }
    let active_hq: Vec<&str> = hq.active_key_points().iter().map(|k| k.id.as_str()).collect();
    assert_eq!(active_hq, vec!["D3", "D4", "D5"], "#team-hq must keep only the 3 newest active pins");
    for old_id in ["D1", "D2"] {
        let old = hq.key_points.iter().find(|k| k.id == old_id).unwrap();
        assert!(old.resolved);
        assert_eq!(old.resolved_by.as_deref(), Some("auto-cap"));
    }

    let mut proj = ChatRoom::new("proj-app", "#app", Some("app".into()));
    assert_eq!(proj.max_active_pins(), MAX_ACTIVE_PINS_ROOM);
    assert_eq!(proj.max_active_pins(), 5);
    for i in 1..=7u64 {
        proj.append(i, "p-ana", "Ana", "developer", "decision", format!("rule {i}"), vec![], None, Some((KeyPointKind::Constraint, format!("Room rule #{i}"))));
    }
    let active_proj: Vec<&str> = proj.active_key_points().iter().map(|k| k.id.as_str()).collect();
    assert_eq!(active_proj, vec!["C3", "C4", "C5", "C6", "C7"]);
    assert_eq!(proj.key_points[0].resolved_by.as_deref(), Some("auto-cap"));
    assert_eq!(proj.key_points[1].resolved_by.as_deref(), Some("auto-cap"));
}

#[test]
fn pin_text_collapses_single_line_and_truncates_utf8_vietnamese_at_160_chars() {
    let exact: String = "Đ".repeat(MAX_PIN_TEXT_CHARS);
    assert_eq!(normalize_pin_text(&exact), exact);

    let multiline_vn = format!(
        "  Quy tắc quan trọng:\r\n\tKhông spam pin trong phòng chat chung.\n  {}  ",
        "Đảm bảo hiệu năng tối ưu và giữ giao diện gọn gàng sạch sẽ cho người dùng Việt Nam. ".repeat(3)
    );
    let clamped = normalize_pin_text(&multiline_vn);
    assert!(!clamped.contains('\n') && !clamped.contains('\r') && !clamped.contains('\t'));
    assert!(!clamped.contains("  "));
    assert!(clamped.ends_with('…'));
    assert!(clamped.chars().count() <= MAX_PIN_TEXT_CHARS);
    assert!(clamped.starts_with("Quy tắc quan trọng: Không spam pin"));

    let mut room = ChatRoom::new(HQ_ROOM, "#team-hq", None);
    let (_, pid) = room.append(1, "founder", "CEO", "founder", "decision", "body", vec![], None, Some((KeyPointKind::Constraint, multiline_vn)));
    assert_eq!(pid.as_deref(), Some("C1"));
    assert_eq!(room.key_points[0].text, clamped);
}

#[test]
fn duplicate_active_pin_deduplicates_without_evicting_at_cap() {
    let mut hq = ChatRoom::new(HQ_ROOM, "#team-hq", None);
    let p1 = hq.add_key_point(KeyPointKind::Constraint, "Keep files under 400 LOC".into(), "CEO".into(), vec![], 1);
    let p2 = hq.add_key_point(KeyPointKind::Decision, "Use UTF-8 without BOM".into(), "Nam".into(), vec![], 2);
    let p3 = hq.add_key_point(KeyPointKind::Question, "Ship on feat/team-agents?".into(), "An".into(), vec![], 3);
    assert_eq!((p1.as_str(), p2.as_str(), p3.as_str()), ("C1", "D1", "Q1"));

    // Duplicate (different case & whitespace/newlines) returns existing ID and must NOT evict C1.
    let dup = hq.add_key_point(KeyPointKind::Decision, "  use   utf-8\nwithout BOM  ".into(), "CEO".into(), vec![], 4);
    assert_eq!(dup, "D1");
    assert_eq!(hq.active_key_points().len(), 3);
    assert!(!hq.key_points[0].resolved, "duplicate pin must not evict oldest active pin");

    // Once a pin is resolved, the same text may be pinned fresh again.
    assert!(hq.resolve_key_point("D1", "CEO"));
    let fresh = hq.add_key_point(KeyPointKind::Decision, "Use UTF-8 without BOM".into(), "CEO".into(), vec![], 5);
    assert_eq!(fresh, "D2");
    assert_eq!(hq.active_key_points().len(), 3);
}

#[test]
fn load_all_rooms_and_fallback_prune_bloated_pins_and_delta_footer_enforces_discipline() {
    let base = tempfile::tempdir().unwrap();
    let project_dir = base.path().join("proj");
    fs::create_dir_all(&project_dir).unwrap();
    let root = base.path().join("company");
    fs::create_dir_all(&root).unwrap();

    // Seed bloated HQ room (6 active pins) directly on disk, bypassing add_key_point.
    let mut bloated = ChatRoom::new(HQ_ROOM, "#team-hq", None);
    for i in 1..=6u64 {
        bloated.key_points.push(KeyPoint { id: format!("D{i}"), kind: KeyPointKind::Decision, text: format!("Bloated decision #{i}"), author: "CEO".into(), refs: vec![], seq: i, resolved: false, resolved_by: None });
    }
    bloated.append(7, "owner", "You", "owner", "owner", "Clean up pins", vec![], None, None);
    save_room(&root, &bloated, None).unwrap();

    // load_all_rooms prunes bloated pins to HQ cap (3) and persists cleaned JSON.
    let loaded = load_all_rooms(&root);
    let hq = loaded.get(HQ_ROOM).unwrap();
    let active_ids: Vec<&str> = hq.active_key_points().iter().map(|k| k.id.as_str()).collect();
    assert_eq!(active_ids, vec!["D4", "D5", "D6"]);
    for old_id in ["D1", "D2", "D3"] {
        let kp = hq.key_points.iter().find(|k| k.id == old_id).unwrap();
        assert!(kp.resolved && kp.resolved_by.as_deref() == Some("auto-cap"));
    }

    // Seed bloated non-HQ room (7 active pins) in project mirror and load via load_rooms_with_fallback.
    let mut bloated_proj = ChatRoom::new("proj-app", "#app", Some("app".into()));
    for i in 1..=7u64 {
        bloated_proj.key_points.push(KeyPoint { id: format!("C{i}"), kind: KeyPointKind::Constraint, text: format!("Spec #{i}"), author: "Nam".into(), refs: vec![], seq: i, resolved: false, resolved_by: None });
    }
    bloated_proj.append(8, "owner", "You", "owner", "owner", "Status?", vec![], None, None);
    save_room(&project_dir.join(".bytehive"), &bloated_proj, None).unwrap();

    let mut via_fallback = load_rooms_with_fallback(&root, &[project_dir.to_string_lossy().to_string()], &["app".into()]);
    let proj = via_fallback.get_mut("proj-app").unwrap();
    let proj_ids: Vec<&str> = proj.active_key_points().iter().map(|k| k.id.as_str()).collect();
    assert_eq!(proj_ids, vec!["C3", "C4", "C5", "C6", "C7"]);

    // Verify updated delta footer shows live pin usage, mentions resolvePin/resolvePins, and stops nudging pinKind=...
    let delta = proj.take_delta_for("p-ana", Some("app")).unwrap();
    assert!(delta.contains("Pins (5/5)"), "footer must show live pin count/cap: {delta}");
    assert!(delta.contains("resolvePin/resolvePins"), "footer must remind clearing finished pins: {delta}");
    assert!(!delta.contains("pinKind=..."), "footer must no longer nudge routine pinKind usage: {delta}");

    // Verify harness laws contain strict PIN DISCIPLINE rules.
    assert!(crate::company::laws::COMPANY_COMMON.contains("PIN DISCIPLINE"));
    assert!(crate::company::laws::COMPANY_COMMON.contains("resolvePins"));
}

#[test]
fn dm_hides_legacy_kanban_entries_and_emits_conversational_dm_delta_hint() {
    let mut dm = ChatRoom::new("dm-p-ana", "@Ana", Some("app".into()));
    assert!(dm.is_dm() && is_dm_room("dm-p-ana") && !is_dm_room("proj-app"));
    dm.append(1, "p-qa", "An", "kanban", "handoff", "[Kanban Review Needed · T-0001] check", vec![], None, None);
    dm.append(2, "p-qa", "An", "kanban", "verdict", "[Kanban Approved · T-0001] ok", vec![], None, None);
    assert!(dm.visible_messages().is_empty(), "legacy kanban logs must stay hidden in 1-1 DMs");
    assert!(dm.take_delta_for("p-ana", Some("app")).is_none(), "hidden kanban logs must not generate DM deltas");

    dm.append(3, "owner", "You", "owner", "owner", "Chao Ana, tinh hinh toi dau roi?", vec![], None, None);
    let vis = dm.visible_messages();
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].seq, 3);
    assert!(is_dm_visible("dm-p-ana", &vis[0]));
    assert!(!is_dm_visible("dm-p-ana", &dm.messages[0]));
    assert!(is_dm_visible("proj-app", &dm.messages[0]));

    let delta = dm.take_delta_for("p-ana", Some("app")).expect("owner DM message must produce delta");
    assert!(delta.contains("Chao Ana, tinh hinh toi dau roi?"));
    assert!(!delta.contains("Kanban Review Needed") && !delta.contains("Kanban Approved"));
    assert!(delta.contains("Private 1-1 DM: reply naturally in the owner's language via room_post(room=\"dm-p-ana\", text=..., notify=[])"));
    assert!(!delta.contains('\u{2014}') && !delta.contains('\u{2013}'));
}
