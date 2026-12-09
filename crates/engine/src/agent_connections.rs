//! The AI agent's connections as commands (RSB-151): `agent.provider.list`, `agent.provider.set`,
//! `agent.provider.remove`, `agent.model.set`, `agent.model.favorite` and
//! `agent.openrouter.catalog`.
//!
//! The settings are the app's, not a document's: they live in `agents.json` in the settings folder
//! (API keys included), and the code that reads and writes them, `reissbrett-agent`, sits above the
//! engine. The engine owns the commands, so the CLI, the control channel and MCP dispatch them like
//! any other, and reaches that code through a [`Host`] the app installs at start-up ([`install`]).
//! Without one (the browser, a server, a library user) the commands are refused and say so.
//!
//! The key (`apiKey` of `agent.provider.set`) is a secret: no result, error or journal entry may
//! carry it. [`dispatch`] holds the host to that even when it errs (the key is blanked out of
//! messages and a result that holds it is withheld), and the journal does not keep the call
//! (`command_carries_import_bytes`).

use std::sync::{Arc, PoisonError, RwLock};

use serde_json::Value;

use crate::cmd::CommandSpec;
use crate::{EngineError, Result, bad, spec};

/// Why the host refused a call, so the engine can answer with the right kind of error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    /// The parameters are wrong or name something that is not there.
    Bad(String),
    /// Right now this is not allowed (a permission is missing); the message says how it is given.
    Disabled(String),
    /// It was allowed and failed (a damaged file, a network error).
    Failed(String),
}

/// What answers the `agent.*` commands. Installed by the app (`reissbrett`, `reissbrett-cli`); it
/// owns where `agents.json` is.
pub trait Host: Send + Sync {
    /// Run command `command` (`agent.provider.set`, …) with `params`, which may hold the API key.
    fn call(&self, command: &str, params: &Value) -> std::result::Result<Value, HostError>;
}

/// What a command says when no app installed a host.
pub const NO_HOST: &str = "the AI agent's connections are kept by the desktop app and the command-line tool; this build has none";

static HOST: RwLock<Option<Arc<dyn Host>>> = RwLock::new(None);

/// Let `host` answer the `agent.*` commands for the rest of this process, replacing an earlier one.
pub fn install(host: Arc<dyn Host>) {
    *HOST.write().unwrap_or_else(PoisonError::into_inner) = Some(host);
}

/// Take the host away again (tests).
pub fn uninstall() {
    *HOST.write().unwrap_or_else(PoisonError::into_inner) = None;
}

/// What a confined session (`--automation-read-root`/`--automation-write-root`) is told: the settings
/// file lives, with its keys, outside the folders it was given.
pub const CONFINED: &str =
    "the AI agent's connections (and their keys) are kept in the app's settings folder, outside the folders this session may use";

fn dispatch(id: &'static str, p: &Value) -> Result<Value> {
    // The host reads and writes `agents.json` itself, outside any root: a session held to folders
    // gets none of it (else it could repoint a connection and have the saved key sent elsewhere).
    if crate::file_access::current().is_some() {
        return Err(EngineError::Disabled(id.into(), CONFINED.into()));
    }
    let host = HOST.read().unwrap_or_else(PoisonError::into_inner).clone();
    let Some(host) = host else { return Err(EngineError::Disabled(id.into(), NO_HOST.into())) };
    let key = p.get("apiKey").and_then(Value::as_str).filter(|k| !k.is_empty());
    let hide = |text: String| match key {
        Some(k) => text.replace(k, "…"),
        None => text,
    };
    match host.call(id, p) {
        Ok(v) if key.is_some_and(|k| v.to_string().contains(k)) => {
            Err(EngineError::Other(format!("{id}: the result held the API key and was withheld (the setting may have been saved)")))
        }
        Ok(v) => Ok(v),
        Err(HostError::Bad(m)) => Err(bad(id, hide(m))),
        Err(HostError::Disabled(m)) => Err(EngineError::Disabled(id.into(), hide(m))),
        Err(HostError::Failed(m)) => Err(EngineError::Other(hide(m))),
    }
}

/// The `agent.*` commands.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "agent.provider.list",
            "List AI agent connections",
            "{}  the connections of the app's Agent tab, from its settings file (`agents.json`) → {providers: [{name, kind (openAiCompletions|anthropicMessages|claudeCode|codex|openCode), baseUrl, model, hasKey (whether a key is saved: the key itself is never returned), active, ready (a request can go out), openrouter, vision, contextWindow, maxTokens, reasoning, priceIn, priceOut (US dollars per million tokens), favorites, recent}], active (the name or null), presets: [names to use as `preset`], catalogAllowed (whether `agent.openrouter.catalog` may contact openrouter.ai)}. The running app shows a change at once",
            false,
            |_, p| dispatch("agent.provider.list", p)
        ),
        spec!(
            "agent.provider.set",
            "Set an AI agent connection",
            "{name? (the connection; with `preset` its default is the preset's name), preset? (Anthropic, OpenAI, OpenCode Go, OpenCode Zen, OpenRouter, DeepSeek, Ollama, LM Studio, Claude Code, Codex or OpenCode: fills in kind and baseUrl), kind? (openAiCompletions|anthropicMessages|claudeCode|codex|openCode), baseUrl? (http:// or https://, not for the command-line kinds), apiKey? (an empty string removes the saved key; never echoed, logged or journaled; not for the command-line kinds), model?, contextWindow?, maxTokens?, vision?, reasoning? (auto|low|medium|high), priceIn?, priceOut? (US dollars per million tokens), active? (true: requests go to this connection)} → {created, provider (as `agent.provider.list` shows it, with `hasKey` and no key), modelVerified?, modelNote?}: adds the connection or changes the one with this name (only what is given); the file is readable by you alone, as the Agent tab writes it. A model on an OpenRouter connection is checked against the catalog when a fresh one was read (`agent.openrouter.catalog`), otherwise it is saved unchecked and `modelVerified` says false",
            false,
            |_, p| dispatch("agent.provider.set", p)
        ),
        spec!(
            "agent.provider.remove",
            "Remove an AI agent connection",
            "{name}  removes the connection with this name, its saved key included (the active one moves to the first that is left) → {removed, active}",
            false,
            |_, p| dispatch("agent.provider.remove", p)
        ),
        spec!(
            "agent.model.set",
            "Set an AI agent model",
            "{provider? (a connection's name; default the active one), model (an id such as anthropic/claude-sonnet-5.5; empty only for a command-line connection, which then uses its own default)} → {provider, model, modelVerified, modelNote?, checks?}: on an OpenRouter connection with a fresh catalog (read by `agent.openrouter.catalog` in the last five minutes) a model the catalog doesn't list, or that can't call tools or read images where the connection needs it, is refused, and the context size and prices follow the catalog; without a fresh catalog the model is saved unchecked and `modelVerified` is false",
            false,
            |_, p| dispatch("agent.model.set", p)
        ),
        spec!(
            "agent.model.favorite",
            "Star an AI agent model",
            "{provider? (a connection's name; default the active one), model, on? (true: a favorite, false: not; without it the star is toggled)} → {provider, model, favorite, favorites}: the model picker's Favorites tab shows these",
            false,
            |_, p| dispatch("agent.model.favorite", p)
        ),
        spec!(
            "agent.openrouter.catalog",
            "List OpenRouter models",
            "{provider? (an OpenRouter connection's name; default the active one, else the first), query? (words of the name, vendor or id), tools? (true: only models that call tools), images? (true: only models that read images), minContext? (tokens), maxInputPrice?, maxOutputPrice? (US dollars per million tokens), vendor?, tab? (all|suited|favorites|recent; default all), sort? (relevance|priceIn|priceOut|context|newest), limit? (default 25, at most 200), refresh? (true: read the catalog again)} → {provider, state (ready|loading), models: [{id, name, vendor, context, maxOutput, tools, images (yes|no|unknown), priceIn, priceOut (null when the catalog states none), priceVaries, expires, favorite, recent, gone?}], matches, shown, catalogSize, ageSeconds}: reads openrouter.ai's public model list (no key is sent) only after the person allowed it: by opening the model picker of the Agent tab, or the operator starting this process with REISSBRETT_ALLOW_AGENT_CATALOG=1; otherwise it is refused and says so, and no command can allow it. The list is kept for five minutes; a slow answer comes back as state loading and is there on the next call",
            false,
            |_, p| dispatch("agent.openrouter.catalog", p)
        ),
    ]
}

#[cfg(test)]
#[path = "agent_connections_tests.rs"]
mod tests;
