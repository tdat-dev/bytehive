// Not a glob: gpui_kit::* in fleet.rs brings a `test` macro of its own.
use super::{Extras, Spec, run_extras, run_extras_with, seat_env};

fn spec(cli: &str, role: Option<&str>) -> Spec {
    Spec {
        id: "a1".into(),
        name: "Ana".into(),
        cli: cli.into(),
        args: vec![],
        cwd: "D:\\p".into(),
        session_id: None,
        started_ms: 0,
        title: None,
        race: None,
        worktree: None,
        branch: None,
        merged_into: None,
        role: role.map(Into::into),
        person: None,
        company_root: None,
    }
}

#[test]
fn a_plain_claude_seat_still_gets_the_laws() {
    let (args, env) = run_extras(&spec("claude", None), "claude").unwrap();
    assert_eq!(args, ["--append-system-prompt".to_string(), crate::laws::for_role(None).to_string()]);
    assert!(env.is_empty());
}

#[test]
fn the_director_gets_the_dispatch_laws() {
    let (args, _) = run_extras(&spec("claude", Some("conductor")), "claude").unwrap();
    assert_eq!(args[1], crate::laws::for_role(Some("conductor")));
    assert_ne!(args[1], crate::laws::for_role(None));
}

#[test]
fn codex_gets_the_laws_as_developer_instructions() {
    let (args, env) = run_extras(&spec("codex", None), "codex").unwrap();
    assert_eq!(args, ["-c".to_string(), format!("developer_instructions='{}'", crate::laws::for_role(None))]);
    assert!(env.is_empty());
}

#[test]
fn a_cli_with_no_harness_way_gets_nothing_added() {
    assert_eq!(run_extras(&spec("aider", None), "aider"), Ok((vec![], vec![])));
}

#[test]
fn a_spec_saved_before_people_reads_as_no_person() {
    let json = r#"{"id":"a1","name":"Ana","cli":"claude","cwd":"D:\\p","started_ms":0}"#;
    assert_eq!(serde_json::from_str::<Spec>(json).unwrap().person, None);
}

fn person(cli: &str) -> Spec {
    Spec { person: Some("p1".into()), ..spec(cli, None) }
}

fn company_launch() -> Extras {
    (vec!["--append-system-prompt-file".into(), r"C:\c\people\p1\prompt.md".into()], vec![("BYTEHIVE_AGENT_ID".into(), "p1".into())])
}

#[test]
fn a_person_seat_gets_exactly_the_company_launch_and_no_laws() {
    let got = run_extras_with(&person("claude"), "claude", |_| Ok(company_launch())).unwrap();
    assert_eq!(got, company_launch());
    assert!(!got.0.iter().any(|a| a == "--append-system-prompt"));
}

#[test]
fn a_person_seat_whose_launch_fails_does_not_start_on_the_laws() {
    let got = run_extras_with(&person("claude"), "claude", |_| Err("the app's MCP server is missing".into()));
    assert_eq!(got, Err("the app's MCP server is missing".to_string()));
}

#[test]
fn a_person_on_codex_runs_role_pack_and_unsupported_cli_starts_as_plain_seat() {
    let codex_got = run_extras_with(&person("codex"), "codex", |_| Ok(company_launch())).unwrap();
    assert_eq!(codex_got, company_launch());
    let agy_got = run_extras_with(&person("agy"), "agy", |_| Ok(company_launch())).unwrap();
    assert_eq!(agy_got, company_launch());
    let plain_got = run_extras_with(&person("custom-ai"), "custom-ai", |_| panic!("custom-ai has no Role Pack launch"));
    assert_eq!(plain_got, run_extras(&spec("custom-ai", None), "custom-ai"));
}

#[test]
fn takes_in_a_branch_read_off_the_ui_thread() {
    let mut f = super::Fleet::default();
    f.seats.push(super::Seat { spec: spec("claude", None), terminal: None, branch: None, pid: None, preparing: false, changes: Default::default() });
    f.branches.lock().unwrap().push(("a1".into(), Some("main".into())));
    assert!(f.absorb());
    assert_eq!(f.seats[0].branch.as_deref(), Some("main"));
    assert!(!f.absorb(), "nothing new");
}

#[test]
fn seat_env_propagates_live_hub_file_for_plain_and_company_seats() {
    let hub = r"C:\Users\me\.bytehive\browser-hub.json";
    let plain = seat_env("Ana", r"D:\p", r"D:\p", Some(hub), vec![]);
    assert!(plain.contains(&("BYTEHIVE_HUB_FILE".into(), hub.into())));
    assert!(plain.contains(&("BYTEHIVE_AGENT".into(), "Ana".into())));

    let company = seat_env(
        "Linh",
        r"D:\p",
        r"D:\wt\linh",
        Some(hub),
        vec![("BYTEHIVE_AGENT_ID".into(), "p1".into()), ("BYTEHIVE_COMPANY_ROOT".into(), r"D:\co".into())],
    );
    assert!(company.contains(&("BYTEHIVE_HUB_FILE".into(), hub.into())));
    assert!(company.contains(&("BYTEHIVE_AGENT_ID".into(), "p1".into())));
    assert!(company.contains(&("BYTEHIVE_COMPANY_ROOT".into(), r"D:\co".into())));

    let no_hub = seat_env("Ana", r"D:\p", r"D:\p", Some("   "), vec![]);
    assert!(!no_hub.iter().any(|(k, _)| k == "BYTEHIVE_HUB_FILE"));
}
