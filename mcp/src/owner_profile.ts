/* Durable global Owner Profile Memory (~/.bytehive/owner-profile.json).
 * Byte-compatible with native/src/company/owner_profile.rs: max 30 active traits,
 * <=240 chars each, secret-filtered, deduplicated, supports supersedes, atomic write. */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { looksSecret } from "../../src/projectmemory";

export const OWNER_TRAIT_CATEGORIES = [
  "style",
  "communication",
  "engineering",
  "product",
  "preference",
  "principle",
] as const;
export type OwnerTraitCategory = (typeof OWNER_TRAIT_CATEGORIES)[number];

export const MAX_OWNER_TRAITS = 30;
export const MAX_OWNER_TRAIT_CHARS = 240;

export interface OwnerTrait {
  id: string;
  category: OwnerTraitCategory;
  text: string;
  updatedAt: number;
  by: string;
  supersedes?: string;
}

export interface OwnerProfile {
  version: 1;
  updatedAt: number;
  traits: OwnerTrait[];
}

export function resolveHomeDir(): string {
  return process.env.USERPROFILE?.trim() || process.env.HOME?.trim() || os.homedir();
}

export function ownerProfilePath(home = resolveHomeDir()): string {
  return path.join(home, ".bytehive", "owner-profile.json");
}

export function stripBom(raw: string): string {
  return raw.startsWith("\uFEFF") ? raw.slice(1) : raw;
}

function normTrait(s: string): string {
  return s.toLowerCase().replace(/\s+/g, " ").replace(/[.\s]+$/, "").trim();
}

function parseTraitNum(id?: string): number {
  const m = id ? /^op(\d+)$/.exec(id) : null;
  return m ? Number(m[1]) : 0;
}

function nextTraitId(traits: OwnerTrait[]): string {
  let max = 0;
  for (const t of traits) {
    max = Math.max(max, parseTraitNum(t.id), parseTraitNum(t.supersedes));
  }
  return `op${max + 1}`;
}

export function loadOwnerProfile(home = resolveHomeDir()): OwnerProfile {
  const file = ownerProfilePath(home);
  if (!fs.existsSync(file)) return { version: 1, updatedAt: 0, traits: [] };
  try {
    const parsed = JSON.parse(stripBom(fs.readFileSync(file, "utf8"))) as Partial<OwnerProfile>;
    const rawTraits = Array.isArray(parsed.traits) ? parsed.traits : [];
    const traits: OwnerTrait[] = [];
    for (const item of rawTraits) {
      if (!item || typeof item.text !== "string") continue;
      const text = item.text.replace(/\s+/g, " ").trim();
      if (!text || Array.from(text).length > MAX_OWNER_TRAIT_CHARS || looksSecret(text)) continue;
      if (traits.some((e) => normTrait(e.text) === normTrait(text))) continue;
      const cat = OWNER_TRAIT_CATEGORIES.includes(item.category as OwnerTraitCategory)
        ? (item.category as OwnerTraitCategory)
        : "preference";
      traits.push({
        id: typeof item.id === "string" && item.id.trim() ? item.id.trim() : nextTraitId(traits),
        category: cat,
        text,
        updatedAt: typeof item.updatedAt === "number" ? item.updatedAt : 0,
        by: typeof item.by === "string" ? item.by : "",
        ...(typeof item.supersedes === "string" && item.supersedes.trim() ? { supersedes: item.supersedes.trim() } : {}),
      });
      if (traits.length >= MAX_OWNER_TRAITS) break;
    }
    return { version: 1, updatedAt: typeof parsed.updatedAt === "number" ? parsed.updatedAt : 0, traits };
  } catch {
    return { version: 1, updatedAt: 0, traits: [] };
  }
}

function saveOwnerProfile(profile: OwnerProfile, home = resolveHomeDir()): void {
  const file = ownerProfilePath(home);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.${process.pid}.${Date.now()}.tmp`;
  fs.writeFileSync(tmp, `${JSON.stringify(profile, null, 2)}\n`, "utf8");
  fs.renameSync(tmp, file);
}

export function updateOwnerProfile(
  args: { category: OwnerTraitCategory; text: string; replacesId?: string; by?: string; now?: number; home?: string },
): { status: string; trait: OwnerTrait; totalTraits: number } {
  const home = args.home ?? resolveHomeDir();
  const now = args.now ?? Date.now();
  const by = args.by?.trim() || "agent";
  const clean = args.text.replace(/\s+/g, " ").trim();
  if (!clean) throw new Error("Owner profile trait text must not be empty.");
  if (Array.from(clean).length > MAX_OWNER_TRAIT_CHARS) {
    throw new Error(`Keep owner profile traits under ${MAX_OWNER_TRAIT_CHARS} characters.`);
  }
  if (looksSecret(clean)) {
    throw new Error("That looks like a secret, key, token, or password. Owner profile never stores secrets.");
  }

  const profile = loadOwnerProfile(home);
  const normNew = normTrait(clean);
  const replaceKey = args.replacesId?.trim();

  if (replaceKey) {
    const pos = profile.traits.findIndex((t) => t.id.toLowerCase() === replaceKey.toLowerCase());
    if (pos === -1) throw new Error(`No owner profile trait "${replaceKey}" found to replace.`);
    const oldId = profile.traits[pos].id;
    const dupPos = profile.traits.findIndex((t, i) => i !== pos && normTrait(t.text) === normNew);
    if (dupPos !== -1) {
      profile.traits.splice(pos, 1);
      const adj = dupPos > pos ? dupPos - 1 : dupPos;
      profile.traits[adj] = { ...profile.traits[adj], category: args.category, updatedAt: now, by, supersedes: oldId };
      profile.updatedAt = now;
      saveOwnerProfile(profile, home);
      return { status: "superseded", trait: profile.traits[adj], totalTraits: profile.traits.length };
    }
    const entry: OwnerTrait = { id: nextTraitId(profile.traits), category: args.category, text: clean, updatedAt: now, by, supersedes: oldId };
    profile.traits[pos] = entry;
    profile.updatedAt = now;
    saveOwnerProfile(profile, home);
    return { status: "superseded", trait: entry, totalTraits: profile.traits.length };
  }

  const existing = profile.traits.find((t) => normTrait(t.text) === normNew);
  if (existing) {
    existing.category = args.category;
    existing.updatedAt = now;
    existing.by = by;
    profile.updatedAt = now;
    saveOwnerProfile(profile, home);
    return { status: "updated", trait: existing, totalTraits: profile.traits.length };
  }

  if (profile.traits.length >= MAX_OWNER_TRAITS) {
    throw new Error(`Owner profile is full (${MAX_OWNER_TRAITS} traits). Pass replacesId to supersede an outdated trait.`);
  }
  const entry: OwnerTrait = { id: nextTraitId(profile.traits), category: args.category, text: clean, updatedAt: now, by };
  profile.traits.push(entry);
  profile.updatedAt = now;
  saveOwnerProfile(profile, home);
  return { status: "saved", trait: entry, totalTraits: profile.traits.length };
}
