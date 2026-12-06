/* Role-Pack Factory validator & quality evaluator for the ByteHive MCP server.
 * Mirrors native/src/company/role_factory.rs so the CEO gets immediate actionable
 * feedback before queuing shallow stubs via team_hire or job_plan.newRoles. */
import { FOUNDER_ID, type RoleSkillDraft } from "../../src/company/types";
import { validRoleId } from "../../src/company/org";

export const MIN_PROMPT_CHARS = 320;
export const MIN_HANDOFF_CHARS = 16;
export const MIN_SKILL_CHARS = 24;

export interface RoleQualityReport {
  strong: boolean;
  score: number;
  promptChars: number;
  hasHandoff: boolean;
  missingPillars: string[];
}

export interface RolePackInput {
  id: string;
  title?: string;
  department?: string;
  prompt?: string;
  handoffTemplate?: string;
  skills?: RoleSkillDraft[];
}

const PILLARS: ReadonlyArray<[string, readonly string[]]> = [
  ["Mission & Domain Mastery", ["mission", "domain", "mastery", "objective", "expertise", "ownership", "mandate", "you are a", "you are the", "sứ mệnh", "chuyên môn"]],
  ["Step-by-Step SOP & Frameworks", ["sop", "step-by-step", "operating procedure", "workflow", "framework", "methodology", "playbook", "process", "quy trình"]],
  ["Hard Guardrails & Anti-Patterns", ["guardrail", "anti-pattern", "anti pattern", "never ", "must not", "do not ", "forbidden", "prohibited", "hard rule", "constraint", "boundary", "tuyệt đối không"]],
  ["Quality Bar & Verification Rubric", ["quality", "verification", "rubric", "self-check", "self check", "checklist", "acceptance", "definition of done", "verify", "audit", "evidence", "tiêu chuẩn", "kiểm chứng"]],
];

export function validSkillSlug(slug: string): boolean {
  if (slug.length < 2 || slug.length > 40) return false;
  if (!/^[a-z][a-z0-9-]*[a-z0-9]$/.test(slug) || slug.includes("--")) return false;
  if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/.test(slug)) return false;
  return true;
}

export function evaluateRoleQuality(prompt: string, handoffTemplate?: string): RoleQualityReport {
  const trimmed = (prompt ?? "").trim();
  const lower = trimmed.toLowerCase();
  const promptChars = [...trimmed].length;
  const hasHandoff = [...(handoffTemplate ?? "").trim()].length >= MIN_HANDOFF_CHARS;
  const hasNumbered = lower.includes("1.") && lower.includes("2.");

  const missingPillars: string[] = [];
  PILLARS.forEach(([label, needles], idx) => {
    const hit = needles.some((k) => lower.includes(k)) || (idx === 1 && hasNumbered);
    if (!hit) missingPillars.push(label);
  });
  const score = 4 - missingPillars.length;
  const strong = score === 4 && promptChars >= MIN_PROMPT_CHARS && hasHandoff;
  return { strong, score, promptChars, hasHandoff, missingPillars };
}

export function validateRolePackDraft(draft: RolePackInput): string[] {
  const errors: string[] = [];
  const id = (draft.id ?? "").trim();
  if (id === FOUNDER_ID) {
    errors.push("Role founder refused: the company has one.");
  } else if (!validRoleId(id)) {
    errors.push(`Role ${id} refused: an id is 2 to 31 lowercase letters, digits or dashes, starting with a letter, and not a Windows device name.`);
  }
  if (!draft.title?.trim()) errors.push(`Role ${id} has no title.`);
  if (!draft.department?.trim()) errors.push(`Role ${id} has no department.`);

  const q = evaluateRoleQuality(draft.prompt ?? "", draft.handoffTemplate);
  if (q.promptChars === 0) {
    errors.push(`Role ${id} has no prompt.`);
  } else {
    if (q.promptChars < MIN_PROMPT_CHARS) {
      errors.push(`Role ${id} prompt is too short (${q.promptChars} chars; need at least ${MIN_PROMPT_CHARS} chars for a production Role Pack).`);
    }
    if (q.missingPillars.length > 0) {
      errors.push(
        `Role ${id} prompt is missing required harness pillars: ${q.missingPillars.join(", ")}. Include Mission & Domain Mastery, Step-by-Step SOP & Frameworks, Hard Guardrails & Anti-Patterns, and Quality Bar & Verification Rubric.`,
      );
    }
  }
  if (!q.hasHandoff) {
    errors.push(`Role ${id} requires a non-empty handoffTemplate (>= ${MIN_HANDOFF_CHARS} chars) defining deliverables and handoff contract.`);
  }

  const seen = new Set<string>();
  for (const sk of draft.skills ?? []) {
    const slug = (sk.name ?? "").trim();
    if (!validSkillSlug(slug)) {
      errors.push(`Role ${id} skill '${slug}' refused: skill slug must be 2..=40 lowercase letters, digits, or single dashes starting with a letter.`);
    } else if (seen.has(slug)) {
      errors.push(`Role ${id} lists duplicate skill '${slug}'.`);
    } else {
      seen.add(slug);
    }
    if ([...(sk.content ?? "").trim()].length < MIN_SKILL_CHARS) {
      errors.push(`Role ${id} skill '${slug}' content is too short (need at least ${MIN_SKILL_CHARS} chars of SKILL.md guidance).`);
    }
  }
  return errors;
}
