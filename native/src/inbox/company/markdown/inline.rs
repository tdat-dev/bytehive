//! Inline Markdown parser producing monotonic, non-overlapping, UTF-8-safe spans.
//! Handles `**bold**`, `*italic*`, `_italic_`, `` `code` ``, `~~strike~~`,
//! `***bold italic***`, `[label](target)`, backslash escapes, and auto-links.

use super::ast::{InlineDoc, InlineStyle, LinkTarget};
use super::links::{normalize_file_path, push_tokenized_plain};

pub(super) fn parse_inline(input: &str) -> InlineDoc {
    let mut doc = InlineDoc::default();
    parse_into(input, InlineStyle::default(), &mut doc);
    doc
}

fn parse_into(input: &str, style: InlineStyle, doc: &mut InlineDoc) {
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let flush_plain = |doc: &mut InlineDoc, start: &mut usize, end: usize| {
        if *start < end {
            push_tokenized_plain(&input[*start..end], style, doc);
            *start = end;
        }
    };

    while i < input.len() {
        let rest = &input[i..];
        let line = &rest[..rest.find('\n').unwrap_or(rest.len())];

        if let Some(after) = rest.strip_prefix('\\')
            && let Some(ch) = after.chars().next()
            && matches!(ch, '*' | '_' | '`' | '~' | '\\' | '#' | '>' | '[' | ']' | '|')
        {
            flush_plain(doc, &mut plain_start, i);
            doc.push(&after[..ch.len_utf8()], style, None);
            i += 1 + ch.len_utf8();
            plain_start = i;
        } else if let Some((consumed, label, target)) = parse_md_link(line) {
            flush_plain(doc, &mut plain_start, i);
            doc.push(label, style, Some(target));
            i += consumed;
            plain_start = i;
        } else if let Some(after) = line.strip_prefix("``")
            && let Some(pos) = after.find("``")
            && pos > 0
        {
            flush_plain(doc, &mut plain_start, i);
            emit_code(&after[..pos], style, doc);
            i += 4 + pos;
            plain_start = i;
        } else if let Some(after) = line.strip_prefix('`')
            && let Some(pos) = after.find('`')
            && pos > 0
        {
            flush_plain(doc, &mut plain_start, i);
            emit_code(&after[..pos], style, doc);
            i += 2 + pos;
            plain_start = i;
        } else if line.starts_with("***") {
            if !(style.bold && style.italic) && let Some(inner) = find_delimited(line, "***", '*') {
                flush_plain(doc, &mut plain_start, i);
                parse_into(inner, InlineStyle { bold: true, italic: true, ..style }, doc);
                i += 6 + inner.len();
                plain_start = i;
            } else {
                i += 3;
            }
        } else if line.starts_with("**") {
            if !style.bold && let Some(inner) = find_delimited(line, "**", '*') {
                flush_plain(doc, &mut plain_start, i);
                parse_into(inner, InlineStyle { bold: true, ..style }, doc);
                i += 4 + inner.len();
                plain_start = i;
            } else {
                i += 2;
            }
        } else if line.starts_with("~~") {
            if !style.strike && let Some(inner) = find_delimited(line, "~~", '~') {
                flush_plain(doc, &mut plain_start, i);
                parse_into(inner, InlineStyle { strike: true, ..style }, doc);
                i += 4 + inner.len();
                plain_start = i;
            } else {
                i += 2;
            }
        } else if !style.italic && line.starts_with('*') && !line.starts_with("**")
            && let Some(inner) = find_single(line, '*', false)
        {
            flush_plain(doc, &mut plain_start, i);
            parse_into(inner, InlineStyle { italic: true, ..style }, doc);
            i += 2 + inner.len();
            plain_start = i;
        } else if !style.italic && line.starts_with('_') && !line.starts_with("__")
            && !input[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_')
            && let Some(inner) = find_single(line, '_', true)
        {
            flush_plain(doc, &mut plain_start, i);
            parse_into(inner, InlineStyle { italic: true, ..style }, doc);
            i += 2 + inner.len();
            plain_start = i;
        } else {
            let ch = rest.chars().next().unwrap();
            i += ch.len_utf8();
        }
    }
    flush_plain(doc, &mut plain_start, input.len());
}

fn emit_code(code: &str, style: InlineStyle, doc: &mut InlineDoc) {
    let link = normalize_file_path(code).map(LinkTarget::FilePath);
    doc.push(code, InlineStyle { code: true, ..style }, link);
}

fn parse_md_link(line: &str) -> Option<(usize, &str, LinkTarget)> {
    let after_open = line.strip_prefix('[')?;
    let close_bracket = after_open.find(']')?;
    let label = &after_open[..close_bracket];
    if label.is_empty() || label.contains('[') {
        return None;
    }
    let after_paren = after_open.get(close_bracket + 1..)?.strip_prefix('(')?;
    let close_paren = after_paren.find(')')?;
    let dest = after_paren[..close_paren].trim();
    if dest.is_empty() {
        return None;
    }
    let target = if dest.starts_with("https://") || dest.starts_with("http://") {
        LinkTarget::Url(dest.to_string())
    } else if let Some(path) = normalize_file_path(dest) {
        LinkTarget::FilePath(path)
    } else {
        return None;
    };
    Some((1 + close_bracket + 2 + close_paren + 1, label, target))
}

fn find_delimited<'a>(line: &'a str, delim: &str, ch_mark: char) -> Option<&'a str> {
    let after = line.strip_prefix(delim)?;
    if after.chars().next()?.is_whitespace() || after.starts_with(ch_mark) {
        return None;
    }
    let mut search = 0usize;
    while let Some(rel) = after[search..].find(delim) {
        let mut pos = search + rel;
        // Support `**bold *it***`: close outer `**` after the inner `*`.
        if delim == "**" && after[pos..].starts_with("***") && !after[pos..].starts_with("****") {
            pos += 1;
        }
        let inner = &after[..pos];
        if !inner.is_empty() && !inner.chars().next_back().is_some_and(char::is_whitespace) {
            return Some(inner);
        }
        search = pos + delim.len();
    }
    None
}

fn find_single(line: &str, ch_mark: char, word_bounded: bool) -> Option<&str> {
    let after = line.strip_prefix(ch_mark)?;
    if after.chars().next()?.is_whitespace() || after.starts_with(ch_mark) {
        return None;
    }
    let double = if ch_mark == '*' { "**" } else { "__" };
    let mut search = 0usize;
    while let Some(rel) = after[search..].find(ch_mark) {
        let pos = search + rel;
        // Skip `**` (bold) inside `*...*`; for `*a **b***`, `**` at `pos` advances by 2 onto the final `*`.
        if after[pos..].starts_with(double) {
            search = pos + 2;
            continue;
        }
        let next_word = word_bounded && after[pos + 1..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_');
        let inner = &after[..pos];
        let bad_tail = inner.chars().next_back().is_some_and(|c| {
            c.is_whitespace() || (ch_mark == '_' && c == '_')
        });
        if !next_word && !inner.is_empty() && !bad_tail {
            return Some(inner);
        }
        search = pos + 1;
    }
    None
}
