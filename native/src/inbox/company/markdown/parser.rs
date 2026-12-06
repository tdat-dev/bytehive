//! Block-level Markdown parser: headings, paragraphs, task & bullet/numbered lists,
//! blockquotes, GFM pipe tables, horizontal rules, and 3+ backtick fenced code blocks.

use super::ast::{Block, TableAlign, TableData};
use super::inline::parse_inline;

/// Parses Markdown text into blocks. Normalizes CRLF and never panics.
pub(super) fn parse_blocks(raw: &str) -> Vec<Block> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let (mut blocks, mut para, mut i) = (Vec::new(), Vec::<&str>::new(), 0usize);
    let flush = |para: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !para.is_empty() {
            blocks.push(Block::Paragraph(parse_inline(&para.join("\n"))));
            para.clear();
        }
    };

    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            flush(&mut para, &mut blocks);
            i += 1;
        } else if let Some(fence) = open_fence(line) {
            flush(&mut para, &mut blocks);
            let (blk, next_i) = consume_fence(&lines, i, fence);
            blocks.push(blk);
            i = next_i;
        } else if let Some((table, next_i)) = try_parse_table(&lines, i) {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Table(table));
            i = next_i;
        } else if line.trim_start().starts_with('>') {
            flush(&mut para, &mut blocks);
            let mut qlines = Vec::new();
            while let Some(rest) = lines.get(i).and_then(|l| l.trim_start().strip_prefix('>')) {
                qlines.push(rest.strip_prefix(' ').unwrap_or(rest));
                i += 1;
            }
            blocks.push(Block::Quote(parse_inline(&qlines.join("\n"))));
        } else if let Some(blk) = parse_line_block(line) {
            flush(&mut para, &mut blocks);
            blocks.push(blk);
            i += 1;
        } else {
            para.push(line);
            i += 1;
        }
    }
    flush(&mut para, &mut blocks);
    blocks
}

enum FenceOpen<'a> {
    SingleLine(&'a str),
    MultiLine { ticks: usize, lang: String },
}

/// Validates 3+ backtick fence openers per CommonMark:
/// - Info strings for multi-line backtick fences cannot contain backticks.
/// - Trailing whitespace is trimmed; language is the first whitespace token.
/// - Single-line ```` ```code``` ```` is supported cleanly without swallowing later lines.
fn open_fence(line: &str) -> Option<FenceOpen<'_>> {
    let trimmed = line.trim_start();
    let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
    if ticks < 3 {
        return None;
    }
    let after = trimmed.get(ticks..)?;
    if after.contains('`') {
        let rest_trimmed = after.trim_end();
        let closing = rest_trimmed.bytes().rev().take_while(|&b| b == b'`').count();
        if closing >= ticks {
            let inner = &rest_trimmed[..rest_trimmed.len() - closing];
            if !inner.is_empty() && !inner.contains('`') {
                return Some(FenceOpen::SingleLine(inner));
            }
        }
        return None;
    }
    let lang = after.trim().split_whitespace().next().unwrap_or("").to_string();
    Some(FenceOpen::MultiLine { ticks, lang })
}

fn is_closing_fence(line: &str, min_ticks: usize) -> bool {
    let trimmed = line.trim_start();
    let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
    ticks >= min_ticks && trimmed[ticks..].trim().is_empty()
}

fn consume_fence(lines: &[&str], start: usize, fence: FenceOpen<'_>) -> (Block, usize) {
    match fence {
        FenceOpen::SingleLine(code) => (Block::CodeBlock { lang: String::new(), code: code.to_string() }, start + 1),
        FenceOpen::MultiLine { ticks, lang } => {
            let mut i = start + 1;
            let mut body = Vec::new();
            while i < lines.len() && !is_closing_fence(lines[i], ticks) {
                body.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            (Block::CodeBlock { lang, code: body.join("\n") }, i)
        }
    }
}

fn try_parse_table(lines: &[&str], start: usize) -> Option<(TableData, usize)> {
    let header_line = *lines.get(start)?;
    let sep_line = *lines.get(start + 1)?;
    if !header_line.contains('|') || !sep_line.contains('|') {
        return None;
    }
    let aligns = parse_table_separator(sep_line)?;
    let header_cells = split_table_row(header_line);
    if header_cells.is_empty() || header_cells.len() != aligns.len() {
        return None;
    }
    let col_count = aligns.len();
    let headers = header_cells.into_iter().map(|c| parse_inline(&c)).collect();
    let mut rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() || !line.contains('|') || open_fence(line).is_some() {
            break;
        }
        let mut cells = split_table_row(line);
        if cells.is_empty() {
            break;
        }
        cells.truncate(col_count);
        while cells.len() < col_count {
            cells.push(String::new());
        }
        rows.push(cells.into_iter().map(|c| parse_inline(&c)).collect());
        i += 1;
    }
    Some((TableData { headers, aligns, rows }, i))
}

fn parse_table_separator(line: &str) -> Option<Vec<TableAlign>> {
    let cells = split_table_row(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in cells {
        let s = cell.trim();
        let left = s.starts_with(':');
        let right = s.ends_with(':');
        let dashes = s.trim_start_matches(':').trim_end_matches(':');
        if dashes.len() < 3 || !dashes.bytes().all(|b| b == b'-') {
            return None;
        }
        aligns.push(match (left, right) {
            (true, true) => TableAlign::Center,
            (false, true) => TableAlign::Right,
            _ => TableAlign::Left,
        });
    }
    Some(aligns)
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(r) = s.strip_prefix('|') { s = r; }
    if let Some(r) = s.strip_suffix('|') && !r.ends_with('\\') { s = r; }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            cur.push('|');
            chars.next();
        } else if ch == '|' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn parse_line_block(line: &str) -> Option<Block> {
    if is_rule(line.trim()) {
        return Some(Block::Rule);
    }
    let s = line.trim_start();
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes)
        && let Some(body) = s.get(hashes..).and_then(|r| r.strip_prefix(' ')).map(str::trim)
        && !body.is_empty()
    {
        return Some(Block::Heading { level: hashes as u8, doc: parse_inline(body) });
    }
    let (indent, rest) = leading_indent(line);
    if let Some(body) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")).or_else(|| rest.strip_prefix("• ")) {
        if let Some(task_body) = body.strip_prefix("[ ] ").filter(|b| !b.trim().is_empty()) {
            return Some(Block::Task { indent, checked: false, doc: parse_inline(task_body) });
        }
        if let Some(task_body) = body.strip_prefix("[x] ").or_else(|| body.strip_prefix("[X] ")).filter(|b| !b.trim().is_empty()) {
            return Some(Block::Task { indent, checked: true, doc: parse_inline(task_body) });
        }
        if !body.trim().is_empty() {
            return Some(Block::Bullet { indent, doc: parse_inline(body) });
        }
    }
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if (1..=3).contains(&digits)
        && let Some(body) = rest.get(digits..).and_then(|r| r.strip_prefix(". "))
        && !body.trim().is_empty()
    {
        return Some(Block::Numbered { indent, marker: format!("{}.", &rest[..digits]), doc: parse_inline(body) });
    }
    None
}

fn leading_indent(line: &str) -> (usize, &str) {
    let (mut cols, mut cut) = (0usize, 0usize);
    for (idx, ch) in line.char_indices() {
        match ch {
            ' ' => { cols += 1; cut = idx + 1; }
            '\t' => { cols += 2; cut = idx + 1; }
            _ => break,
        }
    }
    ((cols / 2).min(4), &line[cut..])
}

fn is_rule(trimmed: &str) -> bool {
    let (mut mark, mut count) = (None, 0usize);
    for ch in trimmed.chars().filter(|&c| c != ' ') {
        if !matches!(ch, '-' | '*' | '_') || mark.is_some_and(|m| m != ch) { return false; }
        mark = Some(ch);
        count += 1;
    }
    count >= 3
}
