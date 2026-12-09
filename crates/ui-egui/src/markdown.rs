//! The little Markdown the Context tab reads and writes: headings, bulleted and numbered lists,
//! quotes, fenced code blocks, rules, and inside a line bold, italic, inline code and links.
//!
//! `parse` turns a text into blocks of styled spans, `show` draws them with the theme's tokens (so
//! the preview in the editor and on a canvas card read the same), and the edit functions at the end
//! are what the formatting toolbar does to a text and a selection. The text itself stays plain
//! Markdown; nothing here changes what is stored. Unmatched markers stay literal, so no input is
//! refused.

use egui::{Align, Layout, RichText, Ui};

use crate::theme::{Tokens, regular, semibold};

/// How deep inline styles nest (bold in a link in italic…); deeper text is shown as written.
const MAX_NESTING: usize = 6;
/// Longest run of blocks a preview draws, so a huge text cannot stall a frame.
pub const MAX_BLOCKS: usize = 400;

/// A run of text with one style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// Where a link goes (the text is its label).
    pub link: Option<String>,
}

/// A block of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    /// One item of a bulleted list; `depth` is its indent in steps of two spaces.
    Bullet {
        depth: usize,
        spans: Vec<Span>,
    },
    /// One item of a numbered list, with the number as written.
    Numbered {
        depth: usize,
        number: String,
        spans: Vec<Span>,
    },
    Quote(Vec<Span>),
    Code {
        language: String,
        text: String,
    },
    Rule,
}

/// The blocks of `src`.
pub fn parse(src: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<(String, Vec<&str>)> = None;
    let flush = |paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(inline(&paragraph.join(" "))));
            paragraph.clear();
        }
    };
    let src = src.replace("\r\n", "\n");
    for line in src.lines() {
        if let Some((language, lines)) = &mut code {
            if line.trim_start().starts_with("```") {
                blocks.push(Block::Code { language: std::mem::take(language), text: lines.join("\n") });
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            flush(&mut paragraph, &mut blocks);
            code = Some((rest.trim().to_string(), Vec::new()));
        } else if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
        } else if let Some((level, text)) = heading_of(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading { level, spans: inline(text) });
        } else if is_rule(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
        } else if let Some(text) = trimmed.strip_prefix("> ").or_else(|| trimmed.strip_prefix('>')) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Quote(inline(text.trim_start())));
        } else if let Some(text) = bullet_of(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Bullet { depth: indent_of(line), spans: inline(text) });
        } else if let Some((number, text)) = numbered_of(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Numbered { depth: indent_of(line), number: number.to_string(), spans: inline(text) });
        } else {
            paragraph.push(trimmed);
        }
    }
    flush(&mut paragraph, &mut blocks);
    // A fence that never closes is still a code block (the text is being typed).
    if let Some((language, lines)) = code {
        blocks.push(Block::Code { language, text: lines.join("\n") });
    }
    blocks
}

/// `# Title` as (1, "Title"): one to three marks, then a space.
pub(crate) fn heading_of(line: &str) -> Option<(u8, &str)> {
    let marks = line.chars().take_while(|c| *c == '#').count();
    let rest = line.get(marks..)?;
    (1..=3).contains(&marks).then_some(())?;
    let text = rest.strip_prefix(' ')?;
    Some((marks as u8, text.trim()))
}

pub(crate) fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3 && ["-", "*", "_"].iter().any(|m| line.chars().all(|c| c.to_string() == *m))
}

pub(crate) fn bullet_of(line: &str) -> Option<&str> {
    line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).or_else(|| line.strip_prefix("+ ")).map(str::trim)
}

pub(crate) fn numbered_of(line: &str) -> Option<(&str, &str)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let (number, rest) = line.split_at(digits);
    let text = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
    Some((number, text.trim()))
}

/// Indent steps: two leading spaces (or a tab) make one.
fn indent_of(line: &str) -> usize {
    let spaces: usize = line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 2 } else { 1 }).sum();
    (spaces / 2).min(6)
}

/// The spans of one line of text.
pub fn inline(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    spans(&chars, &Span::default(), 0, &mut out);
    // Neighbours in one style read as one run.
    let mut merged: Vec<Span> = Vec::new();
    for s in out {
        match merged.last_mut() {
            Some(last) if last.bold == s.bold && last.italic == s.italic && last.code == s.code && last.link == s.link => last.text.push_str(&s.text),
            _ => merged.push(s),
        }
    }
    merged
}

fn push(out: &mut Vec<Span>, style: &Span, text: String) {
    if !text.is_empty() {
        out.push(Span { text, ..style.clone() });
    }
}

/// How far a closing marker may sit from its opening one (characters). A text full of markers
/// that never close would otherwise cost a scan to its end for each of them.
const MAX_SPAN: usize = 2000;

/// The index of `needle` in `chars` from `from`, within [`MAX_SPAN`] characters, if it is there.
fn find(chars: &[char], from: usize, needle: &[char]) -> Option<usize> {
    if needle.is_empty() || chars.len() < needle.len() {
        return None;
    }
    let last = (chars.len() - needle.len()).min(from.saturating_add(MAX_SPAN));
    (from..=last).find(|&i| chars[i..i + needle.len()] == *needle)
}

fn spans(chars: &[char], style: &Span, depth: usize, out: &mut Vec<Span>) {
    let mut plain = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if depth >= MAX_NESTING {
            plain.push(c);
            i += 1;
            continue;
        }
        // A backslash makes the next character literal.
        if c == '\\' && next.is_some_and(|n| "\\`*_[]()#>-+".contains(n)) {
            plain.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '`'
            && let Some(end) = find(chars, i + 1, &['`'])
            && end > i + 1
        {
            push(out, style, std::mem::take(&mut plain));
            push(out, &Span { code: true, ..style.clone() }, chars[i + 1..end].iter().collect());
            i = end + 1;
            continue;
        }
        if (c == '*' || c == '_') && next == Some(c) {
            let marker = [c, c];
            if let Some(mut end) = find(chars, i + 2, &marker)
                && end > i + 2
            {
                // `**bold *and italic***`: the closing run's last two characters close the bold.
                while chars.get(end + 2) == Some(&c) {
                    end += 1;
                }
                push(out, style, std::mem::take(&mut plain));
                spans(&chars[i + 2..end], &Span { bold: true, ..style.clone() }, depth + 1, out);
                i = end + 2;
                continue;
            }
        }
        if c == '*' || c == '_' {
            // An underscore inside a word (snake_case) is not emphasis.
            let inside_word = c == '_' && i > 0 && chars[i - 1].is_alphanumeric();
            if !inside_word
                && next.is_some_and(|n| !n.is_whitespace())
                && let Some(end) = find(chars, i + 1, &[c])
                && end > i + 1
                && !chars[end - 1].is_whitespace()
                && !(c == '_' && chars.get(end + 1).is_some_and(|n| n.is_alphanumeric()))
            {
                push(out, style, std::mem::take(&mut plain));
                spans(&chars[i + 1..end], &Span { italic: true, ..style.clone() }, depth + 1, out);
                i = end + 1;
                continue;
            }
        }
        if c == '['
            && let Some(mid) = find(chars, i + 1, &[']', '('])
            && let Some(end) = find(chars, mid + 2, &[')'])
        {
            let url: String = chars[mid + 2..end].iter().collect();
            push(out, style, std::mem::take(&mut plain));
            spans(&chars[i + 1..mid], &Span { link: Some(url.trim().to_string()), ..style.clone() }, depth + 1, out);
            i = end + 1;
            continue;
        }
        plain.push(c);
        i += 1;
    }
    push(out, style, plain);
}

/// Whether a link may be opened: only web and mail addresses are. Anything else (a `file:` path,
/// a script) is drawn as a link's text and does nothing.
pub fn openable(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:")
}

/// The text without its markers: what a card's one-line summary or a screen reader reads.
pub fn plain(src: &str) -> String {
    parse(src)
        .iter()
        .filter_map(|b| match b {
            Block::Heading { spans, .. }
            | Block::Paragraph(spans)
            | Block::Bullet { spans, .. }
            | Block::Numbered { spans, .. }
            | Block::Quote(spans) => Some(spans.iter().map(|s| s.text.as_str()).collect::<String>()),
            Block::Code { text, .. } => Some(text.clone()),
            Block::Rule => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------------------------
// Drawing.

fn rich(t: &Tokens, s: &Span, size: f32, heading: bool) -> RichText {
    let mut r = RichText::new(&s.text).color(t.text);
    r = if s.code {
        r.font(egui::FontId::monospace(size - 0.5)).background_color(t.field)
    } else if s.bold || heading {
        r.font(semibold(size))
    } else {
        r.font(regular(size))
    };
    if s.italic {
        r = r.italics();
    }
    if s.link.is_some() {
        r = r.color(t.accent_text).underline();
    }
    r
}

/// What the spans say, without their styles.
fn text_of(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The spans of one block, wrapping inside the width. A `heading` level names the block a heading
/// for a screen reader.
fn show_spans(ui: &mut Ui, t: &Tokens, spans: &[Span], size: f32, heading: Option<u8>) {
    let shown = ui.scope(|ui| {
        // A row is as tall as its text, so a list marker beside it sits on the same line. The row's
        // height starts from the enclosing `Ui`'s spacing, so it is set here, before the row opens.
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for s in spans {
                match s.link.as_deref() {
                    Some(url) if openable(url) => {
                        ui.add(egui::Hyperlink::from_label_and_url(rich(t, s, size, heading.is_some()), url));
                    }
                    _ => {
                        ui.add(egui::Label::new(rich(t, s, size, heading.is_some())).selectable(true));
                    }
                }
            }
        })
    });
    if let Some(level) = heading {
        crate::a11y::heading(&shown.inner.response, &text_of(spans), level);
    }
}

/// The blocks of `src`, parsed again only when the text changes (a preview draws every frame).
fn parsed(ui: &Ui, src: &str) -> std::sync::Arc<Vec<Block>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut h);
    let key = h.finish();
    let id = ui.scope_id().with("markdown-cache");
    if let Some((k, blocks)) = ui.data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<Block>>)>(id))
        && k == key
    {
        return blocks;
    }
    let blocks = std::sync::Arc::new(parse(src));
    ui.data_mut(|d| d.insert_temp(id, (key, blocks.clone())));
    blocks
}

/// Draw `src` as formatted text: at most `max_blocks` blocks (a card shows the start of a long
/// text). Returns whether blocks were left out.
pub fn show(ui: &mut Ui, src: &str, max_blocks: usize) -> bool {
    let t = Tokens::get(ui.ctx());
    let blocks = parsed(ui, src);
    let cut = blocks.len() > max_blocks.min(MAX_BLOCKS);
    for b in blocks.iter().take(max_blocks.min(MAX_BLOCKS)) {
        match b {
            Block::Heading { level, spans } => {
                ui.add_space(4.0);
                show_spans(ui, &t, spans, [17.0, 15.0, 13.5][usize::from(level.saturating_sub(1)).min(2)], Some(*level));
            }
            Block::Paragraph(spans) => show_spans(ui, &t, spans, 12.0, None),
            Block::Bullet { depth, spans } => marked(ui, &t, "•", *depth, spans),
            Block::Numbered { depth, number, spans } => marked(ui, &t, &format!("{number}."), *depth, spans),
            Block::Quote(spans) => {
                let bar = ui.horizontal_top(|ui| {
                    ui.add_space(10.0);
                    ui.vertical(|ui| show_spans(ui, &t, spans, 12.0, None));
                });
                let r = bar.response.rect;
                ui.painter().line_segment(
                    [r.left_top() + egui::vec2(3.0, 1.0), r.left_bottom() + egui::vec2(3.0, -1.0)],
                    egui::Stroke::new(2.0, t.border_strong),
                );
            }
            Block::Code { language, text } => draw_code(ui, &t, language, text),
            Block::Rule => {
                ui.add_space(4.0);
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
                ui.painter().line_segment([r.left_center(), r.right_center()], egui::Stroke::new(1.0, t.border));
                ui.add_space(4.0);
            }
        }
        // A list item sits close to the next one.
        if !matches!(b, Block::Bullet { .. } | Block::Numbered { .. }) {
            ui.add_space(3.0);
        }
    }
    cut
}

/// A list item: the marker is drawn, not a label of its own, so a screen reader hears the item
/// (with its nesting) and not "bullet" before every one.
fn marked(ui: &mut Ui, t: &Tokens, mark: &str, depth: usize, spans: &[Span]) {
    let row = ui.horizontal_top(|ui| {
        ui.add_space(4.0 + depth as f32 * 14.0);
        let galley = ui.painter().layout_no_wrap(mark.into(), regular(12.0), t.text_secondary);
        let (at, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
        ui.painter().galley(at.min, galley, t.text_secondary);
        ui.vertical(|ui| show_spans(ui, t, spans, 12.0, None));
    });
    crate::a11y::list_text(&row.response, &text_of(spans), depth);
}

fn draw_code(ui: &mut Ui, t: &Tokens, language: &str, text: &str) {
    egui::Frame::NONE
        .fill(t.field)
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !language.is_empty() {
                ui.label(RichText::new(language).font(regular(9.5)).color(t.text_secondary));
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::horizontal().id_salt(("context-code", text.len(), language)).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(text).font(egui::FontId::monospace(11.0)).color(t.text)).extend().selectable(true));
                });
            });
        });
}

// ---------------------------------------------------------------------------------------------
// The formatting toolbar's edits: a text and a selection (character indexes, `from <= to`) in, the
// new text and selection out.

/// A text and the selection in it, in characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    pub from: usize,
    pub to: usize,
}

fn chars_of(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn string_of(chars: &[char]) -> String {
    chars.iter().collect()
}

fn clamp(chars: &[char], from: usize, to: usize) -> (usize, usize) {
    let (a, b) = (from.min(to), from.max(to));
    (a.min(chars.len()), b.min(chars.len()))
}

/// Wrap the selection in `open`/`close` (bold, italic, code), or take them off when it already
/// sits inside them. With nothing selected the markers go in empty, the caret between them.
pub fn wrap(text: &str, from: usize, to: usize, open: &str, close: &str) -> Edit {
    let chars = chars_of(text);
    let (a, b) = clamp(&chars, from, to);
    let (o, c): (Vec<char>, Vec<char>) = (open.chars().collect(), close.chars().collect());
    // Already wrapped, the markers just outside the selection: take them off.
    if a >= o.len() && chars[a - o.len()..a] == o[..] && chars.get(b..b + c.len()) == Some(&c[..]) {
        let mut out = chars[..a - o.len()].to_vec();
        out.extend_from_slice(&chars[a..b]);
        out.extend_from_slice(&chars[b + c.len()..]);
        return Edit { text: string_of(&out), from: a - o.len(), to: b - o.len() };
    }
    // The selection includes the markers: take them off.
    if b - a >= o.len() + c.len() && chars[a..a + o.len()] == o[..] && chars[b - c.len()..b] == c[..] {
        let mut out = chars[..a].to_vec();
        out.extend_from_slice(&chars[a + o.len()..b - c.len()]);
        out.extend_from_slice(&chars[b..]);
        return Edit { text: string_of(&out), from: a, to: b - o.len() - c.len() };
    }
    let mut out = chars[..a].to_vec();
    out.extend_from_slice(&o);
    out.extend_from_slice(&chars[a..b]);
    out.extend_from_slice(&c);
    out.extend_from_slice(&chars[b..]);
    Edit { text: string_of(&out), from: a + o.len(), to: b + o.len() }
}

/// The start and end (exclusive, without the line break) of each line the selection touches.
fn selected_lines(chars: &[char], a: usize, b: usize) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0;
    for i in 0..=chars.len() {
        if i == chars.len() || chars[i] == '\n' {
            // A line is touched when the selection overlaps it or the caret sits in it.
            if a <= i && (b > start || (b == a && a >= start)) {
                lines.push((start, i));
            }
            start = i + 1;
        }
    }
    lines
}

/// Rewrite each selected line with `f`, keeping the selection over the same text.
fn per_line(text: &str, from: usize, to: usize, f: impl Fn(&str, usize) -> String) -> Edit {
    let chars = chars_of(text);
    let (a, b) = clamp(&chars, from, to);
    let lines = selected_lines(&chars, a, b);
    let mut out = Vec::new();
    let mut at = 0;
    let (mut na, mut nb) = (a, b);
    for (k, (s, e)) in lines.iter().enumerate() {
        out.extend_from_slice(&chars[at..*s]);
        let old: String = string_of(&chars[*s..*e]);
        let new = f(&old, k);
        let (old_n, new_n) = (old.chars().count() as isize, new.chars().count() as isize);
        // The selection's ends follow the lines they sit after.
        if a > *s {
            na = (na as isize + (new_n - old_n)).max(*s as isize) as usize;
        }
        if b > *s {
            nb = (nb as isize + (new_n - old_n)).max(*s as isize) as usize;
        }
        out.extend(new.chars());
        at = *e;
    }
    out.extend_from_slice(&chars[at..]);
    let len = out.len();
    Edit { text: string_of(&out), from: na.min(len), to: nb.min(len) }
}

/// The text of a line without a heading, list or quote mark.
fn without_mark(line: &str) -> &str {
    let t = line.trim_start();
    if let Some((_, rest)) = heading_of(t) {
        return rest;
    }
    if let Some(rest) = bullet_of(t) {
        return rest;
    }
    if let Some((_, rest)) = numbered_of(t) {
        return rest;
    }
    t
}

/// Make the selected lines headings of `level` (1 to 3), or plain again when they all are already.
pub fn heading(text: &str, from: usize, to: usize, level: u8) -> Edit {
    let level = level.clamp(1, 3);
    let chars = chars_of(text);
    let (a, b) = clamp(&chars, from, to);
    let all = selected_lines(&chars, a, b).iter().all(|(s, e)| heading_of(string_of(&chars[*s..*e]).trim_start()).is_some_and(|(l, _)| l == level));
    per_line(text, from, to, |line, _| {
        let body = without_mark(line);
        if all { body.to_string() } else { format!("{} {}", "#".repeat(usize::from(level)), body) }
    })
}

/// The level of the heading the caret is in (0: none).
pub fn heading_level(text: &str, at: usize) -> u8 {
    let chars = chars_of(text);
    let (a, _) = clamp(&chars, at, at);
    selected_lines(&chars, a, a).first().and_then(|(s, e)| heading_of(string_of(&chars[*s..*e]).trim_start()).map(|(l, _)| l)).unwrap_or(0)
}

/// Make the selected lines a bulleted or numbered list, or plain lines again when they all are one.
pub fn list(text: &str, from: usize, to: usize, numbered: bool) -> Edit {
    let chars = chars_of(text);
    let (a, b) = clamp(&chars, from, to);
    let is_list = |line: &str| {
        let t = line.trim_start();
        if numbered { numbered_of(t).is_some() } else { bullet_of(t).is_some() }
    };
    let all = selected_lines(&chars, a, b).iter().all(|(s, e)| is_list(&string_of(&chars[*s..*e])));
    per_line(text, from, to, |line, k| {
        let body = without_mark(line);
        if all {
            body.to_string()
        } else if numbered {
            format!("{}. {}", k + 1, body)
        } else {
            format!("- {body}")
        }
    })
}

/// Put the selection in a fenced code block on lines of their own (a new empty block with the
/// caret inside when nothing is selected).
pub fn code_block(text: &str, from: usize, to: usize) -> Edit {
    let chars = chars_of(text);
    let (a, b) = clamp(&chars, from, to);
    let before_break = a == 0 || chars[a - 1] == '\n';
    let after_break = b == chars.len() || chars[b] == '\n';
    let mut out = chars[..a].to_vec();
    let mut lead = 0;
    if !before_break {
        out.push('\n');
        lead += 1;
    }
    out.extend("```\n".chars());
    let inner_from = a + lead + 4;
    out.extend_from_slice(&chars[a..b]);
    let inner_to = inner_from + (b - a);
    out.extend("\n```".chars());
    if !after_break {
        out.push('\n');
    }
    out.extend_from_slice(&chars[b..]);
    Edit { text: string_of(&out), from: inner_from, to: inner_to }
}

/// Turn the selection into a link: `[selection](https://)` with the address selected to type over.
pub fn link(text: &str, from: usize, to: usize) -> Edit {
    let chars = chars_of(text);
    let (a, b) = clamp(&chars, from, to);
    let label: String = string_of(&chars[a..b]);
    // A selected web address becomes the target of a link with a label to type.
    let (label, url) = if openable(label.trim()) { (String::new(), label.trim().to_string()) } else { (label, "https://".to_string()) };
    let mut out = chars[..a].to_vec();
    let head = format!("[{label}](");
    out.extend(head.chars());
    out.extend(url.chars());
    out.push(')');
    out.extend_from_slice(&chars[b..]);
    let url_from = a + head.chars().count();
    if label.is_empty() {
        // The label is empty: the caret goes between the brackets.
        Edit { text: string_of(&out), from: a + 1, to: a + 1 }
    } else {
        Edit { text: string_of(&out), from: url_from, to: url_from + url.chars().count() }
    }
}
