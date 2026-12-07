use super::*;
use crate::company::laws::{COMPANY_COMMON, FOUNDER_LAWS, LEAD_LAWS, STAFF_LAWS};
use crate::company::types::{FOUNDER_ID, Floor, Look};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::PathBuf;

fn look() -> Look {
    Look { shirt: "#fff".into(), hair: "#000".into(), prop: "none".into(), ..Default::default() }
}

fn role() -> RoleDef {
    RoleDef {
        id: "marketing".into(),
        title: "Marketing".into(),
        department: "Marketing".into(),
        rank: Rank::Staff,
        cli: "claude".into(),
        model: None,
        effort: None,
        deny_tools: vec![],
        look: look(),
        prompt: "You are the marketer.".into(),
        skills: vec!["campaign-brief".into()],
        mcp_servers: vec![],
        writable_paths: vec![],
        handoff_template: None,
        memory: None,
    }
}

fn person() -> Person {
    Person {
        id: "p1".into(),
        name: "Vy".into(),
        role: "marketing".into(),
        rank: Rank::Staff,
        floor: Some("gcare".into()),
        boss: Some(FOUNDER_ID.into()),
        cli: "claude".into(),
        model: None,
        effort: None,
        look: look(),
        session: None,
        worktree: None,
        branch: None,
        extra: Map::new(),
    }
}

fn company() -> Company {
    let mut c = Company::empty();
    c.floors = vec![Floor { id: "gcare".into(), dir: "D:\\gcare".into(), name: "gcare".into(), extra: Map::new() }];
    c.people.push(person());
    c
}

fn files(plugin: Option<&str>, settings: Option<&str>) -> PersonFiles {
    PersonFiles { prompt: "f".into(), mcp: "m".into(), plugin: plugin.map(PathBuf::from), settings: settings.map(PathBuf::from) }
}

// composePrompt

#[test]
fn compose_prompt_puts_the_ranks_laws_the_role_and_the_persons_place_in_one_prompt() {
    let text = compose_prompt(&person(), &role(), &company());
    for part in [STAFF_LAWS, "You are the marketer.", "Vy", "Founder", "gcare"] {
        assert!(text.contains(part), "{part}");
    }
    assert!(text.contains("Your name is Vy. Your role is Marketing (Marketing). You report to Founder. You work on the gcare project floor."), "{text}");
}

#[test]
fn compose_prompt_picks_the_laws_by_rank() {
    let lead = Person { rank: Rank::Lead, ..person() };
    assert!(compose_prompt(&lead, &role(), &company()).contains(LEAD_LAWS));
    let founder = Person { rank: Rank::Founder, floor: None, boss: None, ..person() };
    let text = compose_prompt(&founder, &role(), &company());
    assert!(text.contains(FOUNDER_LAWS));
    assert!(text.contains("You answer only to the person who owns the company.\n\n"), "{text}");
}

#[test]
fn compose_prompt_gives_each_rank_its_laws_first() {
    for (rank, laws) in [(Rank::Founder, FOUNDER_LAWS), (Rank::Lead, LEAD_LAWS), (Rank::Staff, STAFF_LAWS)] {
        let text = compose_prompt(&Person { rank, ..person() }, &role(), &company());
        assert!(text.starts_with(&format!("{laws}\n\n")));
        assert!(laws.starts_with(COMPANY_COMMON));
    }
    // A rank a newer build wrote gets the fewest rights.
    let other = Person { rank: Rank::Other("intern".into()), ..person() };
    assert!(compose_prompt(&other, &role(), &company()).starts_with(STAFF_LAWS));
}

#[test]
fn compose_prompt_does_not_tell_a_member_to_wait_for_the_users_approval() {
    assert!(!STAFF_LAWS.to_lowercase().contains("wait for the user"));
}

#[test]
fn the_founders_laws_say_a_new_role_goes_in_the_plan_for_the_owner_to_read() {
    assert!(FOUNDER_LAWS.contains("newRoles"));
    assert!(!FOUNDER_LAWS.contains("role_propose"));
}

#[test]
fn what_the_founder_is_told_about_open_jobs_says_company_status_and_mission_status() {
    assert!(FOUNDER_LAWS.contains("company_status"));
    assert!(FOUNDER_LAWS.contains("mission_status"));
}

#[test]
fn what_the_founder_is_told_about_a_job_with_nothing_to_do_says_to_tell_the_owner_with_job_finish() {
    let at = FOUNDER_LAWS.find("needs no work").unwrap();
    assert!(FOUNDER_LAWS[at..].contains("job_finish"));
}

#[test]
fn what_a_specialist_is_told_includes_stage_submit_and_team_post() {
    assert!(STAFF_LAWS.contains("stage_submit"));
    assert!(STAFF_LAWS.contains("team_post"));
    assert!(STAFF_LAWS.contains("stage_verdict"));
}

// founderFolder

#[test]
fn founder_folder_is_the_active_project() {
    assert_eq!(founder_folder(Some(Some("D:\\b")), &[Some("D:\\a"), Some("D:\\b")]).as_deref(), Some("D:\\b"));
}

#[test]
fn founder_folder_is_the_first_open_project_with_a_folder_when_the_active_one_has_none() {
    assert_eq!(founder_folder(Some(None), &[None, Some("D:\\a"), Some("D:\\b")]).as_deref(), Some("D:\\a"));
}

#[test]
fn founder_folder_is_the_first_open_project_with_a_folder_when_none_is_active() {
    assert_eq!(founder_folder(None, &[Some("D:\\a"), Some("D:\\b")]).as_deref(), Some("D:\\a"));
}

#[test]
fn founder_folder_is_nothing_when_no_open_project_has_a_folder() {
    assert_eq!(founder_folder(Some(None), &[None]), None);
    assert_eq!(founder_folder(None, &[]), None);
}

// nodeVerdict

const NEEDS: &str = "ByteHive needs Node.js 22.13 or newer to run the Company.";

fn printed(text: &str, code: Option<i32>) -> NodeVerdict {
    node_verdict(&NodeRun::Printed { printed: text.into(), code })
}

#[test]
fn node_verdict_lets_a_new_enough_node_through() {
    for v in ["v22.13.0", "v22.13.0\r\n", "v22.14.1\n", "v23.0.0", "v24.6.0\r\n", "v100.1.0"] {
        assert_eq!(printed(v, Some(0)), NodeVerdict::Ok, "{v:?}");
    }
}

#[test]
fn node_verdict_refuses_an_old_node_naming_the_version() {
    for (v, found) in [("v22.12.9", "v22.12.9"), ("v22.9.0\r\n", "v22.9.0"), ("v20.19.0\n", "v20.19.0"), ("v18.20.0", "v18.20.0"), ("v9.99.0", "v9.99.0")] {
        assert_eq!(printed(v, Some(0)), NodeVerdict::Refuse(format!("{NEEDS} Found {found}.")), "{v:?}");
    }
}

#[test]
fn node_verdict_says_node_was_not_found_when_the_command_printed_nothing_and_failed() {
    for (v, code) in [("", 1), ("\r\n", 1), ("  ", 9009)] {
        let want = format!("{NEEDS} Node.js was not found. If you just installed it, restart ByteHive.");
        assert_eq!(printed(v, Some(code)), NodeVerdict::Refuse(want), "{v:?} {code}");
    }
}

#[test]
fn node_verdict_does_not_call_node_missing_on_empty_output_without_a_failed_exit() {
    for code in [Some(0), None] {
        let NodeVerdict::Log(text) = printed("", code) else { panic!("{code:?}") };
        assert!(text.contains("printed nothing"), "{text}");
    }
}

#[test]
fn node_verdict_does_not_block_when_the_check_itself_failed_or_timed_out_and_gives_the_reason_to_log() {
    let NodeVerdict::Log(text) = node_verdict(&NodeRun::Failed("node took longer than 30 s".into())) else { panic!() };
    assert!(text.contains("node took longer than 30 s"));
}

#[test]
fn node_verdict_does_not_block_on_an_answer_it_cannot_read() {
    for v in ["'node' is not recognized", "22", "Welcome to nvm"] {
        let NodeVerdict::Log(text) = printed(v, Some(0)) else { panic!("{v}") };
        assert!(text.contains(v), "{text}");
    }
}

#[test]
fn every_rank_is_told_to_keep_out_of_the_owners_claude_files() {
    for laws in [FOUNDER_LAWS, LEAD_LAWS, STAFF_LAWS] {
        assert!(laws.contains("Never save memories or write files outside"), "{laws}");
        assert!(laws.contains("personal Claude memory"), "{laws}");
    }
}

// buildRoleLaunch

#[test]
fn args_pass_the_prompt_file_the_mcp_config_the_plugin_and_env_the_identity() {
    let f = PersonFiles { prompt: "C:\\p\\prompt.md".into(), mcp: "C:\\p\\mcp.json".into(), plugin: Some("C:\\p\\plugin".into()), settings: None };
    assert_eq!(args(&role(), &f), ["--append-system-prompt-file", "C:\\p\\prompt.md", "--mcp-config", "C:\\p\\mcp.json", "--strict-mcp-config", "--plugin-dir", "C:\\p\\plugin"]);
    let home = "C:\\Users\\me";
    let real = std::path::PathBuf::from(store::company_root(home));
    assert_eq!(env(&person(), &real, home), [("BYTEHIVE_AGENT_ID".to_string(), "p1".to_string())]);
}

#[test]
fn args_add_denied_tools_only_when_the_role_has_some_and_skip_an_empty_plugin() {
    let r = RoleDef { deny_tools: vec!["Edit".into(), "Write".into()], ..role() };
    assert_eq!(args(&r, &files(None, None)), ["--append-system-prompt-file", "f", "--mcp-config", "m", "--strict-mcp-config", "--disallowedTools", "Edit,Write"]);
}

#[test]
fn env_names_a_sandbox_root_so_the_mcp_server_reads_the_same_company() {
    let sandbox = std::path::Path::new("D:\\sandbox\\company");
    let e = env(&person(), sandbox, "C:\\Users\\me");
    assert_eq!(e[1], ("BYTEHIVE_COMPANY_ROOT".to_string(), "D:\\sandbox\\company".to_string()));
}

// the Founder's settings

#[test]
fn the_founders_settings_turn_every_hook_off() {
    assert_eq!(serde_json::from_str::<Value>(FOUNDER_SETTINGS).unwrap(), json!({ "disableAllHooks": true }));
}

#[test]
fn the_founders_settings_are_passed_when_given_and_only_then() {
    assert_eq!(args(&role(), &files(None, Some("C:\\p\\settings.json"))), ["--append-system-prompt-file", "f", "--mcp-config", "m", "--strict-mcp-config", "--settings", "C:\\p\\settings.json"]);
    assert!(!args(&role(), &files(None, None)).contains(&"--settings".to_string()));
}

// mcpConfig, pluginManifest

#[test]
fn mcp_config_starts_the_server_the_app_carries_with_node_under_the_name_the_laws_use() {
    let server = "C:\\Program Files\\ByteHive\\mcp-server\\bytehive-mcp.mjs";
    let v: Value = serde_json::from_str(&mcp_config(server)).unwrap();
    assert_eq!(v, json!({ "mcpServers": { "bytehive": { "command": "node", "args": [server] } } }));
}

#[test]
fn plugin_manifest_is_valid_json_with_a_safe_name() {
    let v: Value = serde_json::from_str(&plugin_manifest(&Person { id: "p 1!".into(), ..person() })).unwrap();
    assert_eq!(v["name"], "bytehive-role-p-1");
    assert_eq!(v["version"], "1.0.0");
    let v: Value = serde_json::from_str(&plugin_manifest(&Person { id: "--AB_c".into(), ..person() })).unwrap();
    assert_eq!(v["name"], "bytehive-role-ab-c");
}

// person_files (engine.ts personSpec and refreshFiles)

#[test]
fn person_files_writes_the_prompt_the_mcp_config_and_the_plugin_and_gives_back_where() {
    let root = tempfile::tempdir().unwrap();
    let server = std::path::Path::new("C:\\app\\mcp-server\\bytehive-mcp.mjs");
    let f = person_files(root.path(), &person(), &role(), &company(), server).unwrap();
    let base = root.path().join("people").join("p1");
    assert_eq!((f.prompt.clone(), f.mcp.clone(), f.settings.clone()), (base.join("prompt.md"), base.join("mcp.json"), None));
    assert_eq!(fs::read_to_string(&f.prompt).unwrap(), compose_prompt(&person(), &role(), &company()));
    assert_eq!(fs::read_to_string(&f.mcp).unwrap(), mcp_config("C:\\app\\mcp-server\\bytehive-mcp.mjs"));
    let plugin = f.plugin.clone().unwrap();
    assert_eq!(plugin, base.join("plugin"));
    assert_eq!(fs::read_to_string(plugin.join(".claude-plugin").join("plugin.json")).unwrap(), plugin_manifest(&person()));
    let brief = fs::read_to_string(plugin.join("skills").join("campaign-brief").join("SKILL.md")).unwrap();
    assert!(brief.starts_with("---\nname: "));
    assert!(!base.join("settings.json").exists());
}

#[test]
fn person_files_gives_the_founder_settings_and_no_plugin_without_skills() {
    let root = tempfile::tempdir().unwrap();
    let founder = Company::empty().people[0].clone();
    let r = RoleDef { skills: vec![], rank: Rank::Founder, ..role() };
    let f = person_files(root.path(), &founder, &r, &Company::empty(), std::path::Path::new("s.mjs")).unwrap();
    let settings = f.settings.clone().unwrap();
    assert_eq!(settings, root.path().join("people").join(FOUNDER_ID).join("settings.json"));
    assert_eq!(fs::read_to_string(settings).unwrap(), FOUNDER_SETTINGS);
    assert_eq!(f.plugin, None);
    assert!(args(&r, &f).contains(&"--settings".to_string()));
}

#[test]
fn person_files_reads_the_owners_edited_skill() {
    let root = tempfile::tempdir().unwrap();
    let mine = root.path().join("roles/marketing/skills/campaign-brief");
    fs::create_dir_all(&mine).unwrap();
    fs::write(mine.join("SKILL.md"), "mine").unwrap();
    let f = person_files(root.path(), &person(), &role(), &company(), std::path::Path::new("s.mjs")).unwrap();
    assert_eq!(fs::read_to_string(f.plugin.unwrap().join("skills/campaign-brief/SKILL.md")).unwrap(), "mine");
}

#[test]
fn refresh_files_rewrites_whoever_has_a_role_and_names_what_could_not_be_written() {
    let root = tempfile::tempdir().unwrap();
    let c = company();
    let roles = vec![role()];
    let server = std::path::Path::new("s.mjs");
    // The Founder has no role loaded here, so nothing of theirs is written.
    assert!(refresh_files(root.path(), &c.people, &roles, &c, server).is_empty());
    assert!(root.path().join("people/p1/prompt.md").is_file());
    assert!(!root.path().join("people").join(FOUNDER_ID).exists());
    // A file where Vy's folder should be.
    let blocked = tempfile::tempdir().unwrap();
    fs::write(blocked.path().join("people"), "x").unwrap();
    let failed = refresh_files(blocked.path(), &c.people, &roles, &c, server);
    assert_eq!(failed.len(), 3, "{failed:?}");
    assert!(failed[0].starts_with("Vy's prompt was not updated: "));
    assert!(failed[1].starts_with("Vy's MCP config was not updated: "));
    assert!(failed[2].starts_with("Vy's skills were not updated: "));
}

#[test]
fn compose_prompt_takes_an_empty_boss_or_floor_name_for_none() {
    let mut c = company();
    c.people[0].name = String::new();
    c.floors[0].name = String::new();
    let text = compose_prompt(&person(), &role(), &c);
    assert!(text.contains("Your name is Vy. Your role is Marketing (Marketing). You answer only to the person who owns the company.\n\n"), "{text}");
}

#[test]
fn compose_prompt_includes_role_memory_and_writable_paths() {
    let r = RoleDef {
        writable_paths: vec!["docs/**".into()],
        memory: Some("Always cite file paths.".into()),
        ..role()
    };
    let text = compose_prompt(&person(), &r, &company());
    assert!(text.contains("Writable file scope for your specialty: docs/**"), "{text}");
    assert!(text.contains("Always cite file paths."), "{text}");
}

#[test]
fn mcp_config_for_merges_only_requested_specialist_servers() {
    let mut host = serde_json::Map::new();
    host.insert("playwright".into(), json!({"command": "npx", "args": ["playwright-mcp"]}));
    host.insert("stitch".into(), json!({"command": "npx", "args": ["stitch-mcp"]}));
    host.insert("unused".into(), json!({"command": "npx", "args": ["unused"]}));
    let out: Value = serde_json::from_str(&mcp_config_for("s.mjs", &["playwright".into()], &host)).unwrap();
    let map = out["mcpServers"].as_object().unwrap();
    assert!(map.contains_key("bytehive"));
    assert!(map.contains_key("playwright"));
    assert!(!map.contains_key("stitch"));
    assert!(!map.contains_key("unused"));
}

#[test]
fn cli_launch_supports_codex_and_antigravity_role_packs() {
    let root = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let p = person();
    let r = role();
    let server = std::path::Path::new("C:/bytehive/mcp.mjs");
    let f = person_files(root.path(), &p, &r, &company(), server).unwrap();

    let (codex_args, codex_env) = cli_launch("codex", ws.path().to_str().unwrap(), root.path(), &p, &r, &f, server, "C:\\Users\\t");
    assert!(codex_args.iter().any(|a| a.starts_with("developer_instructions=")), "{codex_args:?}");
    assert!(codex_args.iter().any(|a| a.contains("mcp_servers.bytehive.command")), "{codex_args:?}");
    assert!(codex_args.iter().any(|a| a.contains("BYTEHIVE_COMPANY_ROOT")), "{codex_args:?}");
    assert!(codex_env.iter().any(|(k, v)| k == "BYTEHIVE_AGENT_ID" && v == "p1"));
    assert!(codex_env.iter().any(|(k, _)| k == "BYTEHIVE_COMPANY_ROOT"));

    let (_agy_args, agy_env) = cli_launch("agy", ws.path().to_str().unwrap(), root.path(), &p, &r, &f, server, "C:\\Users\\t");
    assert!(ws.path().join(".agents/rules/bytehive.md").is_file());
    assert!(agy_env.iter().any(|(k, v)| k == "BYTEHIVE_AGENT_ID" && v == "p1"));

    let (_cur_args, cur_env) = cli_launch("cursor", ws.path().to_str().unwrap(), root.path(), &p, &r, &f, server, "C:\\Users\\t");
    assert!(ws.path().join(".cursor/rules/bytehive.mdc").is_file());
    assert!(cur_env.iter().any(|(k, v)| k == "BYTEHIVE_AGENT_ID" && v == "p1"));
    assert!(cur_env.iter().any(|(k, _)| k == "BYTEHIVE_COMPANY_ROOT"));
}

#[test]
fn cli_launch_wires_model_and_effort_with_person_over_role_precedence() {
    let root = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let server = std::path::Path::new("C:/bytehive/mcp.mjs");
    let r = RoleDef { model: Some("sonnet".into()), effort: Some("medium".into()), ..role() };
    let p_inherit = person();
    let f = person_files(root.path(), &p_inherit, &r, &company(), server).unwrap();

    // Inherits role default when person.model/effort are None.
    let (claude_inherit, _) = cli_launch("claude", ws.path().to_str().unwrap(), root.path(), &p_inherit, &r, &f, server, "C:\\Users\\t");
    assert!(claude_inherit.windows(2).any(|w| w == ["--model", "sonnet"]), "{claude_inherit:?}");
    assert!(claude_inherit.windows(2).any(|w| w == ["--effort", "medium"]), "{claude_inherit:?}");

    // Person override wins over role default.
    let p_override = Person { model: Some("opus".into()), effort: Some("max".into()), ..person() };
    let (claude_over, _) = cli_launch("claude", ws.path().to_str().unwrap(), root.path(), &p_override, &r, &f, server, "C:\\Users\\t");
    assert!(claude_over.windows(2).any(|w| w == ["--model", "opus"]), "{claude_over:?}");
    assert!(claude_over.windows(2).any(|w| w == ["--effort", "max"]), "{claude_over:?}");

    // Codex uses --model + -c model_reasoning_effort='...' and clears incompatible claude model/effort.
    let p_codex = Person { cli: "codex".into(), model: Some("gpt-5.4".into()), effort: Some("xhigh".into()), ..person() };
    let (codex_args, _) = cli_launch("codex", ws.path().to_str().unwrap(), root.path(), &p_codex, &role(), &f, server, "C:\\Users\\t");
    assert!(codex_args.windows(2).any(|w| w == ["--model", "gpt-5.4"]), "{codex_args:?}");
    assert!(codex_args.windows(2).any(|w| w == ["-c", "model_reasoning_effort='xhigh'"]), "{codex_args:?}");

    // Antigravity uses --model + --effort.
    let p_agy = Person { cli: "agy".into(), model: Some("gemini-4-neon-high".into()), effort: Some("high".into()), ..person() };
    let (agy_args, _) = cli_launch("agy", ws.path().to_str().unwrap(), root.path(), &p_agy, &role(), &f, server, "C:\\Users\\t");
    assert!(agy_args.windows(2).any(|w| w == ["--model", "gemini-4-neon-high"]), "{agy_args:?}");
    assert!(agy_args.windows(2).any(|w| w == ["--effort", "high"]), "{agy_args:?}");

    // Backward-compatible JSON roundtrip without model/effort fields still deserializes cleanly.
    let legacy = r#"{"id":"p1","name":"Vy","role":"marketing","rank":"staff","floor":"gcare","boss":"founder","cli":"claude","look":{}}"#;
    let parsed: Person = serde_json::from_str(legacy).unwrap();
    assert_eq!(parsed.model, None);
    assert_eq!(parsed.effort, None);
    let ser = serde_json::to_string(&parsed).unwrap();
    assert!(!ser.contains("\"model\""), "None model should be omitted: {ser}");
    assert!(!ser.contains("\"effort\""), "None effort should be omitted: {ser}");

    // Explicit "default" on person overrides Role Pack default so cli_launch emits neither --model nor --effort.
    let p_reset = Person { model: Some("default".into()), effort: Some("default".into()), ..person() };
    let (claude_reset, _) = cli_launch("claude", ws.path().to_str().unwrap(), root.path(), &p_reset, &r, &f, server, "C:\\Users\\t");
    assert!(!claude_reset.iter().any(|a| a == "--model" || a == "--effort"), "{claude_reset:?}");

    // OpenCode apply_model_override clears stale "model" when resetting to None with no owner opencode.json.
    let lean = tempfile::tempdir().unwrap();
    let owner = tempfile::tempdir().unwrap();
    crate::harness::opencode::apply_model_override(lean.path(), owner.path(), Some("kaggle/DeepSeek-R1")).unwrap();
    let oc1: Value = serde_json::from_str(&std::fs::read_to_string(lean.path().join("opencode.json")).unwrap()).unwrap();
    assert_eq!(oc1["model"], "kaggle/DeepSeek-R1");
    crate::harness::opencode::apply_model_override(lean.path(), owner.path(), None).unwrap();
    let oc2: Value = serde_json::from_str(&std::fs::read_to_string(lean.path().join("opencode.json")).unwrap()).unwrap();
    assert!(oc2.get("model").is_none(), "stale opencode model should be removed: {oc2}");
}

#[test]
fn non_claude_clis_receive_role_skills_on_disk_and_in_prompt() {
    let root = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let server = std::path::Path::new("C:/bytehive/mcp.mjs");
    let skill_dir = root.path().join("roles/marketing/skills/campaign-brief");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "# Campaign Brief\nDefine target audience, funnel KPI, and CTA.").unwrap();

    // 1. Antigravity (`agy`) writes people/p1/skills/campaign-brief/SKILL.md and inlines compact skill into prompt.md & .agents/rules/bytehive.md
    let p_agy = Person { cli: "agy".into(), ..person() };
    let r = role();
    let f_agy = person_files(root.path(), &p_agy, &r, &company(), server).unwrap();
    assert!(root.path().join("people/p1/skills/campaign-brief/SKILL.md").is_file());
    let prompt_agy = std::fs::read_to_string(&f_agy.prompt).unwrap();
    assert!(prompt_agy.contains("## Role Skills"), "{prompt_agy}");
    assert!(prompt_agy.contains("Campaign Brief"), "{prompt_agy}");
    let _ = cli_launch("agy", ws.path().to_str().unwrap(), root.path(), &p_agy, &r, &f_agy, server, "C:\\Users\\t");
    let rules = std::fs::read_to_string(ws.path().join(".agents/rules/bytehive.md")).unwrap();
    assert!(rules.contains("Campaign Brief"), "agy rules file must carry Role Skills");

    // 2. Codex receives Role Skills in prompt.md too; large skills (>4000 chars) switch cleanly to path index.
    let big_body = format!("# Big Playbook\n{}", "Check every metric thoroughly. ".repeat(200));
    std::fs::write(skill_dir.join("SKILL.md"), &big_body).unwrap();
    let p_codex = Person { id: "p2".into(), cli: "codex".into(), ..person() };
    let f_codex = person_files(root.path(), &p_codex, &r, &company(), server).unwrap();
    let prompt_codex = std::fs::read_to_string(&f_codex.prompt).unwrap();
    assert!(prompt_codex.contains("## Role Skills") && prompt_codex.contains("people/p2/skills/campaign-brief/SKILL.md"), "{prompt_codex}");
    assert!(prompt_codex.len() < big_body.len(), "large skills should be indexed by path, not inlined whole");

    // 3. Claude loads via --plugin-dir without duplicating inline Role Skills into prompt.md.
    let p_claude = Person { id: "p3".into(), cli: "claude".into(), ..person() };
    let f_claude = person_files(root.path(), &p_claude, &r, &company(), server).unwrap();
    let prompt_claude = std::fs::read_to_string(&f_claude.prompt).unwrap();
    assert!(!prompt_claude.contains("## Role Skills"), "claude uses --plugin-dir natively");
    assert!(f_claude.plugin.is_some());

    // 4. Claude plugin directory prunes deleted skills AND cleans up when all skills are removed.
    let s2_dir = root.path().join("roles/marketing/skills/copy-qa");
    std::fs::create_dir_all(&s2_dir).unwrap();
    std::fs::write(s2_dir.join("SKILL.md"), "# Copy QA\nVerify headline clarity and CTA consistency.").unwrap();
    let r_two = RoleDef { skills: vec!["campaign-brief".into(), "copy-qa".into()], ..role() };
    let _ = person_files(root.path(), &p_claude, &r_two, &company(), server).unwrap();
    assert!(root.path().join("people/p3/plugin/skills/campaign-brief/SKILL.md").is_file());
    assert!(root.path().join("people/p3/plugin/skills/copy-qa/SKILL.md").is_file());

    // Drop `copy-qa` -> plugin/skills/copy-qa must be pruned cleanly.
    let r_one = RoleDef { skills: vec!["campaign-brief".into()], ..role() };
    let _ = person_files(root.path(), &p_claude, &r_one, &company(), server).unwrap();
    assert!(root.path().join("people/p3/plugin/skills/campaign-brief/SKILL.md").is_file());
    assert!(!root.path().join("people/p3/plugin/skills/copy-qa").exists());

    // Drop all skills -> plugin/skills directory must be removed and plugin returns None.
    let r_none = RoleDef { skills: vec![], ..role() };
    let f_none = person_files(root.path(), &p_claude, &r_none, &company(), server).unwrap();
    assert!(f_none.plugin.is_none());
    assert!(!root.path().join("people/p3/plugin/skills").exists());
}

#[test]
fn cli_launch_preserves_hub_env_across_all_five_company_clis() {
    let root = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let p = person();
    let r = role();
    let server = std::path::Path::new("C:/bytehive/mcp.mjs");
    let f = person_files(root.path(), &p, &r, &company(), server).unwrap();

    for cli in ["claude", "codex", "opencode", "agy", "cursor-agent"] {
        let (launch_args, launch_env) = cli_launch(cli, ws.path().to_str().unwrap(), root.path(), &p, &r, &f, server, "C:\\Users\\t");
        assert!(launch_env.iter().any(|(k, v)| k == "BYTEHIVE_AGENT_ID" && v == "p1"), "{cli} missing BYTEHIVE_AGENT_ID");
        assert!(!launch_env.iter().any(|(k, _)| k == "BYTEHIVE_HUB_FILE"), "{cli} must not shadow parent BYTEHIVE_HUB_FILE");
        if cli == "codex" {
            let env_vars = launch_args.iter().find(|a| a.starts_with("mcp_servers.bytehive.env_vars=")).expect("codex env_vars");
            assert!(env_vars.contains("'BYTEHIVE_HUB_FILE'"), "codex company seat must forward BYTEHIVE_HUB_FILE: {env_vars}");
            assert!(env_vars.contains("'BYTEHIVE_AGENT_ID'"), "codex company seat must forward BYTEHIVE_AGENT_ID: {env_vars}");
        }
    }
}
