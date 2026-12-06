//! CLI terminal screen parser extracting `LiveAgentActivity` (thinking preview,
//! phase, elapsed seconds, and typed tool/file/command/MCP steps) across
//! `agy`, `claude`, `codex`, and `opencode`.

use super::{ActivityPhase, ActivityStep, LiveAgentActivity, StepKind, StepStatus};

const MAX_STEPS: usize = 16;
const MAX_PREVIEW_CHARS: usize = 180;

/// Parses live CLI terminal output into `LiveAgentActivity`. UTF-8 safe and never panics.
pub fn parse_live_activity(screen: &str, _cli: &str, elapsed_secs: u64) -> LiveAgentActivity {
    let mut act = LiveAgentActivity { phase: ActivityPhase::Working, elapsed_secs, ..Default::default() };
    let mut expect_thinking_body = false;

    for raw_line in screen.lines() {
        let stripped = strip_ansi(raw_line);
        let trimmed = stripped.trim();
        if trimmed.is_empty() || is_chrome_line(trimmed) {
            continue;
        }
        let (has_spinner, is_subline, status_hint, raw_clean) = strip_status_prefix(trimmed);
        let clean = strip_ui_hints(raw_clean);
        if clean.is_empty() {
            continue;
        }
        if let Some((secs, summary)) = parse_thought_header(clean) {
            if act.elapsed_secs == 0 && secs > 0 {
                act.elapsed_secs = secs;
            }
            act.phase = ActivityPhase::Thinking;
            if let Some(s) = summary {
                act.thinking_preview = Some(clip_utf8(s, MAX_PREVIEW_CHARS));
                expect_thinking_body = false;
            } else {
                expect_thinking_body = true;
            }
            continue;
        }
        if let Some(preview) = parse_thinking_line(clean) {
            act.phase = ActivityPhase::Thinking;
            expect_thinking_body = preview.is_empty();
            if !preview.is_empty() {
                act.thinking_preview = Some(clip_utf8(preview, MAX_PREVIEW_CHARS));
            }
            continue;
        }
        if let Some((kind, label)) = classify_step(clean) {
            expect_thinking_body = false;
            let status = status_hint.unwrap_or(if has_spinner { StepStatus::Running } else { StepStatus::Done });
            let clipped = clip_utf8(label, 110);
            push_step(&mut act, kind, clipped, status);
            act.phase = phase_for_kind(kind);
            continue;
        }
        if has_spinner && !is_subline {
            let (thought_text, maybe_secs) = strip_trailing_timer(clean);
            if act.elapsed_secs == 0
                && let Some(secs) = maybe_secs
            {
                act.elapsed_secs = secs;
            }
            if !thought_text.is_empty() && !is_noise_status(thought_text) {
                act.phase = ActivityPhase::Thinking;
                act.thinking_preview = Some(clip_utf8(thought_text, MAX_PREVIEW_CHARS));
                expect_thinking_body = false;
            }
            continue;
        }
        if expect_thinking_body && !clean.starts_with(['$', '>', '❯', '›']) {
            act.thinking_preview = Some(clip_utf8(clean, MAX_PREVIEW_CHARS));
            expect_thinking_body = false;
        }
    }

    if act.steps.len() > MAX_STEPS {
        let drop_n = act.steps.len() - MAX_STEPS;
        act.steps.drain(0..drop_n);
    }
    act
}

fn push_step(act: &mut LiveAgentActivity, kind: StepKind, label: String, status: StepStatus) {
    if act.steps.last().is_some_and(|p| p.kind == kind && p.label == label) {
        if let Some(last) = act.steps.last_mut() {
            last.status = status;
        }
        return;
    }
    for prev in &mut act.steps {
        if prev.status == StepStatus::Running {
            prev.status = StepStatus::Done;
        }
    }
    act.steps.push(ActivityStep { kind, label, status });
}

fn phase_for_kind(kind: StepKind) -> ActivityPhase {
    match kind {
        StepKind::Read => ActivityPhase::Reading,
        StepKind::Edit => ActivityPhase::Editing,
        StepKind::Command => ActivityPhase::Running,
        StepKind::McpTool => ActivityPhase::CallingTool,
        StepKind::Checklist => ActivityPhase::Working,
    }
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn is_chrome_line(t: &str) -> bool {
    t.chars().all(|c| matches!(c, '─' | '━' | '═' | '╭' | '╮' | '╰' | '╯' | '│' | '┃' | '┌' | '┐' | '└' | '┘' | '-' | '=' | ' '))
}

fn is_braille(c: char) -> bool {
    ('\u{2800}'..='\u{28FF}').contains(&c)
}

fn strip_status_prefix(t: &str) -> (bool, bool, Option<StepStatus>, &str) {
    let Some(first) = t.chars().next() else {
        return (false, false, None, t);
    };
    let rest = t[first.len_utf8()..].trim_start();
    if is_braille(first) || matches!(first, '◐' | '◓' | '◑' | '◒' | '⟳' | '⏳') {
        return (true, false, Some(StepStatus::Running), rest);
    }
    if matches!(first, '✓' | '✔' | '☑') {
        return (false, false, Some(StepStatus::Done), rest);
    }
    if matches!(first, '✗' | '✘' | '✖') {
        return (false, false, Some(StepStatus::Failed), rest);
    }
    if matches!(first, '⎿' | '└' | '├') {
        return (false, true, None, rest);
    }
    if matches!(
        first,
        '•' | '●' | '○' | '◦' | '▸' | '▾' | '✦' | '⏺' | '◆' | '◇' | '▪' | '▫' | '★' | '☆' | '∗' | '✻' | '✽' | '✶' | '✢' | '✳'
    ) {
        return (false, false, None, rest);
    }
    (false, false, None, t)
}

/// Strips trailing CLI keybind noise such as `(ctrl+o to expand)` or `(esc to interrupt)`.
fn strip_ui_hints(s: &str) -> &str {
    let mut cur = s.trim();
    loop {
        let lower = cur.to_ascii_lowercase();
        let cut = [
            "(ctrl+o to expand)",
            "(ctrl+r to expand)",
            "(ctrl+o to toggle)",
            "(esc to interrupt)",
            "ctrl+o to expand",
            "esc to interrupt",
        ]
        .iter()
        .find_map(|hint| lower.ends_with(hint).then(|| cur.len() - hint.len()));
        match cut {
            Some(idx) => cur = cur[..idx].trim_end_matches([' ', '·', '•', '-', '—']),
            None => return cur.trim(),
        }
    }
}

/// Parses `Thought for 12.2s (summary...)`, `Thought for 5s, 209 tokens`, or `Thought for 14s — summary`.
fn parse_thought_header(clean: &str) -> Option<(u64, Option<&str>)> {
    let rest = clean
        .strip_prefix("Thought for ")
        .or_else(|| clean.strip_prefix("Thinking for "))
        .or_else(|| clean.strip_prefix("Reasoned for "))?;
    let num_end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
    let num_str = &rest[..num_end];
    if num_str.is_empty() {
        return None;
    }
    let val: f64 = num_str.parse().ok()?;
    let after_num = rest[num_end..].trim_start();
    let (secs, tail_after_unit) = if let Some(after_m) = after_num.strip_prefix('m') {
        let after_m = after_m.trim_start();
        let sec_end = after_m.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(0);
        let extra_s = if sec_end > 0 && after_m[sec_end..].starts_with('s') {
            after_m[..sec_end].parse::<f64>().unwrap_or(0.0)
        } else {
            0.0
        };
        let rest_tail = if sec_end > 0 && after_m[sec_end..].starts_with('s') {
            &after_m[sec_end + 1..]
        } else {
            after_m
        };
        (((val * 60.0 + extra_s).round() as u64).max(1), rest_tail.trim())
    } else {
        let rest_tail = after_num.strip_prefix('s').unwrap_or(after_num).trim();
        let rounded = if val > 0.0 { (val.round() as u64).max(1) } else { 0 };
        (rounded, rest_tail)
    };
    let summary = extract_thought_tail(tail_after_unit);
    Some((secs, summary))
}

fn extract_thought_tail(tail: &str) -> Option<&str> {
    let t = tail.trim();
    if t.is_empty() {
        return None;
    }
    // Parenthesized summary: `(Initial review of parser.rs...)`
    if let Some(open) = t.find('(')
        && let Some(close_rel) = t[open + 1..].rfind(')')
    {
        let inner = t[open + 1..open + 1 + close_rel].trim();
        if !inner.is_empty() && !is_token_or_hint(inner) {
            return Some(inner);
        }
    }
    // Delimited tail: `— summary`, `- summary`, `: summary`
    for sep in ['—', '–', ':', '-'] {
        if let Some(rest) = t.strip_prefix(sep) {
            let trimmed = rest.trim();
            if !trimmed.is_empty() && !is_token_or_hint(trimmed) {
                return Some(trimmed);
            }
        }
    }
    None
}

fn is_token_or_hint(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.ends_with("tokens") || l.ends_with("token") || l.contains("ctrl+o") || l.contains("esc to")
}

/// Strips optional trailing timer tokens like `28s`, `1m 12s`, or `(14s)` from braille streaming thoughts.
fn strip_trailing_timer(clean: &str) -> (&str, Option<u64>) {
    let trimmed = clean.trim();
    if let Some(open) = trimmed.rfind('(')
        && trimmed.ends_with(')')
    {
        let inner = trimmed[open + 1..trimmed.len() - 1].trim();
        if let Some(secs) = parse_short_secs(inner) {
            return (trimmed[..open].trim_end_matches([' ', '·', '•', '-']), Some(secs));
        }
    }
    if let Some((head, last)) = trimmed.rsplit_once(' ')
        && let Some(secs) = parse_short_secs(last)
    {
        return (head.trim_end_matches([' ', '·', '•', '-']), Some(secs));
    }
    (trimmed, None)
}

fn parse_short_secs(tok: &str) -> Option<u64> {
    let num = tok.strip_suffix('s')?;
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let val: f64 = num.parse().ok()?;
    Some(if val > 0.0 { (val.round() as u64).max(1) } else { 0 })
}

fn is_noise_status(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    matches!(l.as_str(), "working" | "working..." | "loading" | "loading..." | "thinking" | "thinking..." | "thinking…")
}

fn parse_thinking_line(clean: &str) -> Option<&str> {
    for prefix in ["Thinking:", "Reasoning:", "Thinking…", "Thinking...", "Thought:"] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            return Some(rest.trim());
        }
    }
    (clean.eq_ignore_ascii_case("thinking")).then_some("")
}

fn classify_step(clean: &str) -> Option<(StepKind, &str)> {
    let lower = clean.to_ascii_lowercase();
    if let Some(label) = match_prefix(clean, &["Called ", "Calling ", "MCP ", "Tool ", "call_mcp_tool(", "bytehive::", "mcp__"]) {
        return Some((StepKind::McpTool, label));
    }
    if lower.contains("mcp tool") || lower.contains("room_post") || lower.contains("room_read") {
        return Some((StepKind::McpTool, clean));
    }
    if let Some(label) = match_prefix(
        clean,
        &[
            "Edited ", "Editing ", "Edit(", "Updated ", "Created ", "Wrote ", "Writing ", "Write(", "Modified ", "Patched ", "edit_file(",
            "write_file(",
        ],
    ) {
        return Some((StepKind::Edit, label));
    }
    if let Some(label) = match_prefix(
        clean,
        &[
            "Explored ", "Exploring ", "Read ", "Read(", "Reading ", "Viewed ", "Viewing ", "Searched ", "Searching ", "Listed ", "Grep ",
            "Grep(", "Glob ", "Glob(", "read_file(",
        ],
    ) {
        return Some((StepKind::Read, label));
    }
    if let Some(label) = match_prefix(
        clean,
        &["Ran ", "Ran(", "Running ", "Running(", "Executed ", "Executing ", "Bash(", "PowerShell(", "run_command(", "$ "],
    ) {
        return Some((StepKind::Command, label));
    }
    is_checklist_progress(clean).then_some((StepKind::Checklist, clean))
}

fn match_prefix<'a>(clean: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    for p in prefixes {
        if clean.starts_with(p) && clean.trim().len() > p.trim().len() {
            return Some(clean.trim());
        }
    }
    None
}

fn is_checklist_progress(clean: &str) -> bool {
    let s = clean.strip_prefix('[').unwrap_or(clean);
    let d1 = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if d1 == 0 || d1 > 2 {
        return false;
    }
    let Some(after) = s.get(d1..).and_then(|r| r.strip_prefix('/')) else { return false };
    let d2 = after.bytes().take_while(|b| b.is_ascii_digit()).count();
    (1..=2).contains(&d2)
}

fn clip_utf8(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::company::activity::MessageActivity;
    use crate::company::chat::ChatMessage;

    #[test]
    fn parses_agy_claude_codex_and_vietnamese_screens() {
        let screen = "\
──────────────────────────\n\
✦ Thought for 14s\n\
Đang kiểm tra parser Markdown và bộ chọn văn bản Tiếng Việt.\n\
• Explored native/src/inbox/company/markdown/render.rs\n\
✓ Edited native/src/inbox/company/chat_view.rs\n\
• Called bytehive::room_read MCP tool\n\
⠋ Ran cargo test inbox::company::markdown\n\
2/5 Build activity package\n";

        let live = parse_live_activity(screen, "agy", 18);
        assert_eq!(live.elapsed_secs, 18);
        assert_eq!(live.thinking_preview.as_deref(), Some("Đang kiểm tra parser Markdown và bộ chọn văn bản Tiếng Việt."));
        assert_eq!(live.steps.len(), 5);
        assert_eq!(live.steps[0].kind, StepKind::Read);
        assert_eq!(live.steps[1].kind, StepKind::Edit);
        assert_eq!(live.steps[2].kind, StepKind::McpTool);
        assert_eq!(live.steps[3].kind, StepKind::Command);
        assert_eq!(live.steps[4].kind, StepKind::Checklist);

        let persisted = live.to_persisted().expect("non-empty activity");
        assert_eq!(persisted.duration_secs, 18);
        assert_eq!(persisted.files_touched, 2);
        assert_eq!(persisted.tools_used, 2);
        assert!(persisted.steps.iter().all(|s| s.status == StepStatus::Done));
        assert_eq!(persisted.summary_label(), "Thought 18s · 5 steps (2 files, 2 tools)");
    }

    #[test]
    fn parses_real_agy_claude_decimal_thought_braille_streaming_and_sublines() {
        let screen = "\
○ Thought for 12.2s (Checking chat_view.rs bubble overflow and flex shrink rules)\n\
● Explored 12 files (render.rs, chat_view.rs) (ctrl+o to expand)\n\
⎿  Read(native/src/inbox/company/markdown/render.rs)\n\
● Called 3 MCP tools (room_read, task_list) (ctrl+o to expand)\n\
● Edit(native/src/inbox/company/chat_view.rs)\n\
● Bash(cargo test company::chat) (ctrl+o to expand)\n\
⣷  Initial review of parser.rs... 28s\n";

        let live = parse_live_activity(screen, "agy", 0);
        assert_eq!(live.elapsed_secs, 12);
        assert_eq!(live.phase, ActivityPhase::Thinking);
        assert_eq!(live.thinking_preview.as_deref(), Some("Initial review of parser.rs..."));
        assert_eq!(live.steps.len(), 5);
        assert_eq!(live.steps[0].label, "Explored 12 files (render.rs, chat_view.rs)");
        assert_eq!(live.steps[1].label, "Read(native/src/inbox/company/markdown/render.rs)");
        assert_eq!(live.steps[2].label, "Called 3 MCP tools (room_read, task_list)");
        assert_eq!(live.steps[3].label, "Edit(native/src/inbox/company/chat_view.rs)");
        assert_eq!(live.steps[4].label, "Bash(cargo test company::chat)");
        assert!(!live.steps.iter().any(|s| s.label.contains("ctrl+o")));

        // Decimal thought summary preserved when no later braille thought overrides it; token counts ignored as summary.
        let tok_screen = "✻ Thought for 5.4s, 209 tokens\nChecking room isolation.";
        let live2 = parse_live_activity(tok_screen, "claude", 0);
        assert_eq!(live2.elapsed_secs, 5);
        assert_eq!(live2.thinking_preview.as_deref(), Some("Checking room isolation."));

        let paren_screen = "○ Thought for 12.6s (Inspecting room-scoped active_rooms in engine.rs)";
        let live3 = parse_live_activity(paren_screen, "agy", 0);
        assert_eq!(live3.elapsed_secs, 13);
        assert_eq!(live3.thinking_preview.as_deref(), Some("Inspecting room-scoped active_rooms in engine.rs"));

        let braille_only = "⣽  Room digest output... 28s";
        let live4 = parse_live_activity(braille_only, "agy", 0);
        assert_eq!(live4.elapsed_secs, 28);
        assert_eq!(live4.phase, ActivityPhase::Thinking);
        assert_eq!(live4.thinking_preview.as_deref(), Some("Room digest output..."));
    }

    #[test]
    fn parses_codex_and_opencode_ansi_and_failures() {
        let screen = "\x1b[36mThinking: Kiểm tra lỗi biên dịch\x1b[0m\n✗ Bash(cargo test) failed\n⠋ Reading src/main.rs";
        let live = parse_live_activity(screen, "codex", 0);
        assert_eq!(live.phase, ActivityPhase::Reading);
        assert_eq!(live.thinking_preview.as_deref(), Some("Kiểm tra lỗi biên dịch"));
        assert_eq!(live.steps[0].status, StepStatus::Failed);
        assert_eq!(live.steps[1].status, StepStatus::Running);
    }

    #[test]
    fn thought_tail_handles_multibyte_em_dash_and_vietnamese_without_panic() {
        let screen = "✦ Thought for 14s — Đang phân tích kiến trúc Tiếng Việt";
        let live = parse_live_activity(screen, "agy", 0);
        assert_eq!(live.elapsed_secs, 14);
        assert_eq!(live.phase, ActivityPhase::Thinking);
        assert_eq!(live.thinking_preview.as_deref(), Some("Đang phân tích kiến trúc Tiếng Việt"));
    }

    #[test]
    fn chat_message_activity_serde_is_backward_compatible() {
        let legacy = r#"{"seq":1,"ts":1700000000000,"fromId":"founder","fromName":"CEO","role":"founder","kind":"ceo","text":"Hi"}"#;
        let parsed: ChatMessage = serde_json::from_str(legacy).expect("legacy json");
        assert!(parsed.activity.is_none());

        let mut with_act = parsed;
        with_act.activity = Some(MessageActivity {
            duration_secs: 12,
            thinking_summary: Some("Phân tích xong".into()),
            steps: vec![ActivityStep { kind: StepKind::Edit, label: "Edited chat.rs".into(), status: StepStatus::Done }],
            files_touched: 1,
            tools_used: 0,
        });
        let json = serde_json::to_string(&with_act).expect("serialize");
        let back: ChatMessage = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.activity, with_act.activity);
    }
}
