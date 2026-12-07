import { describe, it, expect, beforeEach, afterEach } from "vitest";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import {
  MAX_OWNER_TRAITS,
  MAX_SNIPPET_CHARS,
  loadOwnerProfile,
  ownerProfilePath,
  recallMemories,
  updateOwnerProfile,
} from "./memory_recall.js";
import { createServer } from "./server.js";

const DAY = 86_400_000;

let home: string;
let workspace: string;
let companyDir: string;

beforeEach(() => {
  home = fs.mkdtempSync(path.join(os.tmpdir(), "bytehive-mem-home-"));
  workspace = fs.mkdtempSync(path.join(os.tmpdir(), "bytehive-mem-ws-"));
  companyDir = path.join(home, ".bytehive", "company");
  fs.mkdirSync(path.join(companyDir, "memory"), { recursive: true });
  fs.mkdirSync(path.join(companyDir, "rooms"), { recursive: true });
  fs.mkdirSync(path.join(workspace, ".bytehive"), { recursive: true });
});

afterEach(() => {
  fs.rmSync(home, { recursive: true, force: true });
  fs.rmSync(workspace, { recursive: true, force: true });
});

describe("owner_profile_update", () => {
  it("validates secrets, deduplicates, supersedes cleanly, and enforces the 30-trait cap", () => {
    expect(() =>
      updateOwnerProfile({ category: "engineering", text: "key sk-abcdefghijklmnopqrstuvwxyz1234", home }),
    ).toThrow(/secret/i);
    expect(() =>
      updateOwnerProfile({ category: "style", text: "   ", home }),
    ).toThrow(/empty/i);
    expect(() =>
      updateOwnerProfile({ category: "style", text: "x".repeat(241), home }),
    ).toThrow(/240/);

    const r1 = updateOwnerProfile({
      category: "communication",
      text: "Zero em-dashes in all messages.",
      by: "CEO",
      now: 1000,
      home,
    });
    expect(r1.status).toBe("saved");
    expect(r1.trait.id).toBe("op1");

    const dup = updateOwnerProfile({
      category: "style",
      text: "  zero em-dashes   in all messages  ",
      by: "Nam",
      now: 1100,
      home,
    });
    expect(dup.status).toBe("updated");
    expect(dup.trait.id).toBe("op1");
    expect(dup.totalTraits).toBe(1);

    const sup = updateOwnerProfile({
      category: "communication",
      text: "Never use em-dashes or robotic bold-colon lists.",
      replacesId: "op1",
      by: "CEO",
      now: 1200,
      home,
    });
    expect(sup.status).toBe("superseded");
    expect(sup.trait.id).toBe("op2");
    expect(sup.trait.supersedes).toBe("op1");
    expect(sup.totalTraits).toBe(1);

    for (let i = 1; i < MAX_OWNER_TRAITS; i++) {
      updateOwnerProfile({ category: "engineering", text: `Clean code invariant #${i}`, now: 2000 + i, home });
    }
    expect(loadOwnerProfile(home).traits.length).toBe(MAX_OWNER_TRAITS);
    expect(() =>
      updateOwnerProfile({ category: "engineering", text: "Trait 31 over cap", now: 5000, home }),
    ).toThrow(/full/i);

    const fileText = fs.readFileSync(ownerProfilePath(home), "utf8");
    expect(fileText.charCodeAt(0)).not.toBe(0xfeff);
  });
});

describe("memory_recall (BM25 + forgetting curve + importance weight)", () => {
  it("recalls high-importance 100-day-old decisions above stale casual chatter and respects recency", () => {
    const now = 1_800_000_000_000;

    // 100-day-old high-importance consolidated episode (decision + pin)
    const oldDecision = {
      version: 1,
      id: "ep-team-hq-1-20",
      date: "2026-08-29",
      room: "team-hq",
      seqRange: [1, 20],
      createdAt: now - 100 * DAY,
      lastTs: now - 100 * DAY,
      topics: ["cloudflare", "relay", "encryption"],
      decisions: ["Use local catch-up memory with zero idle RAM and E2EE sync compatibility."],
      pinnedPoints: ["[D1] Local zero-daemon memory architecture"],
      ownerDirectives: ["Zero idle RAM daemons"],
      importance: 5,
      summary: "2026-08-29 #team-hq (seq 1-20): Decision: local zero-daemon catch-up memory with E2EE compatibility.",
    };
    fs.writeFileSync(path.join(companyDir, "memory", "episodes.jsonl"), `${JSON.stringify(oldDecision)}\n`, "utf8");

    // 100-day-old low-importance casual chatter with same keyword
    const casualOld = {
      seq: 21,
      ts: now - 100 * DAY,
      fromId: "d1",
      fromName: "Nam",
      role: "developer",
      kind: "specialist",
      text: "Quick note about local memory test run.",
    };
    const recentCasual = {
      seq: 22,
      ts: now - 1 * DAY,
      fromId: "d1",
      fromName: "Nam",
      role: "developer",
      kind: "specialist",
      text: "Quick note about local memory test run.",
    };
    fs.writeFileSync(
      path.join(companyDir, "rooms", "team-hq.jsonl"),
      `${JSON.stringify(casualOld)}\n${JSON.stringify(recentCasual)}\nnot-valid-json\n`,
      "utf8",
    );

    // Project memory + Owner profile
    fs.writeFileSync(
      path.join(workspace, ".bytehive", "memory.json"),
      JSON.stringify({
        version: 1,
        entries: [{ id: "m1", text: "All native files stay under 400 LOC and BOM-free.", at: now - 10 * DAY, by: "CEO" }],
      }),
      "utf8",
    );
    updateOwnerProfile({
      category: "principle",
      text: "Prefers local zero-daemon memory over resident background processes.",
      by: "CEO",
      now: now - 95 * DAY,
      home,
    });

    const recalled = recallMemories({
      query: "local zero-daemon memory",
      workspaceDir: workspace,
      companyDir,
      home,
      now,
      limit: 5,
    });
    expect(recalled.count).toBeGreaterThanOrEqual(3);
    expect(["episode", "profile"]).toContain(recalled.results[0].source);
    for (const r of recalled.results) {
      expect(Array.from(r.snippet).length).toBeLessThanOrEqual(MAX_SNIPPET_CHARS);
      expect(r.score).toBeGreaterThan(0);
    }

    // Between two identical casual room messages, fresher one strictly outranks 100-day-old one.
    const roomOnly = recallMemories({
      query: "quick note local memory test",
      scope: "rooms",
      workspaceDir: workspace,
      companyDir,
      home,
      now,
      limit: 4,
    });
    expect(roomOnly.results.length).toBe(2);
    expect(roomOnly.results[0].seq).toBe("22");
    expect(roomOnly.results[1].seq).toBe("21");
    expect(roomOnly.results[0].score).toBeGreaterThan(roomOnly.results[1].score);
  });

  it("works end-to-end over MCP client transport with both tools registered", async () => {
    const prevHome = process.env.USERPROFILE;
    const prevRoot = process.env.BYTEHIVE_COMPANY_ROOT;
    process.env.USERPROFILE = home;
    process.env.BYTEHIVE_COMPANY_ROOT = companyDir;
    try {
      const server = createServer(workspace);
      const [cT, sT] = InMemoryTransport.createLinkedPair();
      const client = new Client({ name: "mem-test", version: "1.0.0" });
      await Promise.all([server.connect(sT), client.connect(cT)]);

      const list = await client.listTools();
      const names = list.tools.map((t) => t.name);
      expect(names).toContain("memory_recall");
      expect(names).toContain("owner_profile_update");

      const saveRes = await client.callTool({
        name: "owner_profile_update",
        arguments: { category: "engineering", text: "Keep modules cohesive under 350 LOC." },
      });
      expect(saveRes.isError).toBeFalsy();

      const recRes = await client.callTool({
        name: "memory_recall",
        arguments: { query: "cohesive modules 350 LOC", scope: "profile", limit: 3 },
      });
      expect(recRes.isError).toBeFalsy();
      const payload = JSON.parse((recRes.content as Array<{ text: string }>)[0].text) as { count: number; results: Array<{ source: string; snippet: string }> };
      expect(payload.count).toBe(1);
      expect(payload.results[0].source).toBe("profile");
      expect(payload.results[0].snippet).toContain("350 LOC");
    } finally {
      if (prevHome === undefined) delete process.env.USERPROFILE;
      else process.env.USERPROFILE = prevHome;
      if (prevRoot === undefined) delete process.env.BYTEHIVE_COMPANY_ROOT;
      else process.env.BYTEHIVE_COMPANY_ROOT = prevRoot;
    }
  });
});
