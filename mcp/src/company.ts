/* The company seen from an agent. This side only reads company.json and queues
 * requests; the app owns the file and checks everything again on delivery. */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import type { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
import { parseOwned, personById, resolveTargets, validatePlan } from "../../src/company/org";
import type { Company, CompanyRequest, Job, JobPlan, RoleDef } from "../../src/company/types";
import { appendLine } from "./fleet.js";
import { registerKanbanTools } from "./kanban.js";
import { evaluateRoleQuality, validateRolePackDraft } from "./role_factory.js";
import { normalizePinText, pinCapReminder, safeRoomFile } from "./room_pins.js";

export {
  MAX_ACTIVE_PINS_HQ,
  MAX_ACTIVE_PINS_ROOM,
  MAX_PIN_TEXT_CHARS,
  maxActivePinsForRoom,
  normalizePinText,
  pinCapReminder,
  readActivePins,
} from "./room_pins.js";
export { loadOwnerProfile, recallMemories, updateOwnerProfile } from "./memory_recall.js";

export const companyRoot = (home = os.homedir()) => process.env.BYTEHIVE_COMPANY_ROOT?.trim() || path.join(home, ".bytehive", "company");

export function readCompany(root: string): Company | null {
  try {
    return parseOwned<Company>(fs.readFileSync(path.join(root, "company.json"), "utf8"));
  } catch {
    return null;
  }
}

/** A Lead or the Founder moves a card to Doing for someone else; only the person
 *  who does the work takes it that way, so the app's watchers follow the worker. */
export function claimsCards(root: string, personId: string): boolean {
  const rank = readCompany(root)?.people.find((p) => p.id === personId)?.rank;
  return rank !== "lead" && rank !== "founder";
}

export function readRoles(root: string): RoleDef[] {
  const dir = path.join(root, "roles");
  if (!fs.existsSync(dir)) return [];
  const out: RoleDef[] = [];
  for (const id of fs.readdirSync(dir)) {
    try {
      const def = parseOwned<Omit<RoleDef, "prompt">>(fs.readFileSync(path.join(dir, id, "role.json"), "utf8"));
      out.push({ ...def, prompt: fs.readFileSync(path.join(dir, id, "prompt.md"), "utf8") });
    } catch { /* an incomplete role is not offered */ }
  }
  return out;
}

const CLOSED: Job["status"][] = ["done", "rejected", "stopped"];

/** Every Job that still wants something, for a Founder who may have lost track of
 *  one: it has a new session after a full context, or it restarted. */
function openJobs(root: string): unknown[] {
  const dir = path.join(root, "jobs");
  if (!fs.existsSync(dir)) return [];
  const out: Job[] = [];
  for (const name of fs.readdirSync(dir).filter((n) => n.endsWith(".json")).sort()) {
    try {
      out.push(parseOwned<Job>(fs.readFileSync(path.join(dir, name), "utf8")));
    } catch { /* the app raises an alert for a damaged Job file */ }
  }
  return out.filter((j) => !CLOSED.includes(j.status)).map(({ id, title, status, tokensUsed, tokenCap, people }) => ({ id, title, status, tokensUsed, tokenCap, people }));
}

export function queueRequest(root: string, req: CompanyRequest): void {
  fs.mkdirSync(root, { recursive: true });
  appendLine(path.join(root, "requests.jsonl"), JSON.stringify(req));
}

const company = (root: string): Company => {
  const c = readCompany(root);
  if (!c) throw new Error("The company has not been set up in ByteHive yet.");
  return c;
};

function founderOnly(c: Company, id: string): void {
  if (personById(c, id)?.rank !== "founder") throw new Error("Only the Founder can do this. Ask your boss.");
}

export function sendAsMember(root: string, from: string, to: string | undefined, message: string, now: number): string {
  const text = message.trim();
  if (!text) throw new Error("message must not be empty");
  const r = resolveTargets(company(root), from, to?.trim() || null);
  if ("error" in r) throw new Error(r.error);
  for (const p of r.people) queueRequest(root, { type: "message", ts: now, from, to: p.name, message: text });
  return `queued for ${r.people.map((p) => p.name).join(", ")}. If a job holds it, you will hear back.`;
}

export function planAsFounder(root: string, from: string, job: string, plan: JobPlan, now: number): void {
  const c = company(root);
  founderOnly(c, from);
  const roles = readRoles(root);
  const errors = validatePlan(c, plan, roles);
  for (const draft of plan.newRoles ?? []) {
    for (const err of validateRolePackDraft(draft)) {
      if (!errors.includes(err)) errors.push(err);
    }
  }
  if (errors.length) throw new Error(errors.join(" "));
  queueRequest(root, { type: "plan", ts: now, from, job, plan });
}

export function listRolesSummary(root: string): unknown[] {
  return readRoles(root).map((r) => ({
    id: r.id,
    title: r.title,
    department: r.department,
    cli: r.cli,
    ...(r.model ? { model: r.model } : {}),
    ...(r.effort ? { effort: r.effort } : {}),
    skills: r.skills ?? [],
    ...(r.mcpServers?.length ? { mcpServers: r.mcpServers } : {}),
    ...(r.writablePaths?.length ? { writablePaths: r.writablePaths } : {}),
    ...(r.denyTools?.length ? { denyTools: r.denyTools } : {}),
    ...(r.handoffTemplate ? { handoffTemplate: r.handoffTemplate } : {}),
    quality: evaluateRoleQuality(r.prompt, r.handoffTemplate),
  }));
}

export interface HireStaffArgs {
  role: string;
  name?: string;
  title?: string;
  department?: string;
  prompt?: string;
  cli?: string;
  model?: string;
  effort?: string;
  skills?: Array<{ name: string; content: string }>;
  mcpServers?: string[];
  writablePaths?: string[];
  denyTools?: string[];
  handoffTemplate?: string;
  memory?: string;
  updateExisting?: boolean;
  floor?: string;
  room?: string;
}

export function hireStaffAsFounder(root: string, from: string, args: HireStaffArgs, now = Date.now()): string {
  founderOnly(company(root), from);
  const cleanRole = args.role.trim().toLowerCase().replace(/[^a-z0-9_-]/g, "-").replace(/^-+|-+$/g, "");
  if (!cleanRole || cleanRole === "founder") throw new Error("role must be a valid non-founder role id");
  const existing = readRoles(root).find((r) => r.id === cleanRole);
  if (!existing || args.updateExisting) {
    const errs = validateRolePackDraft({
      id: cleanRole,
      title: args.title?.trim() || existing?.title,
      department: args.department?.trim() || existing?.department,
      prompt: args.prompt?.trim() || existing?.prompt,
      handoffTemplate: args.handoffTemplate?.trim() || existing?.handoffTemplate,
      skills: args.skills,
    });
    if (errs.length) throw new Error(errs.join(" "));
  }
  queueRequest(root, {
    type: "hire-staff",
    ts: now,
    from,
    role: cleanRole,
    name: args.name?.trim() || undefined,
    title: args.title?.trim() || undefined,
    department: args.department?.trim() || undefined,
    prompt: args.prompt?.trim() || undefined,
    cli: args.cli?.trim() || undefined,
    model: args.model?.trim() || undefined,
    effort: args.effort?.trim() || undefined,
    skills: args.skills?.length ? args.skills : undefined,
    mcpServers: args.mcpServers !== undefined ? args.mcpServers : undefined,
    writablePaths: args.writablePaths?.length ? args.writablePaths : undefined,
    denyTools: args.denyTools?.length ? args.denyTools : undefined,
    handoffTemplate: args.handoffTemplate?.trim() || undefined,
    memory: args.memory?.trim() || undefined,
    updateExisting: args.updateExisting || undefined,
    floor: args.floor?.trim() || undefined,
    room: args.room?.trim() || undefined,
  });
  return args.updateExisting && existing
    ? `queued Role Pack upgrade for "${cleanRole}"${args.name?.trim() ? ` (+ hire ${args.name.trim()})` : ""}; synced permanently to this project's team`
    : `queued hire for role "${cleanRole}"${args.name?.trim() ? ` (${args.name.trim()})` : ""}; saved permanently to this project's team`;
}

export function statusFor(root: string, id: string): unknown {
  const c = company(root);
  const me = personById(c, id);
  const people = c.people
    .filter((p) => me?.rank === "founder" || p.floor === me?.floor || p.id === me?.boss)
    .map(({ id: pid, name, role, rank, floor, boss, model, effort }) => ({
      id: pid,
      name,
      role,
      rank,
      floor,
      boss,
      ...(model && model.toLowerCase() !== "default" ? { model } : {}),
      ...(effort && effort.toLowerCase() !== "default" ? { effort } : {}),
    }));
  const founder = me?.rank === "founder";
  return { floors: founder ? c.floors : c.floors.filter((f) => f.id === me?.floor), people, limits: c.limits, ...(founder ? { jobs: openJobs(root) } : {}) };
}

export function floorDir(root: string, id: string, floor: string): string {
  const c = company(root);
  founderOnly(c, id);
  const f = c.floors.find((x) => x.id === floor);
  if (!f) throw new Error(`Unknown floor ${floor}. See company_status.`);
  return f.dir;
}

const stageSchema = z.object({
  id: z.string().describe("Short unique stage id, like research, design, build, qa"),
  floor: z.string(),
  title: z.string(),
  role: z.string().describe("Specialist role id, like researcher, designer, developer, qa, marketing"),
  desc: z.string().optional(),
  dependsOn: z.array(z.string()).optional().describe("Stage ids that must complete before this stage starts"),
  inputArtifacts: z.array(z.string()).optional(),
  outputArtifact: z.string().optional().describe("Path to the deliverable file produced by this stage"),
  reviewerRole: z.string().optional().describe("Independent reviewer role id, such as qa or founder"),
  assignee: z.string().optional().describe("Existing specialist name, or omit to match by role"),
});

const planSchema = {
  job: z.string().describe("The job / mission id, like J-0142"),
  summary: z.string().describe("What will be done, in two lines, for the owner to read"),
  cards: z.array(z.object({
    floor: z.string(),
    title: z.string(),
    desc: z.string(),
    checklist: z.array(z.string()),
    assignee: z.string().optional().describe("Name of an existing person, or omit to match by role"),
  })).optional().default([]),
  stages: z.array(stageSchema).optional().describe("Preferred: discipline-owned Mission pipeline stages with dependencies and handoffs"),
  hires: z.array(z.object({ role: z.string(), floor: z.string() })),
  tokenCap: z.number().int().positive().optional(),
  newRoles: z.array(z.object({
    id: z.string().describe("Short lowercase id, like revops-analyst"),
    title: z.string(),
    department: z.string(),
    prompt: z.string().describe("Deep 4-pillar SOP prompt (>=320 chars): Mission & Domain Mastery, Step-by-Step SOP & Frameworks, Hard Guardrails & Anti-Patterns, Quality Bar & Verification Rubric."),
    cli: z.string().optional(),
    model: z.string().optional(),
    effort: z.string().optional(),
    skills: z.array(z.object({ name: z.string(), content: z.string() })).optional().describe("Focused domain skills saved as roles/<id>/skills/<name>/SKILL.md"),
    mcpServers: z.array(z.string()).optional(),
    writablePaths: z.array(z.string()).optional(),
    denyTools: z.array(z.string()).optional(),
    handoffTemplate: z.string().optional().describe("Required concrete deliverables & handoff contract (>=16 chars)"),
    memory: z.string().optional(),
  })).optional().describe("Roles to create when none fits. Staff only, saved only if the owner approves; hire them in hires by id."),
};

function readMissions(root: string, jobId?: string): unknown {
  const dir = path.join(root, "missions");
  if (!fs.existsSync(dir)) return jobId ? { error: `Mission ${jobId} not found.` } : [];
  if (jobId) {
    const file = path.join(dir, jobId, "mission.json");
    if (!fs.existsSync(file)) throw new Error(`Mission ${jobId} not found.`);
    return parseOwned<unknown>(fs.readFileSync(file, "utf8"));
  }
  const out: unknown[] = [];
  for (const name of fs.readdirSync(dir).sort()) {
    const file = path.join(dir, name, "mission.json");
    if (!fs.existsSync(file)) continue;
    try {
      const m = parseOwned<{ jobId: string; title: string; summary: string; stages?: Array<{ id: string; role: string; status: string; assigneeName?: string; outputArtifact?: string }>; feed?: unknown[] }>(fs.readFileSync(file, "utf8"));
      out.push({
        jobId: m.jobId,
        title: m.title,
        summary: m.summary,
        stages: m.stages?.map((s) => ({ id: s.id, role: s.role, status: s.status, assignee: s.assigneeName, artifact: s.outputArtifact })) ?? [],
        recentFeed: (m.feed ?? []).slice(-6),
      });
    } catch { /* skip unreadable mission */ }
  }
  return out;
}

interface RoomKeyPoint {
  id: string;
  kind: string;
  text: string;
  author: string;
  refs?: string[];
  seq: number;
  resolved?: boolean;
}

interface RoomMessage {
  seq: number;
  ts: number;
  fromId: string;
  fromName: string;
  role: string;
  kind: string;
  text: string;
  artifact?: string;
  pinId?: string;
}

interface RoomFile {
  id: string;
  title: string;
  floorId?: string;
  nextSeq?: number;
  messages?: RoomMessage[];
  keyPoints?: RoomKeyPoint[];
  cursors?: Record<string, number>;
}

function readCursorMap(root: string, personId: string): Record<string, number> {
  const file = path.join(root, "rooms", "cursors", `${safeRoomFile(personId)}.json`);
  try {
    return parseOwned<Record<string, number>>(fs.readFileSync(file, "utf8"));
  } catch {
    return {};
  }
}

function writeCursorMap(root: string, personId: string, map: Record<string, number>): void {
  const dir = path.join(root, "rooms", "cursors");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, `${safeRoomFile(personId)}.json`), JSON.stringify(map));
}

/** Reads a group chat room in token-saving delta or lossless digest mode and advances this agent's cursor. */
export function readRoomDelta(
  root: string,
  personId: string,
  roomId = "team-hq",
  mode: "delta" | "digest" | "full" = "delta",
): unknown {
  const id = roomId.trim() || "team-hq";
  const file = path.join(root, "rooms", `${safeRoomFile(id)}.json`);
  if (!fs.existsSync(file)) {
    const dir = path.join(root, "rooms");
    const available = fs.existsSync(dir)
      ? fs.readdirSync(dir).filter((n) => n.endsWith(".json")).map((n) => n.slice(0, -5))
      : [];
    return { room: id, keyPoints: [], messages: [], note: "Room has no messages yet.", availableRooms: available };
  }
  const room = parseOwned<RoomFile>(fs.readFileSync(file, "utf8"));
  const rawMsgs = room.messages ?? [];
  const activePins = (room.keyPoints ?? []).filter((k) => !k.resolved);
  const latestSeq = rawMsgs.length ? rawMsgs[rawMsgs.length - 1].seq : 0;
  const allMsgs = id.startsWith("dm-") ? rawMsgs.filter((m) => m.role !== "kanban") : rawMsgs;

  const cursorMap = readCursorMap(root, personId);
  const engineCursor = room.cursors?.[personId] ?? 0;
  const cursor = Math.max(engineCursor, cursorMap[id] ?? 0);

  if (mode === "full") {
    if (latestSeq > cursor) {
      cursorMap[id] = latestSeq;
      writeCursorMap(root, personId, cursorMap);
    }
    return { room: room.id, title: room.title, mode: "full", keyPoints: activePins, messages: allMsgs };
  }

  const unread = allMsgs.filter((m) => m.seq > cursor);
  const compact = mode === "digest" || cursor === 0 || unread.length > 8;
  const shown = compact ? allMsgs.slice(-6) : unread;
  const compactedCount = compact ? Math.max(0, (mode === "digest" ? allMsgs.length : unread.length) - shown.length) : 0;

  if (latestSeq > cursor) {
    cursorMap[id] = latestSeq;
    writeCursorMap(root, personId, cursorMap);
  }

  return {
    room: room.id,
    title: room.title,
    mode: compact ? "digest" : "delta",
    cursorBefore: cursor,
    cursorNow: latestSeq,
    compactedMessages: compactedCount,
    keyPoints: activePins.map((k) => ({ id: k.id, kind: k.kind, author: k.author, text: k.text, ...(k.refs?.length ? { refs: k.refs } : {}) })),
    messages: shown.map((m) => ({
      seq: m.seq,
      from: m.fromName,
      role: m.role,
      kind: m.kind,
      text: m.text,
      ...(m.pinId ? { pin: m.pinId } : {}),
      ...(m.artifact ? { artifact: m.artifact } : {}),
    })),
  };
}

type Reply = { content: { type: "text"; text: string }[]; isError?: boolean };
const reply = (fn: () => unknown): Reply => {
  try {
    const out = fn();
    return { content: [{ type: "text", text: typeof out === "string" ? out : JSON.stringify(out, null, 2) }] };
  } catch (e) {
    return { content: [{ type: "text", text: e instanceof Error ? e.message : String(e) }], isError: true };
  }
};

/** Tools only members of the company get. */
export function registerCompanyTools(server: McpServer, personId: string, root = companyRoot()): void {
  server.registerTool("company_status", {
    description: "The floors and people you can see in the company, and its limits. The Founder also gets every open job.",
    inputSchema: {},
  }, async () => reply(() => statusFor(root, personId)));

  server.registerTool("role_list", {
    description: "Roles the Founder can hire, including CLI/model/effort, skills, MCP servers, writable paths, handoff template, and harness quality readiness.",
    inputSchema: {},
  }, async () => reply(() => listRolesSummary(root)));

  server.registerTool("job_plan", {
    description: "CEO only: send a Mission plan (stages + hires) for the owner to approve. Hires and pipeline execution start only after approval.",
    inputSchema: planSchema,
  }, async ({ job, summary, cards, stages, hires, tokenCap, newRoles }) =>
    reply(() => { planAsFounder(root, personId, job, { summary, cards: cards ?? [], stages, hires, tokenCap, newRoles }, Date.now()); return "plan sent, wait for the owner's approval"; }));

  server.registerTool("job_finish", {
    description: "CEO only: report a Mission finished so the owner can review and merge it. If an ask needs no work, call this while planning with your answer as the summary.",
    inputSchema: { job: z.string(), summary: z.string() },
  }, async ({ job, summary }) => reply(() => {
    founderOnly(company(root), personId);
    queueRequest(root, { type: "job-done", ts: Date.now(), from: personId, job, summary });
    return "reported to the owner";
  }));

  server.registerTool("mission_status", {
    description: "Read the Mission pipeline stages, handoffs, artifacts, and recent Team Feed. Pass job for one Mission in full, or omit for all active Missions.",
    inputSchema: { job: z.string().optional().describe("Mission id, like J-0001") },
  }, async ({ job }) => reply(() => readMissions(root, job)));

  server.registerTool("team_post", {
    description: "Post a decision, question, or update to the shared Mission room feed so teammates and the CEO stay aligned.",
    inputSchema: {
      job: z.string().describe("Mission id, like J-0001"),
      text: z.string().describe("Concise update, question, or decision"),
      stage: z.string().optional().describe("Optional stage id"),
      artifact: z.string().optional().describe("Optional related file path"),
    },
  }, async ({ job, text, stage, artifact }) => reply(() => {
    company(root);
    const trimmed = text.trim();
    if (!trimmed) throw new Error("text must not be empty");
    queueRequest(root, { type: "team-post", ts: Date.now(), from: personId, job, stage, text: trimmed, artifact });
    return "posted to mission feed";
  }));

  server.registerTool("stage_submit", {
    description: "Specialist: submit your completed Mission stage with a concise handoff (<=300 words) and deliverable path. Automatically wakes QA/Reviewer or the next specialist stage.",
    inputSchema: {
      job: z.string().describe("Mission id, like J-0001"),
      stage: z.string().describe("Stage id from mission_status"),
      handoff: z.string().describe("Concise handoff summary (what changed, key decisions, verification run)"),
      artifact: z.string().optional().describe("Path to the produced deliverable file"),
    },
  }, async ({ job, stage, handoff, artifact }) => reply(() => {
    company(root);
    const trimmed = handoff.trim();
    if (!trimmed) throw new Error("handoff must not be empty");
    queueRequest(root, { type: "stage-submit", ts: Date.now(), from: personId, job, stage, handoff: trimmed, artifact });
    return `submitted stage ${stage}; downstream reviewer or next specialist will be notified`;
  }));

  server.registerTool("stage_verdict", {
    description: "QA / Reviewer: submit an independent pass or fail verdict with concrete evidence for a stage in review.",
    inputSchema: {
      job: z.string().describe("Mission id, like J-0001"),
      stage: z.string().describe("Stage id under review"),
      pass: z.boolean().describe("true if acceptance criteria pass with evidence, false to return for fixes"),
      notes: z.string().describe("Evidence of checks run, or exact file + reproduction steps on failure"),
    },
  }, async ({ job, stage, pass, notes }) => reply(() => {
    company(root);
    const trimmed = notes.trim();
    if (!trimmed) throw new Error("notes must not be empty");
    queueRequest(root, { type: "stage-verdict", ts: Date.now(), from: personId, job, stage, pass, notes: trimmed });
    return pass ? `verdict PASS recorded for ${stage}` : `verdict FAIL recorded for ${stage}; author notified`;
  }));

  server.registerTool("room_post", {
    description: "Post a concise message to a shared team group chat room (`team-hq`, `proj-<floor>`, `ch-<slug>`, `mission-<job>`, or `dm-<person>`). Zero-broadcast by default: pass `notify: []` for silent FYI (0 wake tokens even if prose mentions `@Name`), omit `notify` to wake prose `@mentions`, or pass `notify: [...]` to wake strictly named teammates. PIN DISCIPLINE: hard cap 3 active pins in #team-hq (5 in other rooms), <=160 chars single line; ONLY pin critical active constraints or unresolved blockers; never spam pins for routine updates or handoffs. Pass `resolvePin`/`resolvePins` (with optional empty `text`) to silently clear finished pins.",
    inputSchema: {
      room: z.string().default("team-hq").describe("Room id: team-hq, proj-<floor>, ch-<slug>, mission-<job>, or dm-<person>"),
      text: z.string().optional().default("").describe("Concise message for the room (may be omitted when only resolving pins)"),
      notify: z.array(z.string()).optional().describe("Specific teammate names/roles to wake ([] = silent FYI, omitted = prose @mentions)"),
      pinKind: z.enum(["decision", "constraint", "artifact", "question"]).optional().describe("RARE: hard cap 3 active pins in #team-hq (5 in other rooms; overflow auto-evicts oldest). Only pin critical constraints/blockers, never routine updates/handoffs."),
      pinText: z.string().optional().describe("Single-line pin summary (<=160 chars; newlines collapsed and clamped automatically; defaults to text)"),
      resolvePin: z.string().optional().describe("Single pin id to mark resolved (e.g. Q1)"),
      resolvePins: z.array(z.string()).optional().describe("Multiple pin ids to mark resolved in one call (e.g. ['A1', 'Q1'])"),
      artifact: z.string().optional().describe("Optional related file path"),
    },
  }, async (args) => reply(() => postRoomMessage(root, personId, args)));

  server.registerTool("room_read", {
    description: "Read a shared team chat room without reloading old context. Default `delta` mode returns only unread messages since your cursor (or lossless pinned key points + last 6 messages on cold start) and advances your cursor.",
    inputSchema: {
      room: z.string().default("team-hq").describe("Room id: team-hq, proj-<floor>, ch-<slug>, mission-<job>, or dm-<person>"),
      mode: z.enum(["delta", "digest", "full"]).optional().default("delta").describe("delta = unread only (cheapest), digest = all active key points + last 6 msgs, full = hot window"),
    },
  }, async ({ room, mode }) => reply(() => {
    company(root);
    return readRoomDelta(root, personId, room, mode ?? "delta");
  }));

  server.registerTool("team_hire", {
    description: "CEO only: hire a specialist or manufacture/upgrade a deep production Role Pack (4-pillar prompt, SKILL.md files, handoffTemplate, MCP servers, writablePaths, model/effort, memory). Persists permanently to company.json and roles/<id>/.",
    inputSchema: {
      role: z.string().describe("Short lowercase role id (e.g. developer, qa, or a new custom role like revops-analyst)"),
      name: z.string().optional().describe("Optional human name for the teammate (e.g. Minh, Linh). Defaults to next available persona name."),
      title: z.string().optional().describe("Role display title when creating/upgrading a custom role"),
      department: z.string().optional().describe("Department when creating/upgrading a custom role"),
      prompt: z.string().optional().describe("Deep 4-pillar SOP prompt (>=320 chars): Mission & Domain Mastery, Step-by-Step SOP & Frameworks, Hard Guardrails & Anti-Patterns, Quality Bar & Verification Rubric."),
      cli: z.string().optional().describe("AI engine id (claude, codex, gemini, opencode, agy). Defaults to CEO's active engine."),
      model: z.string().optional().describe("Optional model ID override for this specialist. Omit for role/CLI default."),
      effort: z.string().optional().describe("Optional reasoning/effort override (low, medium, high, xhigh, max where supported)."),
      skills: z.array(z.object({ name: z.string(), content: z.string() })).optional().describe("Focused domain skills saved as roles/<id>/skills/<name>/SKILL.md"),
      mcpServers: z.array(z.string()).optional().describe("Least-privilege specialist MCP server names alongside bytehive (pass [] with updateExisting: true to clear)"),
      writablePaths: z.array(z.string()).optional().describe("Domain glob paths this specialist is expected to edit"),
      denyTools: z.array(z.string()).optional().describe("Tools explicitly denied for this role"),
      handoffTemplate: z.string().optional().describe("Concrete deliverables & handoff contract (>=16 chars, required for new/upgraded Role Packs)"),
      memory: z.string().optional().describe("Initial domain memory seeded into roles/<id>/memory.md"),
      updateExisting: z.boolean().optional().describe("Set true to upgrade an existing Role Pack's harness/skills in place without duplicating the person"),
      floor: z.string().optional().describe("Target project floor id. Defaults to this project's floor."),
      room: z.string().optional().describe("Room id to post hiring confirmation into (defaults to team-hq)."),
    },
  }, async (args) => reply(() => hireStaffAsFounder(root, personId, args)));

  registerKanbanTools(server, personId, root, () => company(root), (req) => queueRequest(root, req), reply);
}

export interface RoomPostArgs {
  room?: string;
  text?: string;
  notify?: string[];
  pinKind?: "decision" | "constraint" | "artifact" | "question";
  pinText?: string;
  resolvePin?: string;
  resolvePins?: string[];
  artifact?: string;
}

export function postRoomMessage(root: string, personId: string, args: RoomPostArgs, now = Date.now()): string {
  company(root);
  const trimmed = (args.text ?? "").trim();
  const resolvedList = [...(args.resolvePin ? [args.resolvePin] : []), ...(args.resolvePins ?? [])]
    .map((s) => s.trim())
    .filter(Boolean);
  if (!trimmed && resolvedList.length === 0) throw new Error("text must not be empty");
  const targetRoom = (args.room ?? "").trim() || "team-hq";
  const effectivePinKind = trimmed ? args.pinKind : undefined;
  const cleanPinText = effectivePinKind ? normalizePinText((args.pinText ?? "").trim() || trimmed) : undefined;
  const pinNote = effectivePinKind && cleanPinText ? pinCapReminder(root, targetRoom, cleanPinText, resolvedList) : undefined;

  queueRequest(root, {
    type: "room-post",
    ts: now,
    from: personId,
    room: targetRoom,
    text: trimmed,
    ...(trimmed ? (args.notify !== undefined ? { notify: args.notify } : {}) : { notify: [] }),
    pinKind: effectivePinKind,
    pinText: cleanPinText,
    resolvePin: args.resolvePin,
    resolvePins: args.resolvePins ?? [],
    artifact: trimmed ? args.artifact : undefined,
  });
  if (!trimmed) {
    return `resolved ${resolvedList.join(", ")} silently in #${targetRoom}`;
  }
  return formatRoomPostReply(targetRoom, args.notify, pinNote);
}

export function formatRoomPostReply(targetRoom: string, notify: string[] | undefined, pinNote?: string): string {
  const base = notify === undefined
    ? `posted to #${targetRoom}; waking any @mentioned teammates`
    : notify.length === 0
      ? `posted silently to #${targetRoom} (0 extra wake tokens)`
      : `posted to #${targetRoom}; waking ${notify.join(", ")} with unread delta`;
  return pinNote ? `${base} [${pinNote}]` : base;
}
