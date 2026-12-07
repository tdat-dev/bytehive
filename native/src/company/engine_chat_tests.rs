//! Phase 2A engine integration tests: CEO DM vs #team-hq isolation, custom `ch-*` channels,
//! zero-leak `fleet_send`, silent `notify: []`, and feedback-survey auto-dismissal.

use super::super::chat::HQ_ROOM;
use super::super::types::FOUNDER_ID;
use super::harness::*;

/// Builds an isolated Engine + Fake host rooted in a fresh temp project folder so tests
/// never inherit stale rooms from host paths like `D:\a` or `D:\b`.
fn isolated_t() -> (tempfile::TempDir, String, T) {
    let proj = tempfile::tempdir().unwrap();
    let dir = proj.path().to_string_lossy().to_string();
    let mut fake = Fake::new();
    fake.projects = vec![project(&dir)];
    fake.active = Some(dir.clone());
    let mut t = T::with(fake);
    t.founder_up(&dir);
    (proj, dir, t)
}

#[test]
fn dm_founder_wakes_only_ceo_and_stays_isolated_from_team_hq() {
    let (_proj, _dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let dev_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == dev_id).unwrap().name.clone();
    t.host.typed.clear();

    // Private CEO DM (`dm-founder`) must wake ONLY Founder even if prose mentions a specialist.
    t.e.post_owner_chat(&mut t.host, "dm-founder", Some(&fid), &format!("Private check about @{dev_name}"), None).unwrap();
    assert_eq!(t.host.typed.len(), 1);
    assert_eq!(t.host.typed[0].0, FOUNDER_ID);
    assert!(t.host.typed[0].1.contains("#dm-founder"));

    let view = t.e.view();
    assert!(view.rooms.get("dm-founder").is_some_and(|r| r.messages.len() == 1));
    assert!(view.rooms.get(HQ_ROOM).is_none_or(|r| r.messages.is_empty()), "dm-founder must never bleed into #team-hq");
}

#[test]
fn custom_channel_crud_and_member_scoped_wake_ignore_non_members() {
    let (_proj, dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let qa_id = t.e.hire_specialist(&mut t.host, "qa", "agy", Some(&fid)).unwrap();
    let now = t.host.now;
    for pid in [&dev_id, &qa_id] {
        t.host.add_seat(pid, pid, &dir, SeatView { running: true, at_prompt: true, spawned_at: Some(now - 60_000), ..SeatView::default() });
    }
    let qa_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == qa_id).unwrap().name.clone();

    // Channel with ONLY dev_id (neither CEO nor QA is a member).
    let ch = t.e.create_channel(&mut t.host, "Backend Ops", "API", Some(fid.clone()), vec![dev_id.clone()]).unwrap();
    assert_eq!(ch.id, "ch-backend-ops");
    t.host.typed.clear();

    // Posting `@channel` or mentioning non-member `@CEO`/`@qa` wakes ONLY dev_id.
    t.e.post_owner_chat(&mut t.host, &ch.id, Some(&fid), &format!("@channel ping @{qa_name} @CEO"), None).unwrap();
    assert_eq!(t.host.typed.len(), 1);
    assert_eq!(t.host.typed[0].0, dev_id);

    // Rename, update members, archive, and verify persistence on view.
    let renamed = t.e.rename_channel(&mut t.host, &ch.id, "Platform Ops", Some("Infra")).unwrap();
    assert_eq!(renamed.name, "Platform Ops");
    t.e.update_channel_members(&mut t.host, &ch.id, vec![dev_id.clone(), qa_id.clone()]).unwrap();
    t.e.archive_channel(&mut t.host, &ch.id, true).unwrap();
    assert!(t.e.view().channels.iter().find(|c| c.id == ch.id).unwrap().archived);
    assert!(t.e.delete_channel(&mut t.host, &ch.id).unwrap());
    assert!(t.e.view().channels.iter().all(|c| c.id != ch.id));
}

#[test]
fn internal_fleet_send_never_leaks_into_team_hq_and_silent_room_post_wakes_nobody() {
    let (_proj, dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let dev_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == dev_id).unwrap().name.clone();
    let now = t.host.now;
    t.host.add_seat(&dev_id, &dev_name, &dir, SeatView { running: true, at_prompt: true, spawned_at: Some(now - 60_000), ..SeatView::default() });
    t.host.typed.clear();

    // 1. Internal fleet_send (`type: "message"`) goes strictly terminal-to-terminal, NOT #team-hq.
    t.request(serde_json::json!({"type": "message", "ts": 10, "from": "founder", "to": dev_name, "message": "internal ping"}));
    assert_eq!(t.host.typed.len(), 1);
    assert_eq!(t.host.typed[0].0, dev_id);
    assert!(t.e.view().rooms.get(HQ_ROOM).is_none_or(|r| r.messages.is_empty()), "fleet_send must not leak into #team-hq");

    // 2. Silent FYI room_post with explicit `notify: []` suppresses prose `@mentions`.
    t.host.typed.clear();
    t.request(serde_json::json!({"type": "room-post", "ts": 20, "from": dev_id, "room": "team-hq", "text": "FYI @CEO status logged", "notify": []}));
    assert!(t.host.typed.is_empty(), "explicit notify:[] must wake 0 agents even when prose mentions @CEO");
    assert_eq!(t.e.view().rooms.get(HQ_ROOM).map(|r| r.messages.len()), Some(1));
}

#[test]
fn feedback_survey_is_auto_dismissed_and_delivers_once_prompt_is_ready() {
    let (_proj, _dir, mut t) = isolated_t();
    t.host.survey = true;
    t.give("ship phase 2a").unwrap();

    // Must not type into an active feedback survey; instead auto-dismisses it once.
    assert!(t.host.typed.is_empty());
    assert_eq!(t.host.dismissed, vec!["founder".to_string()]);
    assert_eq!(t.e.waiting().len(), 1);

    // Once survey clears and prompt is ready, the queued wake delivers cleanly.
    t.host.survey = false;
    t.advance(STEP);
    assert_eq!(t.host.typed.len(), 1);
    assert!(t.host.typed[0].1.contains("JOB J-0001"));
    assert!(t.e.waiting().is_empty());
}

#[test]
fn dm_room_post_never_wakes_or_leaks_private_transcript_to_third_party() {
    let (_proj, dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let qa_id = t.e.hire_specialist(&mut t.host, "qa", "agy", Some(&fid)).unwrap();
    let dev_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == dev_id).unwrap().name.clone();
    let qa_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == qa_id).unwrap().name.clone();
    let now = t.host.now;
    for (pid, name) in [(&dev_id, &dev_name), (&qa_id, &qa_name)] {
        t.host.add_seat(pid, name, &dir, SeatView { running: true, at_prompt: true, spawned_at: Some(now - 60_000), ..SeatView::default() });
    }
    t.host.typed.clear();

    // 1. CEO replies in private `dm-founder` mentioning `@dev` with notify omitted -> must NOT wake dev!
    t.request(serde_json::json!({"type": "room-post", "ts": 10, "from": "founder", "room": "dm-founder", "text": format!("I will check with @{dev_name} privately")}));
    assert!(t.host.typed.is_empty(), "omitted notify in dm-founder must never wake third-party @{dev_name}");

    // 2. CEO replies in private `dm-founder` with explicit `notify: [dev_name]` -> STILL must NOT leak dm-founder!
    t.request(serde_json::json!({"type": "room-post", "ts": 11, "from": "founder", "room": "dm-founder", "text": "Confidential note", "notify": [dev_name]}));
    assert!(t.host.typed.is_empty(), "explicit notify in dm-founder must never wake third-party");

    // 3. CEO posts in `dm-<dev_id>` mentioning `@qa` -> wakes ONLY `dev_id`, never third-party `qa_id`.
    let dm_dev = format!("dm-{dev_id}");
    t.request(serde_json::json!({"type": "room-post", "ts": 12, "from": "founder", "room": dm_dev, "text": format!("@{dev_name} check @{qa_name}'s report")}));
    assert_eq!(t.host.typed.len(), 1);
    assert_eq!(t.host.typed[0].0, dev_id);
}

#[test]
fn kanban_review_wakes_qa_without_leaking_to_team_hq_and_prunes_expired_done() {
    let (_proj, dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let qa_id = t.e.hire_specialist(&mut t.host, "qa", "agy", Some(&fid)).unwrap();
    let now = t.host.now;
    for pid in [&dev_id, &qa_id] {
        t.host.add_seat(pid, pid, &dir, SeatView { running: true, at_prompt: true, spawned_at: Some(now - 60_000), ..SeatView::default() });
    }
    t.host.typed.clear();

    // Agent creates a company-grade task via MCP request, starts it, and submits for review
    t.request(serde_json::json!({
        "type": "task-create", "ts": now, "from": dev_id,
        "title": "Build per-agent Kanban engine", "deliverable": "kanban.rs", "scope": "company/kanban"
    }));
    let tid = t.e.view().kanban[0].id.clone();
    t.request(serde_json::json!({"type": "task-transition", "ts": now + 1, "from": dev_id, "taskId": tid, "action": "start"}));
    t.request(serde_json::json!({"type": "task-transition", "ts": now + 2, "from": dev_id, "taskId": tid, "action": "submit_review", "note": "Tests green"}));

    // Must wake floor QA (`qa_id`) and NEVER leak into #team-hq or any 1-1 DM room!
    assert_eq!(t.host.typed.len(), 1);
    assert_eq!(t.host.typed[0].0, qa_id);
    for rid in [HQ_ROOM.to_string(), format!("dm-{qa_id}"), format!("dm-{dev_id}"), format!("dm-{FOUNDER_ID}")] {
        assert!(t.e.view().rooms.get(&rid).is_none_or(|r| r.messages.is_empty()), "kanban review must never leak into {rid}");
    }

    // QA rejects -> wakes dev_id to fix without polluting DM rooms
    t.host.typed.clear();
    t.request(serde_json::json!({"type": "task-transition", "ts": now + 3, "from": qa_id, "taskId": tid, "action": "reject", "note": "Add boundary test"}));
    assert_eq!(t.host.typed.len(), 1);
    assert_eq!(t.host.typed[0].0, dev_id);
    assert_eq!(t.e.view().kanban[0].status, super::super::kanban::TaskStatus::Doing);
    assert!(t.e.view().rooms.get(&format!("dm-{dev_id}")).is_none_or(|r| r.messages.is_empty()));

    // Dev re-submits, QA approves -> Done without DM mirroring, then auto-pruned after 25h on tick
    t.request(serde_json::json!({"type": "task-transition", "ts": now + 4, "from": dev_id, "taskId": tid, "action": "submit_review"}));
    t.request(serde_json::json!({"type": "task-transition", "ts": now + 5, "from": qa_id, "taskId": tid, "action": "approve", "note": "Verified"}));
    assert_eq!(t.e.view().kanban[0].status, super::super::kanban::TaskStatus::Done);
    assert!(t.e.view().rooms.get(&format!("dm-{dev_id}")).is_none_or(|r| r.messages.is_empty()));

    t.host.now += 25 * 3_600_000;
    t.e.tick(&mut t.host);
    assert!(t.e.view().kanban.is_empty(), "Done task past 24h TTL must auto-prune on tick");
}

#[test]
fn engine_model_effort_persists_sanitizes_on_cli_switch_and_inherits_on_hire() {
    let (_proj, _dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();

    // 1. Set CEO to Claude + opus + max, verify persisted on Founder & Founder role.
    t.e.set_person_cli(&mut t.host, "founder", "claude").unwrap();
    t.e.set_person_model_effort(&mut t.host, "founder", Some("opus"), Some("max")).unwrap();
    let ceo = t.e.view().company.unwrap().people.into_iter().find(|p| p.id == "founder").unwrap();
    assert_eq!(ceo.model.as_deref(), Some("opus"));
    assert_eq!(ceo.effort.as_deref(), Some("max"));

    // 2. Switch CEO from Claude -> Codex -> clears incompatible opus model AND unsupported max effort!
    t.e.set_person_cli(&mut t.host, "founder", "codex").unwrap();
    let ceo = t.e.view().company.unwrap().people.into_iter().find(|p| p.id == "founder").unwrap();
    assert_eq!(ceo.cli, "codex");
    assert_eq!(ceo.model, None);
    assert_eq!(ceo.effort, None);

    // 3. Apply team-wide config (agy + gemini-4-neon-high + high) and verify role + newly hired person inherit it.
    t.e.set_team_ai_config(&mut t.host, "agy", Some("gemini-4-neon-high"), Some("high")).unwrap();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let dev = t.e.view().company.unwrap().people.into_iter().find(|p| p.id == dev_id).unwrap();
    assert_eq!(dev.cli, "agy");
    assert_eq!(dev.model.as_deref(), Some("gemini-4-neon-high"));
    assert_eq!(dev.effort.as_deref(), Some("high"));

    // 4. MCP team_hire with explicit model/effort & deep 4-pillar Role Pack creates role + skills + person.
    let deep_prompt = super::super::role_factory::tests::strong_prompt();
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 999,
        "from": "founder",
        "role": "security-auditor",
        "title": "Security Auditor",
        "department": "Security",
        "prompt": deep_prompt,
        "handoffTemplate": "## Summary\n- Findings & severity\n## Verification\n- Repro steps & checks",
        "skills": [{"name": "threat-model", "content": "# Threat Model\nEnumerate trust boundaries, input validation, and authz invariants."}],
        "cli": "codex",
        "model": "gpt-5.4",
        "effort": "xhigh",
        "floor": fid
    }));
    let sec = t.e.view().company.unwrap().people.into_iter().find(|p| p.role == "security-auditor").unwrap();
    assert_eq!(sec.cli, "codex");
    assert_eq!(sec.model.as_deref(), Some("gpt-5.4"));
    assert_eq!(sec.effort.as_deref(), Some("xhigh"));
    assert!(t.root().join("roles/security-auditor/skills/threat-model/SKILL.md").is_file());

    // 5. Specialist reset to Default (CLI) when their Role Pack has a default persists "default" sentinel
    // so effective() resolves to (None, None) instead of falling back to the Role Pack's model/effort!
    t.e.set_person_model_effort(&mut t.host, &dev_id, None, None).unwrap();
    let v = t.e.view();
    let dev_reset = v.company.as_ref().unwrap().people.iter().find(|p| p.id == dev_id).unwrap();
    let dev_role = v.roles.iter().find(|r| r.id == "developer").unwrap();
    assert_eq!(dev_role.model.as_deref(), Some("gemini-4-neon-high"));
    assert_eq!(dev_role.effort.as_deref(), Some("high"));
    assert_eq!(dev_reset.model.as_deref(), Some("default"));
    assert_eq!(dev_reset.effort.as_deref(), Some("default"));
    assert_eq!(
        super::super::models::CliModelCatalog::effective(
            dev_reset.model.as_deref(),
            dev_reset.effort.as_deref(),
            dev_role.model.as_deref(),
            dev_role.effort.as_deref(),
        ),
        (None, None)
    );

    // 6. Specialist switching CLI from agy (role default gemini-4-neon-high/high) -> codex also never falls back to role model.
    t.e.set_person_cli(&mut t.host, &dev_id, "codex").unwrap();
    let v2 = t.e.view();
    let dev_codex = v2.company.as_ref().unwrap().people.iter().find(|p| p.id == dev_id).unwrap();
    assert_eq!(dev_codex.cli, "codex");
    assert_eq!(
        super::super::models::CliModelCatalog::effective(
            dev_codex.model.as_deref(),
            dev_codex.effort.as_deref(),
            dev_role.model.as_deref(),
            dev_role.effort.as_deref(),
        ),
        (None, None)
    );
}

#[test]
fn role_pack_factory_rejects_stubs_and_upgrades_existing_role_without_duplicating_person() {
    let (_proj, _dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();

    // 1. Shallow stub role via team_hire is rejected and never saved to roles/ or company.json.
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 100,
        "from": "founder",
        "role": "lazy-role",
        "title": "Lazy Role",
        "department": "Ops",
        "prompt": "Just do stuff quickly.",
        "floor": fid
    }));
    assert!(!t.root().join("roles/lazy-role/role.json").exists());
    assert!(!t.e.view().company.unwrap().people.iter().any(|p| p.role == "lazy-role"));

    // 2. Deep 4-pillar role with skills succeeds and creates 1 specialist + SKILL.md.
    let prompt_v1 = super::super::role_factory::tests::strong_prompt();
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 101,
        "from": "founder",
        "role": "growth-analyst",
        "title": "Growth Analyst",
        "department": "Growth",
        "prompt": prompt_v1,
        "handoffTemplate": "## Summary\n- Metrics & findings\n## Verification\n- Queries reconciled",
        "skills": [{"name": "funnel-audit", "content": "# Funnel Audit\nVerify each conversion stage against raw event logs."}],
        "cli": "agy",
        "floor": fid
    }));
    assert_eq!(t.e.view().company.unwrap().people.iter().filter(|p| p.role == "growth-analyst").count(), 1);
    assert!(t.root().join("roles/growth-analyst/skills/funnel-audit/SKILL.md").is_file());

    // 3. updateExisting=true upgrades skills + prompt in place WITHOUT duplicating the person!
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 102,
        "from": "founder",
        "role": "growth-analyst",
        "updateExisting": true,
        "skills": [{"name": "cohort-retention", "content": "# Cohort Retention\nCompute D1/D7/D30 retention curves per acquisition cohort."}],
        "floor": fid
    }));
    assert_eq!(t.e.view().company.unwrap().people.iter().filter(|p| p.role == "growth-analyst").count(), 1);
    assert!(t.root().join("roles/growth-analyst/skills/cohort-retention/SKILL.md").is_file());
    assert!(!t.root().join("roles/growth-analyst/skills/funnel-audit").exists());

    // 4. Upgrading role CLI (agy -> codex) via updateExisting clears stale session and preserves None inheritance of new role model.
    {
        let p = t.e.state_mut().company.people.iter_mut().find(|p| p.role == "growth-analyst").unwrap();
        p.session = Some("old-agy-sess".into());
        p.model = None;
        p.effort = None;
    }
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 103,
        "from": "founder",
        "role": "growth-analyst",
        "updateExisting": true,
        "cli": "codex",
        "floor": fid
    }));
    let upgraded = t.e.view().company.unwrap().people.into_iter().find(|p| p.role == "growth-analyst").unwrap();
    assert_eq!(upgraded.cli, "codex");
    assert_eq!(upgraded.session, None, "CLI change must clear stale session");
    assert_eq!(upgraded.model, None, "omitted model must stay None to inherit role default (not 'default')");

    // 5. Team Studio save_role_pack_with_skills switching CLI (codex -> claude) clears session and sanitizes incompatible overrides.
    {
        let p = t.e.state_mut().company.people.iter_mut().find(|p| p.role == "growth-analyst").unwrap();
        p.session = Some("old-codex-sess".into());
        p.model = Some("gpt-5.4".into());
        p.effort = Some("high".into());
    }
    let mut role_edit = t.e.view().roles.into_iter().find(|r| r.id == "growth-analyst").unwrap();
    role_edit.cli = "claude".into();
    role_edit.model = Some("sonnet".into());
    role_edit.effort = Some("medium".into());
    t.e.save_role_pack_with_skills(&mut t.host, role_edit, &[]).unwrap();
    let after = t.e.view().company.unwrap().people.into_iter().find(|p| p.role == "growth-analyst").unwrap();
    assert_eq!(after.cli, "claude");
    assert_eq!(after.session, None);
    assert_eq!(after.model, None, "incompatible gpt-5.4 cleared to None so it inherits role sonnet");
    assert_eq!(after.effort.as_deref(), Some("high"), "compatible effort preserved");
}

#[test]
fn engine_room_post_enforces_pin_caps_normalizes_text_dedups_and_updates_delta_footer() {
    let (_proj, dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let dev_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == dev_id).unwrap().name.clone();
    let now = t.host.now;
    t.host.add_seat(&dev_id, &dev_name, &dir, SeatView { running: true, at_prompt: true, spawned_at: Some(now - 60_000), ..SeatView::default() });
    t.host.typed.clear();

    // 1. Posting 5 pins to #team-hq caps active pins at 3 (auto-resolving oldest 2 with "auto-cap").
    for i in 1..=5u64 {
        t.request(serde_json::json!({
            "type": "room-post",
            "ts": 100 + i,
            "from": "founder",
            "room": HQ_ROOM,
            "text": format!("Update #{i}"),
            "notify": [],
            "pinKind": "constraint",
            "pinText": format!("HQ constraint #{i}")
        }));
    }
    let hq = t.e.view().rooms.get(HQ_ROOM).unwrap().clone();
    let active_hq: Vec<&str> = hq.active_key_points().iter().map(|k| k.id.as_str()).collect();
    assert_eq!(active_hq, vec!["C3", "C4", "C5"]);
    assert_eq!(hq.key_points[0].resolved_by.as_deref(), Some("auto-cap"));
    assert_eq!(hq.key_points[1].resolved_by.as_deref(), Some("auto-cap"));

    // 2. Duplicate pin (case/whitespace variation) deduplicates without evicting C3,
    //    and waking a specialist delivers the updated delta footer (Pins 3/3, no pinKind=... nudge).
    t.host.typed.clear();
    t.request(serde_json::json!({
        "type": "room-post",
        "ts": 200,
        "from": "founder",
        "room": HQ_ROOM,
        "text": format!("@{dev_name} confirm constraint"),
        "notify": [dev_name],
        "pinKind": "constraint",
        "pinText": "  hq   constraint\n#4 "
    }));
    let hq2 = t.e.view().rooms.get(HQ_ROOM).unwrap().clone();
    assert_eq!(hq2.active_key_points().iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), vec!["C3", "C4", "C5"]);
    assert_eq!(t.host.typed.len(), 1);
    let delivered = &t.host.typed[0].1;
    assert!(delivered.contains("Pins (3/3)"), "delta footer must report live HQ pin count/cap: {delivered}");
    assert!(delivered.contains("resolvePin/resolvePins"));
    assert!(!delivered.contains("pinKind=..."));

    // 3. Project room allows 5 active pins and clamps multiline Vietnamese pinText to <=160 chars.
    let proj_room = format!("proj-{fid}");
    let long_vn = format!("Chốt kiến trúc:\n{}", "Giữ module gọn nhẹ, không tạo file khổng lồ, ưu tiên kiểm thử tự động. ".repeat(4));
    for i in 1..=6u64 {
        let ptext = if i == 6 { long_vn.clone() } else { format!("Project rule #{i}") };
        t.request(serde_json::json!({
            "type": "room-post",
            "ts": 300 + i,
            "from": dev_id,
            "room": proj_room,
            "text": format!("msg {i}"),
            "notify": [],
            "pinKind": "decision",
            "pinText": ptext
        }));
    }
    let proj = t.e.view().rooms.get(&proj_room).unwrap().clone();
    let active_proj: Vec<&str> = proj.active_key_points().iter().map(|k| k.id.as_str()).collect();
    assert_eq!(active_proj, vec!["D2", "D3", "D4", "D5", "D6"]);
    let d6 = proj.active_key_points().into_iter().find(|k| k.id == "D6").unwrap();
    assert!(!d6.text.contains('\n'));
    assert!(d6.text.ends_with('…'));
    assert!(d6.text.chars().count() <= super::super::chat::MAX_PIN_TEXT_CHARS);
}

#[test]
fn active_rooms_strictly_scopes_dm_and_channel_turns_and_clears_on_reply_or_idle() {
    let (_proj, dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let dev_id = t.e.hire_specialist(&mut t.host, "developer", "agy", Some(&fid)).unwrap();
    let dev_name = t.e.view().company.unwrap().people.iter().find(|p| p.id == dev_id).unwrap().name.clone();
    let now = t.host.now;
    t.host.add_seat(&dev_id, &dev_name, &dir, SeatView { running: true, at_prompt: true, spawned_at: Some(now - 60_000), ..SeatView::default() });
    t.host.typed.clear();

    // 1. Owner posts in private CEO DM (`dm-founder`) -> CEO's active_room is strictly `dm-founder`.
    t.e.post_owner_chat(&mut t.host, "dm-founder", Some(&fid), "Private CEO check", None).unwrap();
    let view = t.e.view();
    assert_eq!(view.active_rooms.get(FOUNDER_ID).map(String::as_str), Some("dm-founder"));
    assert_eq!(view.active_rooms.get(&dev_id), None);

    // 2. When CEO replies in `dm-founder`, CEO's active_room clears immediately.
    t.request(serde_json::json!({
        "type": "room-post",
        "ts": 500,
        "from": FOUNDER_ID,
        "room": "dm-founder",
        "text": "Got it privately.",
        "notify": []
    }));
    assert_eq!(t.e.view().active_rooms.get(FOUNDER_ID), None, "replying must clear sender active_room");

    // 3. CEO posts in `proj-<fid>` waking `@dev` -> dev's active_room is strictly `proj-<fid>`.
    let proj_room = format!("proj-{fid}");
    t.request(serde_json::json!({
        "type": "room-post",
        "ts": 600,
        "from": FOUNDER_ID,
        "room": proj_room,
        "text": format!("@{dev_name} check build"),
        "notify": [dev_name]
    }));
    assert_eq!(t.e.view().active_rooms.get(&dev_id).map(String::as_str), Some(proj_room.as_str()));
    assert_eq!(t.e.view().active_rooms.get(FOUNDER_ID), None);

    // 4. Once dev's seat returns to idle prompt past the grace window, tick() prunes stale active_room.
    t.host.now += 5_000;
    t.e.tick(&mut t.host);
    assert_eq!(t.e.view().active_rooms.get(&dev_id), None, "idle seat past grace window must clear active_room");
}

#[test]
fn team_hire_update_existing_clears_mcp_servers_only_when_explicit_empty_array_passed() {
    let (_proj, _dir, mut t) = isolated_t();
    let fid = t.e.view().company.unwrap().floors[0].id.clone();
    let prompt = super::super::role_factory::tests::strong_prompt();

    // 1. Create a role with playwright + stitch attached.
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 700,
        "from": FOUNDER_ID,
        "role": "web-growth",
        "title": "Web Growth",
        "department": "Growth",
        "prompt": prompt,
        "handoffTemplate": "## Summary\n- Campaign metrics\n## Verification\n- Live Chrome checks",
        "mcpServers": ["playwright", "stitch"],
        "cli": "claude",
        "floor": fid
    }));
    let r1 = t.e.view().roles.into_iter().find(|r| r.id == "web-growth").unwrap();
    assert_eq!(r1.mcp_servers, vec!["playwright", "stitch"]);

    // 2. Omitting mcpServers on updateExisting=true preserves the existing list.
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 701,
        "from": FOUNDER_ID,
        "role": "web-growth",
        "updateExisting": true,
        "title": "Web Growth Strategist",
        "floor": fid
    }));
    let r2 = t.e.view().roles.into_iter().find(|r| r.id == "web-growth").unwrap();
    assert_eq!(r2.title, "Web Growth Strategist");
    assert_eq!(r2.mcp_servers, vec!["playwright", "stitch"]);

    // 3. Explicit mcpServers: [] on updateExisting=true clears the list in memory and on disk.
    t.request(serde_json::json!({
        "type": "hire-staff",
        "ts": 702,
        "from": FOUNDER_ID,
        "role": "web-growth",
        "updateExisting": true,
        "mcpServers": [],
        "floor": fid
    }));
    let r3 = t.e.view().roles.into_iter().find(|r| r.id == "web-growth").unwrap();
    assert!(r3.mcp_servers.is_empty(), "explicit [] must clear mcp_servers: {:?}", r3.mcp_servers);
    let persisted = super::super::roles::load(&t.root()).unwrap().into_iter().find(|r| r.id == "web-growth").unwrap();
    assert!(persisted.mcp_servers.is_empty(), "persisted role.json must have empty mcp_servers");
}
