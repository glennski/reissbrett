//! The components a handed-over screen uses, as shared definitions: one per component set or
//! component, called with props instead of copied layers. What instances change that no property
//! of the design says (a text, a shown or hidden layer, the variant of a nested instance) becomes a
//! property on a scratch copy of the document; the file itself is not touched.
//!
//! The properties come from every instance in the file, so two screens get the same definition.

use std::collections::{BTreeMap, BTreeSet};

use reissbrett_doc::{Document, NodeId, NodeKind, PropDef, Sizing};
use serde_json::{Value, json};

use crate::code_connect::owner;
use crate::codegen::CodeLang;
use crate::component_codegen::{component_type_name, usage};
use crate::components::{path_map, slot_edited};

/// Scratch-document mark on an instance wider than its component: the call is given that width.
pub(crate) const WIDTH: &str = "reissbrett.callWidth";

/// The most components one answer defines, and the most instances outside the handed-over layers
/// looked at for one of them.
const MAX_COMPONENTS: usize = 100;
const MAX_INSTANCES: usize = 2_000;

pub(crate) struct Shared {
    /// The document with the extra properties, and component names made unique.
    pub doc: Document,
    /// The components and sets used, those nested in others first.
    pub owners: Vec<NodeId>,
    /// Of `owners`, those some instance stretches or resizes: their definition fills its place.
    pub resized: BTreeSet<NodeId>,
    /// Instances under the roots with what their props cannot say.
    pub left_out: Vec<(NodeId, String)>,
}

/// The variants of a set, or a component itself.
fn variants_of(doc: &Document, id: NodeId) -> Vec<NodeId> {
    match doc.node(id) {
        Some(n) if matches!(n.kind, NodeKind::ComponentSet { .. }) => n.children.clone(),
        _ => vec![id],
    }
}

fn is_instance(doc: &Document, id: NodeId) -> bool {
    doc.node(id).is_some_and(|n| matches!(n.kind, NodeKind::Instance { .. }))
}

fn visit(doc: &Document, id: NodeId, seen: &mut BTreeSet<NodeId>, out: &mut Vec<NodeId>) {
    if seen.len() >= MAX_COMPONENTS || !seen.insert(id) {
        return;
    }
    for v in variants_of(doc, id) {
        for n in doc.subtree(v) {
            if n != v
                && is_instance(doc, n)
                && let Some(o) = owner(doc, n)
            {
                visit(doc, o, seen, out);
            }
        }
    }
    out.push(id);
}

/// Every component and set of the file gets a type name of its own (two "Button"s are `Button`
/// and `Button2`, by age), and a root that would be named like one is called a screen.
fn unique_names(doc: &mut Document, roots: &[NodeId], used: &[NodeId]) {
    let mut all: Vec<NodeId> = doc.nodes().filter(|n| owner(doc, n.id) == Some(n.id)).map(|n| n.id).collect();
    all.sort_unstable();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for id in all {
        let Some(name) = doc.node(id).map(|n| n.name.clone()) else { continue };
        let mut next = name.clone();
        let mut k = 1;
        while !taken.insert(component_type_name(&next)) {
            k += 1;
            next = format!("{name} {k}");
        }
        if next != name
            && let Some(n) = doc.node_mut(id)
        {
            n.name = next;
        }
    }
    let components: BTreeSet<String> = used.iter().filter_map(|o| doc.node(*o)).map(|n| component_type_name(&n.name)).collect();
    for root in roots {
        if let Some(name) = doc.node(*root).filter(|n| !is_instance(doc, n.id) && owner(doc, n.id).is_none()).map(|n| n.name.clone())
            && components.contains(&component_type_name(&name))
            && let Some(n) = doc.node_mut(*root)
        {
            n.name = format!("{name} screen");
        }
    }
}

/// The components under `roots` (and `roots` that are one), ready to be written once each.
pub(crate) fn prepare(doc: &Document, roots: &[NodeId]) -> Shared {
    let mut seen = BTreeSet::new();
    let mut owners = Vec::new();
    for root in roots {
        for n in doc.subtree(*root) {
            if let Some(o) = owner(doc, n)
                && (is_instance(doc, n) || n == *root)
            {
                visit(doc, o, &mut seen, &mut owners);
            }
        }
    }
    let mut shared = Shared { doc: doc.clone(), owners, resized: BTreeSet::new(), left_out: Vec::new() };
    unique_names(&mut shared.doc, roots, &shared.owners);
    let inside: BTreeSet<NodeId> = roots.iter().flat_map(|r| doc.subtree(*r)).collect();
    for o in shared.owners.clone() {
        extend(&mut shared, o, &inside);
    }
    // Past the most components, say which calls have no definition.
    for n in &inside {
        if is_instance(doc, *n)
            && let Some(o) = owner(doc, *n)
            && !seen.contains(&o)
        {
            let what = format!("{}: not defined, one answer defines at most {MAX_COMPONENTS} components", shared.name(o));
            shared.left_out.push((*n, what));
        }
    }
    shared
}

impl Shared {
    /// The type name component or set `id` is called by.
    pub fn name(&self, id: NodeId) -> String {
        self.doc.node(id).map_or_else(|| "Component".to_string(), |n| component_type_name(&n.name))
    }

    /// The import lines `code` needs for the components it calls: a connected component's own,
    /// else the shared file next to it.
    pub fn imports(&self, code: &str) -> Vec<String> {
        let calls = |name: &str| [" ", "/", ">", "\n"].iter().any(|end| code.contains(&format!("<{name}{end}")));
        let mut out: Vec<String> = Vec::new();
        for id in &self.owners {
            let line = match crate::code_connect::link(&self.doc, *id, CodeLang::React) {
                Some(l) if calls(l.name.split('.').next().unwrap_or_default()) => crate::code_connect::import_line(l, CodeLang::React),
                Some(_) => continue,
                None => {
                    let name = self.name(*id);
                    if !calls(&name) || code.contains(&format!("export function {name}(")) {
                        continue;
                    }
                    format!("import {{ {name} }} from \"./{name}\";")
                }
            };
            if !line.is_empty() && !code.contains(&line) && !out.contains(&line) {
                out.push(line);
            }
        }
        out
    }
}

/// Gives component or set `id` the properties its instances need.
fn extend(shared: &mut Shared, id: NodeId, inside: &BTreeSet<NodeId>) {
    let Some(default) = crate::component_codegen::main_of(&shared.doc, id) else { return };
    let connected = crate::code_connect::link(&shared.doc, id, CodeLang::React).is_some();
    let variants: BTreeSet<NodeId> = variants_of(&shared.doc, id).into_iter().collect();
    let defaults: BTreeMap<String, NodeId> = path_map(&shared.doc, default, false).into_iter().map(|(id, path)| (path, id)).collect();
    let mut instances: Vec<NodeId> = shared
        .doc
        .nodes()
        .filter(|n| matches!(n.kind, NodeKind::Instance { component, .. } if variants.contains(&component)))
        .map(|n| n.id)
        .collect();
    // Every instance handed over is written: the limit is for the rest of the file.
    instances.sort_unstable_by_key(|i| (!inside.contains(i), *i));
    let handed = instances.iter().filter(|i| inside.contains(i)).count();
    instances.truncate(handed.saturating_add(MAX_INSTANCES));
    instances.sort_unstable();
    // The width each instance is called with, should the definition have to fill its place.
    let mut widths: Vec<(NodeId, String)> = Vec::new();
    for i in instances {
        let doc = &shared.doc;
        let Some(root) = doc.node(i) else { continue };
        let NodeKind::Instance { component, .. } = root.kind else { continue };
        let listed = inside.contains(&i);
        let mut lost: Vec<String> = Vec::new();

        // The instance's own size and looks.
        if let Some(main) = doc.node(component) {
            let sizing = root.child_layout.sizing_h;
            match sizing {
                Sizing::Fixed => widths.push((i, format!("{}px", root.width.round()))),
                Sizing::Hug => widths.push((i, "fit-content".to_string())),
                Sizing::Fill => {}
            }
            if sizing == Sizing::Fill || (sizing == Sizing::Fixed && (root.width - main.width).abs() > 0.5) {
                shared.resized.insert(id);
            }
            if root.child_layout.sizing_v == Sizing::Fixed && (root.height - main.height).abs() > 0.5 {
                lost.push(format!("height {}", root.height.round()));
            }
        }
        let own: Vec<&str> = root
            .overrides
            .iter()
            .map(String::as_str)
            // Which variant or component it is, the call says itself.
            .filter(|g| !matches!(*g, "component" | "name" | "size" | "resizing" | "visible" | "interactions" | "exports" | "slot"))
            .collect();
        if !own.is_empty() {
            lost.push(format!("{}: {}", root.name, own.join(", ")));
        }
        let paths = path_map(doc, i, true);
        let mut stack = root.children.clone();
        // (layer of the default variant, the property field, its value in this instance)
        let mut set: Vec<(NodeId, &'static str, Value)> = Vec::new();
        while let Some(l) = stack.pop() {
            let Some(n) = doc.node(l) else { continue };
            let nested = is_instance(doc, l);
            let Some(d) = paths.get(&l).and_then(|p| defaults.get(p)).and_then(|d| doc.node(*d)) else {
                if n.visible {
                    lost.push(format!("{}: a layer the default variant does not have", n.name));
                }
                continue;
            };
            let bound = |field: &str| d.prop_refs.contains_key(field);
            if n.visible != d.visible || bound("visible") {
                set.push((d.id, "visible", json!(n.visible)));
            }
            if nested {
                if !bound("mainComponent") && usage(doc, l, CodeLang::React, 0) != usage(doc, d.id, CodeLang::React, 0) {
                    set.push((d.id, "mainComponent", json!(l.0)));
                }
                // Its own overrides are its component's to say: it is listed there.
                continue;
            }
            if let (NodeKind::Text(t), NodeKind::Text(dt)) = (&n.kind, &d.kind)
                && (t.characters != dt.characters || bound("characters"))
            {
                set.push((d.id, "characters", json!(t.characters)));
            }
            let other: Vec<&str> = n
                .overrides
                .iter()
                .map(String::as_str)
                .filter(|g| !matches!(*g, "name" | "characters" | "visible" | "size" | "resizing" | "interactions" | "exports" | "slot"))
                .collect();
            if !other.is_empty() {
                lost.push(format!("{}: {}", n.name, other.join(", ")));
            }
            if !slot_edited(doc, l) {
                stack.extend(n.children.iter().copied());
            }
        }
        for (layer, field, value) in set {
            if connected {
                // The mapping's template has the design's own properties only.
                if !shared.doc.node(layer).is_some_and(|d| d.prop_refs.contains_key(field)) {
                    let name = shared.doc.node(layer).map(|d| d.name.clone()).unwrap_or_default();
                    let what = match field {
                        "characters" => format!("the text {value}"),
                        "visible" => format!("visible {value}"),
                        _ => "another variant or content".to_string(),
                    };
                    lost.push(format!("{name}: {what} (the code connection has no property for it)"));
                }
                continue;
            }
            let Some(prop) = property(&mut shared.doc, &variants, layer, field) else { continue };
            if let Some(NodeKind::Instance { props, .. }) = shared.doc.node_mut(i).map(|n| &mut n.kind) {
                // A property the design already sets on the instance says it itself.
                props.entry(prop).or_insert(value);
            }
        }
        if listed {
            shared.left_out.extend(lost.into_iter().map(|what| (i, what)));
        }
    }
    if shared.resized.contains(&id) {
        for (i, width) in widths {
            if let Some(n) = shared.doc.node_mut(i) {
                n.plugin_data.insert(WIDTH.into(), width);
            }
        }
    }
}

/// The name of the property bound to `field` of `layer`, made and bound when there is none.
fn property(doc: &mut Document, variants: &BTreeSet<NodeId>, layer: NodeId, field: &str) -> Option<String> {
    let n = doc.node(layer)?;
    if let Some(name) = n.prop_refs.get(field) {
        return Some(name.clone());
    }
    let def = match (field, &n.kind) {
        ("visible", _) => PropDef::Boolean { default: n.visible },
        ("characters", NodeKind::Text(t)) => PropDef::Text { default: t.characters.clone() },
        // The layer itself: its call, with its own props, is the default.
        ("mainComponent", _) => PropDef::InstanceSwap { default: layer, preferred: Vec::new() },
        _ => return None,
    };
    let base = if field == "visible" { format!("show {}", n.name) } else { n.name.clone() };
    let taken = |doc: &Document, name: &str| {
        variants.iter().filter_map(|v| doc.node(*v)).any(|v| {
            matches!(&v.kind, NodeKind::Component { props, .. } if props.contains_key(name))
                || crate::components::variant_props(&v.name).contains_key(name)
        })
    };
    let mut name = base.clone();
    let mut k = 1;
    while taken(doc, &name) {
        k += 1;
        name = format!("{base} {k}");
    }
    for v in variants {
        if let Some(NodeKind::Component { props, prop_order, .. }) = doc.node_mut(*v).map(|n| &mut n.kind) {
            props.insert(name.clone(), def.clone());
            prop_order.push(name.clone());
        }
    }
    doc.node_mut(layer)?.prop_refs.insert(field.to_string(), name.clone());
    Some(name)
}
