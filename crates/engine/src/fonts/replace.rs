//! `font.replace` (RSB-113): swap one font family for another in the document's text, the way a
//! replace dialog does. The command is the whole feature: the Missing fonts window, a CLI script
//! and an MCP agent all call it, so a file with a font this machine lacks can be settled without a
//! window. It edits the document (it is undoable), so a saved or exported file carries the
//! replacement; the stand-in a missing family is drawn and measured in until then is the fallback
//! font (`reissbrett_text`), and [`missing_hint`] says so in a result.

use std::collections::BTreeSet;

use reissbrett_doc::{Document, NodeId, NodeKind, Style, StyleKind, VariableType, VariableValue};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::fonts::{Missing, missing, refit};
use crate::params::{get, req_string, req_targets};
use crate::{Result, Session, bad, spec};

/// One place the text of a document names a font family.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edit {
    /// The font of a text layer.
    Layer(NodeId),
    /// The font of a styled range (its index in the layer's runs).
    Run(NodeId, usize),
    /// A text style, by its id.
    Style(String),
    /// A font family variable's value in one mode (variable id, mode id).
    Variable(String, String),
}

impl Edit {
    /// The edit as a result or a `font.replace` parameter carries it.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Layer(id) => json!({"layer": id}),
            Self::Run(id, run) => json!({"layer": id, "run": run}),
            Self::Style(id) => json!({"style": id}),
            Self::Variable(id, mode) => json!({"variable": id, "mode": mode}),
        }
    }

    /// The edit a result's entry names; `None` for anything else.
    pub fn from_json(v: &Value) -> Option<Self> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        if let Some(layer) = v.get("layer").and_then(Value::as_u64).map(NodeId) {
            return Some(match v.get("run").and_then(Value::as_u64) {
                Some(run) => Self::Run(layer, usize::try_from(run).ok()?),
                None => Self::Layer(layer),
            });
        }
        if let Some(style) = text("style") {
            return Some(Self::Style(style));
        }
        Some(Self::Variable(text("variable")?, text("mode")?))
    }
}

/// What [`replace`] changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Replaced {
    /// Text layers whose own font or styled ranges changed.
    pub layers: Vec<NodeId>,
    /// Text styles that named the family.
    pub styles: usize,
    /// Values of string variables bound to a font family that named it.
    pub variables: usize,
    /// Auto-sizing layers whose box was measured again in the replacement.
    pub resized: Vec<NodeId>,
    /// Every place that changed. Handed back to [`replace`] as `exact` with the two families
    /// swapped, it puts exactly these places back.
    pub edits: Vec<Edit>,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The places of `doc` that name `family` (any case): the font of the layers under `under` (every
/// layer: `None`), their styled ranges and, for the whole document, the text styles and the font
/// family variables.
fn find(doc: &Document, family: &str, under: Option<&[NodeId]>) -> Vec<Edit> {
    let scope: Option<BTreeSet<NodeId>> = under.map(|ids| ids.iter().flat_map(|i| doc.subtree(*i)).collect());
    let mut found = Vec::new();
    for n in doc.nodes().filter(|n| scope.as_ref().is_none_or(|s| s.contains(&n.id))) {
        let NodeKind::Text(t) = &n.kind else { continue };
        if same(&t.style.font_family, family) {
            found.push(Edit::Layer(n.id));
        }
        found.extend(t.runs.iter().enumerate().filter(|(_, r)| same(&r.style.font_family, family)).map(|(i, _)| Edit::Run(n.id, i)));
    }
    if scope.is_none() {
        for st in &doc.styles {
            if let StyleKind::Text { style, .. } = &st.kind
                && same(&style.font_family, family)
            {
                found.push(Edit::Style(st.id.clone()));
            }
        }
        let bound: BTreeSet<&String> =
            doc.nodes().filter_map(|n| n.bound.get("fontFamily")).chain(doc.styles.iter().filter_map(|s| s.bound.get("fontFamily"))).collect();
        for var in doc.variables.variables.iter().filter(|v| v.kind == VariableType::String && bound.contains(&v.id)) {
            for (mode, value) in &var.values {
                if matches!(value, VariableValue::String(s) if same(s, family)) {
                    found.push(Edit::Variable(var.id.clone(), mode.clone()));
                }
            }
        }
    }
    found
}

/// Use `with` wherever the text of `doc` names `family` (any case): the font of the layers under
/// `under` (every layer: `None`), their styled ranges and, for the whole document, the text styles
/// and the font family variables. With `exact` (the `edits` an earlier call returned) only those
/// places change, and only where they name `family` still: that is how a replacement is taken
/// back without touching what else used `with`. Auto-sizing layers are measured again.
pub fn replace(doc: &mut Document, family: &str, with: &str, under: Option<&[NodeId]>, exact: Option<&[Edit]>) -> Replaced {
    let mut edits = find(doc, family, if exact.is_some() { None } else { under });
    if let Some(exact) = exact {
        edits.retain(|e| exact.contains(e));
    }
    let before = doc.clone();
    let mut out = Replaced::default();
    for edit in &edits {
        match edit {
            Edit::Layer(id) | Edit::Run(id, _) => {
                let Some(NodeKind::Text(t)) = doc.get_mut(*id).ok().map(|n| &mut n.kind) else { continue };
                match edit {
                    Edit::Run(_, i) => {
                        if let Some(run) = t.runs.get_mut(*i) {
                            run.style.font_family = with.to_string();
                        }
                    }
                    _ => t.style.font_family = with.to_string(),
                }
                if !out.layers.contains(id) {
                    out.layers.push(*id);
                }
            }
            Edit::Style(id) => {
                if let Some(Style { kind: StyleKind::Text { style, .. }, .. }) = doc.styles.iter_mut().find(|s| &s.id == id) {
                    style.font_family = with.to_string();
                    out.styles += 1;
                }
            }
            Edit::Variable(id, mode) => {
                if let Some(var) = doc.variables.variables.iter_mut().find(|v| &v.id == id)
                    && let Some(value) = var.values.get_mut(mode)
                {
                    *value = VariableValue::String(with.to_string());
                    out.variables += 1;
                }
            }
        }
    }
    out.edits = edits;
    if !out.layers.is_empty() {
        doc.mark_dirty(out.layers.iter().copied());
        crate::normalize(doc, &before);
        out.resized = refit(doc, Some(&out.layers), None);
    }
    out
}

/// A sentence for a result: these families aren't installed, so the text is drawn and measured in
/// a stand-in font. `None` when nothing is missing.
pub fn missing_hint(missing: &[Missing]) -> Option<String> {
    if missing.is_empty() {
        return None;
    }
    let names: Vec<String> = missing.iter().map(|m| format!("\"{}\"", m.family)).collect();
    Some(format!(
        "fonts not installed here: {}. Their text is laid out and drawn in a stand-in font, so sizes and exports differ from the real fonts. Settle it with font.replace {{family, with}}, or, with a connection and downloads allowed (the user's setting in the app; for a headless run `--allow-font-downloads` or REISSBRETT_ALLOW_FONT_DOWNLOADS=1, set by whoever starts it), font.download {{family}}",
        names.join(", ")
    ))
}

/// The `missingFonts` and `fontWarning` entries of a result for `doc`, once the installed fonts are
/// indexed (before that every family would look missing). Empty when nothing is missing.
pub fn missing_note(doc: &Document) -> Option<(Vec<Value>, String)> {
    // A headless process indexes the installed fonts when the database is first asked: ask, so a
    // run that laid out no text yet doesn't see every family as missing.
    let _ = reissbrett_text::has_family("");
    if !reissbrett_text::installed_fonts_known() {
        return None;
    }
    let list = missing(doc);
    let hint = missing_hint(&list)?;
    Some((list.iter().map(|m| json!({"family": m.family, "layers": m.layers, "source": m.source})).collect(), hint))
}

fn font_replace(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "font.replace";
    let family = req_string(CMD, p, "family")?.trim().to_string();
    let with = req_string(CMD, p, "with")?.trim().to_string();
    if family.is_empty() || with.is_empty() {
        return Err(bad(CMD, "`family` and `with` are family names"));
    }
    if same(&family, &with) {
        return Err(bad(CMD, "`with` is the family itself: name another family"));
    }
    // The replacement is drawn from now on, so it has to be a font this machine has.
    if !reissbrett_text::has_family(&with) {
        return Err(bad(CMD, format!("{with} is not installed: replace with an installed family (font.installed lists them)")));
    }
    let exact = match get(p, "edits") {
        None | Some(Value::Null) => None,
        Some(Value::Array(list)) => Some(
            list.iter()
                .map(Edit::from_json)
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| bad(CMD, "`edits` are the entries a font.replace result returned"))?,
        ),
        Some(_) => return Err(bad(CMD, "`edits` is a list of the entries a font.replace result returned")),
    };
    let under = match get(p, "ids") {
        None | Some(Value::Null) => None,
        Some(_) if exact.is_some() => return Err(bad(CMD, "give `ids` or `edits`, not both")),
        Some(_) => Some(req_targets(CMD, s, p)?),
    };
    let r = replace(s.doc_mut()?, &family, &with, under.as_deref(), exact.as_deref());
    let still = s.doc().map(missing).unwrap_or_default();
    Ok(json!({
        "family": family,
        "with": with,
        "layers": r.layers,
        "styles": r.styles,
        "variables": r.variables,
        "resized": r.resized,
        "edits": r.edits.iter().map(Edit::to_json).collect::<Vec<_>>(),
        "missing": still.iter().map(|m| json!({"family": m.family, "layers": m.layers, "source": m.source})).collect::<Vec<_>>(),
    }))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![spec!(
        "font.replace",
        "Replace font",
        "{family, with, ids? (only these layers and the text in them; default: the whole document, which also takes its text styles and font family variables), edits? (the `edits` an earlier result returned: only those places change, and only where they still name `family`; call with the two families swapped to take a replacement back exactly, text styles and variables included)}  uses the installed family `with` wherever the text names `family` (any case), e.g. for a font this machine lacks, and measures auto-sizing text again. Undoable; a script of a CLI run or an agent sends it before its other steps (`reissbrett-cli run`, MCP). Also settles a family that stays downloadable later: font.download still fetches it → {family, with, layers: [ids], styles, variables, resized: [ids], edits: [places changed], missing: [{family, layers, source}] (what the document still names that isn't installed)}",
        true,
        font_replace
    )]
}
