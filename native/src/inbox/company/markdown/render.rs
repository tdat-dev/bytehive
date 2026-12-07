//! GPUI Markdown renderer transforming parsed `Block` AST nodes into selectable,
//! clickable GPUI elements with code-block Copy headers, GFM tables, and task lists.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

use super::super::look::*;
use super::ast::{Block, InlineDoc, LinkTarget, TableAlign, TableData, TagTone};
use super::inline::parse_inline;
use super::parser::parse_blocks;
use super::selectable::{InlinePill, LinkHandler, SelectableRichText};

const MONO_FONT: &str = "Geist Mono";

pub(in crate::inbox::company) type CodeCopyHandler = Rc<dyn Fn(String, String, &mut App)>;

/// Rendering context injected into the Markdown renderer (decoupled from `Inbox`).
pub(in crate::inbox::company) struct MarkdownContext {
    pub id_prefix: String,
    pub tone: u32,
    pub on_tinted: bool,
    pub copied_key: Option<String>,
    pub on_copy_code: Option<CodeCopyHandler>,
    pub on_link: Option<LinkHandler>,
    pub doc_order: Rc<Cell<u64>>,
    pub focus_handle: Option<FocusHandle>,
}

impl MarkdownContext {
    pub(super) fn next_doc_order(&self) -> u64 {
        let next = self.doc_order.get().wrapping_add(1);
        self.doc_order.set(next);
        next
    }
}

pub(in crate::inbox::company) struct MarkdownRenderer<'a> {
    ctx: &'a MarkdownContext,
}

impl<'a> MarkdownRenderer<'a> {
    pub(super) fn new(ctx: &'a MarkdownContext) -> Self { Self { ctx } }

    pub(super) fn render_document(&self, raw: &str) -> Div {
        let blocks = parse_blocks(raw);
        if blocks.is_empty() {
            return text(BODY, self.ctx.tone).w_full().min_w_0().child(raw.to_string());
        }
        let mut root = div().w_full().min_w_0().flex().flex_col();
        let mut prev_kind: Option<BlockKind> = None;
        for (idx, block) in blocks.into_iter().enumerate() {
            let kind = BlockKind::of(&block);
            let mut el = self.render_block(idx, block);
            if let Some(prev) = prev_kind {
                el = el.mt(px(block_top_gap(prev, kind)));
            }
            prev_kind = Some(kind);
            root = root.child(el);
        }
        root
    }

    pub(super) fn render_inline_line(&self, raw: &str, scale: (f32, f32, FontWeight)) -> Div {
        let doc = parse_inline(raw);
        text(scale, self.ctx.tone)
            .child(self.selectable_inline(format!("{}-inl", self.ctx.id_prefix), doc, self.ctx.tone))
    }

    fn selectable_inline(&self, id: String, doc: InlineDoc, tone: u32) -> SelectableRichText {
        let on_tinted = self.ctx.on_tinted;
        let plain: SharedString = doc.text.clone().into();
        let (code_bg, code_border) = inline_code_pill_colors(on_tinted);
        let code_fg = if on_tinted {
            c(0xffffff)
        } else if is_dark() {
            c(0xededf0)
        } else {
            c(0x242428)
        };
        let code_link_fg = if on_tinted {
            c(0xd8ecff)
        } else if is_dark() {
            c(0x9ec5f8)
        } else {
            c(0x2563a8)
        };
        let link_color = if on_tinted { c(0xbde0ff) } else { c(review()) };
        let mut highlights = Vec::with_capacity(doc.spans.len());
        let mut pills = Vec::new();
        let mut mono = Vec::new();
        let mut links = Vec::new();

        for span in doc.spans {
            let s = span.style;
            let mut hs = HighlightStyle {
                color: s.code.then_some(code_fg),
                font_weight: s.bold.then_some(FontWeight::SEMIBOLD),
                font_style: s.italic.then_some(FontStyle::Italic),
                strikethrough: s.strike.then_some(StrikethroughStyle { thickness: px(1.0), color: None }),
                ..Default::default()
            };
            if s.code {
                pills.push(InlinePill { range: span.range.clone(), bg: code_bg, border: Some(code_border), radius: 5.0 });
            }
            if let Some(tag) = span.tag {
                let (fg, bg) = tag_colors(tag, on_tinted);
                hs.color = Some(fg);
                hs.font_weight = Some(FontWeight::SEMIBOLD);
                pills.push(InlinePill { range: span.range.clone(), bg, border: Some(fg.opacity(0.22)), radius: 5.0 });
            } else if let Some(target) = &span.link {
                match target {
                    LinkTarget::Mention(name) => {
                        let is_ceo = name.eq_ignore_ascii_case("ceo") || name.eq_ignore_ascii_case("founder");
                        let (fg, bg) = mention_colors(is_ceo, on_tinted);
                        hs.color = Some(fg);
                        hs.font_weight = Some(FontWeight::SEMIBOLD);
                        pills.push(InlinePill { range: span.range.clone(), bg, border: Some(fg.opacity(0.22)), radius: 5.0 });
                    }
                    LinkTarget::Channel(_) => {
                        let (fg, bg) = channel_colors(on_tinted);
                        hs.color = Some(fg);
                        hs.font_weight = Some(FontWeight::SEMIBOLD);
                        pills.push(InlinePill { range: span.range.clone(), bg, border: Some(fg.opacity(0.22)), radius: 5.0 });
                    }
                    LinkTarget::Url(_) | LinkTarget::FilePath(_) => {
                        if s.code {
                            hs.color = Some(code_link_fg);
                        } else {
                            hs.color = Some(link_color);
                            hs.underline = Some(UnderlineStyle { thickness: px(1.0), color: Some(link_color.opacity(0.55)), wavy: false });
                        }
                    }
                }
            }
            if s.code {
                mono.push((span.range.clone(), SharedString::from(MONO_FONT)));
            }
            if let Some(target) = span.link {
                links.push((span.range.clone(), target));
            }
            highlights.push((span.range, hs));
        }
        let st = if highlights.is_empty() {
            StyledText::new(doc.text)
        } else {
            let st = StyledText::new(doc.text).with_highlights(highlights);
            if mono.is_empty() { st } else { st.with_font_family_overrides(mono) }
        };
        let _ = tone;
        SelectableRichText::new(SharedString::from(id), plain, st, links, self.ctx.on_link.clone(), on_tinted)
            .with_pills(pills)
            .with_hover_underline_color(code_link_fg.opacity(0.85))
            .with_document_order(self.ctx.next_doc_order())
            .with_focus_handle(self.ctx.focus_handle.clone())
    }

    fn render_list_row(&self, id: String, indent: usize, marker: Div, doc: InlineDoc, tone: u32) -> Div {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_start()
            .gap(px(8.0))
            .pl(px(indent as f32 * 18.0))
            .child(marker)
            .child(text(BODY, tone).flex_1().min_w_0().child(self.selectable_inline(id, doc, tone)))
    }

    fn render_block(&self, idx: usize, block: Block) -> Div {
        let id = format!("{}-b{idx}", self.ctx.id_prefix);
        let (tone, on_tinted) = (self.ctx.tone, self.ctx.on_tinted);
        let marker_c = if on_tinted { hsla(0.0, 0.0, 1.0, 0.65) } else { c(ink3()) };

        match block {
            Block::Heading { level, doc } => {
                let scale = match level { 1 => (16.5, 25.0, FontWeight::BOLD), 2 => (15.5, 24.0, FontWeight::SEMIBOLD), _ => (14.5, 23.0, FontWeight::SEMIBOLD) };
                text(scale, tone).w_full().min_w_0().child(self.selectable_inline(id, doc, tone))
            }
            Block::Paragraph(doc) => text(BODY, tone).w_full().min_w_0().child(self.selectable_inline(id, doc, tone)),
            Block::Bullet { indent, doc } => {
                let m = div()
                    .flex_none()
                    .w(px(14.0))
                    .h(px(BODY.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(4.5)).rounded_full().bg(marker_c));
                self.render_list_row(id, indent, m, doc, tone)
            }
            Block::Task { indent, checked, doc } => {
                let box_bg = if checked { c(work()).opacity(0.22) } else { hsla(0.0, 0.0, 0.0, 0.0) };
                let box_ring = if checked { c(work()).opacity(0.70) } else if on_tinted { hsla(0.0, 0.0, 1.0, 0.45) } else { line_control() };
                let checkbox = div().flex_none().mt(px(4.5)).size(px(15.0)).rounded(px(4.0)).bg(box_bg).shadow(vec![ring(box_ring)])
                    .flex().items_center().justify_center().text_size(px(10.5)).font_weight(FontWeight::BOLD)
                    .text_color(if checked { c(work()) } else { marker_c }).child(if checked { "✓" } else { "" });
                let row_tone = if checked && !on_tinted { ink2() } else { tone };
                self.render_list_row(id, indent, checkbox, doc, row_tone)
            }
            Block::Numbered { indent, marker, doc } => {
                let m = div()
                    .flex_none()
                    .min_w(px(18.0))
                    .text_size(px(13.0))
                    .line_height(px(BODY.1))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(marker_c)
                    .child(marker);
                self.render_list_row(id, indent, m, doc, tone)
            }
            Block::Quote(doc) => {
                let bar = if on_tinted { hsla(0.0, 0.0, 1.0, 0.45) } else { c(review()).opacity(0.75) };
                let q_tone = if on_tinted { 0xe5e5e5 } else { ink2() };
                div().w_full().min_w_0().pl(px(10.0)).py(px(1.0)).border_l_2().border_color(bar)
                    .child(text(BODY, q_tone).w_full().min_w_0().child(self.selectable_inline(id, doc, q_tone)))
            }
            Block::Table(table) => self.render_table(&id, table),
            Block::CodeBlock { lang, code } => self.render_code_block(&id, lang, code),
            Block::Rule => div().h(px(1.0)).my(px(2.0)).bg(if on_tinted { hsla(0.0, 0.0, 1.0, 0.2) } else { line() }),
        }
    }

    fn render_code_block(&self, id: &str, lang: String, code: String) -> Div {
        let on_tinted = self.ctx.on_tinted;
        let (bg, border, hdr_bg, lang_c) = if on_tinted {
            (hsla(0.0, 0.0, 0.0, 0.28), hsla(0.0, 0.0, 1.0, 0.14), hsla(0.0, 0.0, 1.0, 0.05), hsla(0.0, 0.0, 1.0, 0.72))
        } else if is_dark() {
            (c(0x111113), line(), hsla(0.0, 0.0, 1.0, 0.04), c(ink3()))
        } else {
            (c(0xe6e6e8), line(), hsla(0.0, 0.0, 0.0, 0.04), c(ink3()))
        };
        let label = if lang.is_empty() { "code".to_string() } else { lang };
        let copy_key = format!("code:{id}");
        let is_copied = self.ctx.copied_key.as_deref() == Some(copy_key.as_str());

        let mut header = div().flex().items_center().justify_between().gap(px(8.0)).px(px(10.0)).py(px(4.0))
            .bg(hdr_bg).border_b_1().border_color(border)
            .child(div().font_family(MONO_FONT).text_size(px(11.0)).line_height(px(15.0)).text_color(lang_c).child(label));

        if let Some(on_copy) = self.ctx.on_copy_code.clone() {
            let k = copy_key.clone();
            let payload = code.clone();
            header = header.child(
                div().id(SharedString::from(format!("cp-{id}"))).cursor_pointer().px(px(7.0)).py(px(1.5)).rounded(px(5.0))
                    .bg(if on_tinted { hsla(0.0, 0.0, 1.0, 0.10) } else { white_at(0.07) })
                    .hover(move |h| h.bg(if on_tinted { hsla(0.0, 0.0, 1.0, 0.18) } else { white_at(0.14) }))
                    .on_click(move |_, _, cx| on_copy(k.clone(), payload.clone(), cx))
                    .child(text(META, if is_copied { work() } else if on_tinted { 0xf5f5f5 } else { ink2() }).child(if is_copied { "Copied ✓" } else { "Copy" })),
            );
        }

        let plain: SharedString = code.clone().into();
        let body_el = SelectableRichText::new(SharedString::from(format!("{id}-code")), plain, StyledText::new(code), Vec::new(), None, on_tinted)
            .with_document_order(self.ctx.next_doc_order())
            .with_focus_handle(self.ctx.focus_handle.clone());
        div().w_full().min_w_0().rounded(px(10.0)).bg(bg).shadow(vec![ring(border)]).overflow_hidden().flex().flex_col()
            .child(header)
            .child(div().w_full().min_w_0().overflow_hidden().px(px(10.0)).py(px(7.0)).font_family(MONO_FONT).text_size(px(12.5)).line_height(px(18.5)).text_color(c(self.ctx.tone)).child(body_el))
    }

    fn render_table(&self, id: &str, table: TableData) -> Div {
        let on_tinted = self.ctx.on_tinted;
        let border = if on_tinted { hsla(0.0, 0.0, 1.0, 0.18) } else { line_control() };
        let hdr_bg = if on_tinted { hsla(0.0, 0.0, 1.0, 0.10) } else { white_at(0.06) };
        let zebra = if on_tinted { hsla(0.0, 0.0, 1.0, 0.04) } else { white_at(0.025) };

        let mut grid = div().w_full().min_w_0().rounded(px(8.0)).shadow(vec![ring(border)]).overflow_hidden().flex().flex_col();
        grid = grid.child(self.render_table_row(format!("{id}-h"), &table.headers, &table.aligns, true, Some(hdr_bg), border));
        for (r_idx, row) in table.rows.iter().enumerate() {
            let bg = (r_idx % 2 == 1).then_some(zebra);
            grid = grid.child(self.render_table_row(format!("{id}-r{r_idx}"), row, &table.aligns, false, bg, border));
        }
        grid
    }

    fn render_table_row(&self, row_id: String, cells: &[InlineDoc], aligns: &[TableAlign], header: bool, bg: Option<Hsla>, border: Hsla) -> Div {
        let mut row = div().w_full().min_w_0().flex().items_stretch();
        if let Some(fill) = bg { row = row.bg(fill); }
        if !header { row = row.border_t_1().border_color(border); }
        let scale = if header { (13.0, 18.0, FontWeight::SEMIBOLD) } else { (13.0, 19.0, FontWeight::NORMAL) };
        for (c_idx, cell) in cells.iter().enumerate() {
            let align = aligns.get(c_idx).copied().unwrap_or_default();
            let mut td = div().flex_1().min_w_0().px(px(8.0)).py(px(5.0)).flex().flex_col();
            td = match align {
                TableAlign::Left => td.items_start(),
                TableAlign::Center => td.items_center(),
                TableAlign::Right => td.items_end(),
            };
            if c_idx > 0 { td = td.border_l_1().border_color(border); }
            td = td.child(text(scale, self.ctx.tone).min_w_0().child(self.selectable_inline(format!("{row_id}-c{c_idx}"), cell.clone(), self.ctx.tone)));
            row = row.child(td);
        }
        row
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockKind {
    Heading,
    Paragraph,
    Bullet,
    Numbered,
    Task,
    Other,
}

impl BlockKind {
    fn of(block: &Block) -> Self {
        match block {
            Block::Heading { .. } => Self::Heading,
            Block::Paragraph(_) => Self::Paragraph,
            Block::Bullet { .. } => Self::Bullet,
            Block::Numbered { .. } => Self::Numbered,
            Block::Task { .. } => Self::Task,
            Block::Quote(_) | Block::Table(_) | Block::CodeBlock { .. } | Block::Rule => Self::Other,
        }
    }
}

/// Editorial vertical rhythm between consecutive Markdown blocks: tight spacing (`5px`) inside
/// homogeneous lists, generous separation (`10-14px`) between paragraphs, lists, headings, and blocks.
pub(super) fn block_top_gap(prev: BlockKind, curr: BlockKind) -> f32 {
    match (prev, curr) {
        (BlockKind::Bullet, BlockKind::Bullet)
        | (BlockKind::Numbered, BlockKind::Numbered)
        | (BlockKind::Task, BlockKind::Task) => 5.0,
        (_, BlockKind::Heading) => 14.0,
        (BlockKind::Heading, _) => 6.0,
        _ => 10.0,
    }
}

fn inline_code_pill_colors(on_tinted: bool) -> (Hsla, Hsla) {
    if on_tinted {
        (hsla(0.0, 0.0, 1.0, 0.14), hsla(0.0, 0.0, 1.0, 0.20))
    } else if is_dark() {
        (white_at(0.065), white_at(0.08))
    } else {
        (hsla(0.0, 0.0, 0.11, 0.055), hsla(0.0, 0.0, 0.11, 0.09))
    }
}

fn mention_colors(is_ceo: bool, on_tinted: bool) -> (Hsla, Hsla) {
    if is_ceo {
        if on_tinted {
            (c(0xffe0a3), c(honey()).opacity(0.32))
        } else {
            (c(honey()), c(honey()).opacity(if is_dark() { 0.22 } else { 0.16 }))
        }
    } else if on_tinted {
        (c(0xffffff), hsla(0.0, 0.0, 1.0, 0.24))
    } else {
        (c(review()), c(review()).opacity(if is_dark() { 0.22 } else { 0.15 }))
    }
}

fn channel_colors(on_tinted: bool) -> (Hsla, Hsla) {
    if on_tinted {
        (c(0xb8f5d6), c(work()).opacity(0.28))
    } else {
        (c(work()), c(work()).opacity(if is_dark() { 0.18 } else { 0.14 }))
    }
}

fn tag_colors(tag: TagTone, on_tinted: bool) -> (Hsla, Hsla) {
    let base = match tag {
        TagTone::Success => work(),
        TagTone::Danger => danger(),
        TagTone::Warn => honey(),
        TagTone::Info => review(),
        TagTone::Neutral => return if on_tinted { (c(0xf5f5f5), hsla(0.0, 0.0, 1.0, 0.18)) } else { (c(ink2()), white_at(0.11)) },
    };
    if on_tinted {
        (c(0xffffff), c(base).opacity(0.36))
    } else {
        (c(base), c(base).opacity(if is_dark() { 0.20 } else { 0.14 }))
    }
}
