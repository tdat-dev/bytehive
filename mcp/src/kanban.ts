/* Per-agent Kanban board MCP helpers: company-grade work item validation,
 * mandatory Ready -> Doing -> InReview -> Done lifecycle checks, and self-approval guards. */
import fs from "node:fs";
import path from "node:path";
import type { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
import type { Company, CompanyRequest, Person } from "../../src/company/types";

export type TaskStatus = "ready" | "doing" | "in-review" | "done";
export type TaskAction = "start" | "submit_review" | "approve" | "reject";

export interface AgentTask {
  id: string;
  assigneeId: string;
  floor?: string;
  title: string;
  deliverable: string;
  scope: string;
  status: TaskStatus;
  reviewerId?: string;
  reviewNote?: string;
  createdBy: string;
  createdAt: number;
  updatedAt: number;
  completedAt?: number;
  ttlHours: number;
}

interface KanbanDisk {
  nextId?: number;
  tasks?: AgentTask[];
}

export const MAX_OPEN_TASKS = 6;
export const MIN_TITLE_LEN = 8;
const HOUR_MS = 3_600_000;
const STALE_TTL_HOURS = 72;

function stripBom(raw: string): string {
  return raw.charCodeAt(0) === 0xfeff ? raw.slice(1) : raw;
}

export function readKanban(root: string, now = Date.now()): AgentTask[] {
  const file = path.join(root, "kanban.json");
  try {
    const disk = JSON.parse(stripBom(fs.readFileSync(file, "utf8"))) as KanbanDisk;
    const list = Array.isArray(disk.tasks) ? disk.tasks : [];
    return list.filter((t) => {
      if (t.status === "done") {
        const doneAt = t.completedAt ?? t.updatedAt ?? 0;
        const ttl = Math.max(1, t.ttlHours ?? 24) * HOUR_MS;
        return now - doneAt < ttl;
      }
      if (t.status === "ready" || t.status === "doing") {
        return now - (t.updatedAt ?? 0) < STALE_TTL_HOURS * HOUR_MS;
      }
      return true;
    });
  } catch {
    return [];
  }
}

function resolvePerson(c: Company, raw: string): Person | undefined {
  const token = raw.trim().replace(/^@/, "").toLowerCase();
  if (!token) return undefined;
  if (token === "ceo" || token === "founder") {
    return c.people.find((p) => p.rank === "founder" || p.id === "founder");
  }
  return c.people.find(
    (p) => p.id.toLowerCase() === token || p.name.toLowerCase() === token || p.role.toLowerCase() === token,
  );
}

function isReviewerRole(p: Person | undefined): boolean {
  return !!p && (p.rank === "founder" || p.rank === "lead" || p.role.toLowerCase() === "qa");
}

export function listKanbanTasks(
  c: Company,
  root: string,
  callerId: string,
  targetPerson?: string,
  now = Date.now(),
): Record<string, unknown> {
  const caller = c.people.find((p) => p.id === callerId);
  if (!caller) throw new Error(`You are not on the company roster (${callerId}).`);
  const all = readKanban(root, now);
  const raw = targetPerson?.trim();
  if (!raw) {
    const mine = all.filter((t) => t.assigneeId === caller.id);
    const openCount = mine.filter((t) => t.status !== "done").length;
    return { assignee: caller.name, assigneeId: caller.id, openCount, maxOpen: MAX_OPEN_TASKS, tasks: mine };
  }
  if (!isReviewerRole(caller)) {
    const resolved = resolvePerson(c, raw);
    if (!resolved || resolved.id !== caller.id) {
      throw new Error("Only CEO, Lead, or QA can inspect another specialist's Kanban board.");
    }
  }
  if (raw === "*" || raw.toLowerCase() === "all") {
    return { scope: "all", total: all.length, tasks: all };
  }
  const target = resolvePerson(c, raw);
  if (!target) throw new Error(`Unknown teammate "${raw}".`);
  const mine = all.filter((t) => t.assigneeId === target.id);
  const openCount = mine.filter((t) => t.status !== "done").length;
  return { assignee: target.name, assigneeId: target.id, openCount, maxOpen: MAX_OPEN_TASKS, tasks: mine };
}

export function validateTaskCreate(
  c: Company,
  root: string,
  callerId: string,
  input: { title: string; deliverable: string; scope: string; assignee?: string; reviewer?: string },
  now = Date.now(),
): { assigneeId: string; assigneeName: string; title: string; deliverable: string; scope: string; reviewer?: string } {
  const caller = c.people.find((p) => p.id === callerId);
  if (!caller) throw new Error(`You are not on the company roster (${callerId}).`);
  const title = input.title.trim();
  if (title.length < MIN_TITLE_LEN) {
    throw new Error(`Task title must be at least ${MIN_TITLE_LEN} characters — avoid micro-tasks; create a complete company-grade work item.`);
  }
  const deliverable = input.deliverable.trim();
  if (!deliverable) throw new Error("deliverable is required — name the concrete file, artifact, or outcome.");
  const scope = input.scope.trim();
  if (!scope) throw new Error("scope is required — specify the bounded module or feature.");

  let target = caller;
  if (input.assignee?.trim()) {
    const resolved = resolvePerson(c, input.assignee);
    if (!resolved) throw new Error(`Unknown assignee "${input.assignee}".`);
    if (resolved.id !== caller.id && caller.rank === "staff") {
      throw new Error("Only CEO or Lead can create tasks on another specialist's board.");
    }
    target = resolved;
  }
  let reviewer: string | undefined;
  if (input.reviewer?.trim()) {
    const rev = resolvePerson(c, input.reviewer);
    if (!rev) throw new Error(`Unknown reviewer "${input.reviewer}".`);
    if (rev.id === target.id) throw new Error("Reviewer must be independent from the task assignee.");
    reviewer = rev.id;
  }

  const existing = readKanban(root, now).filter((t) => t.assigneeId === target.id && t.status !== "done");
  if (existing.some((t) => t.title.toLowerCase() === title.toLowerCase())) {
    throw new Error(`An active task titled "${title}" already exists on ${target.name}'s board.`);
  }
  if (existing.length >= MAX_OPEN_TASKS) {
    throw new Error(`Open task cap reached (${existing.length}/${MAX_OPEN_TASKS}) for ${target.name}. Complete or consolidate existing items first.`);
  }
  return { assigneeId: target.id, assigneeName: target.name, title, deliverable, scope, reviewer };
}

export function validateTaskTransition(
  c: Company,
  root: string,
  callerId: string,
  input: { taskId: string; action: TaskAction; note?: string; artifact?: string },
  now = Date.now(),
): { taskId: string; action: TaskAction; summary: string } {
  const caller = c.people.find((p) => p.id === callerId);
  if (!caller) throw new Error(`You are not on the company roster (${callerId}).`);
  const taskId = input.taskId.trim();
  const tasks = readKanban(root, now);
  const task = tasks.find((t) => t.id.toLowerCase() === taskId.toLowerCase());
  if (!task) throw new Error(`Task "${taskId}" not found on kanban.json.`);

  const canOperate = caller.id === task.assigneeId || caller.rank === "founder" || caller.rank === "lead";
  if (input.action === "start") {
    if (!canOperate) throw new Error("Only the assigned specialist, floor Lead, or CEO can start this task.");
    if (task.status !== "ready") throw new Error(`Task ${task.id} is ${task.status}; only Ready tasks can be started.`);
    return { taskId: task.id, action: input.action, summary: `queued ${task.id} -> Doing` };
  }
  if (input.action === "submit_review") {
    if (!canOperate) throw new Error("Only the assigned specialist, floor Lead, or CEO can submit this task for review.");
    if (task.status !== "doing") throw new Error(`Task ${task.id} is ${task.status}; move it to Doing before submitting for review.`);
    return { taskId: task.id, action: input.action, summary: `queued ${task.id} -> In Review (reviewer will be woken)` };
  }
  if (task.status !== "in-review") {
    throw new Error(`Task ${task.id} is ${task.status}; only In Review tasks can be approved or rejected.`);
  }
  if (caller.id === task.assigneeId && caller.rank !== "founder") {
    throw new Error("Specialists cannot self-review (approve/reject) their own tasks. Wait for QA, Lead, CEO, or Owner review.");
  }
  const allowed = isReviewerRole(caller) || task.reviewerId === caller.id;
  if (!allowed) {
    throw new Error("Only QA, floor Lead, CEO, or the assigned reviewer can approve or reject In Review tasks.");
  }
  const dest = input.action === "approve" ? "Done" : "Doing (changes requested)";
  return { taskId: task.id, action: input.action, summary: `queued ${task.id} -> ${dest}` };
}

type ToolReply = { content: Array<{ type: "text"; text: string }>; isError?: boolean };

export function registerKanbanTools(
  server: McpServer,
  personId: string,
  root: string,
  getCompany: () => Company,
  queue: (req: CompanyRequest) => void,
  wrap: (fn: () => unknown) => ToolReply,
): void {
  server.registerTool("task_list", {
    description: "Read your personal specialist Kanban board (Ready, Doing, In Review, Done). CEO, Lead, and QA may pass `person` (name/id/role or 'all') to inspect other boards.",
    inputSchema: {
      person: z.string().optional().describe("Optional specialist name/id/role (or 'all') — CEO/Lead/QA only; omit for your own board"),
    },
  }, async ({ person }) => wrap(() => listKanbanTasks(getCompany(), root, personId, person)));

  server.registerTool("task_create", {
    description: "Create one complete company-grade work item on a specialist's Kanban board (no random micro-tasks; title >= 8 chars, concrete deliverable + scope required, max 6 open tasks).",
    inputSchema: {
      title: z.string().describe("Complete work item title (>= 8 chars)"),
      deliverable: z.string().describe("Concrete deliverable file, PR, or verifiable output"),
      scope: z.string().describe("Bounded module or feature scope"),
      assignee: z.string().optional().describe("Optional target specialist (CEO/Lead only; defaults to yourself)"),
      reviewer: z.string().optional().describe("Optional independent reviewer (auto-selects QA -> Lead -> CEO on submit)"),
    },
  }, async ({ title, deliverable, scope, assignee, reviewer }) => wrap(() => {
    const v = validateTaskCreate(getCompany(), root, personId, { title, deliverable, scope, assignee, reviewer });
    queue({
      type: "task-create",
      ts: Date.now(),
      from: personId,
      assignee: v.assigneeId,
      title: v.title,
      deliverable: v.deliverable,
      scope: v.scope,
      reviewer: v.reviewer,
    });
    return `queued task "${v.title}" on ${v.assigneeName}'s Kanban board (Ready)`;
  }));

  server.registerTool("task_transition", {
    description: "Advance a Kanban task along the mandatory lifecycle: start (Ready->Doing), submit_review (Doing->In Review; wakes QA/Lead/CEO), approve (In Review->Done; no self-approval), or reject (In Review->Doing with feedback).",
    inputSchema: {
      taskId: z.string().describe("Kanban task id, e.g. T-0001"),
      action: z.enum(["start", "submit_review", "approve", "reject"]).describe("Lifecycle transition"),
      note: z.string().optional().describe("Verification summary (submit_review) or review feedback (approve/reject)"),
      artifact: z.string().optional().describe("Optional updated deliverable path when submitting for review"),
    },
  }, async ({ taskId, action, note, artifact }) => wrap(() => {
    const v = validateTaskTransition(getCompany(), root, personId, { taskId, action, note, artifact });
    queue({
      type: "task-transition",
      ts: Date.now(),
      from: personId,
      taskId: v.taskId,
      action: v.action,
      note: note?.trim() || undefined,
      artifact: artifact?.trim() || undefined,
    });
    return v.summary;
  }));
}
