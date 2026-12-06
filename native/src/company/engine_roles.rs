//! Engine Role-Pack Factory handler for `CompanyRequest::HireStaff` (`team_hire`).
//! Enforces the 4-pillar Role Pack quality gate, persists `roles/<id>/skills/<slug>/SKILL.md`,
//! supports in-place Role Pack upgrades (`updateExisting: true`), and refreshes specialist files.

use super::super::chat::HQ_ROOM;
use super::super::host::Host;
use super::super::models::CliModelCatalog;
use super::super::org::person_by_id;
use super::super::role_factory::{RolePackDraft, RolePackFactory, RolePackValidator};
use super::super::store;
use super::super::types::{CompanyRequest, FOUNDER_ID, Person, Rank};
use super::Engine;

fn title_from_slug(slug: &str) -> String {
    slug.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

enum HireOutcome {
    Rejected(String),
    Upgraded { role_title: String, floor_id: String, affected: Vec<Person>, skill_count: usize },
    Hired { person: Person, role_title: String, floor_id: String, skill_count: usize },
}

impl Engine {
    /// Handles `CompanyRequest::HireStaff` from the CEO's `team_hire` MCP tool.
    /// Manufactures or upgrades deep Role Packs (`roles/<id>/` + `skills/<slug>/SKILL.md`)
    /// through `RolePackValidator`, adds or refreshes specialists, and posts confirmation.
    pub(crate) fn apply_hire_staff(&mut self, host: &mut dyn Host, req: &CompanyRequest) {
        let CompanyRequest::HireStaff {
            ts,
            from,
            role,
            name,
            title,
            department,
            prompt,
            cli,
            model,
            effort,
            skills,
            mcp_servers,
            writable_paths,
            deny_tools,
            handoff_template,
            memory,
            update_existing,
            floor,
            room,
        } = req
        else {
            return;
        };

        let is_founder = self
            .state
            .as_ref()
            .and_then(|s| person_by_id(&s.company, from))
            .is_some_and(|p| p.rank == Rank::Founder);
        if !is_founder {
            return;
        }
        let clean_role: String = role
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        if clean_role.is_empty() || clean_role == FOUNDER_ID {
            return;
        }

        self.sync_floors(host);
        let seats = host.seat_names();
        let target_room = room.as_deref().map(str::trim).filter(|r| !r.is_empty()).unwrap_or(HQ_ROOM);
        let root = self.root.clone();

        let outcome: Option<HireOutcome> = {
            let Some(s) = &mut self.state else { return };
            let ceo_cli = s
                .company
                .people
                .iter()
                .find(|p| p.rank == Rank::Founder)
                .map(|p| p.cli.clone())
                .unwrap_or_else(|| "claude".into());
            let existing_role = s.roles.iter().find(|r| r.id == clean_role).cloned();
            if existing_role.as_ref().is_some_and(|r| r.rank == Rank::Founder) {
                return;
            }
            let chosen_cli = cli
                .as_deref()
                .and_then(|c| crate::presets::preset(c).map(|p| p.id.to_string()))
                .or_else(|| existing_role.as_ref().map(|r| r.cli.clone()))
                .unwrap_or(ceo_cli);

            let want_upgrade = update_existing.unwrap_or(false);
            let role_def = if existing_role.is_none() || want_upgrade {
                let eff_title = title
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .or_else(|| existing_role.as_ref().map(|r| r.title.clone()))
                    .unwrap_or_else(|| title_from_slug(&clean_role));
                let eff_dept = department
                    .as_deref()
                    .map(str::trim)
                    .filter(|d| !d.is_empty())
                    .map(str::to_string)
                    .or_else(|| existing_role.as_ref().map(|r| r.department.clone()))
                    .unwrap_or_else(|| "Specialists".into());
                let eff_prompt = prompt
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(str::to_string)
                    .or_else(|| existing_role.as_ref().map(|r| r.prompt.clone()))
                    .unwrap_or_default();
                let eff_handoff = handoff_template
                    .as_deref()
                    .map(str::trim)
                    .filter(|h| !h.is_empty())
                    .map(str::to_string)
                    .or_else(|| existing_role.as_ref().and_then(|r| r.handoff_template.clone()));
                let eff_memory = memory
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .map(str::to_string)
                    .or_else(|| existing_role.as_ref().and_then(|r| r.memory.clone()));
                let eff_skills = if !skills.is_empty() {
                    skills.clone()
                } else if let Some(ex) = existing_role.as_ref() {
                    RolePackFactory::load_skill_drafts(&root, ex)
                } else {
                    Vec::new()
                };
                let eff_mcps = if !mcp_servers.is_empty() {
                    mcp_servers.clone()
                } else {
                    existing_role.as_ref().map(|r| r.mcp_servers.clone()).unwrap_or_default()
                };
                let eff_paths = if !writable_paths.is_empty() {
                    writable_paths.clone()
                } else {
                    existing_role.as_ref().map(|r| r.writable_paths.clone()).unwrap_or_default()
                };
                let eff_deny = if !deny_tools.is_empty() {
                    deny_tools.clone()
                } else {
                    existing_role.as_ref().map(|r| r.deny_tools.clone()).unwrap_or_default()
                };
                let eff_model = model.as_deref().or_else(|| existing_role.as_ref().and_then(|r| r.model.as_deref()));
                let eff_effort = effort.as_deref().or_else(|| existing_role.as_ref().and_then(|r| r.effort.as_deref()));

                let draft = RolePackDraft {
                    id: &clean_role,
                    title: &eff_title,
                    department: &eff_dept,
                    cli: &chosen_cli,
                    model: eff_model,
                    effort: eff_effort,
                    prompt: &eff_prompt,
                    handoff_template: eff_handoff.as_deref(),
                    memory: eff_memory.as_deref(),
                    skills: &eff_skills,
                    mcp_servers: &eff_mcps,
                    writable_paths: &eff_paths,
                    deny_tools: &eff_deny,
                };
                if let Err(errs) = RolePackValidator::validate_new_role_pack(&draft) {
                    Some(HireOutcome::Rejected(format!("Role Pack '{clean_role}' rejected: {}", errs.join(" "))))
                } else {
                    let built = RolePackFactory::build_role_def(&draft, existing_role.as_ref(), s.roles.len());
                    match RolePackFactory::save_role_pack_with_skills(&root, &built, &eff_skills) {
                        Ok(persisted) => {
                            if let Some(slot) = s.roles.iter_mut().find(|r| r.id == persisted.id) {
                                *slot = persisted.clone();
                            } else {
                                s.roles.push(persisted.clone());
                                s.roles.sort_by(|a, b| a.id.cmp(&b.id));
                            }
                            None // handled below with `persisted`
                        }
                        Err(e) => {
                            host.log(&format!("role {clean_role} could not be saved: {e}"));
                            Some(HireOutcome::Rejected(format!("Role Pack '{clean_role}' could not be saved: {e}")))
                        }
                    }
                }
            } else {
                None
            };

            if let Some(early) = role_def {
                Some(early)
            } else {
                let Some(role_def) = s.roles.iter().find(|r| r.id == clean_role).cloned() else { return };
                let floor_id = floor
                    .as_deref()
                    .and_then(|tf| s.company.floors.iter().find(|f| f.id == tf).map(|f| f.id.clone()))
                    .or_else(|| s.company.floors.first().map(|f| f.id.clone()));
                let Some(floor_id) = floor_id else {
                    host.log("team_hire ignored: no project folder connected yet.");
                    return;
                };

                let has_on_floor = s
                    .company
                    .people
                    .iter()
                    .any(|p| p.role == role_def.id && p.floor.as_deref() == Some(&floor_id));
                let explicit_new_name = name.as_deref().map(str::trim).is_some_and(|n| !n.is_empty());

                if want_upgrade && has_on_floor && !explicit_new_name {
                    for p in &mut s.company.people {
                        if p.role == role_def.id && p.floor.as_deref() == Some(&floor_id) {
                            RolePackFactory::sync_person_to_role(
                                p,
                                cli.as_deref().map(|_| chosen_cli.as_str()),
                                model.as_deref(),
                                effort.as_deref(),
                                role_def.model.as_deref(),
                                role_def.effort.as_deref(),
                            );
                        }
                    }
                    let _ = store::save_company(&root, &s.company);
                    let affected: Vec<Person> = s
                        .company
                        .people
                        .iter()
                        .filter(|p| p.role == role_def.id && p.floor.as_deref() == Some(&floor_id))
                        .cloned()
                        .collect();
                    Some(HireOutcome::Upgraded {
                        role_title: role_def.title,
                        floor_id,
                        affected,
                        skill_count: role_def.skills.len(),
                    })
                } else {
                    let taken: Vec<String> = s.company.people.iter().map(|p| p.name.clone()).chain(seats.iter().cloned()).collect();
                    let chosen_name = name
                        .as_deref()
                        .map(str::trim)
                        .filter(|n| !n.is_empty() && !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
                        .map(str::to_string)
                        .unwrap_or_else(|| super::owner::name_for_new(&role_def.title, &taken));
                    let (eff_m, eff_e) = CliModelCatalog::effective(
                        model.as_deref(),
                        effort.as_deref(),
                        role_def.model.as_deref(),
                        role_def.effort.as_deref(),
                    );
                    let (clean_m, clean_e) = CliModelCatalog::sanitize_for_cli(&chosen_cli, eff_m.as_deref(), eff_e.as_deref());
                    let person = Person {
                        id: format!("p{}", crate::board::uid("")),
                        name: chosen_name,
                        role: role_def.id.clone(),
                        rank: role_def.rank.clone(),
                        floor: Some(floor_id.clone()),
                        boss: Some(FOUNDER_ID.into()),
                        cli: chosen_cli,
                        model: clean_m,
                        effort: clean_e,
                        look: role_def.look.clone(),
                        session: None,
                        worktree: None,
                        branch: None,
                        extra: serde_json::Map::new(),
                    };
                    s.company.people.push(person.clone());
                    if let Err(e) = store::save_company(&root, &s.company) {
                        host.log(&format!("company.json could not be saved after team_hire: {e:#}"));
                    }
                    Some(HireOutcome::Hired {
                        person,
                        role_title: role_def.title,
                        floor_id,
                        skill_count: role_def.skills.len(),
                    })
                }
            }
        };

        match outcome {
            Some(HireOutcome::Rejected(msg)) => {
                host.log(&msg);
                self.mirror_to_room(target_room, None, *ts, "system", "ByteHive", "system", "system", &msg, None, None);
                self.changed();
            }
            Some(HireOutcome::Upgraded { role_title, floor_id, affected, skill_count }) => {
                self.refresh_files(host, &affected, false);
                let sk = if skill_count > 0 { format!(" · {skill_count} skills") } else { String::new() };
                self.mirror_to_room(
                    target_room,
                    Some(&floor_id),
                    *ts,
                    "system",
                    "ByteHive",
                    "system",
                    "system",
                    &format!("CEO upgraded Role Pack {role_title}{sk} and synced {} specialist(s).", affected.len()),
                    None,
                    None,
                );
                self.changed();
            }
            Some(HireOutcome::Hired { person, role_title, floor_id, skill_count }) => {
                self.refresh_files(host, std::slice::from_ref(&person), false);
                let ai_name = crate::presets::preset(&person.cli).map(|p| p.label).unwrap_or(&person.cli);
                let sk = if skill_count > 0 { format!(" · {skill_count} skills") } else { String::new() };
                self.mirror_to_room(
                    target_room,
                    Some(&floor_id),
                    *ts,
                    "system",
                    "ByteHive",
                    "system",
                    "system",
                    &format!("CEO hired {} ({role_title} · {ai_name}{sk}) and saved to this project's team.", person.name),
                    None,
                    None,
                );
                self.changed();
            }
            None => {}
        }
    }
}
