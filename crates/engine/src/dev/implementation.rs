//! Whether a frame is something to build: the designer marks app screens, and the frames that only
//! help (click catalogues, prototype or documentation aids) as not to be implemented. Kept in layer
//! data like the screen size marks ([`crate::responsive`]), so the file format doesn't change. A
//! frame nobody marked is `unmarked`: that says nothing either way. Nothing is worked out from
//! names, and the development status ([`reissbrett_doc::DevStatus`]) is a different thing.

use reissbrett_doc::{Document, Node, NodeId, NodeKind};
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::params::req_targets;
use crate::{Result, Session, bad, spec};

/// Layer data key: what a frame or section is for.
pub const KEY: &str = "reissbrett.implementation";
/// An app screen: build it.
pub const SCREEN: &str = "screen";
/// A prototype or documentation helper: not for implementation.
pub const HELPER: &str = "helper";
/// Nobody said.
pub const UNMARKED: &str = "unmarked";

/// Whether a layer can be marked: frames and sections.
pub fn can_mark(kind: &NodeKind) -> bool {
    crate::responsive::can_mark(kind)
}

/// The mark `n` carries itself. Layer data can hold anything, so only the two values count.
pub fn mark_of(n: &Node) -> Option<&str> {
    n.plugin_data.get(KEY).map(String::as_str).filter(|v| [SCREEN, HELPER].contains(v))
}

/// What layer `id` is for: its own mark, else that of the nearest frame or section around it.
pub fn of(doc: &Document, id: NodeId) -> &'static str {
    std::iter::once(id)
        .chain(doc.ancestors(id))
        .filter_map(|i| doc.node(i))
        .find_map(mark_of)
        .map_or(UNMARKED, |v| if v == HELPER { HELPER } else { SCREEN })
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "dev.setImplementation";
    let ids = req_targets(cmd, s, p)?;
    let mark = match p.get("implementation") {
        None => return Err(bad(cmd, "`implementation` required: screen|helper, or null to clear")),
        Some(Value::Null) => None,
        Some(Value::String(v)) if v == SCREEN || v == HELPER => Some(v.clone()),
        Some(_) => return Err(bad(cmd, "implementation: screen|helper, or null to clear")),
    };
    let doc = s.doc_mut()?;
    for id in &ids {
        if !can_mark(&doc.get(*id)?.kind) {
            return Err(bad(cmd, format!("{id} isn't a frame or section")));
        }
    }
    for id in &ids {
        let n = doc.get_mut(*id)?;
        match &mark {
            Some(v) => {
                n.plugin_data.insert(KEY.into(), v.clone());
            }
            None => {
                n.plugin_data.remove(KEY);
            }
        }
    }
    Ok(json!({"ids": ids, "implementation": mark}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![spec!(
        "dev.setImplementation",
        "Mark for implementation",
        "{ids? (frames or sections; default the selection), implementation: screen (an app screen to build) | helper (a prototype or documentation aid, not to be built) | null (clear: unmarked)}  kept in layer data; a section's mark holds for the frames in it that have none; the development status is not changed",
        true,
        set
    )]
}
