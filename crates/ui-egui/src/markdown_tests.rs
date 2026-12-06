//! The Markdown the Context tab reads and writes: what the preview understands, what the formatting
//! toolbar does to a text and a selection, and that no input is refused.

use crate::markdown::{Block, Span, code_block, heading, heading_level, inline, link, list, openable, parse, plain, wrap};

fn spans_text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The part of `text` between character indexes `from` and `to`.
fn part(text: &str, from: usize, to: usize) -> String {
    text.chars().skip(from).take(to - from).collect()
}

#[test]
fn headings_lists_quotes_rules_and_fenced_code_become_blocks() {
    let blocks = parse("# Title\n\nSome *words*.\n\n- one\n- two\n\n1. first\n2. second\n\n> quoted\n\n---\n\n```rust\nfn main() {}\n```\n");
    let kinds: Vec<&str> = blocks
        .iter()
        .map(|b| match b {
            Block::Heading { .. } => "heading",
            Block::Paragraph(_) => "paragraph",
            Block::Bullet { .. } => "bullet",
            Block::Numbered { .. } => "numbered",
            Block::Quote(_) => "quote",
            Block::Code { .. } => "code",
            Block::Rule => "rule",
        })
        .collect();
    assert_eq!(kinds, ["heading", "paragraph", "bullet", "bullet", "numbered", "numbered", "quote", "rule", "code"]);
    assert!(matches!(&blocks[8], Block::Code { language, text } if language == "rust" && text == "fn main() {}"));
}

#[test]
fn a_fence_left_open_while_typing_is_still_a_code_block() {
    let blocks = parse("```\nlet x = 1;");
    assert!(matches!(&blocks[..], [Block::Code { text, .. }] if text == "let x = 1;"));
}

#[test]
fn inline_styles_nest_and_unmatched_markers_stay_literal() {
    let spans = inline("plain **bold *and italic*** `code` [site](https://example.com)");
    assert!(spans.iter().any(|s| s.bold && !s.italic && s.text.contains("bold")));
    assert!(spans.iter().any(|s| s.bold && s.italic && s.text.contains("and italic")));
    assert!(spans.iter().any(|s| s.code && s.text == "code"));
    let link = spans.iter().find(|s| s.link.is_some()).expect("a link");
    assert_eq!((link.text.as_str(), link.link.as_deref()), ("site", Some("https://example.com")));
    // What does not close is shown as written, and words with underscores are not italic.
    for text in ["2 * 3 = 6", "**never closed", "snake_case_name", "a [broken](link", "`open"] {
        let spans = inline(text);
        assert_eq!(spans_text(&spans), text, "{text}");
        assert!(spans.iter().all(|s| !s.bold && !s.italic && !s.code && s.link.is_none()), "{text}");
    }
}

#[test]
fn only_web_and_mail_links_open() {
    for url in ["https://example.com", "http://example.com/a", "mailto:me@example.com", "HTTPS://EXAMPLE.COM"] {
        assert!(openable(url), "{url}");
    }
    for url in ["javascript:alert(1)", "file:///etc/passwd", "../up", "", "data:text/html,x"] {
        assert!(!openable(url), "{url}");
    }
}

#[test]
fn plain_text_drops_the_marks() {
    assert_eq!(plain("# Title\n\n- **bold** item"), "Title\nbold item");
}

#[test]
fn bold_wraps_the_selection_and_a_second_press_takes_it_off() {
    let on = wrap("hello world", 6, 11, "**", "**");
    assert_eq!(on.text, "hello **world**");
    assert_eq!(part(&on.text, on.from, on.to), "world", "the selection still covers the same word");
    let off = wrap(&on.text, on.from, on.to, "**", "**");
    assert_eq!(off.text, "hello world");
    assert_eq!(part(&off.text, off.from, off.to), "world");
    // With nothing selected the markers go in empty and the caret sits between them.
    let empty = wrap("ab", 1, 1, "*", "*");
    assert_eq!((empty.text.as_str(), empty.from, empty.to), ("a**b", 2, 2));
}

#[test]
fn headings_step_up_and_off_per_line() {
    let h1 = heading("title", 5, 5, 1);
    assert_eq!(h1.text, "# title");
    assert_eq!(heading_level(&h1.text, 3), 1);
    let h2 = heading(&h1.text, h1.from, h1.to, 2);
    assert_eq!(h2.text, "## title", "a heading is replaced, not stacked");
    assert_eq!(heading(&h2.text, 0, 0, 2).text, "title", "the same level again is plain text");
    // Each selected line, and only those.
    let lines = heading("a\nb\nc", 0, 3, 1);
    assert_eq!(lines.text, "# a\n# b\nc");
}

#[test]
fn a_caret_changes_its_own_line_and_no_later_one() {
    // The caret in the middle line of three, nothing selected: the usual case.
    assert_eq!(heading("a\nb\nc", 2, 2, 1).text, "a\n# b\nc");
    assert_eq!(list("a\nb\nc", 2, 2, false).text, "a\n- b\nc");
    assert_eq!(list("a\nb\nc", 4, 4, true).text, "a\nb\n1. c");
    // The toggle-off check looks at that line only.
    assert_eq!(heading("# a\nb\nc", 0, 0, 1).text, "a\nb\nc");
}

#[test]
fn lists_toggle_and_number_the_selected_lines() {
    let bullets = list("a\nb\nc", 0, 3, false);
    assert_eq!(bullets.text, "- a\n- b\nc");
    assert_eq!(list(&bullets.text, 0, 7, false).text, "a\nb\nc", "all lines already bulleted: plain again");
    assert_eq!(list("x\ny", 0, 3, true).text, "1. x\n2. y");
    // A heading line becomes a list item without keeping its mark.
    assert_eq!(list("# title", 0, 0, false).text, "- title");
}

#[test]
fn a_code_block_goes_on_lines_of_its_own_around_the_selection() {
    let e = code_block("run it now", 4, 6);
    assert_eq!(e.text, "run \n```\nit\n```\n now");
    assert_eq!(part(&e.text, e.from, e.to), "it");
    let empty = code_block("", 0, 0);
    assert_eq!(empty.text, "```\n\n```");
    assert_eq!((empty.from, empty.to), (4, 4), "the caret is inside the block");
}

#[test]
fn a_link_leaves_the_address_selected_to_type_over() {
    let e = link("see docs here", 4, 8);
    assert_eq!(e.text, "see [docs](https://) here");
    assert_eq!(part(&e.text, e.from, e.to), "https://");
    // A selected address becomes the target of a link with a label to type.
    let url = link("https://example.com", 0, 19);
    assert_eq!(url.text, "[](https://example.com)");
    assert_eq!((url.from, url.to), (1, 1));
}

/// Nothing a person can type is refused or panics: odd selections past the end, multi-byte text,
/// unbalanced markers, deep nesting.
#[test]
fn hostile_input_neither_panics_nor_loses_text() {
    let texts: Vec<String> = vec![
        String::new(),
        "\n\n\n".into(),
        "```".into(),
        "[[[[[[](((((((".into(),
        "**__**__**".into(),
        "ä ö ü ß 日本語 **ä**".into(),
        "*a".repeat(500),
        "[a](".repeat(200),
        "> ".repeat(300),
        format!("{}x{}", "**".repeat(40), "**".repeat(40)),
        "[".repeat(30_000),
    ];
    for text in &texts {
        let text = text.as_str();
        let n = text.chars().count();
        let _ = parse(text);
        let _ = plain(text);
        for (a, b) in [(0, 0), (0, n), (n, n), (n + 10, n + 20), (n / 2, n)] {
            let e = wrap(text, a, b, "**", "**");
            assert!(e.from <= e.to && e.to <= e.text.chars().count());
            let e = heading(text, a, b, 2);
            assert!(e.from <= e.to && e.to <= e.text.chars().count());
            let e = list(text, a, b, true);
            assert!(e.from <= e.to && e.to <= e.text.chars().count());
            let e = code_block(text, a, b);
            assert!(e.from <= e.to && e.to <= e.text.chars().count());
            let e = link(text, a, b);
            assert!(e.from <= e.to && e.to <= e.text.chars().count());
        }
    }
}

/// The height `src` draws at in a preview, and the height of one line of its text.
fn drawn(src: &str) -> (f32, f32) {
    let ctx = egui::Context::default();
    // Fonts exist after the first pass.
    ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
    let line = ctx.fonts_mut(|f| f.layout_no_wrap("a".into(), crate::theme::regular(12.0), egui::Color32::BLACK).size().y);
    let mut height = 0.0;
    for _ in 0..2 {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            height = ui.scope(|ui| crate::markdown::show(ui, src, 20)).response.rect.height();
        });
        out.textures_delta.clear();
    }
    (height, line)
}

#[test]
fn list_items_are_as_tall_as_their_text_so_the_marker_sits_on_its_line() {
    // A row used to start from the enclosing ui's control height, which is taller than the text:
    // the text sat lower than the marker and the items drifted apart.
    for src in ["- a\n- b\n- c", "1. a\n2. b\n3. c"] {
        let (height, line) = drawn(src);
        assert!(height < 3.0 * (line + 5.0), "three items take about three lines of text: {height} for lines of {line}: {src:?}");
    }
}
