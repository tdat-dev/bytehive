//! Modular Markdown subsystem for ByteHive chat bubbles.
//!
//! - `ast`: pure AST structs (`Block`, `InlineDoc`, `TableData`, `LinkTarget`)
//! - `links`: clickable URL, file path, `@mention`, and `#channel` recognizer
//! - `inline`: inline style parser (`**bold**`, `*italic*`, `` `code` ``, `~~strike~~`)
//! - `parser`: block parser (headings, tables, task/bullet/numbered lists, quotes, fences)
//! - `selectable`: GPUI `SelectableRichText` element for drag-select, double-click, Ctrl+C & links
//! - `render`: OOP `MarkdownRenderer` with code-block Copy headers and GFM grids

mod ast;
mod inline;
mod links;
mod parser;
mod render;
mod selectable;
#[cfg(test)]
mod tests;

use gpui_kit::*;

pub(super) use ast::LinkTarget as ChatLinkAction;
pub(super) use render::MarkdownContext;

/// Renders a multi-block Markdown chat message body into a selectable GPUI tree.
pub(super) fn render_markdown(raw: &str, ctx: &MarkdownContext) -> Div {
    render::MarkdownRenderer::new(ctx).render_document(raw)
}

/// Renders single-line inline Markdown (used for compact system pills).
pub(super) fn render_inline_line(raw: &str, scale: (f32, f32, FontWeight), ctx: &MarkdownContext) -> Div {
    render::MarkdownRenderer::new(ctx).render_inline_line(raw, scale)
}
