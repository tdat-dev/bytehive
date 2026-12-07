//! What a member of the company is launched with (launch.ts), and the files it
//! reads at start (engine.ts personSpec, refreshFiles). Claude only for now; Codex
//! and OpenCode have different flags and come later.

use super::laws::{FOUNDER_LAWS, LEAD_LAWS, STAFF_LAWS};
use super::org::person_by_id;
use super::roles::{role_skills, write_new};
use super::store;
use super::types::{Company, Person, Rank, RoleDef};
use serde::Serialize;
use std::io;
use std::path::{Path, PathBuf};

/// A rank a newer build wrote gets the staff laws: the fewest rights.
fn laws(rank: &Rank) -> &'static str {
    match rank {
        Rank::Founder => FOUNDER_LAWS,
        Rank::Lead => LEAD_LAWS,
        Rank::Staff | Rank::Other(_) => STAFF_LAWS,
    }
}

pub fn compose_prompt(person: &Person, role: &RoleDef, c: &Company) -> String {
    // An empty name says nothing, as the TS's truthiness has it.
    let boss = person.boss.as_deref().and_then(|b| person_by_id(c, b)).map(|p| p.name.as_str()).filter(|n| !n.is_empty());
    let floor = c.floors.iter().find(|f| Some(&f.id) == person.floor.as_ref()).map(|f| f.name.as_str()).filter(|n| !n.is_empty());
    let peers: Vec<String> = person
        .floor
        .as_deref()
        .map(|fl| {
            c.people
                .iter()
                .filter(|other| other.id != person.id && other.floor.as_deref() == Some(fl))
                .map(|other| format!("{} ({})", other.name, other.role))
                .collect()
        })
        .unwrap_or_default();
    let place = [
        format!("Your name is {}. Your role is {} ({}).", person.name, role.title, role.department),
        boss.map_or_else(|| "You answer only to the person who owns the company.".into(), |b| format!("You report to {b}.")),
        floor.map(|f| format!("You work on the {f} project floor.")).unwrap_or_default(),
        if peers.is_empty() { String::new() } else { format!("Teammates on your floor: {}.", peers.join(", ")) },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let mut sections = vec![laws(&person.rank).to_string(), place, role.prompt.clone()];
    if !role.writable_paths.is_empty() {
        sections.push(format!("Writable file scope for your specialty: {}. Coordinate via fleet_send before editing files outside this scope.", role.writable_paths.join(", ")));
    }
    if let Some(tpl) = role.handoff_template.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        sections.push(format!("Handoff format:\n{tpl}"));
    }
    if let Some(mem) = role.memory.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        sections.push(format!("Role domain memory (lessons from past work):\n{mem}"));
    }
    sections.join("\n\n")
}

/// Where a Founder with no pane starts: the active project's folder, else the first
/// open project with a folder. It works through MCP tools, so the folder limits nothing.
pub fn founder_folder(active: Option<Option<&str>>, open: &[Option<&str>]) -> Option<String> {
    active.flatten().or_else(|| open.iter().flatten().next().copied()).map(String::from)
}

const NEEDS_NODE: &str = "ByteHive needs Node.js 22.13 or newer to run the Company.";

/// How `node --version` went.
pub enum NodeRun {
    Printed { printed: String, code: Option<i32> },
    /// It could not be run, or took too long.
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum NodeVerdict {
    Ok,
    /// Words for the owner: no job until Node is right.
    Refuse(String),
    /// Says nothing about Node: log it and go on.
    Log(String),
}

/// What `node --version` says about giving a job, as it prints v22.13.0. The MCP
/// server needs that, from mcp/package.json. Only a clear answer refuses: a version
/// too old, or no output from a run that failed. Anything else says nothing about Node.
pub fn node_verdict(r: &NodeRun) -> NodeVerdict {
    let (printed, code) = match r {
        NodeRun::Failed(why) => return NodeVerdict::Log(format!("the Node.js check failed: {why}")),
        NodeRun::Printed { printed, code } => (printed.trim(), *code),
    };
    if printed.is_empty() {
        if matches!(code, Some(0) | None) {
            let code = code.map_or("null".into(), |c| c.to_string());
            return NodeVerdict::Log(format!("the Node.js check printed nothing, exit code {code}"));
        }
        return NodeVerdict::Refuse(format!("{NEEDS_NODE} Node.js was not found. If you just installed it, restart ByteHive."));
    }
    let Some((major, minor)) = version(printed) else {
        return NodeVerdict::Log(format!("the Node.js check printed something else: {printed}"));
    };
    if major > 22 || (major == 22 && minor >= 13) { NodeVerdict::Ok } else { NodeVerdict::Refuse(format!("{NEEDS_NODE} Found {printed}.")) }
}

/// The major and minor of a text that starts like v22.13.
fn version(text: &str) -> Option<(u64, u64)> {
    let mut parts = text.strip_prefix('v')?.splitn(3, '.');
    let number = |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten();
    let (major, minor) = (number(parts.next()?)?, number(parts.next()?)?);
    parts.next()?;
    Some((major, minor))
}

/// The Founder's settings file: its hooks stay off, everyone else keeps the owner's.
pub const FOUNDER_SETTINGS: &str = r#"{"disableAllHooks":true}"#;

/// Where a person's launch files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonFiles {
    pub prompt: PathBuf,
    pub mcp: PathBuf,
    /// Only a role with skills has a plugin.
    pub plugin: Option<PathBuf>,
    /// Only the Founder's.
    pub settings: Option<PathBuf>,
}

/// No --strict-mcp-config: the owner's other servers keep working. When they have
/// a `bytehive` of their own, Claude starts this one instead.
pub fn args(role: &RoleDef, files: &PersonFiles) -> Vec<String> {
    let path = |p: &Path| p.to_string_lossy().into_owned();
    // Only the company's server: the owner's own MCP servers, dozens of them, would
    // start again for every person, and slow their start past the server's timeout.
    let mut args = vec!["--append-system-prompt-file".into(), path(&files.prompt), "--mcp-config".into(), path(&files.mcp), "--strict-mcp-config".into()];
    if let Some(dir) = &files.plugin {
        args.extend(["--plugin-dir".into(), path(dir)]);
    }
    if !role.deny_tools.is_empty() {
        args.extend(["--disallowedTools".into(), role.deny_tools.join(",")]);
    }
    if let Some(settings) = &files.settings {
        args.extend(["--settings".into(), path(settings)]);
    }
    args
}

/// Who the person is to the MCP server, and the company root when it is not the
/// usual one under `home`, so the server reads the same company.
pub fn env(person: &Person, root: &Path, home: &str) -> Vec<(String, String)> {
    let mut env = vec![("BYTEHIVE_AGENT_ID".to_string(), person.id.clone())];
    let root = root.to_string_lossy().into_owned();
    if root != store::company_root(home) {
        env.push(("BYTEHIVE_COMPANY_ROOT".into(), root));
    }
    env
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct McpFile<'a> {
    mcp_servers: Servers<'a>,
}

#[derive(Serialize)]
struct Servers<'a> {
    bytehive: Server<'a>,
}

#[derive(Serialize)]
struct Server<'a> {
    command: &'a str,
    args: [&'a str; 1],
}

/// Starts the server the app carries, so a member's tools match the app on any machine.
pub fn mcp_config(server: &str) -> String {
    let file = McpFile { mcp_servers: Servers { bytehive: Server { command: "node", args: [server] } } };
    serde_json::to_string_pretty(&file).expect("plain strings")
}

/// Builds a role's mcp.json: always carries `bytehive`, plus any host MCP servers
/// explicitly listed in `role.mcp_servers` (or all host servers when `"*"` is listed).
pub fn mcp_config_for(server: &str, wanted: &[String], host_servers: &serde_json::Map<String, serde_json::Value>) -> String {
    let mut servers = serde_json::Map::new();
    let wildcard = wanted.iter().any(|w| w.trim() == "*");
    for (name, val) in host_servers {
        if name == "bytehive" {
            continue;
        }
        if wildcard || wanted.iter().any(|w| w.eq_ignore_ascii_case(name)) {
            servers.insert(name.clone(), val.clone());
        }
    }
    servers.insert("bytehive".into(), serde_json::json!({ "command": "node", "args": [server] }));
    serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": servers })).expect("json map")
}

/// Reads named MCP server configs from the owner's Claude or Antigravity config so a
/// Role Pack can opt into specialist servers (e.g. playwright, stitch) without loading all 30.
pub fn read_host_mcp_servers(home: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    let candidates = [
        Path::new(home).join(".claude.json"),
        Path::new(home).join(".gemini").join("antigravity").join("mcp_config.json"),
    ];
    for path in candidates {
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')) else { continue };
        if let Some(map) = val.get("mcpServers").and_then(|v| v.as_object()) {
            for (k, v) in map {
                out.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    out
}

/// Lists every non-bytehive MCP server configured on this machine for Team Studio pickers.
pub fn available_host_mcp_servers() -> Vec<String> {
    let Ok(home) = std::env::var("USERPROFILE") else { return Vec::new() };
    let mut names: Vec<String> = read_host_mcp_servers(&home).keys().filter(|k| k.as_str() != "bytehive").cloned().collect();
    names.sort();
    names
}

/// Builds CLI-specific launch arguments and extra environment variables for a Role Pack.
/// Supports Claude Code, Codex, OpenCode, Antigravity (`agy`), and Cursor Agent (`cursor-agent`).
pub fn cli_launch(
    program: &str,
    run_dir: &str,
    root: &Path,
    person: &Person,
    role: &RoleDef,
    files: &PersonFiles,
    mcp_server: &Path,
    home: &str,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut envs = env(person, root, home);
    let canonical = crate::presets::preset(program).map(|p| p.program).unwrap_or(program);
    if matches!(canonical, "opencode" | "agy" | "cursor-agent") {
        // Ensure global config-file CLIs point at this app's live bytehive-mcp.mjs before launch.
        crate::harness::sync_globals();
    }
    let (eff_model, eff_effort) = super::models::CliModelCatalog::effective(
        person.model.as_deref(),
        person.effort.as_deref(),
        role.model.as_deref(),
        role.effort.as_deref(),
    );
    let model_args = super::models::CliModelCatalog::launch_model_args(
        canonical,
        eff_model.as_deref(),
        eff_effort.as_deref(),
    );
    match canonical.to_ascii_lowercase().as_str() {
        "claude" => {
            let mut a = args(role, files);
            a.extend(model_args);
            (a, envs)
        }
        "codex" => {
            let prompt_path = files.prompt.to_string_lossy().replace('\\', "/");
            let role_line = format!(
                "You are {} ({}, {}). Read and follow your full ByteHive Role Pack instructions at {} before taking any action. Use bytehive MCP tools for team coordination.",
                person.name, role.title, role.department, prompt_path
            )
            .chars()
            .filter(|c| !"\"'%^&|<>!\r\n".contains(*c))
            .collect::<String>();
            let mut a = crate::guard::codex_args();
            a.extend(crate::harness::codex::args(&role_line, Some(mcp_server)));
            a.extend(model_args);
            (a, envs)
        }
        "opencode" => {
            if !cfg!(test)
                && let Some(owner) = crate::harness::opencode::owners_dir()
                && let Ok(full_prompt) = std::fs::read_to_string(&files.prompt)
            {
                let dir = person_dir(root, person).join("opencode");
                if crate::harness::opencode::prepare(&dir, &owner, &full_prompt).is_ok() {
                    let _ = crate::harness::opencode::apply_model_override(&dir, &owner, eff_model.as_deref());
                    let plan = crate::harness::opencode::plan(Some(&dir));
                    envs.extend(plan.env);
                    return (plan.args, envs);
                }
            }
            (Vec::new(), envs)
        }
        "agy" | "antigravity" => {
            if !run_dir.trim().is_empty()
                && let Ok(full_prompt) = std::fs::read_to_string(&files.prompt)
            {
                let plan = crate::harness::antigravity::plan(run_dir, &full_prompt);
                if let Some((path, text)) = &plan.file {
                    let _ = write_new(path, text);
                }
                if let Some(rel) = plan.exclude {
                    let dir = run_dir.to_string();
                    std::thread::spawn(move || {
                        let _ = crate::gitexclude::keep_out_line(&dir, &rel);
                    });
                }
                envs.extend(plan.env);
                let mut a = plan.args;
                a.extend(model_args);
                return (a, envs);
            }
            (model_args, envs)
        }
        "cursor-agent" | "cursor" => {
            if !run_dir.trim().is_empty()
                && let Ok(full_prompt) = std::fs::read_to_string(&files.prompt)
            {
                let plan = crate::harness::cursor_plan(run_dir, &full_prompt);
                if let Some((path, text)) = &plan.file {
                    let _ = write_new(path, text);
                }
                if let Some(rel) = plan.exclude {
                    let dir = run_dir.to_string();
                    std::thread::spawn(move || {
                        let _ = crate::gitexclude::keep_out_line(&dir, &rel);
                    });
                }
                envs.extend(plan.env);
                let mut a = plan.args;
                a.extend(model_args);
                return (a, envs);
            }
            (model_args, envs)
        }
        _ => (model_args, envs),
    }
}

#[derive(Serialize)]
struct Manifest {
    name: String,
    version: &'static str,
}

pub fn plugin_manifest(person: &Person) -> String {
    let mut safe = String::new();
    for ch in person.id.chars() {
        if ch.is_ascii_alphanumeric() {
            safe.push(ch);
        } else if !safe.ends_with('-') {
            safe.push('-');
        }
    }
    let name = format!("bytehive-role-{}", safe.trim_matches('-').to_lowercase());
    serde_json::to_string_pretty(&Manifest { name, version: "1.0.0" }).expect("plain strings")
}

fn person_dir(root: &Path, person: &Person) -> PathBuf {
    root.join("people").join(&person.id)
}

pub const TEAM_BRAIN_FILE: &str = "team-brain.md";

/// Writes a person's role skills into `people/<id>/skills/<slug>/SKILL.md`, pruning removed skills.
/// Returns `(slug, file_path, content)` so non-Claude CLIs can inline or index them in `prompt.md`.
fn write_role_skills(root: &Path, p: &Person, role: &RoleDef) -> io::Result<Vec<(String, PathBuf, String)>> {
    let skills = role_skills(root, role);
    let base = person_dir(root, p).join("skills");
    let mut written = Vec::new();
    for s in skills {
        let file = base.join(&s.name).join("SKILL.md");
        write_new(&file, &s.text)?;
        written.push((s.name, file, s.text));
    }
    if let Ok(entries) = std::fs::read_dir(&base) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !written.iter().any(|(slug, _, _)| slug == &name) {
                let path = entry.path();
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(&path);
                } else {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }
    Ok(written)
}

const INLINE_SKILLS_MAX_CHARS: usize = 4000;

fn write_prompt(root: &Path, p: &Person, role: &RoleDef, c: &Company) -> io::Result<PathBuf> {
    let path = person_dir(root, p).join("prompt.md");
    let mut prompt = compose_prompt(p, role, c);
    let skills = write_role_skills(root, p, role)?;
    let is_claude = crate::presets::preset(&p.cli)
        .map(|pr| pr.id)
        .unwrap_or(&p.cli)
        .eq_ignore_ascii_case("claude");
    // Claude loads skills natively via `--plugin-dir`; non-Claude CLIs (agy, codex, opencode, cursor)
    // receive their Role Pack SKILL.md files inline when compact or as an explicit path index.
    if !is_claude && !skills.is_empty() {
        let total_chars: usize = skills.iter().map(|(_, _, t)| t.chars().count()).sum();
        prompt.push_str("\n\n## Role Skills\n");
        if total_chars <= INLINE_SKILLS_MAX_CHARS {
            for (slug, file, text) in &skills {
                let norm = file.to_string_lossy().replace('\\', "/");
                prompt.push_str(&format!("\n### Skill: {slug} ({norm})\n{}\n", text.trim()));
            }
        } else {
            prompt.push_str("Read the matching `SKILL.md` file below before executing work in that area:\n");
            for (slug, file, text) in &skills {
                let norm = file.to_string_lossy().replace('\\', "/");
                let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Role skill guidance");
                prompt.push_str(&format!("- **{slug}**: `{norm}` ({first})\n"));
            }
        }
    }
    if let Ok(brain) = std::fs::read_to_string(root.join(TEAM_BRAIN_FILE)) {
        let brain = brain.trim();
        if !brain.is_empty() {
            prompt.push_str("\n\nShared Team Brain (company-wide product context, conventions, and rules):\n");
            prompt.push_str(brain);
        }
    }
    if !cfg!(test)
        && let Some(profile_path) = super::owner_profile::default_profile_path()
    {
        super::owner_profile::append_owner_profile(&mut prompt, &profile_path);
    }
    write_new(&path, &prompt)?;
    Ok(path)
}

fn write_mcp(root: &Path, p: &Person, role: &RoleDef, server: &Path) -> io::Result<PathBuf> {
    let path = person_dir(root, p).join("mcp.json");
    let text = if role.mcp_servers.is_empty() || cfg!(test) {
        mcp_config(&server.to_string_lossy())
    } else {
        let host = std::env::var("USERPROFILE").map(|h| read_host_mcp_servers(&h)).unwrap_or_default();
        mcp_config_for(&server.to_string_lossy(), &role.mcp_servers, &host)
    };
    write_new(&path, &text)?;
    Ok(path)
}

/// A person's plugin from their role's skills. Prunes deleted skills so Claude never loads
/// stale SKILL.md files. Gives back its folder, or None when the role has no skills.
fn write_plugin(root: &Path, p: &Person, role: &RoleDef) -> io::Result<Option<PathBuf>> {
    let skills = role_skills(root, role);
    let base = person_dir(root, p).join("plugin");
    let skills_dir = base.join("skills");
    if skills.is_empty() {
        if skills_dir.exists() {
            let _ = std::fs::remove_dir_all(&skills_dir);
        }
        return Ok(None);
    }
    write_new(&base.join(".claude-plugin").join("plugin.json"), &plugin_manifest(p))?;
    let mut keep: Vec<String> = Vec::with_capacity(skills.len());
    for s in skills {
        write_new(&skills_dir.join(&s.name).join("SKILL.md"), &s.text)?;
        keep.push(s.name);
    }
    if let Ok(entries) = std::fs::read_dir(&skills_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !keep.iter().any(|k| k == &name) {
                let path = entry.path();
                if path.is_dir() {
                    let _ = std::fs::remove_dir_all(&path);
                } else {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }
    Ok(Some(base))
}

fn write_settings(root: &Path, p: &Person) -> io::Result<PathBuf> {
    let path = person_dir(root, p).join("settings.json");
    write_new(&path, FOUNDER_SETTINGS)?;
    Ok(path)
}

/// Writes a person's prompt, MCP config, plugin and (the Founder's) settings, and
/// gives back where. The Founder has no shell and needs no hooks.
pub fn person_files(root: &Path, person: &Person, role: &RoleDef, c: &Company, mcp_server: &Path) -> io::Result<PersonFiles> {
    let prompt = write_prompt(root, person, role, c)?;
    let mcp = write_mcp(root, person, role, mcp_server)?;
    let plugin = write_plugin(root, person, role)?;
    let settings = if person.rank == Rank::Founder { Some(write_settings(root, person)?) } else { None };
    Ok(PersonFiles { prompt, mcp, plugin, settings })
}

/// What a person's prompt says about their boss changes with the floor, their MCP
/// config follows the app, and the owner can edit a skill: whoever restarts reads
/// these files again. Gives back whose could not be written.
pub fn refresh_files(root: &Path, people: &[Person], roles: &[RoleDef], c: &Company, mcp_server: &Path) -> Vec<String> {
    let mut failed = Vec::new();
    for p in people {
        let Some(role) = roles.iter().find(|r| r.id == p.role) else { continue };
        let name = &p.name;
        if let Err(e) = write_prompt(root, p, role, c) {
            failed.push(format!("{name}'s prompt was not updated: {e}."));
        }
        if let Err(e) = write_mcp(root, p, role, mcp_server) {
            failed.push(format!("{name}'s MCP config was not updated: {e}."));
        }
        if let Err(e) = write_plugin(root, p, role) {
            failed.push(format!("{name}'s skills were not updated: {e}."));
        }
        if p.rank == Rank::Founder
            && let Err(e) = write_settings(root, p)
        {
            failed.push(format!("{name}'s settings were not updated: {e}."));
        }
    }
    failed
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
