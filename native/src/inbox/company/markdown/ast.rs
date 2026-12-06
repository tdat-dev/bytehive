//! Pure Markdown AST types shared by parser, inline tokenizer, and renderer.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::inbox::company) enum LinkTarget {
    Url(String),
    FilePath(String),
    Mention(String),
    Channel(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TagTone {
    Success,
    Danger,
    Warn,
    Info,
    Neutral,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InlineSpan {
    pub range: Range<usize>,
    pub style: InlineStyle,
    pub link: Option<LinkTarget>,
    pub tag: Option<TagTone>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct InlineDoc {
    pub text: String,
    pub spans: Vec<InlineSpan>,
}

impl InlineDoc {
    pub(super) fn push(&mut self, s: &str, style: InlineStyle, link: Option<LinkTarget>) {
        self.push_tagged(s, style, link, None);
    }

    pub(super) fn push_tagged(&mut self, s: &str, style: InlineStyle, link: Option<LinkTarget>, tag: Option<TagTone>) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(s);
        let end = self.text.len();
        if style == InlineStyle::default() && link.is_none() && tag.is_none() {
            return;
        }
        if link.is_none()
            && tag.is_none()
            && let Some(last) = self.spans.last_mut()
            && last.link.is_none()
            && last.tag.is_none()
            && last.range.end == start
            && last.style == style
        {
            last.range.end = end;
            return;
        }
        self.spans.push(InlineSpan { range: start..end, style, link, tag });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TableAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TableData {
    pub headers: Vec<InlineDoc>,
    pub aligns: Vec<TableAlign>,
    pub rows: Vec<Vec<InlineDoc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Block {
    Heading { level: u8, doc: InlineDoc },
    Paragraph(InlineDoc),
    Bullet { indent: usize, doc: InlineDoc },
    Task { indent: usize, checked: bool, doc: InlineDoc },
    Numbered { indent: usize, marker: String, doc: InlineDoc },
    Quote(InlineDoc),
    Table(TableData),
    CodeBlock { lang: String, code: String },
    Rule,
}
