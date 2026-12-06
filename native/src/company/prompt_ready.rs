//! CLI prompt-readiness and interactive feedback-survey detection so cold-booting
//! seats (especially Antigravity `agy` and Claude Code) never lose their first wake message
//! to a startup banner or a `[1] Good [2] Fine [3] Bad [0] Skip` feedback survey.

/// A horizontal rule of Claude Code / Antigravity's input box.
fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.chars().count() > 10 && t.chars().all(|c| matches!(c, '\u{2500}' | '\u{2501}' | '\u{2014}' | '-'))
}

fn strip_box_edges(line: &str) -> &str {
    line.trim()
        .trim_start_matches(['\u{2502}', '\u{2503}', '|', ' '])
        .trim_end_matches(['\u{2502}', '\u{2503}', '|', ' '])
        .trim()
}

fn is_prompt_cursor_line(line: &str) -> bool {
    let inner = strip_box_edges(line);
    matches!(inner.chars().next(), Some('>' | '\u{203A}' | '\u{276F}'))
}

/// Claude Code (or a similarly boxed CLI) drew its input box: a `>`/`›`/`❯` line between the last two rules.
pub fn composer_drawn(screen: &str) -> bool {
    let lines: Vec<&str> = screen.lines().collect();
    let rules: Vec<usize> = (0..lines.len()).filter(|&i| is_rule(lines[i])).collect();
    let [.., a, b] = rules[..] else { return false };
    lines[a + 1..b].iter().any(|l| is_prompt_cursor_line(l))
}

fn bottom_non_empty(screen: &str, count: usize) -> Vec<String> {
    let mut tail: Vec<String> = screen
        .lines()
        .rev()
        .map(strip_box_edges)
        .filter(|l| !l.is_empty())
        .take(count)
        .map(str::to_ascii_lowercase)
        .collect();
    tail.reverse();
    tail
}

/// Detects an interactive non-destructive CLI feedback survey on the bottom of the screen,
/// such as Antigravity's `[1] Good  [2] Fine  [3] Bad  [0] Skip` prompt.
pub fn is_feedback_survey(screen: &str) -> bool {
    let tail = bottom_non_empty(screen, 12);
    if tail.is_empty() {
        return false;
    }
    let joined = tail.join("\n");
    let has_skip_zero = joined.contains("[0] skip")
        || joined.contains("(0) skip")
        || joined.contains("0. skip")
        || joined.contains("0) skip")
        || joined.contains("0: skip")
        || joined.contains("press 0 to skip");
    let rating_hits = ["good", "fine", "bad", "great", "poor"]
        .iter()
        .filter(|w| joined.contains(**w))
        .count();
    if has_skip_zero && rating_hits >= 2 {
        return true;
    }
    let asks_rating = joined.contains("how is antigravity")
        || joined.contains("how is claude")
        || joined.contains("rate this session")
        || joined.contains("session feedback");
    asks_rating && joined.contains("good") && (joined.contains("bad") || joined.contains("skip") || joined.contains("dismiss"))
}

/// Returns the safe raw keystroke that dismisses an active CLI feedback survey without rating it.
pub fn survey_skip_key(screen: &str) -> Option<&'static [u8]> {
    if !is_feedback_survey(screen) {
        return None;
    }
    let joined = bottom_non_empty(screen, 12).join("\n");
    let has_zero_skip = joined.contains("[0] skip")
        || joined.contains("(0) skip")
        || joined.contains("0. skip")
        || joined.contains("0) skip")
        || joined.contains("0: skip")
        || joined.contains("press 0");
    if has_zero_skip { Some(b"0") } else { Some(b"\x1b") }
}

/// Whether Antigravity (`agy`) has finished its cold-boot banner / MCP loading and is ready at its prompt.
pub fn agy_ready(screen: &str) -> bool {
    if is_feedback_survey(screen) {
        return false;
    }
    let tail = bottom_non_empty(screen, 10);
    if tail.is_empty() {
        return false;
    }
    if composer_drawn(screen) {
        return true;
    }
    let has_prompt_signal = tail.iter().any(|l| {
        is_prompt_cursor_line(l)
            || l.contains("ask anything")
            || l.contains("type a message")
            || l.contains("type your message")
            || l.contains("send a message")
            || l.contains("? for shortcuts")
            || l.contains("enter to send")
            || l.contains("shift+tab")
            || l.contains("bypass permissions")
            || l.contains("ctrl+c to exit")
            || l.contains("/help")
    });
    has_prompt_signal
}

/// Whether a seat running `cli` is genuinely ready to accept a typed message.
/// Blocks delivery during interactive feedback surveys (all CLIs), Claude boot, and Antigravity (`agy`) boot.
pub fn at_prompt(cli: &str, screen: &str) -> bool {
    if is_feedback_survey(screen) {
        return false;
    }
    let norm = cli.trim().to_ascii_lowercase();
    match norm.as_str() {
        "claude" => composer_drawn(screen),
        "agy" | "antigravity" => agy_ready(screen),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{agy_ready, at_prompt, composer_drawn, is_feedback_survey, survey_skip_key};

    const RULE: &str = "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}";

    #[test]
    fn agy_cold_boot_blocks_until_prompt_appears() {
        assert!(!at_prompt("agy", ""));
        assert!(!at_prompt("agy", "Antigravity CLI v2.1\nConnecting to MCP servers..."));
        assert!(!at_prompt("antigravity", "Loading workspace rules...\nInitializing..."));
        assert!(!agy_ready("Welcome to Antigravity\nStarting agent..."));

        let boxed = format!("Antigravity\n{RULE}\n\u{276F} Ask anything...\n{RULE}\n  shift+tab to cycle");
        assert!(at_prompt("agy", &boxed));
        assert!(composer_drawn(&boxed));

        let unboxed = "Antigravity ready\n> Type a message\n  ? for shortcuts";
        assert!(at_prompt("agy", unboxed));
    }

    #[test]
    fn feedback_survey_blocks_prompt_and_returns_safe_skip_key() {
        let survey = format!(
            "Antigravity\n{RULE}\n> \n{RULE}\nHow is Antigravity doing this session?\n[1] Good  [2] Fine  [3] Bad  [0] Skip"
        );
        assert!(is_feedback_survey(&survey));
        assert_eq!(survey_skip_key(&survey), Some(&b"0"[..]));
        assert!(!at_prompt("agy", &survey));
        assert!(!at_prompt("claude", &survey));
        assert!(!at_prompt("codex", &survey));

        // Normal conversation mentioning "good" and "bad" is not a survey.
        let prose = "I checked good and bad paths.\n> Ask anything";
        assert!(!is_feedback_survey(prose));
        assert_eq!(survey_skip_key(prose), None);
        assert!(at_prompt("agy", prose));
    }
}
