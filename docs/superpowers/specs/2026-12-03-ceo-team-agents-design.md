# ByteHive: CEO and Specialist Team Agents Workspace

Date: 2026-12-03. Branch: `feat/team-agents` (cut from `feat/native-gpui`).

## Summary

Replaces micro-task Kanban/Grid management with a 2-tier CEO-led Team Agents architecture plus a one-click Quick Solo path for standalone tasks:

1. **2-tier org with horizontal peer collaboration**: Owner -> CEO -> Specialists. Mandatory middle-manager Lead removed; specialists on the same project floor message each other directly (`org.rs`, `src/company/org.ts`), while cross-project staff messaging routes through CEO.
2. **Multi-CLI and Per-Role MCP Role Packs**: `RoleDef` extended with `mcpServers`, `writablePaths`, `handoffTemplate`, and `memory.md`. `launch.rs` and `seat.rs` integrate with `crate::harness` to support `claude`, `codex`, `opencode`, and `agy` (Antigravity) per specialist role. Shipped 7 specialist Role Packs (`founder` as CEO, `researcher`, `designer`, `developer`, `qa`, `marketing`, `copywriter`) upgraded with structured SOPs and skills (`research-brief`, `ui-spec`, `copy-pack`, `campaign-brief`, `test-report`).
3. **Mission DAG Pipeline and Auto-Handoff/QA**: `company/mission.rs` persists `.bytehive/missions/<job-id>/` (`mission.json`, `brief.md`, `thread.jsonl`, `handoffs/`) and automatically wakes downstream specialists or independent QA reviewers when stages are submitted (`stage_submit`) or graded (`stage_verdict`). Added MCP tools `mission_status`, `team_post`, `stage_submit`, `stage_verdict` and extended `guard/news.mjs` to push live Mission stage and Team Feed diffs per turn.
4. **Team-First UI + Quick Solo + Team Studio**: ByteHive opens directly into the 3-column CEO & Mission Workspace (`workspace.rs`) with a horizontal specialist pipeline strip, Team Feed + Deliverables viewer, Unified Composer (`Message CEO` or `1 Agent Quick Solo`), and `Needs You` decision rail. Added `Team Studio` (`studio.rs`) to create and edit Role Packs visually, and removed micro-task Board, Conductor tick, and Grid/Focus toggles from the primary flow.
