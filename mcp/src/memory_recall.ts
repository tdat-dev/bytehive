/* On-demand long-term memory recall (BM25 * forgetting-curve decay * importance)
 * and MCP tool registration for memory_recall + owner_profile_update.
 * Zero resident daemon, 0 prompt tokens when unused, 100% local disk files. */
import fs from "node:fs";
import path from "node:path";
import type { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { z } from "zod";
import { looksSecret } from "../../src/projectmemory";
import { loadMemory } from "./memory.js";
import {
  OWNER_TRAIT_CATEGORIES,
  loadOwnerProfile,
  resolveHomeDir,
  stripBom,
  updateOwnerProfile,
} from "./owner_profile.js";

export {
  MAX_OWNER_TRAITS,
  MAX_OWNER_TRAIT_CHARS,
  OWNER_TRAIT_CATEGORIES,
  loadOwnerProfile,
  ownerProfilePath,
  resolveHomeDir,
  updateOwnerProfile,
  type OwnerProfile,
  type OwnerTrait,
  type OwnerTraitCategory,
} from "./owner_profile.js";

export const MAX_SNIPPET_CHARS = 220;
const HALF_LIFE_DAYS = 30;
const MS_PER_DAY = 86_400_000;
const BM25_K1 = 1.5;
const BM25_B = 0.75;

export type RecallScope = "all" | "episodes" | "rooms" | "memory" | "profile";

export interface RecallResult {
  source: "episode" | "room" | "pin" | "memory" | "profile";
  room?: string;
  date?: string;
  seq?: string;
  score: number;
  snippet: string;
}

export interface RecallResponse {
  query: string;
  scope: RecallScope;
  count: number;
  results: RecallResult[];
}

interface CandidateDoc {
  source: RecallResult["source"];
  room?: string;
  date?: string;
  seq?: string;
  ts: number;
  importance: number;
  searchText: string;
  snippet: string;
}

function clampSnippet(raw: string, maxChars = MAX_SNIPPET_CHARS): string {
  const single = raw.replace(/[\u2014\u2013]/g, "-").replace(/\s+/g, " ").trim();
  const chars = Array.from(single);
  if (chars.length <= maxChars) return single;
  return `${chars.slice(0, Math.max(1, maxChars - 3)).join("").trimEnd()}...`;
}

function isoDate(ts: number): string | undefined {
  if (!Number.isFinite(ts) || ts <= 0) return undefined;
  try {
    return new Date(ts).toISOString().slice(0, 10);
  } catch {
    return undefined;
  }
}

function tokenize(text: string): string[] {
  const nfc = text.toLowerCase().normalize("NFC");
  const base = nfc.match(/[\p{L}\p{N}_-]+/gu) ?? [];
  const folded = nfc
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/\u0111/g, "d")
    .match(/[a-z0-9_-]+/g) ?? [];
  const out: string[] = [];
  for (const tok of base) {
    const clean = tok.replace(/^[-_]+|[-_]+$/g, "");
    if (clean.length >= 2) out.push(clean);
  }
  for (const tok of folded) {
    const clean = tok.replace(/^[-_]+|[-_]+$/g, "");
    if (clean.length >= 2 && !out.includes(clean)) out.push(clean);
  }
  return out;
}

function collectEpisodes(companyDir: string, out: CandidateDoc[]): void {
  const file = path.join(companyDir, "memory", "episodes.jsonl");
  if (!fs.existsSync(file)) return;
  let raw = "";
  try { raw = stripBom(fs.readFileSync(file, "utf8")); } catch { return; }
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    try {
      const ep = JSON.parse(trimmed) as {
        date?: string; room?: string; seqRange?: [number, number]; lastTs?: number; createdAt?: number;
        topics?: string[]; decisions?: string[]; pinnedPoints?: string[]; ownerDirectives?: string[];
        importance?: number; summary?: string;
      };
      const summary = typeof ep.summary === "string" ? ep.summary : "";
      if (!summary || looksSecret(summary)) continue;
      const bag = [
        summary,
        ...(ep.topics ?? []),
        ...(ep.decisions ?? []),
        ...(ep.pinnedPoints ?? []),
        ...(ep.ownerDirectives ?? []),
      ].join(" ");
      const imp = Math.min(5, Math.max(1, Number(ep.importance) || 2));
      out.push({
        source: "episode",
        room: ep.room,
        date: ep.date ?? isoDate(ep.lastTs ?? ep.createdAt ?? 0),
        seq: Array.isArray(ep.seqRange) ? `${ep.seqRange[0]}-${ep.seqRange[1]}` : undefined,
        ts: Number(ep.lastTs || ep.createdAt || 0),
        importance: imp,
        searchText: bag,
        snippet: clampSnippet(summary),
      });
    } catch { /* skip malformed line */ }
  }
}

function collectRooms(companyDir: string, out: CandidateDoc[]): void {
  const dir = path.join(companyDir, "rooms");
  if (!fs.existsSync(dir)) return;
  const stems = new Set<string>();
  for (const name of fs.readdirSync(dir)) {
    if (name.endsWith(".jsonl")) stems.add(name.slice(0, -6));
    else if (name.endsWith(".json")) stems.add(name.slice(0, -5));
  }
  for (const stem of stems) {
    const jsonlFile = path.join(dir, `${stem}.jsonl`);
    const jsonFile = path.join(dir, `${stem}.json`);
    let parsedRoom: { messages?: Array<Record<string, unknown>>; keyPoints?: Array<Record<string, unknown>> } | null = null;
    if (fs.existsSync(jsonFile)) {
      try { parsedRoom = JSON.parse(stripBom(fs.readFileSync(jsonFile, "utf8"))); } catch { parsedRoom = null; }
    }
    for (const kp of parsedRoom?.keyPoints ?? []) {
      const text = typeof kp.text === "string" ? kp.text : "";
      if (!text || looksSecret(text)) continue;
      const id = typeof kp.id === "string" ? kp.id : "P";
      out.push({
        source: "pin",
        room: stem,
        seq: typeof kp.seq === "number" ? String(kp.seq) : undefined,
        ts: 0,
        importance: 5,
        searchText: `${id} ${text}`,
        snippet: clampSnippet(`[${id}] ${text}`),
      });
    }
    let addedFromJsonl = 0;
    const pushMsg = (m: Record<string, unknown>) => {
      const text = typeof m.text === "string" ? m.text : "";
      if (!text.trim() || looksSecret(text)) return;
      const ts = typeof m.ts === "number" ? m.ts : 0;
      const kind = typeof m.kind === "string" ? m.kind : "";
      const fromName = typeof m.fromName === "string" ? m.fromName : (typeof m.fromId === "string" ? m.fromId : "");
      const imp = m.pinId || kind === "decision" ? 4.5 : kind === "owner" || m.fromId === "owner" ? 3.2 : 1.2;
      out.push({
        source: "room",
        room: stem,
        date: isoDate(ts),
        seq: typeof m.seq === "number" ? String(m.seq) : undefined,
        ts,
        importance: imp,
        searchText: `${fromName} ${text}`,
        snippet: clampSnippet(fromName ? `${fromName}: ${text}` : text),
      });
    };
    if (fs.existsSync(jsonlFile)) {
      try {
        for (const line of stripBom(fs.readFileSync(jsonlFile, "utf8")).split(/\r?\n/)) {
          if (!line.trim()) continue;
          try { pushMsg(JSON.parse(line) as Record<string, unknown>); addedFromJsonl++; } catch { /* skip corrupt */ }
        }
      } catch { /* ignore read failure */ }
    }
    if (addedFromJsonl === 0) {
      for (const m of parsedRoom?.messages ?? []) pushMsg(m);
    }
  }
}

function collectProjectMemory(workspaceDir: string, out: CandidateDoc[]): void {
  try {
    const mem = loadMemory(workspaceDir);
    for (const e of mem.entries) {
      if (!e.text || looksSecret(e.text)) continue;
      out.push({
        source: "memory",
        date: isoDate(e.at),
        seq: e.id,
        ts: e.at,
        importance: 4.0,
        searchText: `${e.id} ${e.text}`,
        snippet: clampSnippet(`[${e.id}] ${e.text}`),
      });
    }
  } catch { /* unreadable memory ignored during recall */ }
}

function collectOwnerProfile(home: string, out: CandidateDoc[]): void {
  const profile = loadOwnerProfile(home);
  for (const t of profile.traits) {
    out.push({
      source: "profile",
      date: isoDate(t.updatedAt),
      seq: t.id,
      ts: t.updatedAt,
      importance: 4.5,
      searchText: `${t.category} ${t.text}`,
      snippet: clampSnippet(`[${t.id}|${t.category}] ${t.text}`),
    });
  }
}

export function recallMemories(args: {
  query: string;
  scope?: RecallScope;
  limit?: number;
  workspaceDir: string;
  companyDir: string;
  home?: string;
  now?: number;
}): RecallResponse {
  const query = args.query.trim();
  if (!query) throw new Error("query must not be empty");
  const scope: RecallScope = args.scope ?? "all";
  const limit = Math.min(8, Math.max(1, Math.trunc(args.limit ?? 4)));
  const now = args.now ?? Date.now();
  const home = args.home ?? resolveHomeDir();

  const docs: CandidateDoc[] = [];
  if (scope === "all" || scope === "episodes") collectEpisodes(args.companyDir, docs);
  if (scope === "all" || scope === "rooms") collectRooms(args.companyDir, docs);
  if (scope === "all" || scope === "memory") collectProjectMemory(args.workspaceDir, docs);
  if (scope === "all" || scope === "profile") collectOwnerProfile(home, docs);

  const qTerms = Array.from(new Set(tokenize(query)));
  if (!docs.length || !qTerms.length) {
    return { query, scope, count: 0, results: [] };
  }

  const tokenized = docs.map((d) => tokenize(d.searchText));
  const avgdl = Math.max(1, tokenized.reduce((acc, t) => acc + t.length, 0) / docs.length);
  const df = new Map<string, number>();
  for (const terms of tokenized) {
    for (const unique of new Set(terms)) df.set(unique, (df.get(unique) ?? 0) + 1);
  }

  const scored: RecallResult[] = [];
  const N = docs.length;
  for (let i = 0; i < docs.length; i++) {
    const terms = tokenized[i];
    if (!terms.length) continue;
    const tf = new Map<string, number>();
    for (const t of terms) tf.set(t, (tf.get(t) ?? 0) + 1);

    let bm25 = 0;
    for (const qt of qTerms) {
      const freq = tf.get(qt) ?? 0;
      if (freq === 0) continue;
      const docFreq = df.get(qt) ?? 0;
      const idf = Math.log(1 + (N - docFreq + 0.5) / (docFreq + 0.5));
      bm25 += idf * ((freq * (BM25_K1 + 1)) / (freq + BM25_K1 * (1 - BM25_B + BM25_B * (terms.length / avgdl))));
    }
    if (bm25 <= 0) continue;

    const d = docs[i];
    const ageDays = d.ts > 0 && now > d.ts ? (now - d.ts) / MS_PER_DAY : 0;
    const rawDecay = Math.pow(0.5, ageDays / HALF_LIFE_DAYS);
    const decayFloor = d.importance >= 4 ? 0.55 : d.importance >= 3 ? 0.30 : 0.12;
    const recencyFactor = decayFloor + (1 - decayFloor) * rawDecay;
    const importanceWeight = 0.75 + 0.35 * d.importance;
    const score = Number((bm25 * recencyFactor * importanceWeight).toFixed(4));

    scored.push({
      source: d.source,
      ...(d.room ? { room: d.room } : {}),
      ...(d.date ? { date: d.date } : {}),
      ...(d.seq ? { seq: d.seq } : {}),
      score,
      snippet: d.snippet,
    });
  }

  scored.sort((a, b) => b.score - a.score);
  const results = scored.slice(0, limit);
  return { query, scope, count: results.length, results };
}

export function registerMemoryRecallTools(
  server: McpServer,
  opts: { workspaceDir: string; companyDir: () => string; by: string },
): void {
  server.registerTool(
    "memory_recall",
    {
      description:
        "Search long-term memory across consolidated episodes, chat room archives, project memory, and owner profile using BM25 + forgetting-curve decay + importance ranking. Call on demand when referencing past decisions or context outside the current chat window.",
      inputSchema: {
        query: z.string().describe("Keywords or topic to recall"),
        scope: z.enum(["all", "episodes", "rooms", "memory", "profile"]).optional().describe("Filter memory source (default all)"),
        limit: z.number().int().min(1).max(8).optional().describe("Max snippets to return (default 4, max 8)"),
      },
    },
    async ({ query, scope, limit }) => {
      try {
        const res = recallMemories({
          query,
          scope,
          limit,
          workspaceDir: opts.workspaceDir,
          companyDir: opts.companyDir(),
        });
        return { content: [{ type: "text", text: JSON.stringify(res) }] };
      } catch (e) {
        return { content: [{ type: "text", text: e instanceof Error ? e.message : String(e) }], isError: true };
      }
    },
  );

  server.registerTool(
    "owner_profile_update",
    {
      description:
        "Save or supersede a lasting personal preference or working habit of the owner in ~/.bytehive/owner-profile.json (max 30 traits, <=240 chars, never secrets). Use sparingly only for durable traits.",
      inputSchema: {
        category: z.enum(OWNER_TRAIT_CATEGORIES).describe("Trait category"),
        text: z.string().describe("Concise durable trait (<=240 chars, no secrets)"),
        replacesId: z.string().optional().describe("Existing trait id (e.g. op1) to supersede"),
      },
    },
    async ({ category, text, replacesId }) => {
      try {
        const res = updateOwnerProfile({ category, text, replacesId, by: opts.by });
        return { content: [{ type: "text", text: JSON.stringify(res) }] };
      } catch (e) {
        return { content: [{ type: "text", text: e instanceof Error ? e.message : String(e) }], isError: true };
      }
    },
  );
}
