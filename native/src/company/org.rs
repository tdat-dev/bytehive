//! The company's rules, with no UI and no IO (org.ts). The bundled MCP server
//! holds the agents to the same rules in TS, so the words here are the oracle's,
//! word for word: the Founder reads them.

use super::types::{Company, FOUNDER_ID, Hire, JobPlan, Look, NewRole, Person, Rank, RoleDef};
use std::collections::{HashMap, HashSet, VecDeque};

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// A role id becomes a folder name, so the app and the MCP tool hold it to this.
/// Windows keeps some names for devices, and a folder can't have them.
pub fn valid_role_id(id: &str) -> bool {
    let b = id.as_bytes();
    let shape = (2..=31).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-');
    let device = matches!(id, "con" | "prn" | "aux" | "nul")
        || (b.len() == 4 && (id.starts_with("com") || id.starts_with("lpt")) && (b'1'..=b'9').contains(&b[3]));
    shape && !device
}

/// A drafted role as the app will run it: always Staff rank, preset-validated CLI,
/// sanitized model/effort, and validated skill slugs.
pub fn from_draft(d: &NewRole) -> RoleDef {
    let draft = super::role_factory::RolePackDraft {
        id: &d.id,
        title: &d.title,
        department: &d.department,
        cli: d.cli.as_deref().unwrap_or("claude"),
        model: d.model.as_deref(),
        effort: d.effort.as_deref(),
        prompt: &d.prompt,
        handoff_template: d.handoff_template.as_deref(),
        memory: d.memory.as_deref(),
        skills: &d.skills,
        mcp_servers: &d.mcp_servers,
        writable_paths: &d.writable_paths,
        deny_tools: &d.deny_tools,
    };
    let mut def = super::role_factory::RolePackFactory::build_role_def(&draft, None, 0);
    def.look = Look { shirt: "#7d8b99".into(), hair: "#2a2e3a".into(), prop: "none".into(), edited: None, ..Default::default() };
    def
}

/// The cap a plan runs under: its own, inside the owner's limit, never above it.
pub fn plan_cap(plan: &JobPlan, limit: u64) -> u64 {
    plan.token_cap.unwrap_or(limit).min(limit)
}

/// A floor's id, from its project's name: two projects can share a name.
pub fn floor_id(name: &str, taken: &[String]) -> String {
    let mut slug = String::new();
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = match slug.trim_matches('-') {
        "" => "floor".to_string(),
        s => s.to_string(),
    };
    let mut id = slug.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{slug}-{n}");
        n += 1;
    }
    id
}

pub fn person_by_id<'a>(c: &'a Company, id: &str) -> Option<&'a Person> {
    c.people.iter().find(|p| p.id == id)
}

pub fn person_by_name<'a>(c: &'a Company, name: &str) -> Option<&'a Person> {
    c.people
        .iter()
        .find(|p| same(&p.name, name) || (p.rank == Rank::Founder && (same(name, "ceo") || same(name, "founder"))))
}

#[cfg_attr(not(test), allow(dead_code))] // org.ts: for the MCP server's side, not the app's
pub fn reports_of<'a>(c: &'a Company, id: &str) -> Vec<&'a Person> {
    c.people.iter().filter(|p| p.boss.as_deref() == Some(id)).collect()
}

#[cfg_attr(not(test), allow(dead_code))]
fn boss_of<'a>(c: &'a Company, p: &Person) -> Option<&'a Person> {
    p.boss.as_deref().and_then(|b| person_by_id(c, b))
}

/// A person talks to their boss, their reports, the CEO, and teammates on the same floor.
/// Cross-floor staff communication still routes through the CEO.
pub fn can_message(c: &Company, from_id: &str, to_id: &str) -> bool {
    let (Some(from), Some(to)) = (person_by_id(c, from_id), person_by_id(c, to_id)) else {
        return false;
    };
    if from.id == to.id {
        return false;
    }
    if from.boss.as_deref() == Some(&to.id) || to.boss.as_deref() == Some(&from.id) {
        return true;
    }
    if from.rank == Rank::Founder || to.rank == Rank::Founder {
        return true;
    }
    from.floor.is_some() && from.floor == to.floor
}

/// Who a message goes to: `to` by name, or with no name the boss, else the reports.
#[cfg_attr(not(test), allow(dead_code))] // org.ts: for the MCP server's side, not the app's
pub fn resolve_targets(c: &Company, from_id: &str, to: Option<&str>) -> Result<Vec<Person>, String> {
    let Some(from) = person_by_id(c, from_id) else {
        return Err(format!("You are not on the company roster ({from_id})."));
    };
    let Some(to) = to else {
        let people: Vec<Person> = match boss_of(c, from) {
            Some(boss) => vec![boss.clone()],
            None => reports_of(c, &from.id).into_iter().cloned().collect(),
        };
        if people.is_empty() {
            return Err("You have nobody to message yet: no boss and no reports.".into());
        }
        return Ok(people);
    };
    let Some(target) = person_by_name(c, to) else {
        return Err(format!("Nobody named {to} works here. See company_status."));
    };
    if can_message(c, &from.id, &target.id) {
        return Ok(vec![target.clone()]);
    }
    let via = boss_of(c, from).map_or("your reports", |b| b.name.as_str());
    Err(format!("You cannot message {} directly. Send it to {via} and they will pass it on.", target.name))
}

fn floor_people<'a>(c: &'a Company, floor: &str) -> Vec<&'a Person> {
    c.people.iter().filter(|p| p.floor.as_deref() == Some(floor)).collect()
}

/// Who speaks for a floor: its Lead, else the one person there.
pub fn floor_contact<'a>(c: &'a Company, floor: &str) -> Option<&'a Person> {
    let here = floor_people(c, floor);
    here.iter().find(|p| p.rank == Rank::Lead).or(here.first()).copied()
}

/// What is wrong with the roles a plan drafts. Enforces both identity safety and the
/// Phase 4 Role-Pack Factory quality gate (4 pillars, >=320 chars, handoffTemplate, safe skills).
fn draft_errors(drafts: &[NewRole], roles: &[RoleDef]) -> Vec<String> {
    let mut errors = Vec::new();
    for (i, d) in drafts.iter().enumerate() {
        let id = d.id.trim();
        let pack = super::role_factory::RolePackDraft {
            id,
            title: &d.title,
            department: &d.department,
            cli: d.cli.as_deref().unwrap_or("claude"),
            model: d.model.as_deref(),
            effort: d.effort.as_deref(),
            prompt: &d.prompt,
            handoff_template: d.handoff_template.as_deref(),
            memory: d.memory.as_deref(),
            skills: &d.skills,
            mcp_servers: &d.mcp_servers,
            writable_paths: &d.writable_paths,
            deny_tools: &d.deny_tools,
        };
        if let Err(mut errs) = super::role_factory::RolePackValidator::validate_new_role_pack(&pack) {
            errors.append(&mut errs);
        }
        if valid_role_id(id) && id != FOUNDER_ID {
            if roles.iter().any(|r| r.id == id) {
                errors.push(format!("Role {id} refused: that role exists already. Use it, or pick another id."));
            } else if drafts.iter().position(|x| x.id.trim() == id) != Some(i) {
                errors.push(format!("Role {id} is in the plan twice."));
            }
        }
    }
    errors
}

/// A plan that hires a role a floor already has: the person there takes the work, and only
/// the hires beyond them stay. Each one on a floor covers one hire of their role, and is named
/// in `reuse`, so they start with the hires. A drafted role nobody is hired into any more goes.
pub fn reuse_staff(c: &Company, plan: &JobPlan) -> JobPlan {
    let mut free: HashMap<(&str, &str), VecDeque<&str>> = HashMap::new();
    for p in &c.people {
        if let Some(floor) = p.floor.as_deref().filter(|f| !f.is_empty()) {
            free.entry((floor, p.role.as_str())).or_default().push_back(&p.id);
        }
    }
    let mut reuse: Vec<String> = Vec::new();
    let hires: Vec<Hire> = plan
        .hires
        .iter()
        .filter(|h| match free.get_mut(&(h.floor.as_str(), h.role.as_str())).and_then(VecDeque::pop_front) {
            Some(who) => {
                reuse.push(who.to_string());
                false
            }
            None => true,
        })
        .cloned()
        .collect();
    if reuse.is_empty() {
        return plan.clone();
    }
    let hired: HashSet<&str> = hires.iter().map(|h| h.role.as_str()).collect();
    let dropped: HashSet<&str> = plan.hires.iter().map(|h| h.role.as_str()).filter(|r| !hired.contains(r)).collect();
    let new_roles = plan.new_roles.as_ref().map(|list| list.iter().filter(|r| !dropped.contains(r.id.as_str())).cloned().collect());
    JobPlan { hires, reuse: Some(reuse), new_roles, ..plan.clone() }
}

/// Everything wrong with a plan, in the words the Founder reads; empty when it holds.
pub fn validate_plan(c: &Company, plan: &JobPlan, roles: &[RoleDef]) -> Vec<String> {
    let drafts = plan.new_roles.as_deref().unwrap_or_default();
    let mut errors = draft_errors(drafts, roles);
    let mut known: Vec<&str> = Vec::new();
    for f in &c.floors {
        if !known.contains(&f.id.as_str()) {
            known.push(&f.id);
        }
    }
    let all: Vec<RoleDef> = roles.iter().cloned().chain(drafts.iter().map(from_draft)).collect();
    let role_of = |id: &str| all.iter().find(|r| r.id == id);
    let is_lead = |id: &str| role_of(id).is_some_and(|r| r.rank == Rank::Lead);
    let limits = &c.limits;
    if plan.hires.len() > limits.people_per_job as usize {
        errors.push(format!("A plan may hire at most {} people.", limits.people_per_job));
    }
    if c.people.len() + plan.hires.len() > limits.people_total as usize {
        errors.push(format!("The company is limited to {} people.", limits.people_total));
    }
    for h in &plan.hires {
        if !known.contains(&h.floor.as_str()) {
            errors.push(format!("Unknown floor {}.", h.floor));
        }
        if h.role == FOUNDER_ID || role_of(&h.role).is_some_and(|r| r.rank == Rank::Founder) {
            errors.push("A plan cannot hire a Founder: the company has one.".into());
        } else if role_of(&h.role).is_none() {
            errors.push(format!("Unknown role {}. See role_list, or draft it in newRoles in this plan.", h.role));
        }
    }
    // Someone hired with nothing to do would only wait.
    let reusing = plan.reuse.as_ref().is_some_and(|r| !r.is_empty());
    if (!plan.hires.is_empty() || reusing) && plan.cards.is_empty() && plan.stages.is_empty() {
        errors.push("It hires people but gives them no stages or cards. Add the stages they will work on.".into());
    }
    for card in &plan.cards {
        if !known.contains(&card.floor.as_str()) {
            errors.push(format!("Card \"{}\" is on unknown floor {}.", card.title, card.floor));
        } else if floor_people(c, &card.floor).is_empty() && !plan.hires.iter().any(|h| h.floor == card.floor) {
            errors.push(format!("Card \"{}\" is on floor {}, where nobody works: hire someone there.", card.title, card.floor));
        }
    }
    validate_stages(c, plan, &known, &all, &mut errors);
    for floor in known {
        let hires: Vec<&Hire> = plan.hires.iter().filter(|h| h.floor == floor).collect();
        if hires.is_empty() {
            continue;
        }
        let now = floor_people(c, floor);
        let leads = now.iter().filter(|p| p.rank == Rank::Lead).count() + hires.iter().filter(|h| is_lead(&h.role)).count();
        let total = now.len() + hires.len();
        if leads > 1 {
            errors.push(format!("Floor {floor} can only have one Lead."));
        }
        if leads > 0 && total - leads > limits.people_per_lead as usize {
            errors.push(format!("A Lead can have at most {} people.", limits.people_per_lead));
        }
    }
    errors
}

/// Validates a Mission's DAG stages: unique ids, valid floors/roles, valid dependencies, no cycles.
fn validate_stages(c: &Company, plan: &JobPlan, known: &[&str], all: &[RoleDef], errors: &mut Vec<String>) {
    if plan.stages.is_empty() {
        return;
    }
    let role_known = |id: &str| id == FOUNDER_ID || id.eq_ignore_ascii_case("ceo") || all.iter().any(|r| r.id == id);
    let mut ids: HashSet<&str> = HashSet::new();
    for s in &plan.stages {
        if s.id.trim().is_empty() {
            errors.push("A stage has an empty id.".into());
        } else if !ids.insert(s.id.as_str()) {
            errors.push(format!("Stage {} appears twice in the plan.", s.id));
        }
        if s.title.trim().is_empty() {
            errors.push(format!("Stage {} has no title.", s.id));
        }
        if !known.contains(&s.floor.as_str()) {
            errors.push(format!("Stage \"{}\" is on unknown floor {}.", s.title, s.floor));
        } else if floor_people(c, &s.floor).is_empty() && !plan.hires.iter().any(|h| h.floor == s.floor) {
            errors.push(format!("Stage \"{}\" is on floor {}, where nobody works: hire someone there.", s.title, s.floor));
        }
        if !role_known(&s.role) {
            errors.push(format!("Stage \"{}\" uses unknown role {}.", s.title, s.role));
        }
        if let Some(rev) = s.reviewer_role.as_deref().filter(|r| !r.trim().is_empty())
            && !role_known(rev)
        {
            errors.push(format!("Stage \"{}\" uses unknown reviewerRole {}.", s.title, rev));
        }
    }
    // Check dependency references and cycle freedom via Kahn's algorithm.
    let mut indegree: HashMap<&str, usize> = ids.iter().map(|&id| (id, 0)).collect();
    let mut edges: HashMap<&str, Vec<&str>> = HashMap::new();
    for s in &plan.stages {
        for dep in &s.depends_on {
            if !ids.contains(dep.as_str()) {
                errors.push(format!("Stage {} depends on unknown stage {}.", s.id, dep));
            } else if dep == &s.id {
                errors.push(format!("Stage {} cannot depend on itself.", s.id));
            } else {
                *indegree.entry(s.id.as_str()).or_default() += 1;
                edges.entry(dep.as_str()).or_default().push(s.id.as_str());
            }
        }
    }
    let mut queue: VecDeque<&str> = indegree.iter().filter(|(_, d)| **d == 0).map(|(&id, _)| id).collect();
    let mut visited = 0usize;
    while let Some(id) = queue.pop_front() {
        visited += 1;
        if let Some(nexts) = edges.get(id) {
            for &n in nexts {
                if let Some(d) = indegree.get_mut(n) {
                    *d -= 1;
                    if *d == 0 {
                        queue.push_back(n);
                    }
                }
            }
        }
    }
    if visited < ids.len() {
        errors.push("Mission stages contain a dependency cycle.".into());
    }
}

/// The company with a plan's hires in it, and who they are. Leads come first and take
/// their floor; staff go under their floor's Lead, else the Founder. `name` picks a name
/// nobody has, `id` a new person id.
pub fn apply_hires(
    c: &Company,
    plan: &JobPlan,
    roles: &[RoleDef],
    mut name: impl FnMut(&[String]) -> String,
    mut id: impl FnMut() -> String,
) -> (Company, Vec<Person>) {
    let mut people = c.people.clone();
    // Indexes into people, so a hire rewired after it was added is given back rewired.
    let mut hired: Vec<usize> = Vec::new();
    let role_of = |rid: &str| roles.iter().find(|r| r.id == rid);
    let is_lead = |rid: &str| role_of(rid).is_some_and(|r| r.rank == Rank::Lead);
    let mut add = |people: &mut Vec<Person>, h: &Hire, boss: String| -> Option<String> {
        // validate_plan has checked the role; one that went missing is no hire.
        let role = role_of(&h.role);
        debug_assert!(role.is_some(), "hire of unknown role {}", h.role);
        let role = role?;
        let pid = id();
        let taken: Vec<String> = people.iter().map(|p| p.name.clone()).collect();
        let person = Person {
            id: pid.clone(),
            name: name(&taken),
            role: role.id.clone(),
            rank: if role.rank == Rank::Lead { Rank::Lead } else { Rank::Staff },
            floor: Some(h.floor.clone()),
            boss: Some(boss),
            cli: role.cli.clone(),
            model: role.model.clone(),
            effort: role.effort.clone(),
            look: role.look.clone(),
            session: None,
            worktree: None,
            branch: None,
            extra: Default::default(),
        };
        people.push(person);
        hired.push(people.len() - 1);
        Some(pid)
    };
    for h in plan.hires.iter().filter(|h| is_lead(&h.role)) {
        let Some(lead) = add(&mut people, h, FOUNDER_ID.into()) else { continue };
        for p in people.iter_mut() {
            if p.floor.as_deref() == Some(h.floor.as_str()) && p.id != lead {
                p.boss = Some(lead.clone());
            }
        }
    }
    for h in plan.hires.iter().filter(|h| !is_lead(&h.role)) {
        let lead = people.iter().find(|p| p.floor.as_deref() == Some(h.floor.as_str()) && p.rank == Rank::Lead);
        let boss = lead.map_or_else(|| FOUNDER_ID.to_string(), |p| p.id.clone());
        add(&mut people, h, boss);
    }
    let hired = hired.iter().map(|&i| people[i].clone()).collect();
    (Company { people, ..c.clone() }, hired)
}

#[cfg(test)]
#[path = "org_tests.rs"]
mod tests;
