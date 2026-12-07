import { describe, it, expect, beforeEach, afterEach } from "vitest";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { claimsCards, companyRoot, floorDir, formatRoomPostReply, hireStaffAsFounder, listRolesSummary, maxActivePinsForRoom, normalizePinText, planAsFounder, postRoomMessage, queueRequest, readCompany, readRoles, readRoomDelta, sendAsMember, statusFor } from "./company.js";
import { listKanbanTasks, validateTaskCreate, validateTaskTransition } from "./kanban.js";

describe("companyRoot", () => {
  afterEach(() => { delete process.env.BYTEHIVE_COMPANY_ROOT; });
  it("is the home folder's company by default", () => {
    expect(companyRoot("C:\\h")).toBe(path.join("C:\\h", ".bytehive", "company"));
  });
  it("follows the app when it runs a sandbox", () => {
    process.env.BYTEHIVE_COMPANY_ROOT = "D:\\sandbox";
    expect(companyRoot("C:\\h")).toBe("D:\\sandbox");
  });
});

let root: string;
const look = { shirt: "#fff", hair: "#000", prop: "none" };
const people = [
  { id: "founder", name: "Founder", role: "founder", rank: "founder", floor: null, boss: null, cli: "claude", look },
  { id: "l1", name: "Hai", role: "lead", rank: "lead", floor: "a", boss: "founder", cli: "claude", look },
  { id: "d1", name: "Linh", role: "developer", rank: "staff", floor: "a", boss: "l1", cli: "claude", look },
];
const limits = { peoplePerJob: 5, peoplePerLead: 5, peopleTotal: 20, tokensPerJob: 5000000, stallMinutes: 10, maxReturns: 3 };

beforeEach(() => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), "bytehive-company-"));
  fs.writeFileSync(path.join(root, "company.json"), JSON.stringify({ version: 1, floors: [{ id: "a", dir: "D:\\a", name: "a" }], people, limits, nextJob: 1 }));
  const r = path.join(root, "roles", "developer");
  fs.mkdirSync(r, { recursive: true });
  fs.writeFileSync(path.join(r, "role.json"), JSON.stringify({ id: "developer", title: "Developer", department: "Eng", rank: "staff", cli: "claude", denyTools: [], look, skills: [] }));
  fs.writeFileSync(path.join(r, "prompt.md"), "p");
});
afterEach(() => fs.rmSync(root, { recursive: true, force: true }));

const lines = () => fs.readFileSync(path.join(root, "requests.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));

describe("claimsCards", () => {
  it("lets only the people who do the work take a card by moving it to Doing", () => {
    expect(claimsCards(root, "d1")).toBe(true);
    expect(claimsCards(root, "l1")).toBe(false);
    expect(claimsCards(root, "founder")).toBe(false);
    expect(claimsCards(root, "nobody")).toBe(true);
  });
});

describe("company MCP", () => {
  it("reads the roster", () => {
    expect(readCompany(root)?.people.length).toBe(3);
  });
  it("reads files saved with a byte order mark, as Windows editors do", () => {
    for (const f of ["company.json", path.join("roles", "developer", "role.json")]) {
      const at = path.join(root, f);
      fs.writeFileSync(at, `﻿${fs.readFileSync(at, "utf8")}`);
    }
    expect(readCompany(root)?.people.length).toBe(3);
    expect(readRoles(root).map((r) => r.id)).toEqual(["developer"]);
  });
  it("queues a message to the boss when no target is given", () => {
    expect(sendAsMember(root, "d1", undefined, "done", 5)).toBe("queued for Hai. If a job holds it, you will hear back.");
    expect(lines()[0]).toMatchObject({ type: "message", from: "d1", to: "Hai", message: "done", ts: 5 });
  });
  it("tells a person with nobody to message so, instead of saying it was sent", () => {
    const at = path.join(root, "company.json");
    fs.writeFileSync(at, JSON.stringify({ version: 1, floors: [], people: [people[0]], limits, nextJob: 1 }));
    expect(() => sendAsMember(root, "founder", undefined, "hi", 5)).toThrow(/nobody/);
    expect(fs.existsSync(path.join(root, "requests.jsonl"))).toBe(false);
  });
  it("allows direct messaging to CEO and same-floor peers, while refusing cross-floor staff", () => {
    const at = path.join(root, "company.json");
    const peer = { id: "d2", name: "Minh", role: "developer", rank: "staff", floor: "a", boss: "founder", cli: "claude", look };
    const other = { id: "d3", name: "Vy", role: "developer", rank: "staff", floor: "b", boss: "founder", cli: "claude", look };
    fs.writeFileSync(at, JSON.stringify({
      version: 1,
      floors: [{ id: "a", dir: "D:\\a", name: "a" }, { id: "b", dir: "D:\\b", name: "b" }],
      people: [...people, peer, other],
      limits,
      nextJob: 1,
    }));
    expect(() => sendAsMember(root, "d1", "Vy", "hi", 5)).toThrow(/Hai/);
    expect(fs.existsSync(path.join(root, "requests.jsonl"))).toBe(false);
    expect(sendAsMember(root, "d1", "Minh", "check API", 6)).toContain("Minh");
    expect(sendAsMember(root, "d1", "Founder", "escalate", 7)).toContain("Founder");
  });
  it("accepts a 2-tier specialist stage pipeline without a Lead and rejects cycles", () => {
    const good = {
      summary: "Design and build",
      cards: [],
      stages: [
        { id: "s1", floor: "a", title: "Spec", role: "developer", outputArtifact: "docs/spec.md" },
        { id: "s2", floor: "a", title: "Build", role: "developer", dependsOn: ["s1"], reviewerRole: "founder" },
      ],
      hires: [{ role: "developer", floor: "a" }, { role: "developer", floor: "a" }],
    };
    planAsFounder(root, "founder", "J-0002", good, 8);
    expect(lines()[0]).toMatchObject({ type: "plan", job: "J-0002" });
    const cyclic = {
      ...good,
      stages: [
        { id: "s1", floor: "a", title: "A", role: "developer", dependsOn: ["s2"] },
        { id: "s2", floor: "a", title: "B", role: "developer", dependsOn: ["s1"] },
      ],
    };
    expect(() => planAsFounder(root, "founder", "J-0003", cyclic, 9)).toThrow(/cycle/i);
  });
  it("only lets the Founder plan, and validates the plan", () => {
    const plan = { summary: "s", cards: [], hires: [{ role: "developer", floor: "a" }] };
    expect(() => planAsFounder(root, "l1", "J-0001", plan, 5)).toThrow(/Founder/);
    expect(() => planAsFounder(root, "founder", "J-0001", { ...plan, hires: [{ role: "ghost", floor: "a" }] }, 5)).toThrow(/ghost/);
    planAsFounder(root, "founder", "J-0001", plan, 5);
    expect(lines()[0]).toMatchObject({ type: "plan", job: "J-0001" });
  });
  it("lets the Founder read any floor and others only their own", () => {
    expect(floorDir(root, "founder", "a")).toBe("D:\\a");
    expect(() => floorDir(root, "d1", "a")).toThrow(/Founder/);
  });
  it("shows the Founder the floors and people", () => {
    expect(statusFor(root, "founder")).toMatchObject({ floors: [{ id: "a" }], people: expect.any(Array) });
  });
  it("reads group chat rooms in lossless digest mode on cold start and delta-only on follow-up", () => {
    const dir = path.join(root, "rooms");
    fs.mkdirSync(dir, { recursive: true });
    const msgs = Array.from({ length: 12 }, (_, i) => ({
      seq: i + 1,
      ts: 100 + i,
      fromId: "founder",
      fromName: "CEO",
      role: "founder",
      kind: "ceo",
      text: `msg ${i + 1}`,
    }));
    fs.writeFileSync(
      path.join(dir, "proj-a.json"),
      JSON.stringify({
        id: "proj-a",
        title: "#a",
        floorId: "a",
        nextSeq: 13,
        messages: msgs,
        keyPoints: [
          { id: "D1", kind: "decision", text: "Use Postgres 16", author: "CEO", seq: 1, resolved: false },
          { id: "Q1", kind: "question", text: "Old resolved question", author: "Linh", seq: 2, resolved: true },
        ],
        cursors: {},
      }),
    );

    const first = readRoomDelta(root, "d1", "proj-a", "delta") as {
      mode: string;
      compactedMessages: number;
      keyPoints: Array<{ id: string }>;
      messages: Array<{ seq: number }>;
    };
    expect(first.mode).toBe("digest");
    expect(first.compactedMessages).toBe(6);
    expect(first.keyPoints.map((k) => k.id)).toEqual(["D1"]);
    expect(first.messages.map((m) => m.seq)).toEqual([7, 8, 9, 10, 11, 12]);

    // Second read with no new messages returns empty delta (0 redundant context).
    const second = readRoomDelta(root, "d1", "proj-a", "delta") as { mode: string; messages: unknown[] };
    expect(second.mode).toBe("delta");
    expect(second.messages).toEqual([]);
  });
  it("lists the open jobs for the Founder, so a job can't be forgotten", () => {
    const dir = path.join(root, "jobs");
    fs.mkdirSync(dir);
    const job = (id: string, status: string) => fs.writeFileSync(path.join(dir, `${id}.json`), JSON.stringify({ id, title: `t ${id}`, ask: "a", status, plan: null, tokenCap: 10, tokensUsed: 1, tokenBase: {}, people: ["d1"], createdAt: 1 }));
    for (const [id, status] of [["J-1", "running"], ["J-2", "paused"], ["J-3", "planning"], ["J-4", "awaiting-plan"], ["J-5", "awaiting-merge"], ["J-6", "done"], ["J-7", "rejected"], ["J-8", "stopped"]]) job(id, status);
    fs.writeFileSync(path.join(dir, "J-9.json"), "{ half");
    const seen = statusFor(root, "founder") as { jobs: Array<{ id: string; status: string; title: string }> };
    expect(seen.jobs.map((j) => j.id)).toEqual(["J-1", "J-2", "J-3", "J-4", "J-5"]);
    expect(seen.jobs[0]).toEqual({ id: "J-1", title: "t J-1", status: "running", tokensUsed: 1, tokenCap: 10, people: ["d1"] });
    expect(statusFor(root, "l1")).not.toHaveProperty("jobs");
    expect(statusFor(root, "d1")).not.toHaveProperty("jobs");
  });
  it("lists no jobs before there are any", () => {
    expect(statusFor(root, "founder")).toMatchObject({ jobs: [] });
  });
  describe("what company_status shows", () => {
    const other = { id: "l2", name: "Vy", role: "lead", rank: "lead", floor: "b", boss: "founder", cli: "claude", look };
    const two = () => fs.writeFileSync(path.join(root, "company.json"), JSON.stringify({
      version: 1, floors: [{ id: "a", dir: "D:\\a", name: "a" }, { id: "b", dir: "D:\\b", name: "b" }], people: [...people, other], limits, nextJob: 1,
    }));
    const seen = (id: string) => statusFor(root, id) as { floors: Array<{ id: string }>; people: Array<{ id: string }> };

    it("gives the Founder everything", () => {
      two();
      expect(seen("founder").floors.map((f) => f.id)).toEqual(["a", "b"]);
      expect(seen("founder").people.map((p) => p.id)).toEqual(["founder", "l1", "d1", "l2"]);
    });
    it("gives a Lead their floor and their boss", () => {
      two();
      expect(seen("l1").floors.map((f) => f.id)).toEqual(["a"]);
      expect(seen("l1").people.map((p) => p.id)).toEqual(["founder", "l1", "d1"]);
    });
    it("gives staff their floor, which holds their boss, and nobody from another floor", () => {
      two();
      expect(seen("d1").floors.map((f) => f.id)).toEqual(["a"]);
      expect(seen("d1").people.map((p) => p.id)).toEqual(["l1", "d1"]);
    });
    it("gives someone not on the roster nothing", () => {
      two();
      expect(seen("ghost")).toMatchObject({ floors: [], people: [] });
    });
    it("leaves out what a person should not read about another", () => {
      expect(seen("d1").people[0]).toEqual({ id: "l1", name: "Hai", role: "lead", rank: "lead", floor: "a", boss: "founder" });
    });
  });
  it("appends rather than overwrites", () => {
    queueRequest(root, { type: "job-done", ts: 1, from: "founder", job: "J-1", summary: "x" });
    queueRequest(root, { type: "job-done", ts: 2, from: "founder", job: "J-2", summary: "y" });
    expect(lines().length).toBe(2);
  });
});

const DEEP_ROLE_PROMPT = [
  "## Mission & Domain Mastery",
  "You are a Senior Data Analyst owning pipeline diagnostics, SQL auditing, and metric integrity for the company.",
  "## Step-by-Step SOP & Frameworks",
  "1. Inspect raw schemas and billing ledgers before computing conversion rates.",
  "2. Apply cohort analysis frameworks with explicit date windows and denominators.",
  "## Hard Guardrails & Anti-Patterns",
  "- Never fabricate numbers or mix unverified estimates with audited metrics.",
  "## Quality Bar & Verification Rubric",
  "- Verify every query result against source records and document caveats before handoff.",
].join("\n");

describe("a new role in a plan", () => {
  const draft = {
    id: "data-analyst",
    title: "Analyst",
    department: "Data",
    prompt: DEEP_ROLE_PROMPT,
    handoffTemplate: "## Summary\n- Findings\n## Verification\n- Queries checked",
  };
  const plan = { summary: "s", cards: [], hires: [{ role: "data-analyst", floor: "a" }], newRoles: [draft] };
  it("travels with the plan and saves nothing", () => {
    planAsFounder(root, "founder", "J-0001", plan, 5);
    expect(lines()[0]).toMatchObject({ type: "plan", plan: { newRoles: [draft] } });
    expect(readRoles(root).map((r) => r.id)).toEqual(["developer"]);
  });
  it("refuses an id the app would refuse, or a role that exists", () => {
    expect(() => planAsFounder(root, "founder", "J-0001", { ...plan, newRoles: [{ ...draft, id: "../founder" }] }, 5)).toThrow(/id/);
    expect(() => planAsFounder(root, "founder", "J-0001", { ...plan, newRoles: [{ ...draft, id: "developer" }] }, 5)).toThrow(/exists/);
    expect(fs.existsSync(path.join(root, "requests.jsonl"))).toBe(false);
  });
});

describe("room_post silent multi-pin resolve & custom ch-* channels", () => {
  it("queues resolvePins with empty text for silent cleanup", () => {
    queueRequest(root, { type: "room-post", ts: 10, from: "founder", room: "proj-app", text: "", notify: [], resolvePins: ["A1", "Q1"] });
    expect(lines()[0]).toMatchObject({ type: "room-post", room: "proj-app", text: "", resolvePins: ["A1", "Q1"] });
  });
  it("reads custom ch-* channel rooms via readRoomDelta and preserves notify semantics", () => {
    const roomsDir = path.join(root, "rooms");
    fs.mkdirSync(roomsDir, { recursive: true });
    fs.writeFileSync(
      path.join(roomsDir, "ch-design.json"),
      JSON.stringify({
        id: "ch-design",
        title: "#design",
        nextSeq: 2,
        messages: [{ seq: 1, ts: 100, fromId: "owner", fromName: "You", role: "owner", kind: "owner", text: "Check palette" }],
        keyPoints: [],
        cursors: {},
      }),
    );
    const delta = readRoomDelta(root, "d1", "ch-design", "delta") as { room: string; messages: Array<{ text: string }> };
    expect(delta.room).toBe("ch-design");
    expect(delta.messages[0].text).toBe("Check palette");
    queueRequest(root, { type: "room-post", ts: 11, from: "d1", room: "ch-design", text: "FYI @CEO", notify: [] });
    expect(lines()[0]).toMatchObject({ type: "room-post", room: "ch-design", notify: [] });
  });
  it("reports accurate room_post reply text for omitted, empty, and explicit notify", () => {
    expect(formatRoomPostReply("team-hq", undefined)).toBe("posted to #team-hq; waking any @mentioned teammates");
    expect(formatRoomPostReply("team-hq", [])).toBe("posted silently to #team-hq (0 extra wake tokens)");
    expect(formatRoomPostReply("ch-design", ["Nam", "An"])).toBe("posted to #ch-design; waking Nam, An with unread delta");
  });
  it("normalizes pinText to <=160 single-line chars and appends pin cap reminders without dropping messages", () => {
    expect(maxActivePinsForRoom("team-hq")).toBe(3);
    expect(maxActivePinsForRoom("proj-a")).toBe(5);
    expect(maxActivePinsForRoom("ch-ops")).toBe(5);

    const exact = "Đ".repeat(160);
    expect(normalizePinText(exact)).toBe(exact);
    const longVn = `  Quy tắc:\r\n\t${"Không spam pin trong nhóm chat và luôn dọn pin cũ khi hoàn tất công việc. ".repeat(4)}`;
    const clamped = normalizePinText(longVn);
    expect(clamped).not.toMatch(/[\r\n\t]/);
    expect(clamped.endsWith("…")).toBe(true);
    expect(Array.from(clamped).length).toBeLessThanOrEqual(160);

    // Seed #team-hq with 2 active pins (1 resolved) so adding 1 reaches 3/3 cap.
    const roomsDir = path.join(root, "rooms");
    fs.mkdirSync(roomsDir, { recursive: true });
    const seedRoom = (id: string, activeCount: number) => {
      const keyPoints = Array.from({ length: activeCount }, (_, i) => ({
        id: `C${i + 1}`,
        kind: "constraint",
        text: `Active constraint ${i + 1}`,
        author: "CEO",
        seq: i + 1,
        resolved: false,
      }));
      keyPoints.push({ id: "Q1", kind: "question", text: "Old resolved", author: "CEO", seq: 99, resolved: true });
      fs.writeFileSync(path.join(roomsDir, `${id}.json`), JSON.stringify({ id, title: `#${id}`, nextSeq: 10, messages: [], keyPoints, cursors: {} }));
    };

    // 1 active pin in #team-hq -> adding 1 hits 2/3 (near cap reminder) and queues clamped pinText.
    seedRoom("team-hq", 1);
    const nearReply = postRoomMessage(root, "d1", { room: "team-hq", text: "Heads up", notify: [], pinKind: "constraint", pinText: longVn }, 100);
    expect(nearReply).toContain("posted silently to #team-hq");
    expect(nearReply).toContain("pin cap 2/3");
    expect(lines()[0]).toMatchObject({ type: "room-post", room: "team-hq", pinKind: "constraint", pinText: clamped });

    // 3 active pins in #team-hq -> adding 1 warns auto-evict (3/3 exceeded) AND still queues the message cleanly.
    seedRoom("team-hq", 3);
    const overReply = postRoomMessage(root, "d1", { room: "team-hq", text: "Blocker found", notify: ["Founder"], pinKind: "question" }, 101);
    expect(overReply).toContain("waking Founder");
    expect(overReply).toContain("pin cap 3/3 exceeded");
    expect(lines()[1]).toMatchObject({ type: "room-post", room: "team-hq", text: "Blocker found", pinKind: "question", pinText: "Blocker found" });

    // Resolving an old pin in the same call frees a slot (3 -> 2 + 1 = 3/3 reached, not exceeded).
    const swapReply = postRoomMessage(root, "d1", { room: "team-hq", text: "Replacing C1", notify: [], pinKind: "decision", pinText: "New rule", resolvePin: "C1" }, 102);
    expect(swapReply).toContain("pin cap 3/3 reached");
    expect(swapReply).not.toContain("exceeded");

    // Non-HQ room (cap=5): 2 active -> adding 1 stays well under cap (no noisy reminder); 4 active -> 5/5 reached.
    seedRoom("proj-a", 2);
    const quietReply = postRoomMessage(root, "d1", { room: "proj-a", text: "Spec", notify: [], pinKind: "constraint", pinText: "Keep <400 LOC" }, 103);
    expect(quietReply).toBe("posted silently to #proj-a (0 extra wake tokens)");
    seedRoom("proj-a", 4);
    const fullProjReply = postRoomMessage(root, "d1", { room: "proj-a", text: "Spec 5", notify: [], pinKind: "constraint", pinText: "Fifth rule" }, 104);
    expect(fullProjReply).toContain("pin cap 5/5 reached");
  });
});

describe("per-agent Kanban MCP validation & permissions", () => {
  it("enforces anti-micro-task discipline, WIP cap, board permissions, and blocks self-approval", () => {
    const c = readCompany(root)!;
    // Rejects short micro-task, missing deliverable, missing scope, and staff assigning to others
    expect(() => validateTaskCreate(c, root, "d1", { title: "fix", deliverable: "a.ts", scope: "ui" })).toThrow(/at least 8/);
    expect(() => validateTaskCreate(c, root, "d1", { title: "Implement OAuth flow", deliverable: "", scope: "auth" })).toThrow(/deliverable/);
    expect(() => validateTaskCreate(c, root, "d1", { title: "Implement OAuth flow", deliverable: "auth.ts", scope: " " })).toThrow(/scope/);
    expect(() => validateTaskCreate(c, root, "d1", { title: "Implement OAuth flow", deliverable: "auth.ts", scope: "auth", assignee: "Hai" })).toThrow(/Only CEO or Lead/);

    const ok = validateTaskCreate(c, root, "d1", { title: "Implement OAuth flow", deliverable: "src/auth.ts", scope: "auth" });
    expect(ok.assigneeId).toBe("d1");

    // Seed kanban.json with an In Review task owned by d1
    const now = Date.now();
    fs.writeFileSync(
      path.join(root, "kanban.json"),
      JSON.stringify({
        nextId: 2,
        tasks: [
          {
            id: "T-0001",
            assigneeId: "d1",
            floor: "a",
            title: "Implement OAuth flow",
            deliverable: "src/auth.ts",
            scope: "auth",
            status: "in-review",
            reviewerId: "l1",
            createdBy: "d1",
            createdAt: now,
            updatedAt: now,
            ttlHours: 24,
          },
        ],
      }),
    );

    // Duplicate title rejected
    expect(() => validateTaskCreate(c, root, "d1", { title: "implement oauth flow", deliverable: "src/auth.ts", scope: "auth" })).toThrow(/already exists/);

    // Staff cannot inspect another person's board; Lead/CEO can
    expect(() => listKanbanTasks(c, root, "d1", "Hai", now)).toThrow(/Only CEO, Lead, or QA/);
    const leadView = listKanbanTasks(c, root, "l1", "Linh", now) as { openCount: number; tasks: Array<{ id: string }> };
    expect(leadView.openCount).toBe(1);
    expect(leadView.tasks[0].id).toBe("T-0001");

    // Self-approval & self-reject blocked for specialist (including QA on own task), allowed for Lead reviewer
    expect(() => validateTaskCreate(c, root, "d1", { title: "Independent check", deliverable: "x.ts", scope: "core", reviewer: "Linh" })).toThrow(/independent/i);
    expect(() => validateTaskTransition(c, root, "d1", { taskId: "T-0001", action: "approve" }, now)).toThrow(/self-review/i);
    expect(() => validateTaskTransition(c, root, "d1", { taskId: "T-0001", action: "reject", note: "nope" }, now)).toThrow(/self-review/i);
    const approved = validateTaskTransition(c, root, "l1", { taskId: "T-0001", action: "approve" }, now);
    expect(approved.summary).toContain("Done");

    // Non-owner staff cannot start or submit_review another specialist's task
    const cWithQa = {
      ...c,
      people: [...c.people, { id: "q1", name: "An", role: "qa", rank: "staff" as const, floor: "a", boss: "founder", cli: "claude", look }],
    };
    fs.writeFileSync(
      path.join(root, "kanban.json"),
      JSON.stringify({
        nextId: 3,
        tasks: [
          { id: "T-0002", assigneeId: "d1", floor: "a", title: "Build cache layer", deliverable: "cache.ts", scope: "core", status: "ready", createdBy: "d1", createdAt: now, updatedAt: now, ttlHours: 24 },
          { id: "T-0003", assigneeId: "q1", floor: "a", title: "Audit QA smoke script", deliverable: "qa.ts", scope: "qa", status: "in-review", createdBy: "q1", createdAt: now, updatedAt: now, ttlHours: 24 },
        ],
      }),
    );
    expect(() => validateTaskTransition(cWithQa, root, "q1", { taskId: "T-0002", action: "start" }, now)).toThrow(/Only the assigned specialist/);
    expect(() => validateTaskTransition(cWithQa, root, "q1", { taskId: "T-0003", action: "reject", note: "self" }, now)).toThrow(/self-review/i);
  });
});

describe("per-CLI model & effort metadata", () => {
  it("exposes optional model & effort in statusFor, readRoles, and hire-staff requests", () => {
    const c = readCompany(root)!;
    c.people[0].cli = "agy";
    c.people[0].model = "gemini-4-neon-high";
    c.people[0].effort = "high";
    fs.writeFileSync(path.join(root, "company.json"), JSON.stringify(c));

    const st = statusFor(root, "founder") as { people: Array<{ id: string; model?: string; effort?: string }> };
    const founder = st.people.find((p) => p.id === "founder")!;
    expect(founder.model).toBe("gemini-4-neon-high");
    expect(founder.effort).toBe("high");
    const dev = st.people.find((p) => p.id === "d1")!;
    expect(dev.model).toBeUndefined();
    expect(dev.effort).toBeUndefined();

    const roleDir = path.join(root, "roles", "designer");
    fs.mkdirSync(roleDir, { recursive: true });
    fs.writeFileSync(
      path.join(roleDir, "role.json"),
      JSON.stringify({ id: "designer", title: "Designer", department: "Product", rank: "staff", cli: "codex", model: "gpt-5.4", effort: "xhigh", denyTools: [], look, skills: [] }),
    );
    fs.writeFileSync(path.join(roleDir, "prompt.md"), "Design cleanly.");
    const designer = readRoles(root).find((r) => r.id === "designer")!;
    expect(designer.model).toBe("gpt-5.4");
    expect(designer.effort).toBe("xhigh");

    queueRequest(root, {
      type: "hire-staff",
      ts: 123,
      from: "founder",
      role: "designer",
      cli: "codex",
      model: "gpt-5.4",
      effort: "xhigh",
    });
    const reqs = fs.readFileSync(path.join(root, "requests.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
    const hire = reqs.find((r: { type: string }) => r.type === "hire-staff");
    expect(hire.model).toBe("gpt-5.4");
    expect(hire.effort).toBe("xhigh");
  });
});

describe("CEO Role-Pack Factory (quality gate, team_hire, and role_list)", () => {
  it("rejects shallow stubs and traversal skill slugs, accepts deep packs, supports updateExisting, and enriches role_list", () => {
    // Rejects shallow stub prompt and missing handoffTemplate
    expect(() =>
      hireStaffAsFounder(root, "founder", { role: "thin-role", title: "Thin", department: "Ops", prompt: "Do good work." }),
    ).toThrow(/too short|missing required harness pillars/);

    // Rejects path-traversal skill slug
    expect(() =>
      hireStaffAsFounder(root, "founder", {
        role: "sec-ops",
        title: "SecOps",
        department: "Security",
        prompt: DEEP_ROLE_PROMPT,
        handoffTemplate: "## Summary\n- Findings\n## Verification\n- Evidence",
        skills: [{ name: "../escape", content: "# Bad\nShould be blocked immediately by validator." }],
      }),
    ).toThrow(/skill slug/i);

    // Accepts deep 4-pillar pack with valid skill
    const okMsg = hireStaffAsFounder(root, "founder", {
      role: "revops-analyst",
      title: "RevOps Analyst",
      department: "Growth",
      prompt: DEEP_ROLE_PROMPT,
      handoffTemplate: "## Summary\n- Pipeline findings\n## Verification\n- Queries reconciled",
      skills: [{ name: "funnel-audit", content: "# Funnel Audit\nVerify every conversion stage against source ledgers." }],
      writablePaths: ["docs/revops/**"],
      mcpServers: ["bytehive"],
      cli: "agy",
      model: "gemini-4-neon-high",
      effort: "high",
    });
    expect(okMsg).toContain("revops-analyst");

    // Enriched role_list includes quality readiness, skills, writablePaths, handoffTemplate
    const roleDir = path.join(root, "roles", "revops-analyst");
    fs.mkdirSync(roleDir, { recursive: true });
    fs.writeFileSync(
      path.join(roleDir, "role.json"),
      JSON.stringify({
        id: "revops-analyst",
        title: "RevOps Analyst",
        department: "Growth",
        rank: "staff",
        cli: "agy",
        model: "gemini-4-neon-high",
        effort: "high",
        denyTools: [],
        look,
        skills: ["funnel-audit"],
        writablePaths: ["docs/revops/**"],
        handoffTemplate: "## Summary\n- Pipeline findings\n## Verification\n- Queries reconciled",
      }),
    );
    fs.writeFileSync(path.join(roleDir, "prompt.md"), DEEP_ROLE_PROMPT);
    const listed = listRolesSummary(root) as Array<{ id: string; skills: string[]; quality: { strong: boolean; score: number } }>;
    const revops = listed.find((r) => r.id === "revops-analyst")!;
    expect(revops.skills).toEqual(["funnel-audit"]);
    expect(revops.quality.strong).toBe(true);
    expect(revops.quality.score).toBe(4);

    // updateExisting on existing role queues upgrade message cleanly; omitted mcpServers stays undefined
    const upMsg = hireStaffAsFounder(root, "founder", {
      role: "revops-analyst",
      updateExisting: true,
      skills: [{ name: "cohort-audit", content: "# Cohort Audit\nTrack D1/D7/D30 retention by signup week." }],
    });
    expect(upMsg).toContain("upgrade");
    const queuedAfterOmit = lines();
    expect(queuedAfterOmit[queuedAfterOmit.length - 1]).not.toHaveProperty("mcpServers");

    // Explicit mcpServers: [] on updateExisting must be preserved in requests.jsonl so Rust clears old servers
    hireStaffAsFounder(root, "founder", {
      role: "revops-analyst",
      updateExisting: true,
      mcpServers: [],
    });
    const queuedAfterClear = lines();
    expect(queuedAfterClear[queuedAfterClear.length - 1].mcpServers).toEqual([]);
  });

  it("hides legacy role=kanban entries in 1-1 dm-* rooms across delta, digest, and full modes", () => {
    const roomsDir = path.join(root, "rooms");
    fs.mkdirSync(roomsDir, { recursive: true });
    const seed = (roomId: string) =>
      fs.writeFileSync(
        path.join(roomsDir, `${roomId}.json`),
        JSON.stringify({
          id: roomId,
          title: roomId,
          nextSeq: 4,
          messages: [
            { seq: 1, ts: 100, fromId: "qa", fromName: "An", role: "kanban", kind: "handoff", text: "[Kanban Review Needed] check" },
            { seq: 2, ts: 101, fromId: "owner", fromName: "You", role: "owner", kind: "owner", text: "Chao Linh, xong chua?" },
            { seq: 3, ts: 102, fromId: "qa", fromName: "An", role: "kanban", kind: "verdict", text: "[Kanban Approved] ok" },
          ],
          keyPoints: [],
          cursors: {},
        }),
      );
    seed("dm-d1");
    seed("proj-a");

    const dmDelta = readRoomDelta(root, "d1", "dm-d1", "delta") as { cursorNow: number; messages: Array<{ seq: number; role: string }> };
    expect(dmDelta.cursorNow).toBe(3);
    expect(dmDelta.messages.map((m) => m.seq)).toEqual([2]);

    const dmFull = readRoomDelta(root, "d1", "dm-d1", "full") as { messages: Array<{ seq: number; role: string }> };
    expect(dmFull.messages.map((m) => m.seq)).toEqual([2]);

    const projFull = readRoomDelta(root, "d1", "proj-a", "full") as { messages: Array<{ seq: number; role: string }> };
    expect(projFull.messages.map((m) => m.seq)).toEqual([1, 2, 3]);
  });

  it("keeps company.ts, role_factory.ts, owner_profile.ts, and memory_recall.ts prompts/descriptions free of U+2014 em-dashes", () => {
    for (const rel of ["company.ts", "role_factory.ts", "owner_profile.ts", "memory_recall.ts"]) {
      const src = fs.readFileSync(path.join(import.meta.dirname, rel), "utf8");
      expect(src, `${rel} must not contain U+2014 em-dash`).not.toContain("\u2014");
    }
  });
});
