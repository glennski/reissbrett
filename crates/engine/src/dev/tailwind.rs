//! React + Tailwind CSS v4 for a layer tree, ready to drop into a web project: every layer's look
//! as utility classes instead of a stylesheet, bound variables as theme utilities (`bg-accent`,
//! `rounded-card`) that `variable.export {format: "tailwind"}` declares in an `@theme` block, auto
//! layout frames and text that grow with the page (`w-full max-w-[…]`) instead of fixed pixel
//! boxes, and instances inlined with their overrides. Given a mobile frame too, the code is mobile
//! first: the mobile frame's classes, and the desktop frame's where they differ behind `lg:`.

use std::collections::{BTreeSet, HashMap};

use reissbrett_doc::{Document, NodeId, NodeKind, Variable, VariableId, VariableType};

use crate::codegen::{CodeLang, Ctx, Markup, Union, css_var_name, css_var_of, num};
use crate::component_codegen::component_type_name;
use crate::token_roles::{NumberRole, Roles};

/// The breakpoint desktop classes sit behind in responsive code.
// ponytail: one breakpoint (lg = 1024px); a tablet frame would need a second pass and `md:`.
const BREAKPOINT: &str = "lg";

/// The roles and Tailwind theme names of a file's variables, computed once per export so code
/// and the `@theme` block always agree.
#[derive(Default)]
pub struct Theme {
    roles: Roles,
    names: HashMap<VariableId, String>,
}

impl Theme {
    pub fn new(doc: &Document) -> Self {
        let vars = &doc.variables.variables;
        let roles = Roles::new(doc);
        let mut t = Theme { roles, names: HashMap::new() };
        // Short names ("accent") where they are unique, the full path ("palette-accent") where two
        // variables would share one, and a numeric suffix as a last resort.
        let short: Vec<String> = vars.iter().map(|v| t.candidate(v, false)).collect();
        // Linear in the number of variables: counts for clashes, a set of names taken and the next
        // suffix per base, so a file with very many variables can't make this quadratic.
        let mut count: HashMap<&str, usize> = HashMap::new();
        for n in &short {
            *count.entry(n.as_str()).or_default() += 1;
        }
        let mut taken: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut next: HashMap<String, usize> = HashMap::new();
        for i in crate::codegen::naming_order(vars) {
            let (v, s) = (&vars[i], &short[i]);
            let base = if count.get(s.as_str()).copied().unwrap_or(0) > 1 { t.candidate(v, true) } else { s.clone() };
            let mut name = base.clone();
            if taken.contains(&name) {
                let k = next.entry(base.clone()).or_insert(1);
                loop {
                    *k += 1;
                    name = format!("{base}-{k}");
                    if !taken.contains(&name) {
                        break;
                    }
                }
            }
            taken.insert(name.clone());
            t.names.insert(v.id.clone(), name);
        }
        t
    }

    /// What a number variable measures; a number nothing tells about is a length.
    pub fn role(&self, v: &Variable) -> NumberRole {
        self.roles.role(v)
    }

    /// The theme variable for `v`, unique in the file (see [`Theme::new`]).
    pub fn name(&self, v: &Variable) -> String {
        self.names.get(&v.id).cloned().unwrap_or_else(|| self.candidate(v, false))
    }

    /// `--color-*` for colours, `--radius-*`, `--text-*`, `--spacing-*` for numbers by role,
    /// `--font-*` for font families, others their CSS name; from the last path segment, or the
    /// whole path (`full`). A name already in the namespace isn't prefixed twice.
    fn candidate(&self, v: &Variable, full: bool) -> String {
        let ns = match v.kind {
            VariableType::Color => Some("color"),
            VariableType::Number => match self.role(v) {
                NumberRole::Radius => Some("radius"),
                NumberRole::FontSize => Some("text"),
                NumberRole::Spacing => Some("spacing"),
                NumberRole::Length | NumberRole::Unitless => None,
            },
            VariableType::String if v.scopes.as_ref().is_some_and(|s| s.iter().any(|s| s == "FONT_FAMILY")) => Some("font"),
            _ => None,
        };
        let Some(ns) = ns else {
            return if full { css_var_name(&v.name) } else { css_var_of(v) };
        };
        let source = if full { v.name.as_str() } else { v.name.rsplit('/').next().unwrap_or(&v.name) };
        let slug = css_var_name(source);
        let slug = slug.trim_start_matches('-');
        let slug = [format!("{ns}s-"), format!("{ns}-")].iter().find_map(|p| slug.strip_prefix(p.as_str())).unwrap_or(slug);
        // A variable named after its namespace ("radius", "colors") is the namespace's base value.
        let slug = if slug == ns || slug == format!("{ns}s") { "base" } else { slug };
        format!("--{ns}-{slug}")
    }
}

// ------------------------------------------------------------------ declarations → classes

/// An arbitrary value: spaces become underscores (Tailwind's escape), underscores are escaped.
fn arb(v: &str) -> String {
    format!("[{}]", v.trim().replace('_', "\\_").replace(' ', "_"))
}

/// Whether `v` has a comma outside any parentheses (a multi-layer `background`).
fn layered(v: &str) -> bool {
    let mut depth = 0usize;
    v.chars().any(|c| match c {
        '(' => {
            depth += 1;
            false
        }
        ')' => {
            depth = depth.saturating_sub(1);
            false
        }
        ',' => depth == 0,
        _ => false,
    })
}

/// The custom property a `var(--name, fallback)` value reads, when that one call is the whole
/// value (not `var(--a, 4px) 8px`, four corners of which only the first is a variable).
fn var_name(v: &str) -> Option<&str> {
    let inner = v.trim().strip_prefix("var(")?;
    let mut depth = 1usize;
    let close = inner.char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })?;
    if close + 1 != inner.len() {
        return None;
    }
    Some(inner.split([',', ')']).next()?.trim())
}

/// `util` with `value`: a theme utility when the value reads a variable of the namespace
/// (`bg-accent`), else the variable in parentheses (`bg-(--x)`, with a type hint for `text-`
/// sizes), else an arbitrary value.
fn util(util: &str, ns: &str, value: &str, hint: &str) -> String {
    match var_name(value) {
        Some(name) => match name.strip_prefix(&format!("--{ns}-")) {
            Some(key) if !ns.is_empty() => format!("{util}-{key}"),
            _ => format!("{util}-({hint}{name})"),
        },
        None => format!("{util}-{}", arb(value)),
    }
}

/// A length on the spacing scale (4px steps) when it fits one, else arbitrary.
fn spacing(prefix: &str, value: &str) -> String {
    if var_name(value).is_some() {
        return util(prefix, "spacing", value, "");
    }
    match value.strip_suffix("px").and_then(|n| n.parse::<f64>().ok()) {
        Some(0.0) => format!("{prefix}-0"),
        Some(px) if px > 0.0 && px <= 384.0 && (px / 4.0).fract() == 0.0 => format!("{prefix}-{}", num(px / 4.0)),
        Some(px) if px < 0.0 && (px / 4.0).fract() == 0.0 => format!("-{prefix}-{}", num(-px / 4.0)),
        _ => format!("{prefix}-{}", arb(value)),
    }
}

/// The values of a `padding` shorthand (top right bottom left), as utilities.
fn padding(value: &str) -> Vec<(String, String)> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut cur = String::new();
    for c in value.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ' ' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    let [t, r, b, l] = match parts.as_slice() {
        [a] => [a, a, a, a],
        [t, r, b, l] => [t, r, b, l],
        _ => return vec![("padding".into(), format!("p-{}", arb(value)))],
    };
    let zero = |v: &str| v == "0px" || v == "0";
    let mut out = Vec::new();
    if t == r && r == b && b == l {
        if !zero(t) {
            out.push(("padding".into(), spacing("p", t)));
        }
    } else if t == b && l == r {
        for (k, p, v) in [("padding-y", "py", t), ("padding-x", "px", l)] {
            if !zero(v) {
                out.push((k.into(), spacing(p, v)));
            }
        }
    } else {
        for (k, p, v) in [("padding-top", "pt", t), ("padding-right", "pr", r), ("padding-bottom", "pb", b), ("padding-left", "pl", l)] {
            if !zero(v) {
                out.push((k.into(), spacing(p, v)));
            }
        }
    }
    out
}

fn font_weight(v: &str) -> String {
    let named = match v.trim() {
        "100" => "thin",
        "200" => "extralight",
        "300" => "light",
        "400" => "normal",
        "500" => "medium",
        "600" => "semibold",
        "700" => "bold",
        "800" => "extrabold",
        "900" => "black",
        _ => return format!("font-{}", arb(v)),
    };
    format!("font-{named}")
}

/// A border shorthand (`1px solid c`) on `side` ("" or "t", "r", "b", "l") as width + colour.
fn border(side: &str, value: &str) -> Vec<(String, String)> {
    // `<width> solid <colour>`, where the width may be `var(--w, 2px)`: split at the style.
    let (width, color) = value.split_once(" solid ").unwrap_or((value, ""));
    let (width, color) = (width.trim(), color.trim());
    let b = if side.is_empty() { "border".to_string() } else { format!("border-{side}") };
    let key = format!("border{}", if side.is_empty() { String::new() } else { format!("-{side}") });
    let w = match width {
        "1px" => b.clone(),
        "0px" => format!("{b}-0"),
        w => match var_name(w) {
            // `border-(--w)` would read as a colour; the hint makes it a width.
            Some(name) => format!("{b}-(length:{name})"),
            None => format!("{b}-{}", arb(w)),
        },
    };
    let mut out = vec![(format!("{key}-width"), w)];
    if !color.is_empty() {
        out.push(("border-color".into(), util("border", "color", color, "")));
    }
    out
}

/// One CSS declaration as utilities, keyed by the property they set (so responsive code can tell
/// which mobile class a desktop class replaces).
fn decl(key: &str, value: &str) -> Vec<(String, String)> {
    let one = |c: String| vec![(key.to_string(), c)];
    let kw = |c: &str| vec![(key.to_string(), c.to_string())];
    match (key, value) {
        ("display", "flex") => kw("flex"),
        ("display", "block") => kw("block"),
        ("display", "grid") => kw("grid"),
        ("display", "none") => kw("hidden"),
        ("grid-template-columns", v) => one(format!("grid-cols-{}", arb(v))),
        ("grid-template-rows", v) => one(format!("grid-rows-{}", arb(v))),
        ("row-gap", v) => one(spacing("gap-y", v)),
        ("column-gap", v) => one(spacing("gap-x", v)),
        ("justify-items", v) => one(format!("justify-items-{v}")),
        ("justify-self", "stretch") => kw("justify-self-stretch"),
        ("flex-direction", "column") => kw("flex-col"),
        ("flex-direction", _) => kw("flex-row"),
        ("flex-wrap", "wrap") => kw("flex-wrap"),
        // Defaults flexbox already has.
        ("justify-content", "flex-start") | ("gap", "0px") => Vec::new(),
        ("justify-content", v) => one(format!("justify-{}", v.trim_start_matches("flex-").trim_start_matches("space-"))),
        ("align-items", v) => one(format!("items-{}", v.trim_start_matches("flex-"))),
        ("align-content", v) => one(format!("content-{}", v.trim_start_matches("flex-").trim_start_matches("space-"))),
        ("align-self", "stretch") => kw("self-stretch"),
        ("flex", "1 1 0") => kw("flex-1"),
        ("position", v) => one(v.to_string()),
        ("left" | "top" | "right" | "bottom", v) => one(spacing(key, v)),
        ("width", "100%") => kw("w-full"),
        ("width", v) => one(spacing("w", v)),
        ("height", v) => one(spacing("h", v)),
        ("max-width", "none") => kw("max-w-none"),
        ("max-width", v) => one(format!("max-w-{}", arb(v))),
        ("min-height", v) => one(format!("min-h-{}", arb(v))),
        ("overflow", "visible") => kw("overflow-visible"),
        ("margin-inline", "auto") => kw("mx-auto"),
        ("gap", v) => one(spacing("gap", v)),
        ("padding", v) => padding(v),
        ("border-radius", "50%") => kw("rounded-full"),
        ("border-radius", v) if v.strip_suffix("px").and_then(|n| n.parse::<f64>().ok()).is_some_and(|r| r >= 999.0) => kw("rounded-full"),
        ("border-radius", v) if v.contains(' ') && var_name(v).is_none() => one(format!("rounded-{}", arb(v))),
        ("border-radius", v) => one(util("rounded", "radius", v, "")),
        ("opacity", v) => match v.parse::<f64>() {
            Ok(o) if ((o * 100.0).round() - o * 100.0).abs() < 1e-9 => one(format!("opacity-{}", num(o * 100.0))),
            _ => one(util("opacity", "", v, "")),
        },
        // Several fills are one layered `background`: commas between the layers, outside any call.
        ("background", v) if layered(v) => one(format!("[background:{}]", arb(v).trim_matches(['[', ']']))),
        ("background", v) if v.contains("gradient(") => one(format!("bg-{}", arb(v))),
        // An image shorthand (`url(…) center / cover`) is a whole `background`, not a bg colour.
        ("background", v) if v.starts_with("url(") => one(format!("[background:{}]", arb(v).trim_matches(['[', ']']))),
        ("background", v) => one(util("bg", "color", v, "color:")),
        ("-webkit-background-clip", "text") => Vec::new(),
        ("background-clip", "text") => kw("bg-clip-text"),
        ("color", "transparent") => kw("text-transparent"),
        ("color", v) => one(util("text", "color", v, "color:")),
        ("border", v) => border("", v),
        ("border-top", v) => border("t", v),
        ("border-right", v) => border("r", v),
        ("border-bottom", v) => border("b", v),
        ("border-left", v) => border("l", v),
        ("box-shadow", v) => one(format!("shadow-{}", arb(v))),
        ("filter", v) => one(match v.strip_prefix("blur(").and_then(|r| r.strip_suffix(')')) {
            Some(r) => format!("blur-{}", arb(r)),
            None => format!("[filter:{}]", arb(v).trim_matches(['[', ']'])),
        }),
        ("backdrop-filter", v) => one(match v.strip_prefix("blur(").and_then(|r| r.strip_suffix(')')) {
            Some(r) => format!("backdrop-blur-{}", arb(r)),
            None => format!("[backdrop-filter:{}]", arb(v).trim_matches(['[', ']'])),
        }),
        ("mix-blend-mode", v) => one(format!("mix-blend-{v}")),
        ("transform", v) => match v.strip_prefix("rotate(").and_then(|r| r.strip_suffix(')')) {
            Some(r) => one(format!("rotate-{}", arb(r))),
            None => one(format!("[transform:{}]", arb(v).trim_matches(['[', ']']))),
        },
        ("transform-origin", "top left" | "0 0") => kw("origin-top-left"),
        // `font-(--x)` would read as a weight; the hint makes an un-namespaced variable a family.
        ("font-family", v) if var_name(v).is_some() => one(util("font", "font", v, "family-name:")),
        ("font-family", v) => {
            // Quotes, backslashes and brackets would end the JSX attribute or the arbitrary value.
            let family: String = v.chars().filter(|c| !matches!(c, '"' | '\\' | '[' | ']' | '\'')).collect();
            one(format!("font-{}", arb(&format!("'{family}'"))))
        }
        ("font-size", v) => one(util("text", "text", v, "length:")),
        ("font-weight", v) => one(font_weight(v)),
        ("font-style", "italic") => kw("italic"),
        ("line-height", v) => match v.strip_suffix('%').and_then(|p| p.parse::<f64>().ok()) {
            Some(p) => one(format!("leading-{}", arb(&num(p / 100.0)))),
            None => one(util("leading", "", v, "")),
        },
        ("letter-spacing", v) => one(util("tracking", "", v, "")),
        ("text-align", v) => one(format!("text-{v}")),
        ("text-transform", "uppercase") => kw("uppercase"),
        ("text-transform", "lowercase") => kw("lowercase"),
        ("text-transform", "capitalize") => kw("capitalize"),
        ("text-wrap", "balance") => kw("text-balance"),
        ("text-wrap", "pretty") => kw("text-pretty"),
        ("text-decoration", "underline") => kw("underline"),
        ("text-decoration", "line-through") => kw("line-through"),
        _ => one(format!("[{key}:{}]", arb(value).trim_matches(['[', ']']))),
    }
}

/// A rule's declarations (`key: value;` lines) as (property, utility) pairs in order.
pub fn classes(decls: &str) -> Vec<(String, String)> {
    decls
        .lines()
        .filter_map(|l| {
            let (k, v) = l.trim().trim_end_matches(';').split_once(':')?;
            Some(decl(k.trim(), v.trim()))
        })
        .flatten()
        .collect()
}

/// The utility that undoes a mobile class at the breakpoint when desktop sets nothing for it.
pub(crate) fn reset(key: &str) -> Option<String> {
    // Border widths by side: `border-t-width` → `border-t-0`.
    if let Some(side) = key.strip_prefix("border").and_then(|k| k.strip_suffix("-width")) {
        return Some(format!("border{side}-0"));
    }
    Some(String::from(match key {
        "display" => "block",
        "flex-direction" => "flex-row",
        "flex-wrap" => "flex-nowrap",
        "flex" => "flex-initial",
        "align-self" => "self-auto",
        "width" => "w-auto",
        "height" => "h-auto",
        "max-width" => "max-w-none",
        "min-height" => "min-h-0",
        "text-align" => "text-left",
        "justify-content" => "justify-start",
        "gap" => "gap-0",
        "position" => "static",
        "text-transform" => "normal-case",
        "opacity" => "opacity-100",
        "border-radius" => "rounded-none",
        "box-shadow" => "shadow-none",
        "font-style" => "not-italic",
        // The whole background: a mobile image or gradient would survive a colour-only reset.
        "background" => "bg-none bg-transparent",
        "border-color" => "border-current",
        "letter-spacing" => "tracking-normal",
        "line-height" => "leading-normal",
        "text-decoration" => "no-underline",
        "align-items" => "items-stretch",
        "filter" => "filter-none",
        "backdrop-filter" => "backdrop-filter-none",
        "transform" => "rotate-0",
        "left" | "top" | "right" | "bottom" => return Some(format!("{key}-auto")),
        "mix-blend-mode" => "mix-blend-normal",
        _ => return None,
    }))
}

/// The sides (top, right, bottom, left) a padding utility's property sets.
fn padding_sides(key: &str) -> [bool; 4] {
    match key {
        "padding" => [true; 4],
        "padding-x" => [false, true, false, true],
        "padding-y" => [true, false, true, false],
        "padding-top" => [true, false, false, false],
        "padding-right" => [false, true, false, false],
        "padding-bottom" => [false, false, true, false],
        "padding-left" => [false, false, false, true],
        _ => [false; 4],
    }
}

/// Utilities zeroing `sides` (as few as cover them: `py-0`, `px-0`, else per side).
fn zero_padding(sides: [bool; 4]) -> Vec<&'static str> {
    let [t, r, b, l] = sides;
    let mut out = Vec::new();
    match (t, b) {
        (true, true) => out.push("py-0"),
        (true, false) => out.push("pt-0"),
        (false, true) => out.push("pb-0"),
        _ => {}
    }
    match (r, l) {
        (true, true) => out.push("px-0"),
        (true, false) => out.push("pr-0"),
        (false, true) => out.push("pl-0"),
        _ => {}
    }
    out
}

/// The pixels of a fixed width class (`w-75`, `w-[337px]`); none for `w-full` and the like.
fn width_px(class: &str) -> Option<f64> {
    let v = class.strip_prefix("w-")?;
    match v.strip_prefix('[') {
        Some(v) => v.strip_suffix("px]")?.parse().ok(),
        None => v.parse::<f64>().ok().map(|steps| steps * 4.0),
    }
}

/// Mobile classes plus, behind the breakpoint, the desktop ones that differ (and resets for what
/// desktop leaves unset). A layer missing on mobile is hidden there.
pub(crate) fn merge(mobile: Option<&[(String, String)]>, desktop: &[(String, String)]) -> Vec<String> {
    let hidden = [("display".to_string(), "hidden".to_string())];
    // A mobile frame's widths are the phone's, not caps: below the breakpoint boxes fill the page.
    // Except a cap that is the layer's own size (a badge, an avatar, a 300 px illustration): desktop
    // caps or sizes it the same, or it is placed absolutely. That one is kept at every width.
    let fluid: Vec<(String, String)>;
    let mobile = match mobile {
        Some(m) => {
            let placed = m.iter().any(|(_, c)| c == "absolute");
            let own = |cap: &str| {
                let size = cap.strip_prefix("max-w-[").and_then(|c| c.strip_suffix("px]")).and_then(|c| c.parse().ok());
                placed || desktop.iter().any(|(k, d)| d == cap || (k == "width" && size.is_some() && width_px(d) == size))
            };
            fluid = m.iter().filter(|(k, c)| k != "max-width" || own(c)).cloned().collect();
            fluid.as_slice()
        }
        None => &hidden,
    };
    let mut out: Vec<String> = mobile.iter().map(|(_, c)| c.clone()).collect();
    let bp = |c: &str| format!("{BREAKPOINT}:{c}");
    for (_, c) in desktop {
        if !mobile.iter().any(|(_, m)| m == c) {
            out.push(bp(c));
        }
    }
    for (k, _) in mobile.iter().filter(|(k, _)| !k.starts_with("padding")) {
        if !desktop.iter().any(|(d, _)| d == k)
            && let Some(r) = reset(k)
        {
            out.extend(r.split_whitespace().map(bp));
        }
    }
    // Padding utilities overlap (p, px/py, pt…): compare side by side, and zero on desktop the
    // sides mobile pads and desktop doesn't.
    let cover = |list: &[(String, String)]| {
        list.iter().fold([false; 4], |mut acc, (k, _)| {
            for (a, s) in acc.iter_mut().zip(padding_sides(k)) {
                *a |= s;
            }
            acc
        })
    };
    let (m, d) = (cover(mobile), cover(desktop));
    let missing = [m[0] && !d[0], m[1] && !d[1], m[2] && !d[2], m[3] && !d[3]];
    out.extend(zero_padding(missing).into_iter().map(bp));
    out.dedup();
    out
}

/// A layer a rule styles (`true`: its vector's inner picture).
type Styled = (NodeId, bool);

/// Classes by the CSS property each sets.
type Classes = Vec<(String, String)>;

/// A rule of a walk (its path, class and declarations) and the layer it styles.
type Rule<'a> = (&'a (String, String, String), Option<Styled>);

/// A Tailwind walk: the markup, its rules by path and the class each layer got.
struct Walk {
    markup: String,
    rules: Vec<(String, String, String)>,
    classes: Vec<(NodeId, String)>,
}

/// The markup walk for `id` in Tailwind mode, in `lang` (React, HTML or Vue). With `calls`,
/// instances are calls of their component; else they are written out with their overrides.
/// `union` writes another tree's layers into this one.
fn walk(doc: &Document, id: NodeId, lang: CodeLang, calls: bool, union: Option<(&Union, BTreeSet<NodeId>)>) -> Walk {
    let ctx = Ctx::new(doc, id);
    let mut m = Markup::new(&ctx, lang);
    m.inline = !calls;
    m.fluid = true;
    m.fluid_leaves = 0.5;
    m.tokens.tailwind = true;
    if let Some((union, apart)) = union {
        m.merged = union.merged.clone();
        m.apart = apart;
    }
    m.node(id, None, 2, "");
    Walk { markup: m.markup, rules: m.rules, classes: m.classes }
}

impl Walk {
    /// The layer each rule styles (`true`: a vector's inner picture), in the rules' order.
    fn layers(&self) -> Vec<Option<Styled>> {
        let by_class: HashMap<&str, NodeId> = self.classes.iter().map(|(n, c)| (c.as_str(), *n)).collect();
        let by_path: HashMap<&str, NodeId> = self.rules.iter().filter_map(|(p, c, _)| Some((p.as_str(), *by_class.get(c.as_str())?))).collect();
        self.rules
            .iter()
            .map(|(p, c, _)| {
                let own = by_class.get(c.as_str()).map(|n| (*n, false));
                own.or_else(|| by_path.get(p.strip_suffix("/$svg")?).map(|n| (*n, true)))
            })
            .collect()
    }
}

/// The Tailwind markup of `id` alone, without a component around it: elements with utility
/// classes in `class`, as HTML or a Vue template (`lang`: HTML or Vue).
pub fn markup(doc: &Document, id: NodeId, lang: CodeLang) -> String {
    let Walk { mut markup, mut rules, .. } = walk(doc, id, lang, false, None);
    // Longest class names first, so "card" never rewrites inside "card-2"'s attribute.
    rules.sort_by_key(|(_, c, _)| std::cmp::Reverse(c.len()));
    for (_, class, decls) in &rules {
        let list: Vec<String> = classes(decls).into_iter().map(|(_, c)| c).collect();
        markup = markup.replace(&format!("class=\"{class}\""), &format!("class=\"{}\"", list.join(" ")));
    }
    collapse_repeats(&markup)
}

/// React + Tailwind for `id` (with `mobile`, mobile first with desktop classes behind `lg:`).
pub fn code(doc: &Document, id: NodeId, mobile: Option<NodeId>) -> String {
    page(doc, id, mobile, false)
}

/// [`code`]; with `calls`, instances call their component (the caller adds the imports).
pub(crate) fn page(doc: &Document, id: NodeId, mobile: Option<NodeId>, calls: bool) -> String {
    let Some(n) = doc.node(id) else { return String::new() };
    // Both sizes as one tree: what only the mobile frame has (or shows differently) is written
    // where it is there, and hidden from the breakpoint.
    let mobile = mobile.filter(|m| doc.contains(*m) && *m != id);
    let mut union = Union::default();
    let side = mobile.map(|m| union.add(&Ctx::new(doc, id), id, m, calls));
    let desktop = walk(doc, id, CodeLang::React, calls, Some((&union, union.apart(side.iter()))));
    let layers = desktop.layers();
    // Each layer's mobile classes, under the layer of the tree written.
    let small: Option<HashMap<Styled, Classes>> = mobile.zip(side.as_ref()).map(|(m, side)| {
        let theirs = walk(doc, m, CodeLang::React, calls, None);
        let found: HashMap<Styled, Classes> =
            theirs.layers().into_iter().zip(&theirs.rules).filter_map(|(l, (_, _, d))| Some((l?, classes(d)))).collect();
        let pairs: HashMap<NodeId, NodeId> = side.pairs.iter().copied().collect();
        layers
            .iter()
            .flatten()
            .filter_map(|(n, svg)| {
                let theirs = pairs.get(n)?;
                // A call with nothing to place it has no rule there, but is there.
                Some(((*n, *svg), found.get(&(*theirs, *svg)).cloned().unwrap_or_default()))
            })
            .collect()
    });
    let only_small: BTreeSet<NodeId> = union.extras.iter().flat_map(|e| doc.subtree(*e)).collect();
    let present: BTreeSet<&str> = match &small {
        Some(small) => {
            layers.iter().zip(&desktop.rules).filter(|(l, _)| l.is_some_and(|l| small.contains_key(&l))).map(|(_, (p, _, _))| p.as_str()).collect()
        }
        None => BTreeSet::new(),
    };
    let mut markup = desktop.markup.clone();
    // Longest class names first, so "card" never rewrites inside "card-2"'s attribute.
    let mut rules: Vec<Rule> = desktop.rules.iter().zip(layers.iter().copied()).collect();
    rules.sort_by_key(|((_, c, _), _)| std::cmp::Reverse(c.len()));
    let paths: Vec<&str> = desktop.rules.iter().map(|(p, _, _)| p.as_str()).collect();
    for ((path, class, decls), layer) in rules {
        let own = classes(decls);
        // Layer names may contain "/": the parent is the longest other path this one extends.
        let parent = paths
            .iter()
            .filter(|p| p.len() < path.len() && path.strip_prefix(**p).is_some_and(|rest| rest.starts_with('/')))
            .max_by_key(|p| p.len())
            .map_or("", |p| *p);
        let mine = layer.and_then(|l| small.as_ref()?.get(&l));
        let list: Vec<String> = match (&small, layer) {
            (Some(_), Some((n, svg))) if only_small.contains(&n) => {
                let hide = (!svg && union.extras.contains(&n)).then(|| format!("{BREAKPOINT}:hidden"));
                mine.into_iter().flatten().map(|(_, c)| c.clone()).chain(hide).collect()
            }
            // Inside a layer hidden on mobile: desktop's classes as they are.
            (Some(_), _) if !path.is_empty() && !present.contains(parent) => own.into_iter().map(|(_, c)| c).collect(),
            (Some(_), _) => merge(mine.map(Vec::as_slice), &own),
            (None, _) => own.into_iter().map(|(_, c)| c).collect(),
        };
        markup = markup.replace(&format!("className=\"{class}\""), &format!("className=\"{}\"", list.join(" ")));
    }
    // Imports of the instances written as their connected code component, once each.
    let mut imports: Vec<String> = Vec::new();
    for i in doc.subtree(id).into_iter().take(if calls { 0 } else { 20_000 }) {
        if i != id
            && doc.node(i).is_some_and(|k| matches!(k.kind, NodeKind::Instance { .. }))
            && let Some(l) = crate::code_connect::link(doc, i, CodeLang::React)
        {
            let line = crate::code_connect::import_line(l, CodeLang::React);
            if !line.is_empty() && !imports.contains(&line) {
                imports.push(line);
            }
        }
    }
    let imports = if imports.is_empty() { String::new() } else { format!("{}\n\n", imports.join("\n")) };
    let markup = collapse_repeats(&markup);
    let name = component_type_name(&n.name);
    let mode = if small.is_some() { format!(", mobile first; desktop from {BREAKPOINT}") } else { String::new() };
    let header = comment_safe(&format!("{} as React + Tailwind CSS v4{mode}. Theme: variable.export {{format: \"tailwind\"}}.", n.name));
    format!("// {header}\n{imports}export function {name}() {{\n  return (\n{markup}  );\n}}\n")
}

/// Neighbours that are written exactly alike (a grid of slots, the rows of a list) become one
/// element in `Array.from`, so the code says "36 of these" instead of repeating them. Three or
/// more in a row; `markup` is the indented JSX of [`walk`], one tag per line.
fn collapse_repeats(markup: &str) -> String {
    let lines: Vec<&str> = markup.lines().collect();
    let mut out = collapse_siblings(&lines).join("\n");
    out.push('\n');
    out
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The sibling blocks of `lines`, which all start at the indentation of the first line.
fn blocks<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let first = lines[i];
        let t = first.trim();
        let opens = t.starts_with('<') && !t.starts_with("</") && !t.ends_with("/>") && !t.contains("</") && t.ends_with('>');
        let mut end = i;
        if opens {
            let base = indent_of(first);
            if let Some(j) = (i + 1..lines.len()).find(|j| indent_of(lines[*j]) == base && lines[*j].trim().starts_with("</")) {
                end = j;
            }
        }
        out.push(lines[i..=end].to_vec());
        i = end + 1;
    }
    out
}

fn collapse_siblings(lines: &[&str]) -> Vec<String> {
    // Each block with its own children collapsed first.
    let rendered: Vec<Vec<String>> = blocks(lines)
        .into_iter()
        .map(|b| {
            if b.len() <= 2 {
                return b.iter().map(|l| (*l).to_string()).collect();
            }
            let mut v = vec![b[0].to_string()];
            v.extend(collapse_siblings(&b[1..b.len() - 1]));
            v.push(b[b.len() - 1].to_string());
            v
        })
        .collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < rendered.len() {
        let mut j = i + 1;
        while j < rendered.len() && rendered[j] == rendered[i] {
            j += 1;
        }
        let count = j - i;
        if count >= 3 && rendered[i].first().is_some_and(|l| l.trim().starts_with('<')) {
            let pad = " ".repeat(indent_of(&rendered[i][0]));
            out.push(format!("{pad}{{Array.from({{ length: {count} }}, (_, i) => ("));
            for (k, line) in rendered[i].iter().enumerate() {
                let line = if k == 0 { keyed(line) } else { line.clone() };
                out.push(format!("  {line}"));
            }
            out.push(format!("{pad})) }}"));
        } else {
            for block in &rendered[i..j] {
                out.extend(block.iter().cloned());
            }
        }
        i = j;
    }
    out
}

/// `line`'s first tag with a `key={i}` attribute.
fn keyed(line: &str) -> String {
    let body = line.trim_start();
    let indent = line.len() - body.len();
    // The tag name ends at the first space after the `<`; a tag with no attribute has none to put it before.
    match body.find([' ', '>']) {
        Some(at) if body.starts_with('<') && !body.starts_with("</") => {
            format!("{}{} key={{i}}{}", &line[..indent], &body[..at], &body[at..])
        }
        _ => line.to_string(),
    }
}

/// `text` for one `//` comment line: every JS line terminator (control characters, U+2028,
/// U+2029) becomes a space, so layer names in it can't end the comment and inject code.
fn comment_safe(text: &str) -> String {
    text.chars().take(2_000).map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect()
}
