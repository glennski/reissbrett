//! Handover: what a coding agent needs to build a design in a project, in pieces that fit its
//! context. `dev.overview` says what the file holds (screens, components, flows, tokens, the code
//! formats on offer), `dev.screen` hands over one screen (facts, and its code in the framework and
//! styling the agent picked, or an outline), `dev.component` one component with its variants, and
//! `dev.tokens` the variables as a stylesheet. Every answer is cut to a byte budget: what does not
//! fit comes back as parts to ask for, not as a cut in the middle of the tree.
//!
//! These commands only read: they are on the read-only profile's list
//! ([`crate::handoff::READ_COMMANDS`]).

use std::collections::{BTreeMap, BTreeSet};

use reissbrett_doc::proto::Action;
use reissbrett_doc::{Document, NodeId, NodeKind, Sizing};
use serde_json::{Map, Value, json};

use crate::cmd::CommandSpec;
use crate::codegen::CodeLang;
use crate::component_codegen::component_type_name;
use crate::handoff::at_revision;
use crate::params::{get, id_of, string};
use crate::shared_components::Shared;
use crate::{Result, Session, bad, spec};

/// What an answer may weigh in bytes unless `maxBytes` says otherwise (about 15,000 tokens).
const DEFAULT_BYTES: usize = 60_000;
/// The most screens, components and flows listed in an overview.
const MAX_LISTED: usize = 300;
/// The screens a flow lists however many flows there are.
const MIN_FLOW_SCREENS: usize = 8;

// ---------------------------------------------------------------- formats

/// How sure the generator is of one framework and styling.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Maturity {
    /// Written for the web and checked against the designs it was made for.
    Checked,
    /// Works, with less behind it.
    Ready,
    /// A starting point for a native app: layout and style, not a pixel-exact translation.
    Approximate,
}

impl Maturity {
    fn id(self) -> &'static str {
        match self {
            Maturity::Checked => "checked",
            Maturity::Ready => "ready",
            Maturity::Approximate => "approximate",
        }
    }
}

/// A framework, the stylings it takes (the first is the default) and how sure each is.
struct Framework {
    id: &'static str,
    label: &'static str,
    stylings: &'static [(&'static str, Maturity)],
    /// What the file or files are, in words.
    output: &'static str,
}

const FRAMEWORKS: &[Framework] = &[
    Framework {
        id: "react",
        label: "React (TSX)",
        stylings: &[("tailwind", Maturity::Checked), ("css", Maturity::Checked), ("css-modules", Maturity::Ready), ("scss-modules", Maturity::Ready)],
        output: "a function component; with css, css-modules and scss-modules also its stylesheet as a second file",
    },
    Framework {
        id: "html",
        label: "HTML",
        stylings: &[("css", Maturity::Checked), ("tailwind", Maturity::Ready)],
        output: "one HTML file (css: with a <style> block; tailwind: utility classes, no stylesheet)",
    },
    Framework {
        id: "vue",
        label: "Vue 3 (single-file component)",
        stylings: &[("css", Maturity::Ready), ("tailwind", Maturity::Ready)],
        output: "a .vue file (css: scoped <style>)",
    },
    Framework { id: "svelte", label: "Svelte", stylings: &[("css", Maturity::Ready)], output: "a .svelte file with a scoped <style>" },
    Framework {
        id: "angular",
        label: "Angular (standalone component)",
        stylings: &[("css", Maturity::Ready)],
        output: "a component class with an inline template and styles",
    },
    Framework { id: "leptos", label: "Leptos (Rust)", stylings: &[("css", Maturity::Ready)], output: "a component with its stylesheet" },
    Framework { id: "swiftui", label: "SwiftUI", stylings: &[("native", Maturity::Approximate)], output: "a SwiftUI view" },
    Framework { id: "compose", label: "Jetpack Compose", stylings: &[("native", Maturity::Approximate)], output: "a composable" },
    Framework { id: "flutter", label: "Flutter", stylings: &[("native", Maturity::Approximate)], output: "a StatelessWidget" },
    Framework { id: "arkui", label: "ArkUI (HarmonyOS)", stylings: &[("native", Maturity::Approximate)], output: "an ArkTS struct" },
    Framework { id: "uno", label: "Uno Platform (C# Markup)", stylings: &[("native", Maturity::Approximate)], output: "a C# Markup expression tree" },
];

/// The formats of the design tokens `dev.tokens` writes.
const TOKEN_FORMATS: &[(&str, &str)] = &[
    ("css", "custom properties: the default mode on :root, other modes on [data-<collection>=\"<mode>\"]"),
    ("scss", "$variables, plus the same custom properties on :root so code can read either"),
    ("tailwind", "a Tailwind CSS v4 @theme block (the names the Tailwind code uses)"),
    ("dtcg", "design tokens in the DTCG format, aliases kept"),
    ("json", "the local variables JSON, as variable.export writes it"),
    ("dart", "a Dart file of constants for Flutter"),
];

fn formats_json() -> Value {
    let list: Vec<Value> = FRAMEWORKS
        .iter()
        .flat_map(|f| {
            f.stylings.iter().enumerate().map(move |(i, (styling, m))| {
                json!({"framework": f.id, "styling": styling, "default": i == 0, "maturity": m.id(), "label": f.label, "output": f.output})
            })
        })
        .collect();
    json!({
        "code": list,
        "tokens": TOKEN_FORMATS.iter().map(|(id, what)| json!({"format": id, "what": what})).collect::<Vec<_>>(),
        "use": "Pass `framework` and `styling` to dev_screen or dev_component, once per project: the same pair for every call. A pair that is `approximate` is a start to adapt, not a translation. Code is reference code: adapt it to the project's own components, tokens and conventions instead of copying it as it is.",
    })
}

/// The framework and styling a call asks for: the pair, or the framework's default styling.
fn pick_format(cmd: &str, p: &Value) -> Result<Option<(&'static Framework, &'static str)>> {
    let Some(framework) = string(p, "framework") else {
        if string(p, "styling").is_some() {
            return Err(bad(cmd, "`styling` needs a `framework` (see formats in dev_overview)"));
        }
        return Ok(None);
    };
    let wanted = framework.trim().to_ascii_lowercase();
    // Spellings agents use.
    let wanted = match wanted.as_str() {
        "tsx" | "jsx" | "next" | "nextjs" | "react-tailwind" => "react",
        "vue3" | "nuxt" | "sfc" => "vue",
        "dart" => "flutter",
        "kotlin" | "android" => "compose",
        "swift" | "ios" => "swiftui",
        "rust" => "leptos",
        other => other,
    }
    .to_string();
    let f = FRAMEWORKS
        .iter()
        .find(|f| f.id == wanted)
        .ok_or_else(|| bad(cmd, format!("framework: one of {}", FRAMEWORKS.iter().map(|f| f.id).collect::<Vec<_>>().join(", "))))?;
    let styling = match string(p, "styling") {
        None => f.stylings[0].0,
        Some(s) => {
            let s = s.trim().to_ascii_lowercase();
            let s = match s.as_str() {
                "tailwindcss" | "tw" => "tailwind",
                "css-module" | "cssmodules" | "module" | "modules" => "css-modules",
                "scss" | "sass" | "scss-module" | "scssmodules" => "scss-modules",
                "plain" | "plain-css" | "stylesheet" => "css",
                other => other,
            }
            .to_string();
            // `scss` alone, on a framework with no modules, is its plain stylesheet.
            f.stylings
                .iter()
                .find(|(id, _)| *id == s)
                .map(|(id, _)| *id)
                .or_else(|| (s == "scss-modules" && f.id != "react").then(|| f.stylings[0].0))
                .ok_or_else(|| bad(cmd, format!("styling for {}: one of {}", f.id, f.stylings.iter().map(|s| s.0).collect::<Vec<_>>().join(", "))))?
        }
    };
    Ok(Some((f, styling)))
}

// ---------------------------------------------------------------- code files

/// One file of generated code.
struct File {
    path: String,
    language: &'static str,
    content: String,
}

impl File {
    fn json(&self) -> Value {
        json!({"path": self.path, "language": self.language, "content": self.content})
    }
}

/// Code for `id` in a framework and styling: its files and notes the agent should read first.
struct Generated {
    files: Vec<File>,
    notes: Vec<String>,
    /// A mobile frame was folded in (mobile-first code).
    responsive: bool,
}

/// Splits React or Leptos component code from its stylesheet (`/* name.css */` at the end).
fn split_stylesheet(code: &str) -> (&str, Option<(&str, &str)>) {
    let Some(at) = code.rfind("\n\n/* ") else { return (code, None) };
    let (head, tail) = code.split_at(at + 2);
    let Some(rest) = tail.strip_prefix("/* ") else { return (code, None) };
    match rest.split_once(" */\n") {
        Some((name, css)) if name.ends_with(".css") && !name.contains('\n') => (head.trim_end(), Some((name, css))),
        _ => (code, None),
    }
}

/// A CSS class name as the property of a CSS module: `styles.card`, `styles["card-2"]`.
fn module_ref(class: &str) -> String {
    let plain = !class.is_empty() && class.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !class.starts_with(|c: char| c.is_ascii_digit());
    if plain { format!("styles.{class}") } else { format!("styles[\"{class}\"]") }
}

/// `tsx` with its `className="x"` read from the CSS module `styles`, and its stylesheet import.
fn to_css_module(tsx: &str, css_name: &str, module_name: &str) -> String {
    let mut out = String::with_capacity(tsx.len() + 64);
    let mut rest = tsx;
    while let Some(at) = rest.find("className=\"") {
        out.push_str(&rest[..at]);
        let after = &rest[at + "className=\"".len()..];
        let Some(end) = after.find('"') else {
            out.push_str(&rest[at..]);
            rest = "";
            break;
        };
        // A class name made of several (never, from this generator) stays a string.
        let classes = &after[..end];
        if classes.contains(' ') {
            out.push_str(&format!("className=\"{classes}\""));
        } else {
            out.push_str(&format!("className={{{}}}", module_ref(classes)));
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out.replacen(&format!("import \"./{css_name}\";"), &format!("import styles from \"./{module_name}\";"), 1)
}

fn type_name(doc: &Document, id: NodeId) -> String {
    doc.node(id).map_or_else(|| "Design".to_string(), |n| component_type_name(&n.name))
}

/// A bare file name from a layer name's type name, for `ext`.
fn file_name(doc: &Document, id: NodeId, ext: &str) -> String {
    format!("{}.{ext}", type_name(doc, id))
}

/// Escapes for the text of a Svelte or Angular template: braces and `@` start code there.
fn template_text(markup: &str, angular: bool) -> String {
    let mut out = markup.replace('{', "&#123;").replace('}', "&#125;");
    if angular {
        out = out.replace('@', "&#64;");
    }
    out
}

/// A string for a TypeScript template literal.
fn ts_template(s: &str) -> String {
    s.replace('\\', "\\\\").replace('`', "\\`").replace("${", "\\${")
}

/// `html()`'s answer: the markup, and what is in its `<style>` block.
fn split_html(code: &str) -> (&str, &str) {
    match code.split_once("\n<style>\n") {
        Some((markup, rest)) => (markup, rest.trim_end().strip_suffix("</style>").unwrap_or(rest).trim_end()),
        None => (code, ""),
    }
}

/// React code split into its files for `styling`; `path` is the component file.
fn react_files(path: String, code: &str, styling: &str, notes: &mut Vec<String>) -> Vec<File> {
    let (tsx, css) = split_stylesheet(code);
    match (styling, css) {
        ("css", Some((css_name, css))) => vec![
            File { path, language: "tsx", content: tsx.to_string() },
            File { path: css_name.to_string(), language: "css", content: css.to_string() },
        ],
        ("css-modules" | "scss-modules", Some((css_name, css))) => {
            let ext = if styling == "scss-modules" { "scss" } else { "css" };
            let module = css_name.trim_end_matches(".css").to_string() + &format!(".module.{ext}");
            let note = "The stylesheet reads the design tokens as custom properties: dev_tokens {format: \"scss\"} writes them as $variables and as the same custom properties on :root.";
            if ext == "scss" && !notes.iter().any(|n| n == note) {
                notes.push(note.into());
            }
            vec![
                File { path, language: "tsx", content: to_css_module(tsx, css_name, &module) },
                File { path: module, language: ext_language(ext), content: css.to_string() },
            ]
        }
        _ => vec![File { path, language: "tsx", content: code.to_string() }],
    }
}

/// An instance handed over on its own: a component that calls the shared one.
fn instance_part(shared: &Shared, id: NodeId) -> Option<String> {
    shared.doc.node(id).filter(|n| matches!(n.kind, NodeKind::Instance { .. }))?;
    let call = crate::component_codegen::usage(&shared.doc, id, CodeLang::React, 2)?;
    Some(format!("export function {}Part() {{\n  return (\n{call}  );\n}}\n", type_name(&shared.doc, id)))
}

/// The files of one shared component: none for one that is connected to code.
fn definition_files(shared: &Shared, owner: NodeId, styling: &str, notes: &mut Vec<String>) -> Vec<File> {
    let doc = &shared.doc;
    if crate::code_connect::link(doc, owner, CodeLang::React).is_some() {
        return Vec::new();
    }
    let Some(c) = crate::component_codegen::main_of(doc, owner).and_then(|m| crate::component_codegen::describe(doc, m)) else {
        return Vec::new();
    };
    let fill = shared.resized.contains(&owner);
    let path = format!("{}.tsx", c.type_name);
    let mut files = if styling == "tailwind" {
        vec![File { path, language: "tsx", content: crate::component_codegen::tailwind_definition(doc, &c, fill) }]
    } else {
        let code = crate::component_codegen::definition(doc, &c, CodeLang::React);
        react_files(path, &code, styling, notes)
    };
    if let Some(f) = files.first_mut() {
        f.content = crate::code_connect::with_imports(&shared.imports(&f.content), std::mem::take(&mut f.content));
    }
    files
}

/// The shared components of an answer: what each id is called and where it comes from.
fn references(shared: &Shared) -> Vec<Value> {
    shared
        .owners
        .iter()
        .filter_map(|o| {
            let name = shared.doc.node(*o)?.name.clone();
            Some(match crate::code_connect::link(&shared.doc, *o, CodeLang::React) {
                Some(l) => json!({"id": o, "name": name, "connected": true, "import": crate::code_connect::import_line(l, CodeLang::React)}),
                None => json!({"id": o, "name": name, "connected": false, "file": format!("{}.tsx", shared.name(*o))}),
            })
        })
        .collect()
}

/// What an agent should know about the components of an answer: which have no code connection, and
/// what their props do not say.
fn component_notes(shared: &Shared, notes: &mut Vec<String>) {
    let unmapped: Vec<String> = shared
        .owners
        .iter()
        .filter(|o| crate::code_connect::link(&shared.doc, **o, CodeLang::React).is_none())
        .map(|o| format!("{} (#{o})", shared.name(*o)))
        .collect();
    if !unmapped.is_empty() {
        notes.push(format!(
            "No code is connected to: {}. Each is one shared component, written once and called with its props: build it once in the project, or connect it to the project's own component (codeConnect.set) and read again.",
            unmapped.join(", ")
        ));
    }
    if !shared.left_out.is_empty() {
        let list: Vec<String> = shared.left_out.iter().take(20).map(|(i, what)| format!("#{i} {what}")).collect();
        let more = shared.left_out.len().saturating_sub(20);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        notes.push(format!("Instance changes the props do not say (compare with the picture): {}{more}.", list.join("; ")));
    }
}

/// The code of `id` in `framework` with `styling`. `mobile` is a mobile frame of the same screen
/// for mobile-first Tailwind code. With `shared` (React), `doc` is its document and instances call
/// their shared component.
fn generate(doc: &Document, id: NodeId, framework: &Framework, styling: &str, mobile: Option<NodeId>, shared: Option<&Shared>) -> Generated {
    let name = type_name(doc, id);
    let mut notes: Vec<String> = Vec::new();
    let mut files: Vec<File> = Vec::new();
    let mut responsive = false;
    match (framework.id, styling) {
        ("react", "tailwind") => {
            let content = match shared {
                Some(sh) => instance_part(sh, id).unwrap_or_else(|| crate::tailwind::page(doc, id, mobile, true)),
                None => crate::tailwind::code(doc, id, mobile),
            };
            files.push(File { path: file_name(doc, id, "tsx"), language: "tsx", content });
            responsive = mobile.is_some();
            notes.push("Theme: dev_tokens {format: \"tailwind\"} writes the @theme block these utility names read.".into());
        }
        ("react", _) => {
            let code = shared.and_then(|sh| instance_part(sh, id)).unwrap_or_else(|| crate::codegen::code_for(doc, id, CodeLang::React));
            files = react_files(file_name(doc, id, "tsx"), &code, styling, &mut notes);
            if mobile.is_some() {
                notes.push("Only the Tailwind code folds a mobile frame in; this code is the one size you asked for, and the responsive rules are in `facts`.".into());
            }
        }
        ("html", "tailwind") => {
            files.push(File { path: file_name(doc, id, "html"), language: "html", content: crate::tailwind::markup(doc, id, CodeLang::Html) });
            notes.push("Theme: dev_tokens {format: \"tailwind\"} writes the @theme block these utility names read.".into());
        }
        ("html", _) => {
            files.push(File { path: file_name(doc, id, "html"), language: "html", content: crate::codegen::code_for(doc, id, CodeLang::Html) });
        }
        ("vue", "tailwind") => {
            let markup = crate::tailwind::markup(doc, id, CodeLang::Vue);
            files.push(File { path: file_name(doc, id, "vue"), language: "vue", content: format!("<template>\n{markup}</template>\n") });
            notes.push("Theme: dev_tokens {format: \"tailwind\"} writes the @theme block these utility names read.".into());
        }
        ("vue", _) => {
            files.push(File { path: file_name(doc, id, "vue"), language: "vue", content: crate::codegen::code_for(doc, id, CodeLang::Vue) })
        }
        ("svelte", _) => {
            let html = crate::codegen::code_for(doc, id, CodeLang::Html);
            let (markup, css) = split_html(&html);
            let content = format!("{}\n\n<style>\n{css}\n</style>\n", template_text(markup, false).trim_end());
            files.push(File { path: file_name(doc, id, "svelte"), language: "svelte", content });
            notes.push("Static markup: layer text is written as it is, without props or state. Make what changes into props.".into());
        }
        ("angular", _) => {
            let html = crate::codegen::code_for(doc, id, CodeLang::Html);
            let (markup, css) = split_html(&html);
            let selector = format!("app-{}", crate::codegen::class_name(&name, "", &mut crate::codegen::Names::default()));
            let content = format!(
                "import {{ Component }} from '@angular/core';\n\n@Component({{\n  selector: '{selector}',\n  standalone: true,\n  template: `\n{}\n`,\n  styles: [`\n{}\n`],\n}})\nexport class {name}Component {{}}\n",
                ts_template(template_text(markup, true).trim_end()),
                ts_template(css)
            );
            files.push(File { path: format!("{}.component.ts", selector.trim_start_matches("app-")), language: "ts", content });
            notes.push("Static markup: layer text is written as it is, without inputs or state. Make what changes into @Input()s.".into());
        }
        ("leptos", _) => files.push(File {
            path: file_name(doc, id, "rs").replace(&name, &name.to_lowercase()),
            language: "rust",
            content: crate::codegen::code_for(doc, id, CodeLang::Leptos),
        }),
        (native, _) => {
            let (lang, ext, language) = match native {
                "swiftui" => (CodeLang::SwiftUi, "swift", "swift"),
                "compose" => (CodeLang::Compose, "kt", "kotlin"),
                "flutter" => (CodeLang::Flutter, "dart", "dart"),
                "arkui" => (CodeLang::ArkUi, "ets", "arkts"),
                _ => (CodeLang::Uno, "cs", "csharp"),
            };
            files.push(File { path: file_name(doc, id, ext), language, content: crate::codegen::code_for(doc, id, lang) });
            notes.push(
                "Native code is a start: layout and style are written, but it is not a pixel-exact translation. Compare it with the picture.".into(),
            );
        }
    }
    if let (Some(sh), Some(f)) = (shared, files.first_mut()) {
        f.content = crate::code_connect::with_imports(&sh.imports(&f.content), std::mem::take(&mut f.content));
    }
    Generated { files, notes, responsive }
}

fn ext_language(ext: &str) -> &'static str {
    if ext == "scss" { "scss" } else { "css" }
}

// ---------------------------------------------------------------- the file's parts

/// What a layer is to whoever builds it: a `screen` (a top-level frame), a `component`, a
/// `componentSet`, a `variant` of a set, an `instance` of one of them, or any other `layer`.
fn role_of(doc: &Document, id: NodeId) -> &'static str {
    let Some(n) = doc.node(id) else { return "layer" };
    match n.kind {
        NodeKind::ComponentSet { .. } => "componentSet",
        NodeKind::Component { .. } if crate::components::variant_set(doc, id).is_some() => "variant",
        NodeKind::Component { .. } => "component",
        NodeKind::Instance { .. } => "instance",
        NodeKind::Frame if n.parent.and_then(|p| doc.node(p)).is_some_and(|p| matches!(p.kind, NodeKind::Page { .. } | NodeKind::Section { .. })) => {
            "screen"
        }
        _ => "layer",
    }
}

/// An id with the layer's name: names repeat, ids tell them apart.
fn id_name(doc: &Document, id: NodeId) -> Value {
    json!({"id": id, "name": doc.node(id).map(|n| n.name.clone())})
}

/// One instance: the variant it shows, the values of its component's properties as they apply,
/// and the layers it changes.
fn instance_json(doc: &Document, id: NodeId) -> Option<Value> {
    let n = doc.node(id)?;
    let NodeKind::Instance { component, .. } = &n.kind else { return None };
    let mut out = json!({"id": id, "name": n.name, "role": "instance"});
    if let Some(outer) = doc.ancestors(id).into_iter().find(|a| doc.node(*a).is_some_and(|k| matches!(k.kind, NodeKind::Instance { .. }))) {
        out["inside"] = json!(outer);
    }
    if crate::components::variant_set(doc, *component).is_some() {
        out["variant"] = id_name(doc, *component);
    }
    let described = crate::component_codegen::main_of(doc, id).and_then(|m| crate::component_codegen::describe(doc, m));
    if let Some(c) = described
        && let Some(values) = crate::component_codegen::instance_values(doc, id, &c)
        && !values.is_empty()
    {
        let props: Map<String, Value> = c
            .params
            .iter()
            .zip(values)
            .map(|(p, (name, v))| match p.kind {
                crate::component_codegen::ParamKind::InstanceSwap => (name, id_of(&v).map_or(Value::Null, |i| id_name(doc, i))),
                _ => (name, v),
            })
            .collect();
        out["properties"] = Value::Object(props);
    }
    // Its own layers: a nested instance lists its changes itself.
    let mut changed = Vec::new();
    let mut stack = vec![id];
    while let Some(l) = stack.pop() {
        let Some(k) = doc.node(l) else { continue };
        if l != id && matches!(k.kind, NodeKind::Instance { .. }) {
            continue;
        }
        if !k.overrides.is_empty() && changed.len() < 30 {
            let mut v = json!({"id": l, "name": k.name, "changed": k.overrides});
            if let NodeKind::Text(t) = &k.kind
                && k.overrides.contains("characters")
            {
                v["text"] = json!(t.characters.chars().take(300).collect::<String>());
            }
            changed.push(v);
        }
        stack.extend(k.children.iter().rev().copied());
    }
    if !changed.is_empty() {
        out["overrides"] = Value::Array(changed);
    }
    Some(out)
}

/// The components `tree` is made of, each once with its instances; and the instances whose
/// component is gone.
fn used_components(doc: &Document, tree: &[NodeId]) -> (Vec<Value>, Vec<Value>) {
    let mut used: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    let mut missing = Vec::new();
    for n in tree {
        if !doc.node(*n).is_some_and(|k| matches!(k.kind, NodeKind::Instance { .. })) {
            continue;
        }
        match crate::code_connect::owner(doc, *n) {
            Some(o) => used.entry(o).or_default().push(*n),
            None => missing.push(id_name(doc, *n)),
        }
    }
    let list = used
        .into_iter()
        .filter_map(|(owner, instances)| {
            let c = doc.node(owner)?;
            let uses: Vec<Value> = instances.iter().take(50).filter_map(|i| instance_json(doc, *i)).collect();
            let mut v = json!({"id": owner, "name": c.name, "role": role_of(doc, owner), "instances": instances.len(), "uses": uses});
            let links: Vec<Value> =
                c.code_links.iter().map(|l| json!({"language": l.language, "name": l.name, "importPath": l.import_path})).collect();
            v["codeConnect"] = if links.is_empty() { json!("none: no code is connected to this component") } else { Value::Array(links) };
            Some(v)
        })
        .collect();
    (list, missing)
}

/// A layer's size and the version of a design it is marked as, if any.
fn screen_json(doc: &Document, id: NodeId) -> Option<Value> {
    let n = doc.node(id)?;
    let mut out = json!({"id": id, "name": n.name, "type": n.kind.type_name(), "role": role_of(doc, id), "width": n.width, "height": n.height});
    if let Some(v) = crate::responsive::viewport_of(n) {
        out["viewport"] = json!(v);
        out["group"] = json!(crate::responsive::group_of(n));
    }
    let layers = doc.subtree(id).len();
    out["layers"] = json!(layers);
    // What it is for (the designer's mark) and, separately, how far it is.
    out["implementation"] = json!(crate::implementation::of(doc, id));
    out["devStatus"] = serde_json::to_value(n.dev_status).unwrap_or(Value::Null);
    Some(out)
}

/// Whether a top-level layer is a screen: a frame or a section of frames.
fn is_screen(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Frame)
}

/// Every screen of a page: its top-level frames and the frames in its sections, each with the
/// section it is in.
fn screens_of(doc: &Document, page: NodeId) -> Vec<(NodeId, Option<String>)> {
    let mut out = Vec::new();
    let Some(p) = doc.node(page) else { return out };
    for c in &p.children {
        let Some(n) = doc.node(*c) else { continue };
        match &n.kind {
            k if is_screen(k) => out.push((*c, None)),
            NodeKind::Section { .. } => {
                for k in &n.children {
                    if doc.node(*k).is_some_and(|k| is_screen(&k.kind)) {
                        out.push((*k, Some(n.name.clone())));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The components of the file (a set once, standalone components) with how often instances use them.
fn components_overview(doc: &Document, sources: &crate::provenance::Sources) -> Vec<Value> {
    let mut uses: BTreeMap<NodeId, usize> = BTreeMap::new();
    for n in doc.nodes() {
        if let NodeKind::Instance { component, .. } = &n.kind {
            let key = doc
                .node(*component)
                .and_then(|c| c.parent)
                .filter(|p| doc.node(*p).is_some_and(|p| matches!(p.kind, NodeKind::ComponentSet { .. })))
                .unwrap_or(*component);
            *uses.entry(key).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for n in doc.nodes() {
        let top = match &n.kind {
            NodeKind::ComponentSet { .. } => true,
            NodeKind::Component { .. } => !n.parent.and_then(|p| doc.node(p)).is_some_and(|p| matches!(p.kind, NodeKind::ComponentSet { .. })),
            _ => false,
        };
        if !top {
            continue;
        }
        let mut v = json!({"id": n.id, "name": n.name, "type": n.kind.type_name(), "role": role_of(doc, n.id), "used": uses.get(&n.id).copied().unwrap_or(0), "page": doc.page_of(n.id)});
        v["provenance"] = crate::provenance::of(doc, Some(sources), n.id);
        let props = crate::cmd::component::describe_props(doc, n.id);
        if let Some(p) = props.get("properties").filter(|p| p.as_array().is_some_and(|a| !a.is_empty())) {
            v["properties"] = p.clone();
        }
        if matches!(n.kind, NodeKind::ComponentSet { .. }) {
            let variants: Vec<&reissbrett_doc::Node> = n.children.iter().filter_map(|c| doc.node(*c)).take(64).collect();
            v["variants"] = json!(variants.iter().map(|c| c.name.clone()).collect::<Vec<_>>());
            v["variantIds"] = json!(variants.iter().map(|c| c.id).collect::<Vec<_>>());
        }
        if !n.code_links.is_empty() {
            v["connectedToCode"] = json!(true);
        }
        out.push(v);
        if out.len() >= MAX_LISTED {
            break;
        }
    }
    out
}

/// Where a layer sends the viewer: for each interaction, its trigger and what its actions do.
fn interactions_of(doc: &Document, id: NodeId) -> Vec<Value> {
    let mut out = Vec::new();
    for n in doc.subtree(id) {
        out.extend(interactions_on(doc, n));
        if out.len() >= 200 {
            out.truncate(200);
            break;
        }
    }
    out
}

/// What one layer does when the viewer triggers it (its own interactions, not its children's).
pub(crate) fn interactions_on(doc: &Document, n: NodeId) -> Vec<Value> {
    let Some(node) = doc.node(n) else { return Vec::new() };
    let mut out = Vec::new();
    for i in crate::proto_run::played(doc, node).iter() {
        let actions: Vec<Value> = reissbrett_doc::proto::walk(&i.actions)
            .filter(|a| !matches!(a, Action::Conditional { .. }))
            .map(|a| {
                let mut v = json!({"action": a.label()});
                if let Some(d) = a.dest()
                    && let Some(target) = doc.node(d)
                {
                    v["to"] = json!({"id": d, "name": target.name, "role": dest_role(a)});
                    // "Change to" swaps a component's variant where it is: the frame its main sits
                    // in is a gallery, not a place the viewer goes.
                    if matches!(a, Action::ChangeTo { .. }) {
                        if let Some(set) = crate::components::variant_set(doc, d).and_then(|s| doc.node(s)) {
                            v["to"]["component"] = json!({"id": set.id, "name": set.name});
                        }
                    } else if dest_role(a) == "overlay" && in_component(doc, d) {
                        // An overlay shows its target alone: a main kept in a gallery is not the
                        // gallery.
                        v["to"]["component"] = json!({"id": d, "name": target.name});
                    } else if dest_role(a) == "overlay" {
                        v["to"]["screen"] = json!({"id": d, "name": target.name});
                    } else {
                        v["to"]["screen"] = screen_of(doc, d);
                    }
                }
                if let Action::OpenUrl { url, .. } = a {
                    v["url"] = json!(url);
                }
                v
            })
            .collect();
        if actions.is_empty() {
            continue;
        }
        out.push(json!({"layer": {"id": n, "name": node.name}, "trigger": i.trigger.label(), "do": actions, "transition": serde_json::to_value(i.transition).ok().and_then(|t| t.get("type").cloned()).unwrap_or(Value::Null)}));
    }
    out
}

/// What the destination of an action is to the viewer: another `screen`, an `overlay` over this
/// one, a `variant` of a component, or a place to `scroll` to.
fn dest_role(a: &Action) -> &'static str {
    match a {
        Action::Navigate { .. } => "screen",
        Action::OpenOverlay { .. } | Action::SwapOverlay { .. } => "overlay",
        Action::ChangeTo { .. } => "variant",
        _ => "scroll",
    }
}

/// Where an action takes the viewer: another screen or an overlay. A variant change and a scroll
/// stay where they are.
fn leads_to(a: &Action) -> Option<NodeId> {
    a.dest().filter(|_| matches!(dest_role(a), "screen" | "overlay"))
}

/// Whether `id` is part of a component's definition, where the viewer never is.
fn in_component(doc: &Document, id: NodeId) -> bool {
    std::iter::once(id).chain(doc.ancestors(id)).any(|a| doc.node(a).is_some_and(|n| matches!(n.kind, NodeKind::Component { .. })))
}

/// The top-level frame (screen) a layer is in, as its id and name.
fn screen_of(doc: &Document, id: NodeId) -> Value {
    let mut cur = Some(id);
    let mut found = None;
    while let Some(c) = cur {
        let Some(n) = doc.node(c) else { break };
        let parent_is_page = n.parent.and_then(|p| doc.node(p)).is_some_and(|p| matches!(p.kind, NodeKind::Page { .. }));
        let parent_is_section = n.parent.and_then(|p| doc.node(p)).is_some_and(|p| matches!(p.kind, NodeKind::Section { .. }));
        if matches!(n.kind, NodeKind::Frame) && (parent_is_page || parent_is_section) {
            found = Some((c, n.name.clone()));
            break;
        }
        cur = n.parent;
    }
    found.map_or(Value::Null, |(id, name)| json!({"id": id, "name": name}))
}

/// The flows of the file (of `only` that page): named starting points with the screens reached from
/// them by navigating. With a `budget`, the flows share it, so a file of many long flows stays
/// small; a flow that lists fewer than it reaches says how many in `screenCount`.
fn flows_overview(doc: &Document, only: Option<NodeId>, budget: Option<usize>) -> Vec<Value> {
    let mut out = Vec::new();
    let pages = || doc.pages.iter().filter(move |p| only.is_none_or(|o| o == **p));
    let flows: usize = pages().filter_map(|p| doc.node(*p)).map(|p| if let NodeKind::Page { flows, .. } = &p.kind { flows.len() } else { 0 }).sum();
    let share = budget.map_or(usize::MAX, |b| (b / flows.max(1)).max(MIN_FLOW_SCREENS));
    for page in pages() {
        let Some(NodeKind::Page { flows, .. }) = doc.node(*page).map(|p| &p.kind) else { continue };
        for f in flows {
            let reached = reachable(doc, f.start);
            let count = reached.len();
            let screens: Vec<Value> = reached
                .into_iter()
                .take(share)
                .filter_map(|(id, overlay)| {
                    let mut v = json!({"id": id, "name": doc.node(id)?.name});
                    if overlay {
                        v["role"] = json!("overlay");
                    }
                    if in_component(doc, id) {
                        v["component"] = json!(true);
                    }
                    let mark = crate::implementation::of(doc, id);
                    if mark != crate::implementation::UNMARKED {
                        v["implementation"] = json!(mark);
                    }
                    Some(v)
                })
                .collect();
            let mut v = json!({
                "name": f.name,
                "start": {"id": f.start, "name": doc.node(f.start).map(|n| n.name.clone()).unwrap_or_default()},
                "screens": screens,
            });
            if count > share {
                v["screenCount"] = json!(count);
            }
            if !f.description.is_empty() {
                v["description"] = json!(f.description);
            }
            out.push(v);
            if out.len() >= MAX_LISTED {
                return out;
            }
        }
    }
    out
}

/// The screens the viewer reaches from `start`, in the order they are found, each with whether it
/// is only ever shown as an overlay.
fn reachable(doc: &Document, start: NodeId) -> Vec<(NodeId, bool)> {
    let mut seen: Vec<(NodeId, bool)> = vec![(start, false)];
    let mut i = 0;
    while i < seen.len() && seen.len() < 200 {
        let from = seen[i].0;
        i += 1;
        for n in doc.subtree(from) {
            let Some(node) = doc.node(n) else { continue };
            for inter in crate::proto_run::played(doc, node).iter() {
                for a in reissbrett_doc::proto::walk(&inter.actions) {
                    let overlay = dest_role(a) == "overlay";
                    // An overlay is its target; a navigation goes to the screen the target is on.
                    let shown =
                        |d: NodeId| if overlay { doc.node(d).map(|_| d) } else { screen_of(doc, d).get("id").and_then(Value::as_u64).map(NodeId) };
                    let Some(id) = leads_to(a).and_then(shown) else { continue };
                    match seen.iter_mut().find(|(s, _)| *s == id) {
                        Some((_, only_overlay)) => *only_overlay &= overlay,
                        None => seen.push((id, overlay)),
                    }
                }
            }
        }
    }
    seen
}

fn tokens_overview(doc: &Document) -> Value {
    let collections: Vec<Value> = doc
        .variables
        .collections
        .iter()
        .map(|c| {
            let vars: Vec<&reissbrett_doc::Variable> = doc.variables.variables.iter().filter(|v| v.collection == c.id).collect();
            let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
            for v in &vars {
                *kinds.entry(format!("{:?}", v.kind).to_lowercase()).or_default() += 1;
            }
            json!({"name": c.name, "modes": c.modes.iter().map(|m| m.name.clone()).collect::<Vec<_>>(), "variables": vars.len(), "types": kinds})
        })
        .collect();
    let mut styles: BTreeMap<&str, usize> = BTreeMap::new();
    for st in &doc.styles {
        *styles.entry(st.kind.type_name()).or_default() += 1;
    }
    json!({"collections": collections, "styles": styles, "export": "dev_tokens {format}"})
}

/// `dev.overview`: what the file holds, so an agent knows what to ask for.
fn overview(s: &mut Session, p: &Value) -> Result<Value> {
    let sources = crate::provenance::sources(s);
    let doc = s.doc()?;
    let only_page = match get(p, "page") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            id_of(v)
                .filter(|id| doc.pages.contains(id))
                .or_else(|| v.as_str().and_then(|n| doc.pages.iter().copied().find(|id| doc.node(*id).is_some_and(|p| p.name == n))))
                .ok_or_else(|| bad("dev.overview", "page: the id or name of a page"))?,
        ),
    };
    let skip = get(p, "skipHelpers").and_then(Value::as_bool).unwrap_or(false);
    let helper = |id: NodeId| crate::implementation::of(doc, id) == crate::implementation::HELPER;
    let mut pages = Vec::new();
    let mut listed = 0usize;
    let mut cut = false;
    for page in &doc.pages {
        if only_page.is_some_and(|o| o != *page) {
            continue;
        }
        let Some(pn) = doc.node(*page) else { continue };
        if doc.is_divider(*page) {
            continue;
        }
        let mut screens = Vec::new();
        let mut left_out = Vec::new();
        for (id, section) in screens_of(doc, *page) {
            if skip && helper(id) {
                left_out.push(id_name(doc, id));
                continue;
            }
            if listed >= MAX_LISTED {
                cut = true;
                break;
            }
            if let Some(mut v) = screen_json(doc, id) {
                if let Some(sec) = section {
                    v["section"] = json!(sec);
                }
                let links = doc.subtree(id).into_iter().filter_map(|n| doc.node(n)).map(|n| crate::proto_run::played(doc, n).len()).sum::<usize>();
                v["interactions"] = json!(links);
                screens.push(v);
                listed += 1;
            }
        }
        let other: Vec<Value> = pn
            .children
            .iter()
            .filter_map(|c| doc.node(*c))
            .filter(|c| {
                !is_screen(&c.kind) && !matches!(c.kind, NodeKind::Section { .. } | NodeKind::Component { .. } | NodeKind::ComponentSet { .. })
            })
            .take(20)
            .map(|c| json!({"id": c.id, "name": c.name, "type": c.kind.type_name()}))
            .collect();
        let mut v = json!({"id": page, "name": pn.name, "screens": screens});
        if !left_out.is_empty() {
            v["helpers"] = json!(left_out);
        }
        if !other.is_empty() {
            v["otherLayers"] = json!(other);
        }
        pages.push(v);
    }
    let groups: Vec<Value> = crate::responsive::groups(doc)
        .into_iter()
        .take(MAX_LISTED)
        .map(|(g, frames)| json!({"group": g, "frames": frames.iter().filter_map(|f| doc.node(*f).map(|n| json!({"id": f, "name": n.name, "viewport": crate::responsive::viewport_of(n), "width": n.width}))).collect::<Vec<_>>()}))
        .collect();
    let mut flows = flows_overview(doc, only_page, Some(MAX_LISTED));
    if skip {
        for f in &mut flows {
            if let Some(screens) = f.get_mut("screens").and_then(Value::as_array_mut) {
                screens.retain(|s| s.get("implementation").and_then(Value::as_str) != Some(crate::implementation::HELPER));
            }
        }
    }
    let mut out = json!({
        "version": 1,
        "document": {"name": doc.name, "colorProfile": doc.color_profile.id()},
        "pages": pages,
        "components": components_overview(doc, &sources),
        "flows": flows,
        "sizesOfOneScreen": groups,
        "tokens": tokens_overview(doc),
        "formats": formats_json(),
        "howTo": [
            "1. Pick a framework and styling from `formats` and keep them for the whole project.",
            "2. dev_tokens {format}: the design tokens as a stylesheet, once.",
            "3. dev_component {id, framework, styling} for each component in `components` that the screens use: build each once. Only what `role` calls a component or componentSet is shared; a frame that repeats is not one until someone makes it one (component.create).",
            "Each screen says its `implementation`: build a `screen`, never a `helper` (a prototype or documentation aid; `skipHelpers: true` leaves them out). `unmarked` says nothing either way: ask when in doubt, don't guess from the name.",
            "4. dev_screen {id, framework, styling} for each screen: a picture, the facts the code cannot say (flow, notes, other sizes) and the code. Build it from the components of step 3.",
            "5. Check the result against each screen's picture from dev_screen (compare_design scores a capture, where your tools include it). Report what you approximated or could not check.",
        ],
    });
    if cut {
        out["truncated"] = json!({"screens": MAX_LISTED, "why": "ask again with `page` for the others"});
    }
    Ok(out)
}

// ---------------------------------------------------------------- one screen

/// The layer a call names: `id`, or the first of `ids`. Never the selection.
fn named(cmd: &str, doc: &Document, p: &Value) -> Result<NodeId> {
    let v = get(p, "id")
        .or_else(|| get(p, "ids").and_then(|l| l.as_array()).and_then(|l| l.first()))
        .ok_or_else(|| bad(cmd, "`id`: the layer to hand over (a frame or a component)"))?;
    let id = id_of(v).ok_or_else(|| bad(cmd, "`id` must be a layer id"))?;
    if !doc.contains(id) {
        return Err(bad(cmd, "no such layer in this file state"));
    }
    Ok(id)
}

fn budget_of(cmd: &str, p: &Value) -> Result<usize> {
    match get(p, "maxBytes") {
        None | Some(Value::Null) => Ok(DEFAULT_BYTES),
        Some(v) => v
            .as_u64()
            .filter(|n| (1_000..=8_000_000).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| bad(cmd, "`maxBytes`: a whole number from 1000 to 8000000")),
    }
}

/// The layers under `id` as an indented outline, one line each, with the id to ask for.
fn outline(doc: &Document, id: NodeId, max_lines: usize, max_depth: usize) -> (String, bool) {
    let mut out = String::new();
    let mut lines = 0usize;
    let mut cut = false;
    let mut stack: Vec<(NodeId, usize)> = vec![(id, 0)];
    while let Some((cur, depth)) = stack.pop() {
        let Some(n) = doc.node(cur) else { continue };
        if !n.visible {
            continue;
        }
        if lines >= max_lines {
            cut = true;
            break;
        }
        lines += 1;
        let mut line = format!(
            "{}- {} #{} {} {}x{}",
            "  ".repeat(depth),
            n.name.replace('\n', " "),
            cur,
            n.kind.type_name().to_lowercase(),
            n.width.round(),
            n.height.round()
        );
        if let Some(l) = &n.layout {
            let mode = match l.mode {
                reissbrett_doc::LayoutMode::Horizontal => "row".to_string(),
                reissbrett_doc::LayoutMode::Vertical => "column".to_string(),
                reissbrett_doc::LayoutMode::Grid => format!("grid {}x{}", l.grid_columns, l.grid_rows),
            };
            line.push_str(&format!(" {mode} gap {}", l.gap));
        }
        let sz = |s: Sizing| match s {
            Sizing::Fixed => "fixed",
            Sizing::Fill => "fill",
            Sizing::Hug => "hug",
        };
        if n.child_layout.sizing_h != Sizing::Fixed || n.child_layout.sizing_v != Sizing::Fixed {
            line.push_str(&format!(" w:{} h:{}", sz(n.child_layout.sizing_h), sz(n.child_layout.sizing_v)));
        }
        if let NodeKind::Instance { component, .. } = &n.kind
            && let Some(c) = doc.node(*component)
        {
            match crate::components::variant_set(doc, *component).and_then(|s| doc.node(s)) {
                Some(set) => line.push_str(&format!(" -> {} #{} ({} #{})", set.name, set.id, c.name, c.id)),
                None => line.push_str(&format!(" -> {} #{}", c.name, c.id)),
            }
        }
        if let NodeKind::Text(t) = &n.kind {
            let text: String = t.characters.chars().filter(|c| !c.is_control()).take(40).collect();
            line.push_str(&format!(" \"{text}\""));
        }
        out.push_str(&line);
        out.push('\n');
        if depth < max_depth {
            for c in n.children.iter().rev() {
                stack.push((*c, depth + 1));
            }
        } else if !n.children.is_empty() {
            out.push_str(&format!("{}  … {} more layers inside\n", "  ".repeat(depth), n.children.len()));
        }
    }
    (out, cut)
}

/// What the code cannot say about `id`: the other sizes, the designer's notes, the components it
/// uses, its pictures and fonts, and where it sends the viewer.
fn facts(s: &mut Session, id: NodeId) -> Result<Value> {
    let doc = s.doc()?;
    let mut facts = Map::new();
    if let Some(n) = doc.node(id) {
        facts.insert("size".into(), json!({"width": n.width, "height": n.height}));
        if let Some(v) = crate::responsive::viewport_of(n) {
            facts.insert("viewport".into(), json!(v));
        }
    }
    let responsive = crate::responsive::context(doc, &[id]);
    facts.insert("responsive".into(), responsive);
    // The notes the designer pinned to layers of this screen.
    let mut notes = Vec::new();
    let tree = doc.subtree(id);
    for n in &tree {
        let Some(node) = doc.node(*n) else { continue };
        for (i, a) in node.annotations.iter().enumerate() {
            notes.push(crate::annotations::annotation_json(doc, *n, i, a));
            if notes.len() >= 100 {
                break;
            }
        }
    }
    if !notes.is_empty() {
        facts.insert("notes".into(), Value::Array(notes));
    }
    // Components the screen is made of: what to import instead of building again.
    let (components, missing) = used_components(doc, &tree);
    if !components.is_empty() {
        facts.insert("components".into(), Value::Array(components));
    }
    if !missing.is_empty() {
        facts.insert("missingComponents".into(), Value::Array(missing));
    }
    let mut fonts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for n in &tree {
        if let Some(NodeKind::Text(t)) = doc.node(*n).map(|n| &n.kind) {
            for (_, _, style) in t.spans() {
                fonts.entry(style.font_family.clone()).or_default().insert(style.font_style.clone());
            }
        }
    }
    if !fonts.is_empty() {
        facts.insert("fonts".into(), json!(fonts.iter().map(|(f, st)| json!({"family": f, "styles": st})).collect::<Vec<_>>()));
    }
    // Prototype: where this screen sends the viewer and who sends the viewer here.
    let outgoing = interactions_of(doc, id);
    let mut incoming: Vec<Value> = Vec::new();
    for n in doc.nodes() {
        if tree.contains(&n.id) || in_component(doc, n.id) {
            continue;
        }
        for i in crate::proto_run::played(doc, n).iter() {
            for a in reissbrett_doc::proto::walk(&i.actions) {
                if let Some(d) = leads_to(a)
                    && tree.contains(&d)
                    && incoming.len() < 50
                {
                    incoming.push(json!({"from": screen_of(doc, n.id), "layer": n.name, "trigger": i.trigger.label(), "do": a.label()}));
                }
            }
        }
    }
    let flows: Vec<Value> = flows_overview(doc, None, None)
        .into_iter()
        .filter(|f| f.get("screens").and_then(Value::as_array).is_some_and(|l| l.iter().any(|s| s.get("id").and_then(Value::as_u64) == Some(id.0))))
        .map(|f| json!({"name": f.get("name"), "start": f.get("start")}))
        .collect();
    if !outgoing.is_empty() || !incoming.is_empty() || !flows.is_empty() {
        facts.insert("prototype".into(), json!({"outgoing": outgoing, "incoming": incoming, "flows": flows}));
    }
    // Pictures and vectors: the files file.exportAssets writes for this screen.
    if let Ok(assets) = s.execute("file.exportAssets", &json!({"ids": [id]})) {
        facts.insert("assets".into(), assets);
    }
    Ok(Value::Object(facts))
}

/// The mobile frame of the design `id` is the desktop (or tablet) version of, if the designer
/// marked one.
fn mobile_version(doc: &Document, id: NodeId) -> Option<NodeId> {
    let me = doc.node(id)?;
    let viewport = crate::responsive::viewport_of(me)?;
    if viewport == "mobile" {
        return None;
    }
    let group = crate::responsive::group_of(me).to_string();
    crate::responsive::groups(doc).into_iter().find(|(g, _)| *g == group).and_then(|(_, frames)| {
        frames.into_iter().find(|f| *f != id && doc.node(*f).is_some_and(|n| crate::responsive::viewport_of(n) == Some("mobile")))
    })
}

/// How big a piece of code is in bytes.
fn bytes_of(g: &Generated) -> usize {
    g.files.iter().map(|f| f.content.len() + f.path.len() + 40).sum()
}

/// The children of `id` (and theirs, where one is still too big) that fit `budget` on their own:
/// the parts to ask for one by one.
fn parts_of(
    doc: &Document,
    id: NodeId,
    framework: &Framework,
    styling: &str,
    budget: usize,
    depth: usize,
    out: &mut Vec<Value>,
    shared: Option<&Shared>,
) {
    let Some(n) = doc.node(id) else { return };
    for c in n.children.iter().copied().filter(|c| doc.node(*c).is_some_and(|k| k.visible)) {
        let size = bytes_of(&generate(doc, c, framework, styling, None, shared));
        let kind = doc.node(c).map(|k| k.kind.type_name()).unwrap_or_default();
        let has_kids = doc.node(c).is_some_and(|k| !k.children.is_empty());
        if size > budget && has_kids && depth < 4 {
            parts_of(doc, c, framework, styling, budget, depth + 1, out, shared);
        } else {
            out.push(json!({"id": c, "name": doc.node(c).map(|k| k.name.clone()), "type": kind, "bytes": size, "fits": size <= budget}));
        }
        if out.len() >= 200 {
            return;
        }
    }
}

/// `dev.screen`: one screen as facts and code (or an outline).
fn screen(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.screen";
    let id = named(cmd, s.doc()?, p)?;
    let format = pick_format(cmd, p)?;
    let budget = budget_of(cmd, p)?;
    let want_outline = get(p, "outline").and_then(Value::as_bool).unwrap_or(format.is_none());
    let responsive = get(p, "responsive").and_then(Value::as_bool).unwrap_or(true);
    let facts = facts(s, id)?;
    let doc = s.doc()?;
    let mut out = json!({"version": 1, "screen": screen_json(doc, id), "page": doc.page_of(id).and_then(|pg| doc.node(pg)).map(|pg| json!({"id": pg.id, "name": pg.name}))});
    if let Some((f, styling)) = format {
        let mobile = if responsive && f.id == "react" && styling == "tailwind" { mobile_version(doc, id) } else { None };
        let shared = (f.id == "react").then(|| crate::shared_components::prepare(doc, &[Some(id), mobile].into_iter().flatten().collect::<Vec<_>>()));
        let shared = shared.as_ref();
        let source = shared.map_or(doc, |sh| &sh.doc);
        let code = generate(source, id, f, styling, mobile, shared);
        out["format"] =
            json!({"framework": f.id, "styling": styling, "maturity": f.stylings.iter().find(|(s, _)| *s == styling).map(|(_, m)| m.id())});
        let mut notes = code.notes.clone();
        notes.push("Reference code: adapt it to the project's own components, tokens and conventions. Layers of the design you reuse as components (see `facts.components`) should be imports in the project, not rebuilt here.".into());
        let used = facts.get("components").is_some();
        match shared {
            Some(sh) if !sh.owners.is_empty() => {
                out["components"] = Value::Array(references(sh));
                component_notes(sh, &mut notes);
            }
            None if used => notes.push("Shared component files come with React. For this format build each of `facts.components` once (dev_component) and use it for all of its instances.".into()),
            _ => {}
        }
        if code.responsive {
            notes.push("Mobile first: the classes without a prefix are the mobile frame's, those behind lg: the desktop frame's. Other sizes and the designer's breakpoints are in `facts.responsive` and `facts.notes`.".into());
        }
        if !code.files.is_empty() && code.files.iter().any(|f| f.content.contains("url(./assets/")) {
            notes.push("Pictures are read from ./assets/<file>: get the files with dev_assets {ids: [<this screen>]} (or export_assets with a `dir`, where Reißbrett runs on the machine of your project) and keep the file names (`facts.assets` lists them).".into());
            if styling == "tailwind" {
                notes.push("url() in a Tailwind class resolves from the CSS file that imports Tailwind, not from the component: put the assets folder beside that file.".into());
            }
        }
        if bytes_of(&code) <= budget {
            let mut files: Vec<Value> = code.files.iter().map(File::json).collect();
            if let Some(sh) = shared {
                let defs = Generated {
                    files: sh.owners.iter().flat_map(|o| definition_files(sh, *o, styling, &mut notes)).collect(),
                    notes: Vec::new(),
                    responsive: false,
                };
                if bytes_of(&code) + bytes_of(&defs) <= budget {
                    files.extend(defs.files.iter().map(File::json));
                } else {
                    notes.push(format!("The shared component files ({} bytes) do not fit in this answer: read each with dev_component {{id, framework, styling}} (ids in `components`).", bytes_of(&defs)));
                }
            }
            out["files"] = Value::Array(files);
        } else {
            let mut parts = Vec::new();
            parts_of(source, id, f, styling, budget, 0, &mut parts, shared);
            out["files"] = Value::Null;
            out["parts"] = Value::Array(parts);
            notes.push(format!("The code of this screen is {} bytes, more than the {budget} you can read in one answer. Ask for each of `parts` with dev_screen {{id, framework, styling}} and put them together under the outline; a part with `fits: false` is one layer that is larger by itself: raise `maxBytes`.", bytes_of(&code)));
        }
        out["notes"] = json!(notes);
    }
    if want_outline {
        let (text, cut) = outline(doc, id, 400, 10);
        out["outline"] = json!(text);
        if cut {
            out["outlineTruncated"] = json!(true);
        }
    }
    if crate::implementation::of(doc, id) == crate::implementation::HELPER {
        let mut notes = out["notes"].as_array().cloned().unwrap_or_default();
        notes.insert(0, json!("The designer marked this frame as a prototype or documentation helper, not for implementation: don't build it unless you were asked for exactly this."));
        out["notes"] = Value::Array(notes);
    }
    out["facts"] = facts;
    Ok(out)
}

// ---------------------------------------------------------------- one component

/// `dev.component`: a component with its variants, properties, where it is used and its code.
fn component(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.component";
    let id = named(cmd, s.doc()?, p)?;
    let format = pick_format(cmd, p)?;
    let budget = budget_of(cmd, p)?;
    let sources = crate::provenance::sources(s);
    let doc = s.doc()?;
    // An instance stands for its component; a variant for its set.
    let comp = match doc.node(id).map(|n| &n.kind) {
        Some(NodeKind::Instance { component, .. }) => *component,
        _ => id,
    };
    let set = match doc.node(comp) {
        Some(n) if matches!(n.kind, NodeKind::Component { .. }) => {
            n.parent.filter(|p| doc.node(*p).is_some_and(|p| matches!(p.kind, NodeKind::ComponentSet { .. }))).unwrap_or(comp)
        }
        Some(n) if matches!(n.kind, NodeKind::ComponentSet { .. }) => comp,
        _ => {
            let what = doc.node(id).map_or_else(String::new, |n| format!("#{id} \"{}\" is a {}, ", n.name, n.kind.type_name().to_lowercase()));
            return Err(bad(
                cmd,
                format!(
                    "`id` must be a component, a component set or an instance: {what}not a component. Hand it over with dev.screen (dev_screen), or make it a component first (component.create {{ids: [{id}]}})."
                ),
            ));
        }
    };
    let node = doc.node(set).ok_or_else(|| bad(cmd, "no such component"))?;
    let mut out = json!({"version": 1, "component": {"id": set, "name": node.name, "type": node.kind.type_name(), "role": role_of(doc, set)}});
    out["component"]["provenance"] = crate::provenance::of(doc, Some(&sources), set);
    if let Some(i) = instance_json(doc, id) {
        out["instance"] = i;
    }
    out["properties"] = crate::cmd::component::describe_props(doc, set).get("properties").cloned().unwrap_or(Value::Null);
    let variants: Vec<NodeId> = if matches!(node.kind, NodeKind::ComponentSet { .. }) { node.children.clone() } else { vec![set] };
    out["variants"] = json!(
        variants
            .iter()
            .filter_map(|v| doc.node(*v))
            .map(|v| json!({"id": v.id, "name": v.name, "role": role_of(doc, v.id), "width": v.width, "height": v.height}))
            .collect::<Vec<_>>()
    );
    // Where it is used.
    let mut screens: BTreeMap<String, usize> = BTreeMap::new();
    let mut total = 0usize;
    for n in doc.nodes() {
        if let NodeKind::Instance { component, .. } = &n.kind
            && (*component == set || variants.contains(component))
        {
            total += 1;
            let name = screen_of(doc, n.id).get("name").and_then(Value::as_str).unwrap_or("(not in a screen)").to_string();
            *screens.entry(name).or_default() += 1;
        }
    }
    out["usedBy"] =
        json!({"instances": total, "screens": screens.iter().take(50).map(|(n, c)| json!({"screen": n, "instances": c})).collect::<Vec<_>>()});
    if !node.code_links.is_empty() {
        out["connectedToCode"] = json!(node.code_links.iter().map(crate::code_connect::link_fields).collect::<Vec<_>>());
    }
    if let Some((f, styling)) = format
        && f.id == "react"
        && crate::code_connect::link(doc, set, CodeLang::React).is_none()
    {
        // The same shared definitions dev.screen hands over, the one asked for first.
        let shared = crate::shared_components::prepare(doc, &[set]);
        let mut notes = Vec::new();
        if styling == "tailwind" {
            notes.push("Theme: dev_tokens {format: \"tailwind\"} writes the @theme block these utility names read.".to_string());
        }
        let own = definition_files(&shared, set, styling, &mut notes);
        let nested: Vec<File> =
            shared.owners.iter().filter(|o| **o != set).flat_map(|o| definition_files(&shared, *o, styling, &mut notes)).collect();
        out["format"] =
            json!({"framework": f.id, "styling": styling, "maturity": f.stylings.iter().find(|(s, _)| *s == styling).map(|(_, m)| m.id())});
        out["components"] = Value::Array(references(&shared));
        component_notes(&shared, &mut notes);
        let size = |files: &[File]| files.iter().map(|f| f.content.len() + f.path.len() + 40).sum::<usize>();
        if size(&own) > budget {
            out["files"] = Value::Null;
            notes.push(format!(
                "The code is {} bytes, more than the {budget} you can read in one answer: raise `maxBytes`, or read the variants one by one.",
                size(&own)
            ));
        } else {
            let mut files: Vec<Value> = own.iter().map(File::json).collect();
            if size(&own) + size(&nested) <= budget {
                files.extend(nested.iter().map(File::json));
            } else {
                notes.push(
                    "The components nested in this one do not fit in this answer: read each with dev_component (ids in `components`).".to_string(),
                );
            }
            out["files"] = Value::Array(files);
        }
        out["notes"] = json!(notes);
    } else if let Some((f, styling)) = format {
        let parametric = matches!(
            (f.id, styling),
            ("react", "css" | "css-modules" | "scss-modules") | ("vue", "css") | ("leptos", _) | ("swiftui" | "compose" | "flutter" | "arkui", _)
        );
        let target = if parametric { set } else { crate::components::default_variant(doc, set).unwrap_or(set) };
        let code = generate(doc, target, f, styling, None, None);
        out["format"] =
            json!({"framework": f.id, "styling": styling, "maturity": f.stylings.iter().find(|(s, _)| *s == styling).map(|(_, m)| m.id())});
        let mut notes = code.notes.clone();
        if !parametric {
            notes.push("This format writes the default variant as it looks: it has no props. Make the component's `properties` into props, and write the other `variants` as the differences from this one (read each with dev_screen {id: <variant>}).".into());
        }
        if bytes_of(&code) <= budget {
            out["files"] = Value::Array(code.files.iter().map(File::json).collect());
        } else {
            out["files"] = Value::Null;
            notes.push(format!(
                "The code is {} bytes, more than the {budget} you can read in one answer: raise `maxBytes`, or read the variants one by one.",
                bytes_of(&code)
            ));
        }
        out["notes"] = json!(notes);
    }
    Ok(out)
}

// ---------------------------------------------------------------- design tokens

/// `css` (custom properties) as SCSS: `$name: value;` for the default mode, then the same names as
/// custom properties on `:root`, so SCSS and plain CSS both read them. Other modes stay as they are.
fn css_to_scss(css: &str) -> String {
    fn scss_value(v: &str) -> String {
        // var(--other) → $other; a fallback form stays.
        let mut out = String::new();
        let mut rest = v;
        while let Some(at) = rest.find("var(--") {
            out.push_str(&rest[..at]);
            let after = &rest[at + 6..];
            match after.find(')') {
                Some(end) if !after[..end].contains(',') => {
                    out.push('$');
                    out.push_str(&after[..end]);
                    rest = &after[end + 1..];
                }
                _ => {
                    out.push_str("var(--");
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    }
    let mut vars: Vec<(String, String)> = Vec::new();
    let mut rest = String::new();
    let mut in_root = false;
    for line in css.lines() {
        let t = line.trim();
        if t == ":root {" && vars.is_empty() && !in_root {
            in_root = true;
        } else if in_root && t == "}" {
            in_root = false;
        } else if in_root {
            if let Some((k, v)) = t.strip_prefix("--").and_then(|r| r.strip_suffix(';')).and_then(|r| r.split_once(':')) {
                vars.push((k.trim().to_string(), v.trim().to_string()));
            }
        } else {
            rest.push_str(line);
            rest.push('\n');
        }
    }
    let mut out = String::from("// Design tokens: $variables for SCSS, the same names as custom properties for plain CSS.\n");
    for (k, v) in &vars {
        out.push_str(&format!("${k}: {};\n", scss_value(v)));
    }
    out.push_str("\n:root {\n");
    for (k, _) in &vars {
        out.push_str(&format!("  --{k}: #{{${k}}};\n"));
    }
    out.push_str("}\n");
    if !rest.trim().is_empty() {
        out.push('\n');
        out.push_str(rest.trim_end());
        out.push('\n');
    }
    out
}

/// `dev.tokens`: the variables as a stylesheet or token file.
fn tokens(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.tokens";
    let format = string(p, "format").unwrap_or_else(|| "css".into()).trim().to_ascii_lowercase();
    if !TOKEN_FORMATS.iter().any(|(id, _)| *id == format) {
        return Err(bad(cmd, format!("format: one of {}", TOKEN_FORMATS.iter().map(|f| f.0).collect::<Vec<_>>().join(", "))));
    }
    let budget = budget_of(cmd, p)?;
    let mut params = Map::new();
    if let Some(c) = get(p, "collections") {
        params.insert("collections".into(), c.clone());
    }
    params.insert("format".into(), json!(if format == "scss" { "css" } else { format.as_str() }));
    let exported = s.execute("variable.export", &Value::Object(params))?;
    let mut text = exported.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
    if format == "scss" {
        text = css_to_scss(&text);
    }
    let mut out = json!({"version": 1, "format": format, "bytes": text.len()});
    if let Some(w) = exported.get("warnings") {
        out["warnings"] = w.clone();
    }
    if text.len() > budget {
        let names: Vec<String> = s.doc()?.variables.collections.iter().map(|c| c.name.clone()).collect();
        let mut cut = budget;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        out["truncated"] = json!({"why": "the tokens are longer than one answer: ask for a few `collections` at a time", "collections": names});
    }
    out["text"] = json!(text);
    out["use"] = json!(match format.as_str() {
        "tailwind" => "Put the @theme block in the project's Tailwind CSS entry file; the utility names in the Tailwind code read it.",
        "scss" => "Save as _tokens.scss and @use it, or import the :root block once.",
        "css" => "Import once at the root of the app; other modes switch on a data attribute of an ancestor.",
        _ => "Save it as the project's token file.",
    });
    Ok(out)
}

// ---------------------------------------------------------------- commands

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "dev.overview",
            "Handover overview",
            "{page? (id or name; default every page), skipHelpers? (leave out the frames marked not for implementation; they are listed by id as `helpers`), expectRevision? (the `revision` of an earlier answer: refused if the design changed since)} → {version, revision, document, pages [{id, name, screens [{id, name, role, implementation (screen|helper|unmarked), devStatus, width, height, viewport?, group?, section?, layers, interactions}]}], components [{id, name, type, role, used, properties?, variants?, variantIds?, connectedToCode?}], flows [{name, start, screens}], sizesOfOneScreen, tokens {collections, styles}, formats {code [{framework, styling, default, maturity}], tokens}, howTo}",
            false,
            |s, p| at_revision(s, "dev.overview", p, overview)
        ),
        spec!(
            "dev.screen",
            "Hand over a screen",
            "{id (a frame), framework? (react|html|vue|svelte|angular|leptos|swiftui|compose|flutter|arkui|uno), styling? (react: tailwind|css|css-modules|scss-modules; html and vue: css|tailwind; the default is the framework's first), outline? (the layer outline; default when no framework), responsive? (default true: mobile-first Tailwind from the marked mobile frame), maxBytes? (default 60000), expectRevision?} → {version, revision, screen {role}, page, format?, files [{path, language, content}] | parts [{id, name, bytes, fits}] (React: the screen, then one shared file per component it uses), components? [{id, name, connected, file | import}], notes, outline?, facts {size, responsive, notes, components [{id, name, role, instances, codeConnect, uses [{id, variant?, properties?, overrides?}]}], missingComponents?, fonts, prototype {outgoing, incoming, flows}, assets}}",
            false,
            |s, p| at_revision(s, "dev.screen", p, screen)
        ),
        spec!(
            "dev.component",
            "Hand over a component",
            "{id (a component, a component set or an instance), framework?, styling? (as dev.screen), maxBytes?, expectRevision?} → {version, revision, component {id, role}, instance?, properties, variants, usedBy {instances, screens}, connectedToCode?, format?, files [{path, language, content}], components?, notes}",
            false,
            |s, p| at_revision(s, "dev.component", p, component)
        ),
        spec!(
            "dev.tokens",
            "Hand over the design tokens",
            "{format? (css|scss|tailwind|dtcg|json|dart; default css), collections? (names or ids), maxBytes?, expectRevision?} → {version, revision, format, text, bytes, use, warnings?, truncated?}",
            false,
            |s, p| at_revision(s, "dev.tokens", p, tokens)
        ),
    ]
}
