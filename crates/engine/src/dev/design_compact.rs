//! The compact form of the design context (`compact: true`): only the settings that take effect,
//! variables as the values they resolve to, and a repeated component once, its instances as what
//! differs from it.

use std::collections::{BTreeMap, BTreeSet};

use reissbrett_doc::{CollectionId, Document, LayoutMode, ModeId, Node, NodeId, NodeKind};
use serde_json::{Map, Value, json};

use crate::{Result, bad};

/// The sections of a layer that are compared key by key.
const SECTIONS: [&str; 3] = ["explicit", "derived", "tokens"];

/// Drops the auto layout settings that do nothing in the frame's mode.
pub(crate) fn effective_layout(n: &Node, explicit: &mut Map<String, Value>) {
    let (Some(al), Some(layout)) = (&n.layout, explicit.get_mut("layout").and_then(Value::as_object_mut)) else { return };
    let mut drop: Vec<&str> = Vec::new();
    if al.mode == LayoutMode::Grid {
        drop.extend(["wrap", "contentAlign"]);
    } else {
        drop.extend(["gridColumns", "gridRows", "columnTracks", "rowTracks"]);
        if !al.wrap {
            drop.extend(["crossGap", "contentAlign"]);
        }
    }
    if !n.has_visible_stroke() {
        drop.push("strokesIncluded");
    }
    for key in drop {
        layout.remove(key);
    }
}

/// What the compact form leaves out and how to read it.
pub(crate) fn explanation(bounds: bool, derived: bool, aliases: bool) -> Value {
    let mut omitted = vec!["auto layout settings without effect in the frame's mode", "variable descriptions"];
    if !bounds {
        omitted.push("absoluteBounds (absoluteBounds: true adds them)");
    }
    if derived {
        omitted.push("derived x and y of layers in an auto layout: the layout places them");
    } else {
        omitted.push("derived sizes and positions (derived: true adds them)");
    }
    if !aliases {
        omitted.push("alias chains of variables (aliases: true adds them)");
    }
    json!({
        "coordinates": "x and y are relative to the parent layer",
        "omitted": omitted,
        "instances": "an instance with instanceOf is that entry of definitions: drop the keys its unset lists, lay its explicit, derived and tokens over it, then apply each of its overrides to the definition layer it names; layers maps definition layer ids to the instance's",
    })
}

/// The ids of the instances in the tree that are complete and built from a definition's layers.
fn instances(doc: &Document, v: &Value, out: &mut BTreeMap<NodeId, usize>) {
    if let Some(component) = candidate(doc, v) {
        *out.entry(component).or_default() += 1;
    }
    for c in children(v) {
        instances(doc, c, out);
    }
}

fn children(v: &Value) -> &[Value] {
    v.get("children").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// Whether nothing under `v` was left out.
fn complete(v: &Value) -> bool {
    v.get("childCount").is_none() && children(v).iter().all(complete)
}

/// The main component of `v`, if `v` is an instance that can be given as a reference to it.
fn candidate(doc: &Document, v: &Value) -> Option<NodeId> {
    let id = v.get("id").and_then(crate::params::id_of)?;
    match doc.node(id)?.kind {
        NodeKind::Instance { component, .. } if v.get("code").is_none() && complete(v) && doc.contains(component) => Some(component),
        _ => None,
    }
}

/// The components that two or more of the instances in `nodes` are built from.
pub(crate) fn repeated(doc: &Document, nodes: &[Value]) -> Vec<NodeId> {
    let mut found = BTreeMap::new();
    for n in nodes {
        instances(doc, n, &mut found);
    }
    found.into_iter().filter(|(_, count)| *count > 1).map(|(id, _)| id).collect()
}

/// A main component's tree as a definition: where it lies on the canvas and what `components`
/// already says are not part of it.
pub(crate) fn definition(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.remove("implementation");
        o.remove("devStatus");
        for (section, keys) in
            [("explicit", &["x", "y", "description", "componentPropertyDefinitions"][..]), ("derived", &["x", "y", "absoluteBounds"][..])]
        {
            if let Some(s) = o.get_mut(section).and_then(Value::as_object_mut) {
                for key in keys {
                    s.remove(*key);
                }
                if s.is_empty() {
                    o.remove(section);
                }
            }
        }
    }
    v
}

/// What `layer` changes against `base`, written into `out`: the keys with another value, the keys
/// it doesn't have (`unset`), and its `unsupported` list if that differs.
fn changes(base: &Value, layer: &Value, out: &mut Map<String, Value>) {
    let empty = Map::new();
    let mut unset = Map::new();
    for section in SECTIONS {
        let was = base.get(section).and_then(Value::as_object).unwrap_or(&empty);
        let is = layer.get(section).and_then(Value::as_object).unwrap_or(&empty);
        let new: Map<String, Value> = is.iter().filter(|(k, v)| was.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !new.is_empty() {
            out.insert(section.into(), Value::Object(new));
        }
        let gone: Vec<&String> = was.keys().filter(|k| !is.contains_key(*k)).collect();
        if !gone.is_empty() {
            unset.insert(section.into(), json!(gone));
        }
    }
    if !unset.is_empty() {
        out.insert("unset".into(), Value::Object(unset));
    }
    if base.get("unsupported") != layer.get("unsupported") {
        out.insert("unsupported".into(), layer.get("unsupported").cloned().unwrap_or_else(|| json!([])));
    }
}

/// The layers of an instance against those of its definition: `layers` gets their ids, `overrides`
/// what differs. A layer whose children aren't the definition's (a swap, slot content) lists them.
fn overlay(
    doc: &Document,
    base: &Value,
    layer: &mut Value,
    path: &str,
    layers: &mut Map<String, Value>,
    overrides: &mut Vec<Value>,
    definitions: &Map<String, Value>,
) {
    let paired = children(base).len() == children(layer).len()
        && children(base).iter().zip(children(layer)).all(|(b, l)| {
            let source = l.get("id").and_then(crate::params::id_of).and_then(|id| doc.node(id)).and_then(|n| n.source);
            source.is_some() && source == b.get("id").and_then(crate::params::id_of)
        });
    if !paired {
        let mut own = children(layer).to_vec();
        for c in &mut own {
            reference(doc, c, definitions);
        }
        overrides.push(json!({"layer": base.get("id"), "path": path, "children": own}));
        return;
    }
    let Some(own) = layer.get_mut("children").and_then(Value::as_array_mut) else { return };
    for (b, l) in children(base).iter().zip(own) {
        let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
        let path = if path.is_empty() { name.to_string() } else { format!("{path}/{name}") };
        if let (Some(from), Some(to)) = (b.get("id"), l.get("id")) {
            layers.insert(from.to_string(), to.clone());
        }
        let mut entry = Map::new();
        changes(b, l, &mut entry);
        if !entry.is_empty() {
            let mut full = Map::from_iter([("layer".to_string(), b.get("id").cloned().unwrap_or(Value::Null)), ("path".to_string(), json!(path))]);
            full.extend(entry);
            overrides.push(Value::Object(full));
        }
        overlay(doc, b, l, &path, layers, overrides, definitions);
    }
}

/// Replaces every instance of a defined component, `v` or under it, by a reference.
pub(crate) fn reference(doc: &Document, v: &mut Value, definitions: &Map<String, Value>) {
    let found = candidate(doc, v).and_then(|c| definitions.get(&c.to_string()).map(|d| (c, d)));
    let Some((component, base)) = found else {
        if let Some(own) = v.get_mut("children").and_then(Value::as_array_mut) {
            for c in own {
                reference(doc, c, definitions);
            }
        }
        return;
    };
    let Some(id) = v.get("id").and_then(crate::params::id_of) else { return };
    let mut entry = Map::new();
    for key in ["id", "name", "type", "implementation", "devStatus"] {
        if let Some(x) = v.get(key) {
            entry.insert(key.into(), x.clone());
        }
    }
    entry.insert("instanceOf".into(), json!(component));
    // Every property with the value this instance has, variants included.
    let properties: Map<String, Value> = crate::cmd::component::describe_props(doc, id)["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["type"] != "slot")
        .filter_map(|p| Some((p["name"].as_str()?.to_string(), p.get("value")?.clone())))
        .collect();
    if !properties.is_empty() {
        entry.insert("properties".into(), Value::Object(properties));
    }
    // Said by instanceOf and properties.
    if let Some(explicit) = v.get_mut("explicit").and_then(Value::as_object_mut) {
        for key in ["mainComponent", "mainComponentName", "componentProperties"] {
            explicit.remove(key);
        }
    }
    changes(base, v, &mut entry);
    let (mut layers, mut overrides) = (Map::new(), Vec::new());
    overlay(doc, base, v, "", &mut layers, &mut overrides, definitions);
    if !layers.is_empty() {
        entry.insert("layers".into(), Value::Object(layers));
    }
    if !overrides.is_empty() {
        entry.insert("overrides".into(), Value::Array(overrides));
    }
    *v = Value::Object(entry);
}

/// One choice of a mode per collection.
type Modes = BTreeMap<CollectionId, ModeId>;

/// The modes to resolve variables in: the ones asked for by name or id, or else the ones in effect
/// on the layers that use a variable or a style.
pub(crate) fn mode_sets(doc: &Document, asked: Option<&[String]>, placed: &BTreeSet<NodeId>) -> Result<Vec<Modes>> {
    let store = &doc.variables;
    let mut out: Vec<Modes> = Vec::new();
    if let Some(asked) = asked {
        let mut first = Modes::new();
        let mut further: Vec<(CollectionId, ModeId)> = Vec::new();
        for name in asked {
            let mut known = false;
            for c in &store.collections {
                if let Some(m) = c.modes.iter().find(|m| m.id == *name || m.name == *name) {
                    known = true;
                    if first.get(&c.id).is_some_and(|x| *x != m.id) {
                        further.push((c.id.clone(), m.id.clone()));
                    } else {
                        first.insert(c.id.clone(), m.id.clone());
                    }
                }
            }
            if !known {
                let names: BTreeSet<&str> = store.collections.iter().flat_map(|c| &c.modes).map(|m| m.name.as_str()).collect();
                let names = names.into_iter().collect::<Vec<_>>().join(", ");
                return Err(bad("inspect.designContext", format!("modes: no mode `{name}`; the file has: {names}")));
            }
        }
        out.push(first.clone());
        for (collection, mode) in further {
            let mut set = first.clone();
            set.insert(collection, mode);
            out.push(set);
        }
    } else {
        for n in placed.iter().filter_map(|id| doc.node(*id)) {
            if n.bound.is_empty() && n.styles.is_empty() && !matches!(n.kind, NodeKind::Text(_)) {
                continue;
            }
            let set = doc.modes_for(n.id);
            if !out.contains(&set) {
                out.push(set);
            }
        }
    }
    if out.is_empty() {
        out.push(Modes::new());
    }
    Ok(out)
}

/// Where one mode gives several values (an alias into another collection), says in which modes
/// of the others each holds.
fn tell_apart(doc: &Document, own: &str, modes: Vec<(Value, &Modes)>) -> Vec<Value> {
    let labels: Vec<Value> = modes.iter().map(|(e, _)| e["mode"].clone()).collect();
    modes
        .into_iter()
        .map(|(mut entry, set)| {
            if labels.iter().filter(|l| **l == entry["mode"]).count() > 1 {
                let others: Map<String, Value> = set
                    .iter()
                    .filter(|(c, _)| c.as_str() != own)
                    .filter_map(|(c, m)| {
                        let collection = doc.variables.collection_by_id(c)?;
                        Some((collection.name.clone(), json!(collection.mode_by_id(m)?.name)))
                    })
                    .collect();
                entry["in"] = Value::Object(others);
            }
            entry
        })
        .collect()
}

/// `ids`' variables as the values they have in `sets`; with `aliases`, also what is stored.
pub(crate) fn variables(doc: &Document, ids: &BTreeSet<String>, sets: &[Modes], aliases: bool, missing: &mut Vec<Value>) -> Value {
    let store = &doc.variables;
    let mut out = Map::new();
    for id in ids {
        let Some(var) = store.variables.iter().find(|v| v.id == *id) else {
            missing.push(json!({"what": "variable", "id": id, "why": "a layer is bound to it, but it isn't in this file"}));
            continue;
        };
        let collection = store.collection_by_id(&var.collection);
        // Each value once, with the first set of modes that gives it.
        let mut modes: Vec<(Value, &Modes)> = Vec::new();
        let mut unresolved = false;
        for set in sets {
            let own = collection.and_then(|c| {
                let chosen = set.get(&c.id).and_then(|m| c.modes.iter().find(|x| x.id == *m));
                chosen.or_else(|| c.default_mode().and_then(|d| c.modes.iter().find(|x| x.id == *d)))
            });
            let resolved = store.resolve(id, set);
            unresolved |= resolved.is_none();
            let mut entry = json!({"mode": own.map(|m| m.name.as_str()), "resolved": resolved.as_ref().map(super::design_context::value_json)});
            if resolved.is_none() {
                entry["unresolved"] = json!(true);
            }
            if aliases {
                entry["value"] = json!(own.and_then(|m| var.values.get(&m.id)).map(super::design_context::value_json));
            }
            if !modes.iter().any(|(e, _)| *e == entry) {
                modes.push((entry, set));
            }
        }
        let modes = tell_apart(doc, &var.collection, modes);
        if unresolved {
            missing.push(
                json!({"what": "variable value", "id": id, "why": "it resolves to no value: an alias of a variable that isn't there, or a cycle"}),
            );
        }
        let mut v = json!({"name": var.name, "collection": collection.map(|c| c.name.as_str()), "type": var.kind, "modes": modes});
        if !var.code_syntax.is_empty() {
            v["codeSyntax"] = json!(var.code_syntax);
        }
        out.insert(id.clone(), v);
    }
    Value::Object(out)
}
