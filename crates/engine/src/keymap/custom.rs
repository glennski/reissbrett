//! The user's own shortcuts: keys chosen in the Keyboard shortcuts panel (or with `pref.shortcut`)
//! replace a command's default keys on every platform and are kept in the preferences. The keymap
//! answers with them wherever it answers with the defaults (menus, tooltips, the canvas, the
//! control channel), so a key is still defined in one place.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError, RwLock};

use serde_json::{Value, json};

use super::{Binding, Context, Group, KEYS, NAMED, Platform, Scope, bindings, display, parse, same_mods};
use crate::cmd::CommandSpec;
use crate::params::{boolean, get, req_string, string};
use crate::{EngineError, Result, Session, bad, spec};

/// The most keys one command takes.
pub const MAX_KEYS: usize = 4;

/// The most commands the preferences keep keys for (more than there are commands).
const MAX_ENTRIES: usize = 4096;

type Table = RwLock<Vec<&'static Binding>>;

/// The bindings the user chose, one per command they changed.
#[cfg(not(test))]
static CUSTOM: Table = RwLock::new(Vec::new());

#[cfg(test)]
thread_local! {
    // Tests run side by side on threads: each keeps its own keys, so one test's rebinding never
    // reaches another's lookups.
    static CUSTOM: Table = const { RwLock::new(Vec::new()) };
}

#[cfg(not(test))]
fn with_table<R>(f: impl FnOnce(&Table) -> R) -> R {
    f(&CUSTOM)
}

#[cfg(test)]
fn with_table<R>(f: impl FnOnce(&Table) -> R) -> R {
    CUSTOM.with(f)
}

/// The user's bindings, one per command whose keys they changed (`[]` keys: they took them away).
pub fn custom() -> Vec<&'static Binding> {
    with_table(|t| t.read().unwrap_or_else(PoisonError::into_inner).clone())
}

/// Every binding in force: the user's own, then the defaults of the commands they left alone.
pub fn active() -> impl Iterator<Item = &'static Binding> {
    let custom = custom();
    let own = custom.clone();
    custom.into_iter().chain(KEYS.iter().filter(move |b| !own.iter().any(|c| c.id == b.id)))
}

/// Whether the user changed `id`'s keys.
pub fn is_custom(id: &str) -> bool {
    custom().iter().any(|c| c.id == id)
}

/// Use `keys` (the preferences' `shortcuts`: command id to its keys, `[]` for none) from now on.
/// Entries naming no command, and lists none of whose keys parse, are left out (and stay in the
/// preferences for a later version that knows them).
pub fn set_custom(keys: &BTreeMap<String, Vec<String>>) {
    let list = keys
        .iter()
        .filter_map(|(id, keys)| {
            let id = command_id(id)?;
            let mut own: Vec<String> = Vec::new();
            for k in keys.iter().filter_map(|k| canonical(k)) {
                if own.len() < MAX_KEYS && !own.contains(&k) {
                    own.push(k);
                }
            }
            (keys.is_empty() || !own.is_empty()).then(|| intern(id, &own))
        })
        .collect();
    with_table(|t| *t.write().unwrap_or_else(PoisonError::into_inner) = list);
}

/// Reads the preferences' `shortcuts` leniently: what isn't a map of lists of texts is dropped, so
/// a settings file edited by hand never costs the other preferences.
pub(crate) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<BTreeMap<String, Vec<String>>, D::Error> {
    use serde::Deserialize as _;
    let v = Value::deserialize(d)?;
    let Some(map) = v.as_object() else { return Ok(BTreeMap::new()) };
    let keys = |v: &Value| Some(v.as_array()?.iter().filter_map(|k| k.as_str().map(str::to_string)).take(MAX_KEYS).collect());
    Ok(map.iter().filter_map(|(id, v)| Some((id.clone(), keys(v)?))).take(MAX_ENTRIES).collect())
}

/// The id as the registry, the menus or the keymap spell it (`None`: no such command).
pub fn command_id(id: &str) -> Option<&'static str> {
    KEYS.iter().map(|b| b.id).chain(crate::catalog::items().map(|m| m.id)).find(|x| *x == id).or_else(|| crate::find_command(id).map(|c| c.id))
}

/// The tab a command without a default key shows in: the one most of the keys of its family
/// (`edit.`, `view.`…) are in.
fn home_group(id: &str) -> Group {
    let family = |s: &'static str| s.split('.').next().unwrap_or(s);
    let mine = id.split('.').next().unwrap_or(id);
    let count = |g: Group| KEYS.iter().filter(|b| b.group == g && family(b.id) == mine).count();
    Group::ALL.into_iter().max_by_key(|g| (count(*g), std::cmp::Reverse(*g as u8))).unwrap_or(Group::Essential)
}

/// One binding per distinct (command, keys), made once.
// shortcut: each distinct list of keys a command is given stays allocated for the process's life
// (a few hundred bytes per change in the panel); move to owned bindings if that ever matters.
fn intern(id: &'static str, keys: &[String]) -> &'static Binding {
    static MADE: Mutex<Vec<&'static Binding>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(b) = made.iter().find(|b| b.id == id && b.mac.iter().eq(keys.iter())) {
        return b;
    }
    let default = KEYS.iter().find(|b| b.id == id);
    let mac: Vec<&'static str> = keys.iter().map(|k| &*Box::leak(k.clone().into_boxed_str())).collect();
    let b: &'static Binding = Box::leak(Box::new(Binding {
        group: default.map_or_else(|| home_group(id), |d| d.group),
        id,
        label: default.map_or("", |d| d.label),
        mac: Box::leak(mac.into_boxed_slice()),
        other: &[],
        context: default.map_or(Context::Canvas, |d| d.context),
        scope: default.map_or(Scope::Any, |d| d.scope),
    }));
    made.push(b);
    b
}

/// `spec` written the way the preferences keep it: modifiers in the order `Ctrl+Alt+Shift+Cmd`,
/// then the key (`Shift+/` for `?`). `None`: not a key.
pub fn canonical(spec: &str) -> Option<String> {
    let (m, key) = parse(spec.trim())?;
    let key = match NAMED.iter().find(|n| n.eq_ignore_ascii_case(key)) {
        Some(named) => (*named).to_string(),
        None if key.chars().count() == 1 => key.to_ascii_uppercase(),
        None => key.to_string(),
    };
    let mut out = String::new();
    for (on, name) in [(m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+"), (m.cmd, "Cmd+")] {
        if on {
            out.push_str(name);
        }
    }
    out.push_str(&key);
    Some(out)
}

/// Keys the canvas keeps for moving around and the panels for focus: Escape and Tab, and the
/// arrows, Space, Enter and digits without Cmd, Ctrl or Alt (nudging, panning, placing, opacity).
pub fn reserved(spec: &str) -> bool {
    let Some((m, key)) = parse(spec) else { return false };
    let plain = !(m.cmd || m.ctrl || m.alt);
    matches!(key, "Escape" | "Tab")
        || (plain
            && (matches!(key, "Space" | "Enter" | "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown") || key.chars().all(|c| c.is_ascii_digit())))
}

fn same_chord(a: &str, b: &str, platform: Platform) -> bool {
    match (parse(a), parse(b)) {
        (Some((ma, ka)), Some((mb, kb))) => ka.eq_ignore_ascii_case(kb) && same_mods(platform, ma, mb),
        _ => false,
    }
}

fn overlap(a: Context, b: Context) -> bool {
    a == b || a == Context::Both || b == Context::Both
}

/// The other commands `spec` already runs on `platform` where `id`'s keys work (in the same
/// context and the same files: a board's key and a design file's don't clash).
pub fn holders(id: &str, spec: &str, platform: Platform) -> Vec<&'static str> {
    let (context, scope) = KEYS.iter().find(|b| b.id == id).map_or((Context::Canvas, Scope::Any), |b| (b.context, b.scope));
    let mut out = Vec::new();
    for b in active().filter(|b| b.id != id && overlap(b.context, context) && b.scope.overlaps(scope)) {
        if b.keys(platform).iter().any(|k| same_chord(k, spec, platform)) && !out.contains(&b.id) {
            out.push(b.id);
        }
    }
    out
}

/// A command's default keys on `platform`, as the preferences write them.
fn defaults(id: &str, platform: Platform) -> Vec<String> {
    KEYS.iter().filter(|b| b.id == id).flat_map(|b| b.keys(platform)).filter_map(|k| canonical(k)).collect()
}

/// Give `id` these keys in the preferences and the keymap (its defaults: the entry goes).
fn store(s: &mut Session, id: &str, keys: Vec<String>) {
    if keys == defaults(id, Platform::current()) {
        s.prefs.shortcuts.remove(id);
    } else {
        s.prefs.shortcuts.insert(id.to_string(), keys);
    }
    set_custom(&s.prefs.shortcuts);
}

/// What `pref.shortcut` answers about `id`.
fn state(id: &str) -> Value {
    let platform = Platform::current();
    let keys: Vec<String> = bindings(id, platform).filter_map(canonical).collect();
    let shown: Vec<String> = keys.iter().map(|k| display(k, platform)).collect();
    json!({"id": id, "keys": keys, "shown": shown, "default": defaults(id, platform), "custom": is_custom(id)})
}

/// The `keys` parameter: key texts, written the preferences' way, each once.
fn read_keys(v: &Value) -> Result<Vec<String>> {
    const CMD: &str = "pref.shortcut";
    let list = v.as_array().ok_or_else(|| bad(CMD, "`keys` must be a list of keys such as [\"Shift+Cmd+L\"] ([] for none)"))?;
    if list.len() > MAX_KEYS {
        return Err(bad(CMD, format!("a command takes at most {MAX_KEYS} keys")));
    }
    let mut keys = Vec::new();
    for k in list {
        let text = k.as_str().unwrap_or_default();
        let key = canonical(text).ok_or_else(|| bad(CMD, format!("`{text}` is not a key (write it like Shift+Cmd+L)")))?;
        if reserved(&key) {
            return Err(bad(
                CMD,
                format!(
                    "`{key}` stays with the canvas and the panels (Escape and Tab, and arrows, Space, Enter and digits without Cmd, Ctrl or Alt)"
                ),
            ));
        }
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// `pref.shortcut`: read, change or reset one command's keys.
fn shortcut(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "pref.shortcut";
    let asked = req_string(CMD, p, "id")?;
    let id = command_id(&asked).ok_or_else(|| bad(CMD, format!("`{asked}` is not a command")))?;
    if boolean(p, "reset") == Some(true) {
        if s.prefs.shortcuts.remove(id).is_some() {
            set_custom(&s.prefs.shortcuts);
            s.prefs_unsaved = true;
        }
        return Ok(state(id));
    }
    let Some(v) = get(p, "keys") else { return Ok(state(id)) };
    let keys = read_keys(v)?;
    let platform = Platform::current();
    let taken: Vec<(&String, Vec<&'static str>)> = keys.iter().map(|k| (k, holders(id, k, platform))).filter(|(_, h)| !h.is_empty()).collect();
    if boolean(p, "replace") != Some(true)
        && let Some((key, owners)) = taken.first()
    {
        let names: Vec<&str> = owners.iter().map(|o| active().find(|b| b.id == *o).map_or(*o, |b| b.title().trim_end_matches('…'))).collect();
        return Err(bad(CMD, format!("`{key}` is the shortcut of {}; pass replace: true to take it from them", names.join(", "))));
    }
    for (key, owners) in &taken {
        for owner in owners {
            let left: Vec<String> = bindings(owner, platform).filter(|k| !same_chord(k, key, platform)).filter_map(canonical).collect();
            store(s, owner, left);
        }
    }
    store(s, id, keys);
    s.prefs_unsaved = true;
    Ok(state(id))
}

/// The most bytes of a shortcuts file read (a few hundred commands take a few tens of KiB).
const MAX_FILE: u64 = 1024 * 1024;

/// What a shortcuts file says about itself.
const FILE_FORMAT: &str = "reissbrett-shortcuts";

/// `pref.shortcutsExport`: the user's own keys as a file's text (or written to `path`).
fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let count = s.prefs.shortcuts.len();
    let file = json!({"format": FILE_FORMAT, "version": 1, "shortcuts": s.prefs.shortcuts});
    let text = serde_json::to_string_pretty(&file).map_err(|e| EngineError::Other(e.to_string()))?;
    match string(p, "path") {
        Some(path) => {
            crate::cmd::file::write(&path, text.as_bytes())?;
            Ok(json!({"path": path, "count": count}))
        }
        None => Ok(json!({"text": text, "count": count})),
    }
}

/// The map of command id to keys a shortcuts file or parameter holds: the file as `export` writes
/// it (`shortcuts` beside a `format`), or the bare map.
fn read_map(p: &Value) -> Result<serde_json::Map<String, Value>> {
    const CMD: &str = "pref.shortcutsImport";
    let parsed: Value = if let Some(path) = string(p, "path") {
        let bytes = crate::cmd::file::read_capped(&path, MAX_FILE)?;
        serde_json::from_slice(&bytes).map_err(|e| bad(CMD, format!("{path} is not a shortcuts file: {e}")))?
    } else if let Some(data) = string(p, "data") {
        use base64::Engine as _;
        if data.len() as u64 > MAX_FILE * 2 {
            return Err(bad(CMD, "the file is larger than a shortcuts file can be"));
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).map_err(|_| bad(CMD, "`data` is not base64"))?;
        serde_json::from_slice(&bytes).map_err(|e| bad(CMD, format!("not a shortcuts file: {e}")))?
    } else {
        match get(p, "shortcuts") {
            Some(Value::String(text)) => serde_json::from_str(text).map_err(|e| bad(CMD, format!("`shortcuts` is not JSON: {e}")))?,
            Some(v @ Value::Object(_)) => v.clone(),
            _ => return Err(bad(CMD, "pass `path` (a shortcuts file), `data` (its contents as base64) or `shortcuts` (the map, or its JSON text)")),
        }
    };
    let Value::Object(top) = parsed else { return Err(bad(CMD, "a shortcuts file is a JSON object of command ids to lists of keys")) };
    let map = match top.get("shortcuts") {
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err(bad(CMD, "`shortcuts` must be an object of command ids to lists of keys")),
        None if top.contains_key("format") => return Err(bad(CMD, "the file has no `shortcuts`")),
        None => top,
    };
    if map.len() > MAX_ENTRIES {
        return Err(bad(CMD, format!("more than {MAX_ENTRIES} commands")));
    }
    Ok(map)
}

/// One entry an import left out: `code` says why, `detail` in English.
fn skip(id: &str, code: &str, detail: String, key: Option<&str>, holders: &[&str]) -> Value {
    let mut v = json!({"id": id, "code": code, "detail": detail});
    if let Some(k) = key {
        v["key"] = json!(k);
    }
    if !holders.is_empty() {
        v["holders"] = json!(holders);
    }
    v
}

/// The keys of one imported entry, written the preferences' way and each once; or why the entry is
/// left out.
fn read_entry(id: &str, v: &Value) -> std::result::Result<Vec<String>, Value> {
    let Some(list) = v.as_array() else {
        return Err(skip(id, "not-a-list", "the keys must be a list of key texts".into(), None, &[]));
    };
    if list.len() > MAX_KEYS {
        return Err(skip(id, "too-many-keys", format!("a command takes at most {MAX_KEYS} keys"), None, &[]));
    }
    let mut keys: Vec<String> = Vec::new();
    for k in list {
        let text = k.as_str().unwrap_or_default();
        let Some(key) = canonical(text) else {
            return Err(skip(id, "invalid-key", format!("`{text}` is not a key"), Some(text), &[]));
        };
        if reserved(&key) {
            return Err(skip(id, "reserved-key", format!("`{key}` stays with the canvas and the panels"), Some(key.as_str()), &[]));
        }
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// `pref.shortcutsImport`: read a shortcuts file in. A command in the file gets its keys; a command
/// not in it keeps its own; an entry that names no command, holds no key, or wants a key another
/// command keeps is left out and reported, and its command keeps what it had.
fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let map = read_map(p)?;
    let platform = Platform::current();
    let total = map.len();
    let mut skipped: Vec<Value> = Vec::new();
    let mut pending: Vec<(&'static str, Vec<String>)> = Vec::new();
    for (asked, v) in &map {
        let Some(id) = command_id(asked) else {
            skipped.push(skip(asked, "unknown-command", format!("`{asked}` is not a command"), None, &[]));
            continue;
        };
        match read_entry(asked, v) {
            Ok(keys) => pending.push((id, keys)),
            Err(why) => skipped.push(why),
        }
    }
    // A command that wants a key another command in the file is giving up goes after it: entries
    // that cannot go yet wait for the next round, and what never can is left out as taken.
    let mut applied = 0usize;
    loop {
        let before = pending.len();
        let mut waiting = Vec::new();
        for (id, keys) in pending {
            if keys.iter().any(|k| !holders(id, k, platform).is_empty()) {
                waiting.push((id, keys));
            } else {
                store(s, id, keys);
                applied += 1;
            }
        }
        pending = waiting;
        if pending.is_empty() || pending.len() == before {
            break;
        }
    }
    for (id, keys) in pending {
        if let Some((key, owners)) = keys.iter().map(|k| (k, holders(id, k, platform))).find(|(_, h)| !h.is_empty()) {
            let names: Vec<&str> = owners.iter().map(|o| active().find(|b| b.id == *o).map_or(*o, |b| b.title().trim_end_matches('…'))).collect();
            skipped.push(skip(id, "key-taken", format!("`{key}` is the shortcut of {}", names.join(", ")), Some(key.as_str()), &owners));
        }
    }
    s.prefs_unsaved |= applied > 0;
    Ok(json!({"applied": applied, "skipped": skipped, "total": total}))
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "pref.shortcutsExport",
            "Save shortcuts",
            "{path? (write the file there)}  the keys the user changed, as a shortcuts file (JSON: `format`, `version`, `shortcuts`: command id to its keys in the keymap's notation) → {text, count}, or {path, count} when written",
            false,
            export
        ),
        spec!(
            "pref.shortcutsImport",
            "Load shortcuts",
            "{path? (a shortcuts file of at most 1 MiB), data? (its contents as base64), shortcuts? (the map of command id to keys, or the file's JSON text)}  every command in the file gets its keys, the others keep theirs → {applied, skipped: [{id, code (unknown-command | not-a-list | too-many-keys | invalid-key | reserved-key | key-taken), detail, key?, holders?}], total}: an entry that names no command, holds something that is not a key, or wants a key another command keeps is left out and reported, and its command keeps what it had; kept in the preferences",
            false,
            import
        ),
        spec!(
            "pref.shortcut",
            "Change a shortcut",
            "{id (a command id), keys? ([\"Shift+Cmd+L\"]: the command's keys from now on, in the keymap's notation where Cmd is Ctrl on Windows and Linux; []: none), reset? (true: back to its default keys), replace? (true: a key another command has is taken from it; without it such a key is refused and the error names the command)} → {id, keys, shown (as this platform writes them), default, custom}: kept in the preferences; menus, tooltips and the canvas use the new keys at once. Neither keys nor reset: just read them",
            false,
            shortcut
        ),
        spec!(
            "pref.shortcutsReset",
            "Reset all shortcuts",
            "{}  every command back to its default keys → {reset (how many had their own)}",
            false,
            |s, _| {
                let reset = std::mem::take(&mut s.prefs.shortcuts).len();
                set_custom(&s.prefs.shortcuts);
                s.prefs_unsaved |= reset > 0;
                Ok(json!({"reset": reset}))
            }
        ),
    ]
}
