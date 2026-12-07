//! Unit tests for Markdown parsing, tables, task lists, QA edge cases, and link tokenization.

use super::ast::{Block, InlineDoc, InlineStyle, LinkTarget, TableAlign};
use super::inline::parse_inline;
use super::parser::parse_blocks;

fn assert_valid(doc: &InlineDoc) {
    let mut prev_end = 0usize;
    for span in &doc.spans {
        assert!(span.range.start < span.range.end && span.range.end <= doc.text.len(), "bad range: {span:?}");
        assert!(doc.text.is_char_boundary(span.range.start) && doc.text.is_char_boundary(span.range.end), "bad utf8 boundary");
        assert!(span.range.start >= prev_end, "overlapping spans: {prev_end} > {}", span.range.start);
        prev_end = span.range.end;
    }
}

#[test]
fn vietnamese_utf8_and_emoji_inline_styles() {
    let doc = parse_inline("🚀 **Việt Nam**, *nghiêng*, `mã_nguồn`, ~~cũ~~ và ***nhấn mạnh***!");
    assert_valid(&doc);
    assert_eq!(doc.text, "🚀 Việt Nam, nghiêng, mã_nguồn, cũ và nhấn mạnh!");
    let got: Vec<(&str, InlineStyle)> = doc.spans.iter().map(|s| (&doc.text[s.range.clone()], s.style)).collect();
    assert_eq!(got, vec![
        ("Việt Nam", InlineStyle { bold: true, ..Default::default() }),
        ("nghiêng", InlineStyle { italic: true, ..Default::default() }),
        ("mã_nguồn", InlineStyle { code: true, ..Default::default() }),
        ("cũ", InlineStyle { strike: true, ..Default::default() }),
        ("nhấn mạnh", InlineStyle { bold: true, italic: true, ..Default::default() }),
    ]);
}

#[test]
fn qa_edge_case_italic_ending_in_bold_and_bold_ending_in_italic() {
    // An's QA note (b): `*a **b***` must parse as italic "a " + bold-italic "b".
    let doc = parse_inline("*a **b***");
    assert_valid(&doc);
    assert_eq!(doc.text, "a b");
    let got: Vec<(&str, InlineStyle)> = doc.spans.iter().map(|s| (&doc.text[s.range.clone()], s.style)).collect();
    assert_eq!(got, vec![
        ("a ", InlineStyle { italic: true, ..Default::default() }),
        ("b", InlineStyle { bold: true, italic: true, ..Default::default() }),
    ]);

    // Reverse nesting `**a *b***`
    let doc2 = parse_inline("**Chạy `cargo test` và *kiểm tra*** xong.");
    assert_valid(&doc2);
    assert_eq!(doc2.text, "Chạy cargo test và kiểm tra xong.");
    assert!(doc2.spans.iter().any(|s| &doc2.text[s.range.clone()] == "kiểm tra" && s.style.bold && s.style.italic));

    // Unmatched `*a**` must not falsely match
    let doc3 = parse_inline("*a**");
    assert_valid(&doc3);
    assert_eq!(doc3.text, "*a**");
    assert!(doc3.spans.is_empty());
}

#[test]
fn qa_edge_case_four_backtick_fences_and_trailing_whitespace() {
    // An's QA note (a): 4+ backtick outer fence wrapping inner ``` fence + trailing spaces on closing fence
    let md = "````markdown   \nHere is a snippet:\n```rust\nfn hi() {}\n```\n````   ";
    let blocks = parse_blocks(md);
    assert_eq!(blocks.len(), 1);
    let Block::CodeBlock { lang, code } = &blocks[0] else { panic!("expected CodeBlock, got {blocks:?}") };
    assert_eq!(lang, "markdown");
    assert!(code.contains("```rust\nfn hi() {}\n```"), "inner fence broken: {code}");

    // Info string containing backticks is not a valid multi-line fence opener
    let bad = "```foo`bar\nplain line";
    let blocks2 = parse_blocks(bad);
    assert!(matches!(&blocks2[0], Block::Paragraph(_)));
}

#[test]
fn parses_gfm_tables_with_alignment_vietnamese_and_escaped_pipes() {
    let md = "| Cột | Giá trị | Trạng thái |\n| :--- | :---: | ---: |\n| **Tên** | `a\\|b` | Đạt |\n| Khác | 42 |";
    let blocks = parse_blocks(md);
    assert_eq!(blocks.len(), 1);
    let Block::Table(t) = &blocks[0] else { panic!("expected Table") };
    assert_eq!(t.aligns, vec![TableAlign::Left, TableAlign::Center, TableAlign::Right]);
    assert_eq!(t.headers.len(), 3);
    assert_eq!(t.headers[0].text, "Cột");
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0][0].text, "Tên");
    assert!(t.rows[0][0].spans[0].style.bold);
    assert_eq!(t.rows[0][1].text, "a|b");
    assert!(t.rows[0][1].spans[0].style.code);
    // Jagged second row padded to 3 columns cleanly
    assert_eq!(t.rows[1].len(), 3);
    assert_eq!(t.rows[1][2].text, "");
}

#[test]
fn parses_task_lists_and_regular_lists() {
    let md = "- [ ] Chưa làm `parser.rs`\n- [x] Đã xong **render**\n  * [X] Subtask\n- Mục thường\n1. Bước một";
    let blocks = parse_blocks(md);
    assert_eq!(blocks.len(), 5);
    assert!(matches!(&blocks[0], Block::Task { indent: 0, checked: false, doc } if doc.text == "Chưa làm parser.rs"));
    assert!(matches!(&blocks[1], Block::Task { indent: 0, checked: true, doc } if doc.text == "Đã xong render"));
    assert!(matches!(&blocks[2], Block::Task { indent: 1, checked: true, doc } if doc.text == "Subtask"));
    assert!(matches!(&blocks[3], Block::Bullet { indent: 0, doc } if doc.text == "Mục thường"));
    assert!(matches!(&blocks[4], Block::Numbered { indent: 0, marker, doc } if marker == "1." && doc.text == "Bước một"));
}

#[test]
fn link_path_mention_and_channel_tokenization() {
    let raw = "Ping @An và @CEO ở #team-hq: xem https://example.com/a_(b). Mở native/src/inbox/company/chat_view.rs:369 và `Cargo.toml`, bỏ qua a@b.com, #f5f5f5, #123, v0.20.1 và [docs](https://rust-lang.org).";
    let doc = parse_inline(raw);
    assert_valid(&doc);
    let links: Vec<(&str, &LinkTarget)> = doc.spans.iter().filter_map(|s| s.link.as_ref().map(|t| (&doc.text[s.range.clone()], t))).collect();
    assert_eq!(links, vec![
        ("@An", &LinkTarget::Mention("An".into())),
        ("@CEO", &LinkTarget::Mention("CEO".into())),
        ("#team-hq", &LinkTarget::Channel("team-hq".into())),
        ("https://example.com/a_(b)", &LinkTarget::Url("https://example.com/a_(b)".into())),
        ("native/src/inbox/company/chat_view.rs:369", &LinkTarget::FilePath("native/src/inbox/company/chat_view.rs".into())),
        ("Cargo.toml", &LinkTarget::FilePath("Cargo.toml".into())),
        ("docs", &LinkTarget::Url("https://rust-lang.org".into())),
    ]);
}

#[test]
fn preserves_snake_case_math_and_malformed_markers() {
    let cases = [
        "**chưa đóng tiếng Việt", "`mã chưa đóng", "*chưa đóng và **cũng chưa",
        "~~gạch chưa đóng", "*** *** ** * ` `` ~", "Đầu dòng `code\nDòng hai có ` khác",
        "```rust\nlet x = \"không đóng fence\";", "```một dòng```",
        "co_chat_msg_row và 2 * 3 * 4 và _nghiêng_",
    ];
    for raw in cases {
        let blocks = parse_blocks(raw);
        assert!(!blocks.is_empty(), "dropped input: {raw}");
        for b in &blocks {
            match b {
                Block::Paragraph(d) | Block::Quote(d) | Block::Heading { doc: d, .. }
                | Block::Bullet { doc: d, .. } | Block::Task { doc: d, .. } | Block::Numbered { doc: d, .. } => assert_valid(d),
                Block::Table(t) => {
                    for h in &t.headers { assert_valid(h); }
                    for r in &t.rows { for c in r { assert_valid(c); } }
                }
                Block::CodeBlock { code, .. } => assert!(!code.is_empty()),
                Block::Rule => {}
            }
        }
    }
    assert!(parse_blocks("   \n\t").is_empty());
}

#[test]
fn document_order_counter_is_strictly_monotonic() {
    use std::cell::Cell;
    use std::rc::Rc;
    use super::render::MarkdownContext;

    let counter = Rc::new(Cell::new(0u64));
    let ctx = MarkdownContext {
        id_prefix: "m1".into(),
        tone: 0xf5f5f5,
        on_tinted: false,
        copied_key: None,
        on_copy_code: None,
        on_link: None,
        doc_order: counter.clone(),
        focus_handle: None,
    };
    let a = ctx.next_doc_order();
    let b = ctx.next_doc_order();
    let c = ctx.next_doc_order();
    assert_eq!((a, b, c), (1, 2, 3));
    assert_eq!(counter.get(), 3);
}

#[test]
fn recognizes_prominent_status_and_work_tags() {
    use super::ast::TagTone;
    let doc = parse_inline("[Phase 1B] [QA PASS] [QA FAIL] [BLOCKED] [WIP] [Marketing] arr[i] [not_a_tag] [C3]");
    assert_valid(&doc);
    let tags: Vec<(&str, TagTone)> = doc.spans.iter().filter_map(|s| s.tag.map(|t| (&doc.text[s.range.clone()], t))).collect();
    assert_eq!(tags, vec![
        ("[Phase 1B]", TagTone::Info),
        ("[QA PASS]", TagTone::Success),
        ("[QA FAIL]", TagTone::Danger),
        ("[BLOCKED]", TagTone::Danger),
        ("[WIP]", TagTone::Warn),
        ("[Marketing]", TagTone::Info),
        ("[C3]", TagTone::Info),
    ]);
}

#[test]
fn editorial_block_spacing_separates_paragraphs_and_groups_lists() {
    use super::render::{BlockKind, block_top_gap};

    assert_eq!(block_top_gap(BlockKind::Bullet, BlockKind::Bullet), 5.0);
    assert_eq!(block_top_gap(BlockKind::Numbered, BlockKind::Numbered), 5.0);
    assert_eq!(block_top_gap(BlockKind::Task, BlockKind::Task), 5.0);
    assert_eq!(block_top_gap(BlockKind::Paragraph, BlockKind::Bullet), 10.0);
    assert_eq!(block_top_gap(BlockKind::Bullet, BlockKind::Paragraph), 10.0);
    assert_eq!(block_top_gap(BlockKind::Paragraph, BlockKind::Paragraph), 10.0);
    assert_eq!(block_top_gap(BlockKind::Paragraph, BlockKind::Heading), 14.0);
    assert_eq!(block_top_gap(BlockKind::Heading, BlockKind::Paragraph), 6.0);
}

#[test]
fn pill_quads_skip_soft_wrap_tail_and_split_multiline_spans() {
    use gpui_kit::{Bounds, Point, px};
    use super::selectable::pill_quads_from_char_positions;

    let bounds = Bounds::from_corners(Point::new(px(10.0), px(0.0)), Point::new(px(210.0), px(72.0)));

    // Single-line pill (`CEO`)
    let single = pill_quads_from_char_positions(
        &[
            (Point::new(px(20.0), px(0.0)), Point::new(px(28.0), px(0.0))),
            (Point::new(px(28.0), px(0.0)), Point::new(px(36.0), px(0.0))),
        ],
        bounds,
        px(24.0),
        px(2.5),
        px(2.5),
    );
    assert_eq!(single.len(), 1);
    assert_eq!(single[0].top(), px(2.5));
    assert_eq!(single[0].bottom(), px(21.5));
    assert_eq!(single[0].left(), px(17.5));
    assert_eq!(single[0].right(), px(38.5));

    // Word pushed to line 2 by soft wrap: char 0 has p0 at tail of line 1, p1 on line 2 -> NO phantom line 1 box!
    let soft_wrapped = pill_quads_from_char_positions(
        &[
            (Point::new(px(192.0), px(0.0)), Point::new(px(18.0), px(24.0))),
            (Point::new(px(18.0), px(24.0)), Point::new(px(26.0), px(24.0))),
        ],
        bounds,
        px(24.0),
        px(2.5),
        px(2.5),
    );
    assert_eq!(soft_wrapped.len(), 1);
    assert_eq!(soft_wrapped[0].top(), px(26.5));
    assert_eq!(soft_wrapped[0].bottom(), px(45.5));
    assert_eq!(soft_wrapped[0].left(), px(10.0));
    assert_eq!(soft_wrapped[0].right(), px(28.5));

    // Genuine 2-line wrapped span: 2 vertically separated quads with 5px gap between them
    let multi = pill_quads_from_char_positions(
        &[
            (Point::new(px(180.0), px(0.0)), Point::new(px(195.0), px(0.0))),
            (Point::new(px(195.0), px(0.0)), Point::new(px(18.0), px(24.0))),
            (Point::new(px(18.0), px(24.0)), Point::new(px(40.0), px(24.0))),
        ],
        bounds,
        px(24.0),
        px(2.5),
        px(2.5),
    );
    assert_eq!(multi.len(), 2);
    assert_eq!(multi[0].bottom(), px(21.5));
    assert_eq!(multi[1].top(), px(26.5));
}
