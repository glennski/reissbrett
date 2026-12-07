//! The formatted view of the Context editor (RSB-149): the Markdown source itself, shown with its
//! formatting and edited in place.
//!
//! There is one text: the canonical Markdown source. The formatted view does not convert it into a
//! second model and back; it lays the same characters out with styles ([`runs`]), hiding the marks
//! (`**`, `` ` ``, `# `, the `[` and `](address)` of a link) instead of showing them. So
//! switching between Formatted and Markdown cannot lose or reorder anything, the cursor and the
//! selection are the same character indexes in both, and what this module does not understand (a
//! table, HTML, a quote, a fence that never closes) stays as written, character for character. The
//! one invariant that holds the design up, and that the tests pin: the runs cover the source
//! exactly once, in order, so their texts joined are the source.
//!
//! Because hidden marks are still characters, the editor needs three helpers so they do not make
//! the text feel broken: [`snap_caret`] (the cursor hops over a hidden mark instead of resting
//! inside it), [`backspace`] and [`delete_forward`] (a key next to a hidden mark removes the
//! visible character beside it, or the heading mark as a whole), and [`continue_list`] (Enter at the
//! end of a list item starts the next one). [`active`] says which formats the selection has, for the
//! toolbar's pressed state, and [`link_at`] which address a link under the cursor points to.
//!
//! All positions are character indexes (what egui's cursors use) unless a name says bytes. Nothing
//! here draws; `context_panel` turns the runs into a text layout.

use std::ops::Range;

use crate::markdown::{Edit, bullet_of, heading_level, heading_of, is_rule, numbered_of};

/// How deep inline styles nest; deeper text is shown as written (as in [`crate::markdown`]).
const MAX_NESTING: usize = 6;
/// How far a closing mark may sit from its opening one (characters), as in [`crate::markdown`].
const MAX_SPAN: usize = 2000;

/// The styles a run of text has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    /// The level of the heading the run is in (1 to 3), 0 outside one.
    pub heading: u8,
    /// A line of a fenced code block.
    pub block_code: bool,
}

/// What a run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// Text the person reads.
    Text,
    /// A mark of the formatting, not shown while the text is formatted.
    Hidden,
    /// A mark that stays visible but quiet: a list bullet, a quote's `>`, a fence, and a link's
    /// markup while the cursor is in the link (so its address can be edited).
    Dim,
}

/// A piece of the source with one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub bytes: Range<usize>,
    pub chars: Range<usize>,
    pub style: Style,
    pub mark: Mark,
    /// A hidden mark at the start of a line (`# `): the cursor never rests before or inside it.
    pub prefix: bool,
    /// For a link (its text and its marks): where its address sits, in bytes.
    pub url: Option<Range<usize>>,
}

/// A run before its byte range is known.
struct Piece {
    a: usize,
    b: usize,
    style: Style,
    mark: Mark,
    prefix: bool,
    url: Option<Range<usize>>,
}

/// The source as runs: every character in exactly one, in order. With `reveal`, the cursor's
/// character index, the markup of the link the cursor is in stays visible.
pub fn runs(src: &str, reveal: Option<usize>) -> Vec<Run> {
    let chars: Vec<char> = src.chars().collect();
    let mut at = Vec::with_capacity(chars.len() + 1);
    let mut byte = 0;
    for c in &chars {
        at.push(byte);
        byte += c.len_utf8();
    }
    at.push(byte);

    let mut pieces: Vec<Piece> = Vec::new();
    let mut in_fence = false;
    let mut start = 0;
    for i in 0..=chars.len() {
        if i < chars.len() && chars[i] != '\n' {
            continue;
        }
        line(&chars, start, i, &mut in_fence, reveal, &mut pieces);
        if i < chars.len() {
            // The line break: plain, in no style of the line before it.
            pieces.push(Piece { a: i, b: i + 1, style: Style::default(), mark: Mark::Text, prefix: false, url: None });
        }
        start = i + 1;
    }

    let mut out: Vec<Run> = Vec::new();
    for p in pieces {
        if p.a >= p.b {
            continue;
        }
        let url = p.url.as_ref().map(|u| at[u.start]..at[u.end]);
        if let Some(last) = out.last_mut()
            && last.chars.end == p.a
            && last.style == p.style
            && last.mark == p.mark
            && last.prefix == p.prefix
            && last.url == url
        {
            last.chars.end = p.b;
            last.bytes.end = at[p.b];
            continue;
        }
        out.push(Run { bytes: at[p.a]..at[p.b], chars: p.a..p.b, style: p.style, mark: p.mark, prefix: p.prefix, url });
    }
    out
}

fn piece(out: &mut Vec<Piece>, a: usize, b: usize, style: Style, mark: Mark) {
    if a < b {
        out.push(Piece { a, b, style, mark, prefix: false, url: None });
    }
}

/// One line, `chars[lo..hi]` without its break.
fn line(c: &[char], lo: usize, hi: usize, in_fence: &mut bool, reveal: Option<usize>, out: &mut Vec<Piece>) {
    let text: String = c[lo..hi].iter().collect();
    let trimmed = text.trim_start();
    let lead = text.chars().count() - trimmed.chars().count();
    let plain = Style::default();
    if *in_fence {
        if trimmed.starts_with("```") {
            *in_fence = false;
            piece(out, lo, hi, plain, Mark::Dim);
        } else {
            piece(out, lo, hi, Style { block_code: true, ..plain }, Mark::Text);
        }
        return;
    }
    if trimmed.starts_with("```") {
        *in_fence = true;
        piece(out, lo, hi, plain, Mark::Dim);
    } else if trimmed.is_empty() {
        piece(out, lo, hi, plain, Mark::Text);
    } else if let Some((level, body)) = heading_of(trimmed) {
        // `# ` and the heading's text: the mark hides once there is text after it.
        let prefix = lead + usize::from(level) + 1;
        let style = Style { heading: level, ..plain };
        if body.is_empty() {
            piece(out, lo, hi, plain, Mark::Dim);
        } else {
            out.push(Piece { a: lo, b: lo + prefix, style: plain, mark: Mark::Hidden, prefix: true, url: None });
            inline(c, lo + prefix, hi, style, 0, reveal, out);
        }
    } else if is_rule(trimmed) {
        piece(out, lo, hi, plain, Mark::Dim);
    } else if let Some(rest) = trimmed.strip_prefix("> ").or_else(|| trimmed.strip_prefix('>')) {
        let mark = trimmed.chars().count() - rest.chars().count();
        piece(out, lo, lo + lead + mark, plain, Mark::Dim);
        inline(c, lo + lead + mark, hi, plain, 0, reveal, out);
    } else if bullet_of(trimmed).is_some() {
        piece(out, lo, lo + lead + 2, plain, Mark::Dim);
        inline(c, lo + lead + 2, hi, plain, 0, reveal, out);
    } else if let Some((number, _)) = numbered_of(trimmed) {
        let mark = number.chars().count() + 2;
        piece(out, lo, lo + lead + mark, plain, Mark::Dim);
        inline(c, lo + lead + mark, hi, plain, 0, reveal, out);
    } else {
        inline(c, lo, hi, plain, 0, reveal, out);
    }
}

/// The first place `needle` starts in `c[from..hi]`, within [`MAX_SPAN`] characters of `from`.
fn find(c: &[char], from: usize, hi: usize, needle: &[char]) -> Option<usize> {
    if needle.is_empty() || hi < needle.len() || from > hi {
        return None;
    }
    let last = (hi - needle.len()).min(from.saturating_add(MAX_SPAN));
    (from..=last).find(|&i| c[i..i + needle.len()] == *needle)
}

/// The same reading of bold, italic, code, links and escapes as [`crate::markdown::inline`], on
/// `c[lo..hi]`, but with the marks kept as runs of their own.
fn inline(c: &[char], lo: usize, hi: usize, style: Style, depth: usize, reveal: Option<usize>, out: &mut Vec<Piece>) {
    let mut plain_from = lo;
    let mut i = lo;
    while i < hi {
        if depth >= MAX_NESTING {
            i += 1;
            continue;
        }
        let ch = c[i];
        let next = if i + 1 < hi { Some(c[i + 1]) } else { None };
        // A backslash makes the next character literal.
        if ch == '\\' && next.is_some_and(|n| "\\`*_[]()#>-+".contains(n)) {
            piece(out, plain_from, i, style, Mark::Text);
            piece(out, i, i + 1, style, Mark::Hidden);
            plain_from = i + 1;
            i += 2;
            continue;
        }
        if ch == '`'
            && let Some(end) = find(c, i + 1, hi, &['`'])
            && end > i + 1
        {
            piece(out, plain_from, i, style, Mark::Text);
            piece(out, i, i + 1, style, Mark::Hidden);
            piece(out, i + 1, end, Style { code: true, ..style }, Mark::Text);
            piece(out, end, end + 1, style, Mark::Hidden);
            i = end + 1;
            plain_from = i;
            continue;
        }
        if (ch == '*' || ch == '_') && next == Some(ch) {
            let marker = [ch, ch];
            if let Some(mut end) = find(c, i + 2, hi, &marker)
                && end > i + 2
            {
                // `**bold *and italic***`: the closing run's last two characters close the bold.
                while end + 2 < hi && c[end + 2] == ch {
                    end += 1;
                }
                piece(out, plain_from, i, style, Mark::Text);
                piece(out, i, i + 2, style, Mark::Hidden);
                inline(c, i + 2, end, Style { bold: true, ..style }, depth + 1, reveal, out);
                piece(out, end, end + 2, style, Mark::Hidden);
                i = end + 2;
                plain_from = i;
                continue;
            }
        }
        if ch == '*' || ch == '_' {
            // An underscore inside a word (snake_case) is not emphasis.
            let inside_word = ch == '_' && i > lo && c[i - 1].is_alphanumeric();
            if !inside_word
                && next.is_some_and(|n| !n.is_whitespace())
                && let Some(end) = find(c, i + 1, hi, &[ch])
                && end > i + 1
                && !c[end - 1].is_whitespace()
                && !(ch == '_' && end + 1 < hi && c[end + 1].is_alphanumeric())
            {
                piece(out, plain_from, i, style, Mark::Text);
                piece(out, i, i + 1, style, Mark::Hidden);
                inline(c, i + 1, end, Style { italic: true, ..style }, depth + 1, reveal, out);
                piece(out, end, end + 1, style, Mark::Hidden);
                i = end + 1;
                plain_from = i;
                continue;
            }
        }
        if ch == '['
            && let Some(mid) = find(c, i + 1, hi, &[']', '('])
            && let Some(end) = find(c, mid + 2, hi, &[')'])
        {
            // The markup shows (quietly) while the cursor is anywhere in the link, to edit its address.
            let shown = reveal.is_some_and(|r| r >= i && r <= end + 1);
            let mark = if shown { Mark::Dim } else { Mark::Hidden };
            piece(out, plain_from, i, style, Mark::Text);
            let first = out.len();
            piece(out, i, i + 1, style, mark);
            inline(c, i + 1, mid, Style { link: true, ..style }, depth + 1, reveal, out);
            piece(out, mid, end + 1, style, mark);
            // Bytes are filled in by the caller's index table: remember the address in characters
            // for now (the outer `runs` maps it).
            for p in &mut out[first..] {
                if p.url.is_none() {
                    p.url = Some(mid + 2..end);
                }
            }
            i = end + 1;
            plain_from = i;
            continue;
        }
        i += 1;
    }
    piece(out, plain_from, hi, style, Mark::Text);
}

// ---------------------------------------------------------------------------------------------
// What the cursor and the toolbar need to know.

/// Which formats the selection has, for the toolbar's pressed state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Active {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    /// The level of the heading line the selection starts in (0: none).
    pub heading: u8,
    pub bullets: bool,
    pub numbers: bool,
}

/// The formats of the selection `from..to`: with a caret, the text it sits in or against; with a
/// selection, those every selected character has.
pub fn active(src: &str, from: usize, to: usize) -> Active {
    let (a, b) = (from.min(to), from.max(to));
    let all = runs(src, None);
    let texts = || all.iter().filter(|r| r.mark == Mark::Text);
    let has = |f: fn(&Style) -> bool| -> bool {
        if a == b {
            texts().any(|r| r.chars.start <= a && a <= r.chars.end && f(&r.style))
        } else {
            let touched: Vec<&Run> = texts().filter(|r| r.chars.start < b && r.chars.end > a).collect();
            !touched.is_empty() && touched.iter().all(|r| f(&r.style))
        }
    };
    let text = line_at(src, a);
    let trimmed = text.trim_start();
    Active {
        bold: has(|s| s.bold),
        italic: has(|s| s.italic),
        code: has(|s| s.code),
        link: has(|s| s.link),
        heading: heading_level(src, a),
        bullets: bullet_of(trimmed).is_some() && !is_rule(trimmed),
        numbers: numbered_of(trimmed).is_some(),
    }
}

/// The line the character index `at` is in, without its break.
fn line_at(src: &str, at: usize) -> String {
    let chars: Vec<char> = src.chars().collect();
    let at = at.min(chars.len());
    let start = chars[..at].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    let end = chars[at..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| at + i);
    chars[start..end].iter().collect()
}

/// The address of the link the cursor is in or against, if there is one.
pub fn link_at(src: &str, caret: usize) -> Option<String> {
    runs(src, None)
        .iter()
        .find(|r| r.url.is_some() && r.chars.start <= caret && caret <= r.chars.end)
        .and_then(|r| r.url.clone())
        .and_then(|u| src.get(u))
        .map(|u| u.trim().to_string())
}

/// A hidden mark: where the cursor must not rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hidden {
    pub chars: Range<usize>,
    pub prefix: bool,
}

/// The hidden marks of `runs`, neighbours joined.
pub fn hidden(runs: &[Run]) -> Vec<Hidden> {
    let mut out: Vec<Hidden> = Vec::new();
    for r in runs.iter().filter(|r| r.mark == Mark::Hidden) {
        match out.last_mut() {
            Some(last) if last.chars.end == r.chars.start && last.prefix == r.prefix => last.chars.end = r.chars.end,
            _ => out.push(Hidden { chars: r.chars.clone(), prefix: r.prefix }),
        }
    }
    out
}

/// Where a collapsed cursor that moved from `prev` to `now` rests: not inside a hidden mark, and
/// not before a heading's mark. It hops over the mark in the direction it was going.
pub fn snap_caret(hidden: &[Hidden], prev: usize, now: usize) -> usize {
    for h in hidden {
        let (s, e) = (h.chars.start, h.chars.end);
        if h.prefix {
            if now >= s && now < e {
                // One step left from the start of the text goes to the end of the line before.
                return if now < prev && prev == e && s > 0 { s - 1 } else { e };
            }
        } else if now > s && now < e {
            return if now >= prev { e } else { s };
        }
    }
    now
}

fn edited(chars: &[char], from: usize, to: usize, caret: usize) -> Edit {
    let mut text: String = chars[..from].iter().collect();
    text.extend(chars[to..].iter());
    Edit { text, from: caret, to: caret }
}

/// Backspace with the cursor at `caret` (collapsed), when it must not do what the text field would:
/// right after a heading's mark it removes the mark (the line is a paragraph again), and right after
/// a hidden mark it removes the visible character before that mark. `None`: let the field handle it.
pub fn backspace(src: &str, hidden: &[Hidden], caret: usize) -> Option<Edit> {
    let chars: Vec<char> = src.chars().collect();
    if caret == 0 || caret > chars.len() {
        return None;
    }
    if let Some(h) = hidden.iter().find(|h| h.prefix && h.chars.end == caret) {
        return Some(edited(&chars, h.chars.start, h.chars.end, h.chars.start));
    }
    let mut at = hidden.iter().find(|h| !h.prefix && h.chars.end == caret)?.chars.start;
    while let Some(h) = hidden.iter().find(|h| !h.prefix && h.chars.end == at) {
        at = h.chars.start;
    }
    // The character before the marks is itself a mark (a closing one of the span before): the field decides.
    if at == 0 || hidden.iter().any(|h| h.chars.start < at && at <= h.chars.end) {
        return None;
    }
    Some(edited(&chars, at - 1, at, at - 1))
}

/// Delete with the cursor at `caret` (collapsed) right before a hidden mark: it removes the visible
/// character after the mark. `None`: let the field handle it.
pub fn delete_forward(src: &str, hidden: &[Hidden], caret: usize) -> Option<Edit> {
    let chars: Vec<char> = src.chars().collect();
    let mut at = hidden.iter().find(|h| !h.prefix && h.chars.start == caret)?.chars.end;
    while let Some(h) = hidden.iter().find(|h| !h.prefix && h.chars.start == at) {
        at = h.chars.end;
    }
    if at >= chars.len() || hidden.iter().any(|h| h.chars.start <= at && at < h.chars.end) {
        return None;
    }
    Some(edited(&chars, at, at + 1, caret))
}

/// Enter with the cursor at the end of a list item: the next item (the same bullet, the next
/// number); on an empty item, the item's mark goes and the list ends. `None` elsewhere, and in a
/// fenced code block.
pub fn continue_list(src: &str, caret: usize) -> Option<Edit> {
    let chars: Vec<char> = src.chars().collect();
    if caret > chars.len() {
        return None;
    }
    let start = chars[..caret].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    let end = chars[caret..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| caret + i);
    if caret != end {
        return None;
    }
    // Inside a fence, a list-like line is code.
    let before: String = chars[..start].iter().collect();
    if before.lines().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1 {
        return None;
    }
    let text: String = chars[start..end].iter().collect();
    let trimmed = text.trim_start();
    let lead: String = text.chars().take(text.chars().count() - trimmed.chars().count()).collect();
    let (body_empty, next) = if is_rule(trimmed) {
        return None;
    } else if let Some(body) = bullet_of(trimmed) {
        let m: String = trimmed.chars().take(1).collect();
        (body.is_empty(), format!("{lead}{m} "))
    } else if let Some((number, body)) = numbered_of(trimmed) {
        let sep = trimmed.chars().nth(number.chars().count()).unwrap_or('.');
        let n: u64 = number.parse().unwrap_or(0);
        (body.is_empty(), format!("{lead}{}{sep} ", n.saturating_add(1)))
    } else {
        return None;
    };
    if body_empty {
        // Leave the list: the empty item becomes an empty line.
        return Some(edited(&chars, start, end, start));
    }
    let mut out: String = chars[..caret].iter().collect();
    out.push('\n');
    out.push_str(&next);
    let at = out.chars().count();
    out.extend(chars[caret..].iter());
    Some(Edit { text: out, from: at, to: at })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text with every construct the formatted view reads, and some it does not.
    const SAMPLE: &str = "# Design principles\n\nClear **hierarchy**, *italic* and `code`, a [link](https://example.org/a_b) and snake_case.\n\n## For the draft\n\n- Clean hierarchy\n  - nested *item*\n1. First\n2) Second\n> a quote with **bold**\n---\n```rust\nlet a = **not bold**;\n```\n| a | b |\n<div>raw *html*</div>\n\\*escaped\\* and **unclosed\n\nÄö 日本語 **ü**";

    fn joined(src: &str, reveal: Option<usize>) -> String {
        runs(src, reveal).iter().map(|r| &src[r.bytes.clone()]).collect()
    }

    #[test]
    fn the_runs_cover_the_source_once_in_order_so_nothing_is_lost_switching_modes() {
        for src in [SAMPLE, "", "\n", "**", "****", "[a](", "[](x)", "a\r\nb", "# ", "- ", "```", "\\", "*a*b_c_d*", "[**a**](u) *[b](v)*"] {
            for reveal in [None, Some(0), Some(src.chars().count() / 2), Some(src.chars().count())] {
                assert_eq!(joined(src, reveal), src, "{src:?} with the cursor at {reveal:?}");
                let all = runs(src, reveal);
                let mut next = 0;
                for r in &all {
                    assert_eq!(r.chars.start, next, "no gap or overlap in {src:?}");
                    assert_eq!(src[r.bytes.clone()].chars().count(), r.chars.len(), "bytes and characters agree in {src:?}");
                    next = r.chars.end;
                }
                assert_eq!(next, src.chars().count());
            }
        }
    }

    #[test]
    fn marks_are_hidden_and_what_they_style_is_not() {
        let src = "a **bold** and `c`";
        let all = runs(src, None);
        let shown: String = all.iter().filter(|r| r.mark == Mark::Text).map(|r| &src[r.bytes.clone()]).collect();
        assert_eq!(shown, "a bold and c");
        let bold = all.iter().find(|r| &src[r.bytes.clone()] == "bold").expect("a run for the word");
        assert!(bold.style.bold && !bold.style.code);
        let code = all.iter().find(|r| &src[r.bytes.clone()] == "c" && r.style.code);
        assert!(code.is_some(), "inline code is styled");
    }

    #[test]
    fn what_is_not_understood_stays_visible_as_written() {
        let src = "| a | b |\n<div>raw *html*</div>\n**unclosed";
        let all = runs(src, None);
        // The table row and the unclosed mark have no hidden characters, so they show as typed.
        assert!(all.iter().filter(|r| r.mark == Mark::Hidden).all(|r| &src[r.bytes.clone()] == "*"), "only the html's emphasis is read");
        assert!(all.iter().any(|r| r.mark == Mark::Text && src[r.bytes.clone()].contains("**unclosed")));
    }

    #[test]
    fn a_fenced_block_is_code_and_nothing_inside_it_is_read() {
        let src = "```\nlet a = **x**;\n```";
        let all = runs(src, None);
        assert!(all.iter().all(|r| r.mark != Mark::Hidden), "no mark hides inside code");
        assert!(all.iter().any(|r| r.style.block_code));
    }

    #[test]
    fn a_link_shows_its_markup_while_the_cursor_is_in_it_and_hides_it_otherwise() {
        let src = "see [docs](https://example.org) now";
        let hidden_chars = |reveal| runs(src, reveal).iter().filter(|r| r.mark == Mark::Hidden).map(|r| r.chars.len()).sum::<usize>();
        assert!(hidden_chars(None) > 0);
        assert_eq!(hidden_chars(Some(7)), 0, "the cursor is in the link: its address can be edited");
        assert!(hidden_chars(Some(1)) > 0, "elsewhere it is hidden again");
        assert_eq!(link_at(src, 7).as_deref(), Some("https://example.org"));
        assert_eq!(link_at(src, 1), None);
    }

    #[test]
    fn the_toolbar_knows_what_the_cursor_or_selection_has() {
        let src = "plain **bold *both*** end";
        assert!(!active(src, 2, 2).bold, "inside plain text");
        assert!(active(src, 10, 10).bold, "inside the bold word");
        let a = active(src, 17, 17);
        assert!(a.bold && a.italic, "in the nested word: {a:?}");
        assert!(!active(src, 0, 12).bold, "a selection counts only when all of it has the format");
        assert!(active(src, 8, 12).bold, "all of it does");
        assert_eq!(active("## Title", 3, 3).heading, 2);
        assert!(active("- item", 4, 4).bullets && active("3. item", 4, 4).numbers);
        assert!(!active("---", 1, 1).bullets, "a rule is not a bullet");
    }

    #[test]
    fn the_cursor_hops_over_a_hidden_mark_in_the_direction_it_moves() {
        let src = "a **b** c";
        let h = hidden(&runs(src, None));
        // `**` at 2..4: moving right from 2 steps into it and leaves it at 4; moving left from 4 leaves it at 2.
        assert_eq!(snap_caret(&h, 2, 3), 4);
        assert_eq!(snap_caret(&h, 4, 3), 2);
        assert_eq!(snap_caret(&h, 4, 4), 4, "resting beside a mark is fine");
        let title = hidden(&runs("# T\nx", None));
        assert_eq!(snap_caret(&title, 3, 0), 2, "Home lands after the mark, not before it");
        assert_eq!(snap_caret(&title, 2, 1), 2, "one step left from the text goes to the end of the line before; none before: stays");
        let two = hidden(&runs("x\n# T", None));
        assert_eq!(snap_caret(&two, 4, 3), 1, "one step left from a heading's text reaches the line above");
    }

    #[test]
    fn backspace_next_to_a_mark_removes_the_mark_or_the_visible_character_never_half_a_mark() {
        let src = "# Title";
        let h = hidden(&runs(src, None));
        let e = backspace(src, &h, 2).expect("at the start of the heading's text");
        assert_eq!((e.text.as_str(), e.from), ("Title", 0), "the heading becomes a paragraph");
        let src = "a **b** c";
        let h = hidden(&runs(src, None));
        let e = backspace(src, &h, 7).expect("right after the closing mark");
        assert_eq!((e.text.as_str(), e.from), ("a **** c", 4), "the visible letter goes, the marks stay whole");
        assert_eq!(backspace(src, &h, 3), None, "not next to a heading mark or the end of a hidden mark");
    }

    #[test]
    fn delete_before_a_mark_removes_the_character_after_it() {
        let src = "a **b** c";
        let h = hidden(&runs(src, None));
        let e = delete_forward(src, &h, 5).expect("before the closing mark: the character after it goes");
        assert_eq!(e.text, "a **b**c");
        assert_eq!(delete_forward(src, &h, 1), None, "not next to a mark");
    }

    #[test]
    fn enter_at_the_end_of_a_list_item_continues_the_list_and_ends_it_on_an_empty_item() {
        let e = continue_list("- one", 5).unwrap();
        assert_eq!((e.text.as_str(), e.from), ("- one\n- ", 8));
        let e = continue_list("1. one\n2. two", 13).unwrap();
        assert_eq!(e.text, "1. one\n2. two\n3. ");
        let e = continue_list("- one\n- ", 8).unwrap();
        assert_eq!((e.text.as_str(), e.from), ("- one\n", 6), "an empty item ends the list");
        assert_eq!(continue_list("- one two", 5), None, "only at the end of the item");
        assert_eq!(continue_list("plain", 5), None);
        assert_eq!(continue_list("```\n- not a list\n", 16), None, "inside a code block");
        assert_eq!(continue_list("---", 3), None, "a rule is not an item");
    }
}
