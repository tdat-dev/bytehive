//! Clickable token recognition for URLs, file paths, @mentions, and #channels.
//! Operates strictly on UTF-8 char boundaries and rejects false positives
//! such as emails, hex colors (#f5f5f5), and version strings (v0.20.1).

use super::ast::{InlineDoc, InlineStyle, LinkTarget, TagTone};

const FILE_EXTS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "toml", "yaml", "yml", "md", "txt",
    "css", "scss", "html", "py", "go", "java", "kt", "c", "h", "cpp", "hpp", "sh", "ps1", "bat",
    "sql", "wgsl", "lock", "svg", "png", "jpg", "jpeg", "webp", "pdf", "xml", "ini", "cfg",
];

enum PlainToken {
    Link(LinkTarget),
    Tag(TagTone),
}

/// Emits `plain` into `doc`, attaching `LinkTarget` / `TagTone` spans for URLs, file paths,
/// `@mentions`, `#channels`, and `[status/work tags]` while preserving `inherited` inline styling.
pub(super) fn push_tokenized_plain(plain: &str, inherited: InlineStyle, doc: &mut InlineDoc) {
    let mut i = 0usize;
    let mut chunk_start = 0usize;
    while i < plain.len() {
        let prev = plain[..i].chars().next_back();
        if let Some((len, tok)) = match_token(&plain[i..], prev) {
            doc.push(&plain[chunk_start..i], inherited, None);
            match tok {
                PlainToken::Link(target) => doc.push(&plain[i..i + len], inherited, Some(target)),
                PlainToken::Tag(tone) => doc.push_tagged(&plain[i..i + len], inherited, None, Some(tone)),
            }
            i += len;
            chunk_start = i;
        } else {
            let ch = plain[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
    }
    doc.push(&plain[chunk_start..], inherited, None);
}

/// Checks if an inline-code body or markdown link destination is a file path,
/// returning the normalized path (line suffixes like `:42` or `#L10-L20` stripped).
pub(super) fn normalize_file_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(' ') || trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return None;
    }
    let clean = strip_line_suffix(trimmed);
    looks_like_file_path(clean).then(|| clean.to_string())
}

fn match_token(rest: &str, prev: Option<char>) -> Option<(usize, PlainToken)> {
    let at_boundary = prev.is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '<' | ',' | ';' | '"' | '\'' | '“'));
    if !at_boundary {
        return None;
    }
    if rest.starts_with("https://") || rest.starts_with("http://") {
        let len = scan_url(rest);
        if len > 8 {
            return Some((len, PlainToken::Link(LinkTarget::Url(rest[..len].to_string()))));
        }
    }
    if let Some(after) = rest.strip_prefix('@') {
        let len = scan_ident(after, true);
        if len >= 2 {
            return Some((1 + len, PlainToken::Link(LinkTarget::Mention(after[..len].to_string()))));
        }
    }
    if let Some(after) = rest.strip_prefix('#') {
        let len = scan_channel(after);
        if len >= 2 {
            return Some((1 + len, PlainToken::Link(LinkTarget::Channel(after[..len].to_string()))));
        }
    }
    if rest.starts_with('[')
        && let Some((len, tone)) = scan_status_tag(rest)
    {
        return Some((len, PlainToken::Tag(tone)));
    }
    if let Some((len, path)) = scan_file_path(rest) {
        return Some((len, PlainToken::Link(LinkTarget::FilePath(path))));
    }
    None
}

/// Recognizes bracketed status/work tags like `[Phase 1A]`, `[QA PASS]`, `[QA FAIL]`,
/// `[BLOCKED]`, `[Marketing]`, `[C3]`, `[D5]` without matching code indexing or empty brackets.
fn scan_status_tag(rest: &str) -> Option<(usize, TagTone)> {
    let after = rest.strip_prefix('[')?;
    let close = after.find(']')?;
    let inner = &after[..close];
    if inner.len() < 2 || inner.len() > 28 || inner.contains(['[', '\n', '\r']) {
        return None;
    }
    // Skip markdown link brackets `[label](url)` if one slipped through
    if after.get(close + 1..).is_some_and(|r| r.starts_with('(')) {
        return None;
    }
    let trimmed = inner.trim();
    if trimmed.len() < 2 || !trimmed.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() > 3 {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    let tone = if ["PASS", "DONE", "SHIPPED", "MERGED", "APPROVED", "FIXED", "READY"].iter().any(|k| upper.contains(k)) {
        TagTone::Success
    } else if ["FAIL", "BLOCKED", "ERROR", "BUG", "URGENT", "CRITICAL"].iter().any(|k| upper.contains(k)) {
        TagTone::Danger
    } else if ["WIP", "WARN", "PENDING", "REVIEW", "TODO", "HOLD", "WAIT"].iter().any(|k| upper.contains(k)) {
        TagTone::Warn
    } else if upper.starts_with("PHASE")
        || ["MARKETING", "ENGINEERING", "QA", "DESIGN", "SEO", "CEO", "BACKEND", "FRONTEND"].iter().any(|k| upper.contains(k))
        || (trimmed.len() <= 3 && matches!(trimmed.as_bytes()[0], b'A' | b'C' | b'D' | b'P' | b'Q') && trimmed[1..].bytes().all(|b| b.is_ascii_digit()))
    {
        TagTone::Info
    } else if trimmed.chars().next().is_some_and(|c| c.is_uppercase()) {
        TagTone::Neutral
    } else {
        return None;
    };
    Some((close + 2, tone))
}

fn scan_url(rest: &str) -> usize {
    let raw_end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'')).unwrap_or(rest.len());
    let mut end = raw_end;
    let open_parens = rest[..end].bytes().filter(|&b| b == b'(').count();
    let mut close_parens = rest[..end].bytes().filter(|&b| b == b')').count();
    while end > 0 {
        let ch = rest[..end].chars().next_back().unwrap();
        if ch == ')' && close_parens > open_parens {
            close_parens -= 1;
            end -= 1;
        } else if matches!(ch, '.' | ',' | ';' | ':' | '!' | '?' | ']' | '}') {
            end -= 1;
        } else {
            break;
        }
    }
    end
}

fn scan_ident(after: &str, allow_unicode: bool) -> usize {
    let mut end = 0usize;
    for (idx, ch) in after.char_indices() {
        let ok = if allow_unicode { ch.is_alphanumeric() || matches!(ch, '-' | '_') } else { ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') };
        if !ok || end >= 32 { break; }
        end = idx + ch.len_utf8();
    }
    while end > 0 && after[..end].ends_with(['-', '_']) {
        end -= 1;
    }
    end
}

fn scan_channel(after: &str) -> usize {
    let Some(first) = after.chars().next() else { return 0 };
    if !first.is_ascii_alphabetic() {
        return 0;
    }
    let len = scan_ident(after, false);
    if len < 2 {
        return 0;
    }
    let slug = &after[..len];
    // Reject CSS hex colors like #fff, #f5f5f5, #aabbccdd (pure hex of length 3/6/8).
    if matches!(slug.len(), 3 | 6 | 8) && slug.bytes().all(|b| b.is_ascii_hexdigit()) {
        return 0;
    }
    len
}

fn scan_file_path(rest: &str) -> Option<(usize, String)> {
    let raw_end = rest.find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | ',' | ';')).unwrap_or(rest.len());
    if raw_end < 4 {
        return None;
    }
    let mut end = raw_end;
    while end > 0 && matches!(rest[..end].chars().next_back(), Some('.' | ':' | '!' | '?')) {
        end -= 1;
    }
    let token = &rest[..end];
    let clean = strip_line_suffix(token);
    looks_like_file_path(clean).then(|| (end, clean.to_string()))
}

fn strip_line_suffix(s: &str) -> &str {
    // Strip `#L10` / `#L10-L20`
    if let Some(hash) = s.rfind("#L")
        && s[hash + 2..].chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        return &s[..hash];
    }
    // Strip `:123` or `:123:45` (careful not to strip Windows drive `D:\`)
    let mut cur = s;
    for _ in 0..2 {
        if let Some(colon) = cur.rfind(':')
            && colon > 1
            && !cur[colon + 1..].is_empty()
            && cur[colon + 1..].bytes().all(|b| b.is_ascii_digit())
        {
            cur = &cur[..colon];
        } else {
            break;
        }
    }
    cur
}

fn looks_like_file_path(s: &str) -> bool {
    if s.len() < 4 || s.starts_with('.') && !s.starts_with("./") && !s.starts_with("../") {
        return false;
    }
    let is_win_abs = s.len() >= 4 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' && matches!(s.as_bytes()[2], b'\\' | b'/');
    let has_sep = s.contains('/') || s.contains('\\');
    let file_name = s.rsplit(['/', '\\']).next().unwrap_or(s);
    let Some((stem, ext)) = file_name.rsplit_once('.') else { return false };
    if stem.is_empty() || ext.is_empty() {
        return false;
    }
    let ext_lower = ext.to_ascii_lowercase();
    if !FILE_EXTS.contains(&ext_lower.as_str()) {
        return false;
    }
    // Reject purely numeric stems like `1.0.rs` or `v0.20` unless it has a directory separator.
    if !has_sep && !is_win_abs && !stem.chars().any(|c| c.is_ascii_alphabetic() || c == '_') {
        return false;
    }
    // Reject obvious URLs or domains (`foo.com`) already filtered by FILE_EXTS, plus require valid path chars.
    s.chars().all(|c| c.is_alphanumeric() || matches!(c, '/' | '\\' | '.' | '_' | '-' | ':' | '~'))
}
