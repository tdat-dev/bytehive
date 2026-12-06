import fs from "node:fs";
import path from "node:path";
import { parseOwned } from "../../src/company/org";

export const MAX_ACTIVE_PINS_HQ = 3;
export const MAX_ACTIVE_PINS_ROOM = 5;
export const MAX_PIN_TEXT_CHARS = 160;

export const safeRoomFile = (id: string) => id.replace(/[^a-zA-Z0-9_-]/g, "_") || "team-hq";

export function maxActivePinsForRoom(roomId: string): number {
  const id = roomId.trim() || "team-hq";
  return id === "team-hq" ? MAX_ACTIVE_PINS_HQ : MAX_ACTIVE_PINS_ROOM;
}

/** Collapses newlines/excess whitespace into a single line and truncates cleanly at a Unicode code-point boundary. */
export function normalizePinText(raw: string, maxChars = MAX_PIN_TEXT_CHARS): string {
  const single = raw.trim().replace(/\s+/g, " ");
  const chars = Array.from(single);
  if (chars.length <= maxChars) return single;
  const prefix = chars.slice(0, Math.max(0, maxChars - 1)).join("").trimEnd();
  return `${prefix}…`;
}

interface StoredPin {
  id: string;
  text: string;
  resolved?: boolean;
}

/** Reads active (unresolved) pins from `<root>/rooms/<room>.json`, returning empty if absent or unreadable. */
export function readActivePins(root: string, roomId: string): Array<{ id: string; text: string }> {
  const file = path.join(root, "rooms", `${safeRoomFile(roomId)}.json`);
  if (!fs.existsSync(file)) return [];
  try {
    const parsed = parseOwned<{ keyPoints?: StoredPin[] }>(fs.readFileSync(file, "utf8"));
    return (parsed.keyPoints ?? [])
      .filter((k) => !k.resolved)
      .map((k) => ({ id: k.id, text: k.text }));
  } catch {
    return [];
  }
}

/** Returns a concise cap reminder when adding a pin leaves the room near, at, or over its hard pin cap. */
export function pinCapReminder(
  root: string,
  roomId: string,
  normalizedPinText: string,
  resolvingIds: string[] = [],
): string | undefined {
  const cap = maxActivePinsForRoom(roomId);
  const resolvedSet = new Set(resolvingIds.map((id) => id.trim().toLowerCase()).filter(Boolean));
  const remaining = readActivePins(root, roomId).filter((k) => !resolvedSet.has(k.id.toLowerCase()));
  const dup = remaining.some((k) => normalizePinText(k.text).toLowerCase() === normalizedPinText.toLowerCase());
  const projected = dup ? remaining.length : remaining.length + 1;

  if (projected > cap) {
    return `pin cap ${cap}/${cap} exceeded: oldest active pin will auto-evict; clear finished pins with resolvePin/resolvePins`;
  }
  if (projected === cap) {
    return `pin cap ${projected}/${cap} reached: clear finished pins with resolvePin/resolvePins before pinning again`;
  }
  if (projected === cap - 1) {
    return `pin cap ${projected}/${cap} (1 slot left): keep pins strictly for critical constraints/blockers`;
  }
  return undefined;
}
