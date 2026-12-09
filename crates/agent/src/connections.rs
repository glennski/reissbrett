//! The agent's connections for the `agent.*` commands (RSB-151): what a script, the CLI or an MCP
//! client can do to `agents.json` without the Agent tab, so an agent can set up another one and the
//! running app shows it.
//!
//! The engine owns the commands ([`reissbrett_engine::agent_connections`]); this is the host the
//! apps install for them. It reads and writes the same file the Agent tab does, readable by the
//! user alone, and answers with views that never hold a key. Rules it keeps:
//!
//! - A key comes in with `apiKey` and goes only to the file. No result, error or log line carries
//!   it; a connection is shown with `hasKey`.
//! - A damaged file is reported and left alone, never overwritten.
//! - OpenRouter's public model list is read only after the person allowed it
//!   ([`Connections::catalog_allowed`]): by using the model picker (the app records that in the
//!   file), or the operator of this process ([`allow_catalog_for_process`],
//!   [`ALLOW_CATALOG_ENV`]). No command gives that permission, and none changes the file's
//!   `catalogConsent`.
//! - A model is checked against the catalog only when a fresh one was read; otherwise it is saved
//!   and the answer says it was not checked.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use reissbrett_engine::agent_connections::{Host, HostError};
use serde_json::{Value, json};

use crate::config::{AgentsFile, ApiKind, PRESETS, Provider, Reasoning, SUBSCRIPTIONS};
use crate::openrouter::{self, CATALOG_TTL, CatalogModel, Fitness, Item, Library, Query, Requirements, Sort, Support, Tab};

/// The environment variable with which whoever starts a process (the CLI, the MCP server, a
/// container) lets its `agent.openrouter.catalog` read OpenRouter's public model list: `1`, `true`,
/// `yes` or `on`.
pub const ALLOW_CATALOG_ENV: &str = "REISSBRETT_ALLOW_AGENT_CATALOG";

/// The operator allowed the catalog for this process.
static PROCESS_OPT_IN: AtomicBool = AtomicBool::new(false);

/// Allow reading the catalog for the rest of this process. For the process's operator; no command
/// calls it.
pub fn allow_catalog_for_process() {
    PROCESS_OPT_IN.store(true, Ordering::Relaxed);
}

fn env_allows(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on" | "y" | "t"))
}

/// What a refusal for the missing permission says.
pub const NO_CONSENT: &str = "reading OpenRouter's model list needs the person's permission, and no command can give it: they give it by opening the model picker in the Agent tab once, or whoever starts this process sets REISSBRETT_ALLOW_AGENT_CATALOG=1";

/// How long a catalog request is waited for before the call answers `loading` (the request goes on).
const WAIT: Duration = Duration::from_secs(4);
/// Rows a catalog answer has unless `limit` says otherwise, and at most.
const DEFAULT_LIMIT: usize = 25;
const MAX_LIMIT: usize = 200;

type Reply = Result<Value, HostError>;
type Outcome = Result<Vec<CatalogModel>, String>;
type Fetch = Arc<dyn Fn(&str) -> Outcome + Send + Sync>;
/// The catalog as read, and how old it is.
type CatalogRead = (Arc<Vec<CatalogModel>>, Duration);

fn bad(message: impl Into<String>) -> HostError {
    HostError::Bad(message.into())
}

/// The catalog this process read, and the request that is reading a new one.
#[derive(Default)]
struct Catalog {
    loaded: Option<(Instant, Arc<Vec<CatalogModel>>)>,
    pending: Option<Receiver<Outcome>>,
}

impl Catalog {
    /// The list, when it was read within [`CATALOG_TTL`], with its age.
    fn fresh(&self) -> Option<(Arc<Vec<CatalogModel>>, Duration)> {
        let (at, models) = self.loaded.as_ref()?;
        (at.elapsed() <= CATALOG_TTL).then(|| (models.clone(), at.elapsed()))
    }

    fn settle(&mut self, outcome: Outcome) -> Result<(), HostError> {
        self.pending = None;
        let models = outcome.map_err(HostError::Failed)?;
        self.loaded = Some((Instant::now(), Arc::new(models)));
        Ok(())
    }
}

/// The settings file and what the commands need around it.
pub struct Connections {
    path: PathBuf,
    fetch: Fetch,
    wake: Arc<dyn Fn() + Send + Sync>,
    wait: Duration,
    /// One change at a time: load, edit and save are one step.
    write: Mutex<()>,
    catalog: Mutex<Catalog>,
}

impl Connections {
    /// The connections kept in `path` (`agents.json`).
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            fetch: Arc::new(|base: &str| openrouter::fetch_catalog(base)),
            wake: Arc::new(|| {}),
            wait: WAIT,
            write: Mutex::new(()),
            catalog: Mutex::new(Catalog::default()),
        }
    }

    /// Call `wake` after the file changed, so an idle window reads it.
    pub fn with_wake(mut self, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        self.wake = wake;
        self
    }

    /// Read the catalog with `fetch` (given the connection's base URL) instead of the network.
    pub fn with_fetch(mut self, fetch: impl Fn(&str) -> Outcome + Send + Sync + 'static) -> Self {
        self.fetch = Arc::new(fetch);
        self
    }

    /// Wait this long for a catalog request before answering `loading`.
    pub fn with_wait(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }

    /// Whether the person (or the operator of this process) allowed reading the catalog.
    pub fn catalog_allowed(&self, file: &AgentsFile) -> bool {
        file.catalog_consent || PROCESS_OPT_IN.load(Ordering::Relaxed) || env_allows(std::env::var(ALLOW_CATALOG_ENV).ok().as_deref())
    }

    fn writing(&self) -> MutexGuard<'_, ()> {
        self.write.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn catalog(&self) -> MutexGuard<'_, Catalog> {
        self.catalog.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The file, or why it can't be used: a damaged one is never replaced.
    fn load(&self) -> Result<AgentsFile, HostError> {
        match AgentsFile::load(Some(&self.path)) {
            (file, None) => Ok(file),
            (_, Some(why)) => Err(HostError::Failed(why)),
        }
    }

    fn save(&self, file: &AgentsFile) -> Result<(), HostError> {
        file.save(Some(&self.path)).map_err(HostError::Failed)?;
        (self.wake)();
        Ok(())
    }

    // ---- agent.provider.list -------------------------------------------------------------

    fn list(&self) -> Reply {
        let file = self.load()?;
        let active = active_index(&file);
        let providers: Vec<Value> = file.providers.iter().enumerate().map(|(i, p)| provider_view(p, i == active)).collect();
        let presets: Vec<&str> = PRESETS.iter().map(|p| p.name).chain(SUBSCRIPTIONS.iter().map(|c| c.name)).collect();
        Ok(json!({
            "providers": providers,
            "active": file.providers.get(active).map(|p| p.name.clone()),
            "presets": presets,
            "catalogAllowed": self.catalog_allowed(&file),
        }))
    }

    // ---- agent.provider.set --------------------------------------------------------------

    fn set_provider(&self, p: &Value) -> Reply {
        let wanted = Wanted::read(p)?;
        let _one = self.writing();
        let mut file = self.load()?;
        let existing = find(&file, &wanted.name);
        let mut provider = match existing.and_then(|i| file.providers.get(i)) {
            Some(p) => p.clone(),
            None => wanted.new_provider()?,
        };
        wanted.apply(&mut provider)?;
        let check = match &wanted.model {
            Some(model) => {
                let check = self.apply_model(&mut provider, model)?;
                wanted.apply_values(&mut provider);
                Some(check)
            }
            None => None,
        };
        let view_of = provider.clone();
        let index = match existing {
            Some(i) => {
                if let Some(slot) = file.providers.get_mut(i) {
                    *slot = provider;
                }
                i
            }
            None => {
                file.providers.push(provider);
                file.providers.len() - 1
            }
        };
        if wanted.active == Some(true) {
            file.active = index;
        }
        self.save(&file)?;
        let mut out = json!({"created": existing.is_none(), "provider": provider_view(&view_of, index == active_index(&file))});
        if let Some(check) = check {
            check.add_to(&mut out);
        }
        Ok(out)
    }

    // ---- agent.provider.remove -----------------------------------------------------------

    fn remove(&self, p: &Value) -> Reply {
        let name = text(p, "name")?.filter(|n| !n.is_empty()).ok_or_else(|| bad("`name` says which connection to remove"))?;
        let _one = self.writing();
        let mut file = self.load()?;
        let index = find(&file, &name).ok_or_else(|| no_connection(&name))?;
        let was_active = active_index(&file) == index;
        let removed = file.providers.remove(index);
        if file.providers.is_empty() || was_active {
            file.active = 0;
        } else if file.active > index {
            file.active -= 1;
        }
        self.save(&file)?;
        Ok(json!({"removed": removed.name, "active": file.providers.get(active_index(&file)).map(|p| p.name.clone())}))
    }

    // ---- agent.model.set -----------------------------------------------------------------

    fn set_model(&self, p: &Value) -> Reply {
        let model = text(p, "model")?.ok_or_else(|| bad("`model` is the model's id (empty only for a command-line connection)"))?;
        let _one = self.writing();
        let mut file = self.load()?;
        let index = target(&file, p)?;
        let Some(provider) = file.providers.get_mut(index) else { return Err(bad("no connection")) };
        let check = self.apply_model(provider, &model)?;
        let name = provider.name.clone();
        self.save(&file)?;
        let mut out = json!({"provider": name, "model": model});
        check.add_to(&mut out);
        Ok(out)
    }

    /// Make `model` the connection's model. On an OpenRouter connection with a fresh catalog the
    /// catalog decides whether it may be used and its limits and prices are taken over; otherwise
    /// it is kept as given and the check says so.
    fn apply_model(&self, provider: &mut Provider, model: &str) -> Result<ModelCheck, HostError> {
        if model.is_empty() {
            if !provider.kind.is_cli() {
                return Err(bad("`model` is empty: only a command-line connection can use its own default model"));
            }
            provider.model.clear();
            return Ok(ModelCheck { verified: false, note: Some("the program's own default model is used".into()) });
        }
        let on_openrouter = openrouter::is_openrouter(provider);
        let fresh = if on_openrouter { self.catalog().fresh().map(|(models, _)| models) } else { None };
        if let Some(models) = fresh {
            let fit = openrouter::fitness(&models, model, provider.vision);
            if fit.blocks() {
                return Err(bad(refusal(fit, model)));
            }
            if let Some(found) = models.iter().find(|m| m.id == model) {
                openrouter::adopt(provider, found);
                return Ok(ModelCheck { verified: true, note: unstated(fit) });
            }
        }
        provider.model = model.to_string();
        if !provider.models.iter().any(|m| m == model) {
            provider.models.insert(0, model.to_string());
        }
        openrouter::remember(&mut provider.recent, model);
        let note = if on_openrouter {
            "not checked against OpenRouter's catalog: none was read in the last five minutes (`agent.openrouter.catalog` reads it)"
        } else {
            "this connection has no catalog to check the model against"
        };
        Ok(ModelCheck { verified: false, note: Some(note.into()) })
    }

    // ---- agent.model.favorite ------------------------------------------------------------

    fn favorite(&self, p: &Value) -> Reply {
        let model = text(p, "model")?.filter(|m| !m.is_empty()).ok_or_else(|| bad("`model` is the model's id"))?;
        let on = flag(p, "on")?;
        let _one = self.writing();
        let mut file = self.load()?;
        let index = target(&file, p)?;
        let Some(provider) = file.providers.get_mut(index) else { return Err(bad("no connection")) };
        let favorite = match on {
            None => openrouter::toggle_favorite(&mut provider.favorites, &model),
            Some(true) => {
                if !provider.favorites.contains(&model) {
                    provider.favorites.push(model.clone());
                }
                true
            }
            Some(false) => {
                provider.favorites.retain(|f| *f != model);
                false
            }
        };
        let out = json!({"provider": provider.name, "model": model, "favorite": favorite, "favorites": provider.favorites});
        self.save(&file)?;
        Ok(out)
    }

    // ---- agent.openrouter.catalog --------------------------------------------------------

    fn catalog_rows(&self, p: &Value) -> Reply {
        let ask = CatalogAsk::read(p)?;
        let file = self.load()?;
        let index = openrouter_connection(&file, p)?;
        let Some(provider) = file.providers.get(index) else { return Err(bad("no connection")) };
        if !provider.base_url.starts_with("https://") {
            return Err(bad("an OpenRouter connection's address must be https://"));
        }
        let allowed = self.catalog_allowed(&file);
        let Some((models, age)) = self.read_catalog(&provider.base_url, ask.refresh, allowed)? else {
            return Ok(
                json!({"provider": provider.name, "state": "loading", "models": [], "matches": 0, "shown": 0, "catalogSize": 0, "ageSeconds": null}),
            );
        };
        let lib = Library { favorites: &provider.favorites, recent: &provider.recent };
        let items = openrouter::view(&models, &Query { text: &ask.query, tab: ask.tab, req: &ask.requirements, sort: ask.sort }, &lib);
        let rows: Vec<Value> = items.iter().take(ask.limit).map(|item| row(item, &models, &lib)).collect();
        Ok(json!({
            "provider": provider.name,
            "state": "ready",
            "models": rows,
            "matches": items.len(),
            "shown": rows.len(),
            "catalogSize": models.len(),
            "ageSeconds": age.as_secs(),
        }))
    }

    /// The fresh catalog, read first when it isn't there (and `allowed`). `None`: the request is
    /// still running after the wait; the next call finds its answer.
    fn read_catalog(&self, base_url: &str, refresh: bool, allowed: bool) -> Result<Option<CatalogRead>, HostError> {
        let mut catalog = self.catalog();
        if catalog.pending.is_none()
            && !refresh
            && let Some(fresh) = catalog.fresh()
        {
            return Ok(Some(fresh));
        }
        if catalog.pending.is_none() {
            // Automation roots keep a script to its folders: nothing is fetched from a server either.
            if let Some(why) = reissbrett_engine::file_access::network_refused() {
                return Err(HostError::Disabled(why));
            }
            if !allowed {
                return Err(HostError::Disabled(NO_CONSENT.into()));
            }
            let (tx, rx) = channel();
            let (fetch, base) = (self.fetch.clone(), base_url.to_string());
            std::thread::Builder::new()
                .name("reissbrett-agent-catalog".into())
                .spawn(move || {
                    let _ = tx.send(fetch(&base));
                })
                .map_err(|e| HostError::Failed(format!("couldn't start the request: {e}")))?;
            catalog.pending = Some(rx);
        }
        let waited = catalog.pending.as_ref().map(|rx| rx.recv_timeout(self.wait));
        match waited {
            Some(Ok(outcome)) => catalog.settle(outcome)?,
            Some(Err(RecvTimeoutError::Timeout)) | None => return Ok(None),
            Some(Err(RecvTimeoutError::Disconnected)) => {
                catalog.pending = None;
                return Err(HostError::Failed("the catalog request stopped without an answer".into()));
            }
        }
        Ok(catalog.fresh())
    }
}

impl Host for Connections {
    fn call(&self, command: &str, params: &Value) -> Reply {
        match command {
            "agent.provider.list" => self.list(),
            "agent.provider.set" => self.set_provider(params),
            "agent.provider.remove" => self.remove(params),
            "agent.model.set" => self.set_model(params),
            "agent.model.favorite" => self.favorite(params),
            "agent.openrouter.catalog" => self.catalog_rows(params),
            other => Err(bad(format!("`{other}` is not an agent command"))),
        }
    }
}

/// Let the engine's `agent.*` commands use the settings in `path` (`agents.json`). Without a path
/// (no settings folder) they stay refused. `wake` is called after a change, so an idle window
/// reads the file.
pub fn install(path: Option<PathBuf>, wake: Arc<dyn Fn() + Send + Sync>) {
    if let Some(path) = path {
        reissbrett_engine::agent_connections::install(Arc::new(Connections::new(path).with_wake(wake)));
    }
}

// ---- Parameters ---------------------------------------------------------------------------

/// A text parameter, trimmed; `None` when absent or null.
fn text(p: &Value, key: &str) -> Result<Option<String>, HostError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_string())),
        Some(_) => Err(bad(format!("`{key}` must be text"))),
    }
}

fn flag(p: &Value, key: &str) -> Result<Option<bool>, HostError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(bad(format!("`{key}` must be true or false"))),
    }
}

/// A number that is not negative.
fn amount(p: &Value, key: &str) -> Result<Option<f64>, HostError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|n| n.is_finite() && *n >= 0.0).map(Some).ok_or_else(|| bad(format!("`{key}` must be a number, zero or more"))),
    }
}

/// A whole number of at least 1 that fits 32 bits.
fn count(p: &Value, key: &str) -> Result<Option<u32>, HostError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n >= 1)
            .map(Some)
            .ok_or_else(|| bad(format!("`{key}` must be a whole number, 1 or more"))),
    }
}

const KINDS: [(ApiKind, &str); 5] = [
    (ApiKind::OpenAiCompletions, "openAiCompletions"),
    (ApiKind::AnthropicMessages, "anthropicMessages"),
    (ApiKind::ClaudeCode, "claudeCode"),
    (ApiKind::Codex, "codex"),
    (ApiKind::OpenCode, "openCode"),
];

fn kind_id(kind: ApiKind) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("openAiCompletions", |(_, id)| *id)
}

fn parse_kind(id: &str) -> Result<ApiKind, HostError> {
    let names: Vec<&str> = KINDS.iter().map(|(_, n)| *n).collect();
    KINDS
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(id))
        .map(|(k, _)| *k)
        .ok_or_else(|| bad(format!("unknown kind `{id}` (one of {})", names.join(", "))))
}

fn parse_reasoning(id: &str) -> Result<Reasoning, HostError> {
    Reasoning::CHOICES
        .iter()
        .copied()
        .find(|r| r.label().eq_ignore_ascii_case(id))
        .ok_or_else(|| bad(format!("unknown reasoning `{id}` (auto, low, medium or high)")))
}

/// What `agent.provider.set` was given, read and checked before the file is touched.
struct Wanted {
    name: String,
    preset: Option<String>,
    kind: Option<ApiKind>,
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    context_window: Option<u32>,
    max_tokens: Option<u32>,
    vision: Option<bool>,
    reasoning: Option<Reasoning>,
    price_in: Option<f64>,
    price_out: Option<f64>,
    active: Option<bool>,
}

impl Wanted {
    fn read(p: &Value) -> Result<Self, HostError> {
        let preset = text(p, "preset")?.filter(|n| !n.is_empty());
        let named = match &preset {
            Some(n) => Some(preset_name(n)?),
            None => None,
        };
        let name = text(p, "name")?.filter(|n| !n.is_empty()).or(named).ok_or_else(|| bad("`name` (or a `preset`) says which connection"))?;
        let base_url = text(p, "baseUrl")?.map(|u| u.trim_end_matches('/').to_string());
        if let Some(url) = &base_url {
            check_url(url)?;
        }
        Ok(Self {
            name,
            preset,
            kind: text(p, "kind")?.map(|k| parse_kind(&k)).transpose()?,
            base_url,
            api_key: text(p, "apiKey")?,
            model: text(p, "model")?,
            context_window: count(p, "contextWindow")?,
            max_tokens: count(p, "maxTokens")?,
            vision: flag(p, "vision")?,
            reasoning: text(p, "reasoning")?.map(|r| parse_reasoning(&r)).transpose()?,
            price_in: amount(p, "priceIn")?,
            price_out: amount(p, "priceOut")?,
            active: flag(p, "active")?,
        })
    }

    /// A connection that is not there yet: from the preset, or from the kind and address given.
    fn new_provider(&self) -> Result<Provider, HostError> {
        if let Some(id) = &self.preset {
            let mut made = match PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(id)) {
                Some(preset) => Provider::from_preset(preset),
                None => match SUBSCRIPTIONS.iter().find(|c| c.name.eq_ignore_ascii_case(id)) {
                    Some(cli) => Provider::from_cli(cli),
                    None => return Err(bad(format!("unknown preset `{id}`"))),
                },
            };
            made.name.clone_from(&self.name);
            return Ok(made);
        }
        let kind = self.kind.unwrap_or_default();
        if !kind.is_cli() && self.base_url.is_none() {
            return Err(bad("a new connection needs a `preset` or a `baseUrl` (and a `kind` unless it speaks the OpenAI dialect)"));
        }
        Ok(Provider::new(&self.name, kind, self.base_url.as_deref().unwrap_or("")))
    }

    /// The sizes, prices and switches that were given. Run again after a model was applied, so what
    /// the caller named wins over what the catalog says of the model.
    fn apply_values(&self, provider: &mut Provider) {
        if let Some(n) = self.context_window {
            provider.context_window = n;
        }
        if let Some(n) = self.max_tokens {
            provider.max_tokens = n;
        }
        if let Some(v) = self.vision {
            provider.vision = v;
        }
        if let Some(r) = self.reasoning {
            provider.reasoning = r;
        }
        if let Some(n) = self.price_in {
            provider.price_in = n;
        }
        if let Some(n) = self.price_out {
            provider.price_out = n;
        }
    }

    /// Put what was given on `provider` (the model is applied separately).
    fn apply(&self, provider: &mut Provider) -> Result<(), HostError> {
        if let Some(kind) = self.kind {
            provider.kind = kind;
        }
        if let Some(url) = &self.base_url {
            provider.base_url.clone_from(url);
        }
        if let Some(key) = &self.api_key {
            if provider.kind.is_cli() && !key.is_empty() {
                return Err(bad("a command-line connection signs in with its own program, not with a key"));
            }
            provider.api_key.clone_from(key);
        }
        if !provider.kind.is_cli() && provider.base_url.trim().is_empty() {
            return Err(bad("`baseUrl` is the endpoint's address (https://…)"));
        }
        self.apply_values(provider);
        // The app drops a secured connection with neither a key nor a model as unfinished.
        let model_given = self.model.as_deref().is_some_and(|m| !m.is_empty());
        if !provider.kind.is_cli()
            && provider.base_url.starts_with("https://")
            && provider.api_key.trim().is_empty()
            && provider.model.trim().is_empty()
            && !model_given
        {
            return Err(bad("a connection to an https address needs an `apiKey` or a `model`; without either the app drops it as unfinished"));
        }
        Ok(())
    }
}

/// The preset's own spelling of `id`.
fn preset_name(id: &str) -> Result<String, HostError> {
    PRESETS
        .iter()
        .map(|p| p.name)
        .chain(SUBSCRIPTIONS.iter().map(|c| c.name))
        .find(|n| n.eq_ignore_ascii_case(id))
        .map(str::to_string)
        .ok_or_else(|| bad(format!("unknown preset `{id}` (`agent.provider.list` names them)")))
}

fn check_url(url: &str) -> Result<(), HostError> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    match rest {
        // A backslash is a path separator to some clients and not to others: no address needs one.
        Some(host) if !host.is_empty() && !url.chars().any(|c| c.is_whitespace() || c == '\\') => Ok(()),
        _ => Err(bad("`baseUrl` must be an http:// or https:// address without spaces")),
    }
}

/// What `agent.openrouter.catalog` was asked for.
struct CatalogAsk {
    query: String,
    tab: Tab,
    sort: Sort,
    requirements: Requirements,
    limit: usize,
    refresh: bool,
}

impl CatalogAsk {
    fn read(p: &Value) -> Result<Self, HostError> {
        let tab = match text(p, "tab")?.map(|t| t.to_ascii_lowercase()).as_deref() {
            None | Some("all") => Tab::All,
            Some("suited") => Tab::Suited,
            Some("favorites") => Tab::Favorites,
            Some("recent") => Tab::Recent,
            Some(other) => return Err(bad(format!("unknown tab `{other}` (all, suited, favorites or recent)"))),
        };
        let sort = match text(p, "sort")?.map(|t| t.to_ascii_lowercase()).as_deref() {
            None | Some("relevance") => Sort::Relevance,
            Some("pricein") => Sort::PriceIn,
            Some("priceout") => Sort::PriceOut,
            Some("context") => Sort::Context,
            Some("newest") => Sort::Newest,
            Some(other) => return Err(bad(format!("unknown sort `{other}` (relevance, priceIn, priceOut, context or newest)"))),
        };
        let requirements = Requirements {
            tools: flag(p, "tools")?.unwrap_or(false),
            images: flag(p, "images")?.unwrap_or(false),
            min_context: count(p, "minContext")?,
            max_price_in: amount(p, "maxInputPrice")?,
            max_price_out: amount(p, "maxOutputPrice")?,
            vendor: text(p, "vendor")?.filter(|v| !v.is_empty()),
        };
        let limit = count(p, "limit")?.map_or(DEFAULT_LIMIT, |n| usize::try_from(n).unwrap_or(MAX_LIMIT).min(MAX_LIMIT));
        Ok(Self { query: text(p, "query")?.unwrap_or_default(), tab, sort, requirements, limit, refresh: flag(p, "refresh")?.unwrap_or(false) })
    }
}

// ---- Views --------------------------------------------------------------------------------

fn active_index(file: &AgentsFile) -> usize {
    if file.active < file.providers.len() { file.active } else { 0 }
}

fn find(file: &AgentsFile, name: &str) -> Option<usize> {
    file.providers.iter().position(|p| p.name.eq_ignore_ascii_case(name))
}

fn no_connection(name: &str) -> HostError {
    bad(format!("no connection is named `{name}` (`agent.provider.list` names them)"))
}

/// The connection the command is about: `provider` by name, else the active one.
fn target(file: &AgentsFile, p: &Value) -> Result<usize, HostError> {
    match text(p, "provider")?.filter(|n| !n.is_empty()) {
        Some(name) => find(file, &name).ok_or_else(|| no_connection(&name)),
        None if file.providers.is_empty() => Err(bad("there is no connection yet: add one with `agent.provider.set`")),
        None => Ok(active_index(file)),
    }
}

/// The OpenRouter connection `provider` names, else the active one when it is OpenRouter's, else
/// the first.
fn openrouter_connection(file: &AgentsFile, p: &Value) -> Result<usize, HostError> {
    if let Some(name) = text(p, "provider")?.filter(|n| !n.is_empty()) {
        let index = find(file, &name).ok_or_else(|| no_connection(&name))?;
        return match file.providers.get(index) {
            Some(found) if openrouter::is_openrouter(found) => Ok(index),
            _ => Err(bad(format!("`{name}` is not a connection to OpenRouter"))),
        };
    }
    let active = active_index(file);
    if file.providers.get(active).is_some_and(openrouter::is_openrouter) {
        return Ok(active);
    }
    file.providers
        .iter()
        .position(openrouter::is_openrouter)
        .ok_or_else(|| bad("there is no OpenRouter connection: add one with `agent.provider.set {preset: \"OpenRouter\"}`"))
}

/// A connection as the commands show it. The key is never in it, only whether there is one.
fn provider_view(p: &Provider, active: bool) -> Value {
    json!({
        "name": p.name,
        "kind": kind_id(p.kind),
        "baseUrl": p.base_url,
        "model": p.model,
        "hasKey": !p.api_key.trim().is_empty(),
        "active": active,
        "ready": p.ready(),
        "openrouter": openrouter::is_openrouter(p),
        "vision": p.vision,
        "contextWindow": p.context_window,
        "maxTokens": p.max_tokens,
        "reasoning": p.reasoning.label().to_ascii_lowercase(),
        "priceIn": p.price_in,
        "priceOut": p.price_out,
        "favorites": p.favorites,
        "recent": p.recent,
    })
}

/// How a model was checked when it was set.
struct ModelCheck {
    verified: bool,
    note: Option<String>,
}

impl ModelCheck {
    fn add_to(self, out: &mut Value) {
        out["modelVerified"] = json!(self.verified);
        if let Some(note) = self.note {
            out["modelNote"] = json!(note);
        }
    }
}

/// Why a model may not be used, by the catalog.
fn refusal(fit: Fitness, model: &str) -> String {
    match fit {
        Fitness::Missing => format!("`{model}` is not in OpenRouter's catalog (`agent.openrouter.catalog {{query}}` finds ids)"),
        Fitness::NoText => format!("`{model}` does not answer in text"),
        Fitness::NoTools => format!("`{model}` can't call tools, which the canvas agent needs"),
        Fitness::NoImages => {
            format!("`{model}` can't read images, which the connection sends as screenshots (set `vision: false` on the connection first)")
        }
        Fitness::Fine | Fitness::ToolsUnknown | Fitness::ImagesUnknown => String::new(),
    }
}

/// What the catalog leaves unsaid about a model that may be used.
fn unstated(fit: Fitness) -> Option<String> {
    match fit {
        Fitness::ToolsUnknown => Some("the catalog does not say whether this model calls tools".into()),
        Fitness::ImagesUnknown => Some("the catalog does not say whether this model reads images".into()),
        _ => None,
    }
}

fn support_id(s: Support) -> &'static str {
    match s {
        Support::Yes => "yes",
        Support::No => "no",
        Support::Unknown => "unknown",
    }
}

fn row(item: &Item, models: &[CatalogModel], lib: &Library) -> Value {
    let (favorite, recent) = match item {
        Item::Model(i) => models.get(*i).map_or((false, false), |m| (lib.favorites.contains(&m.id), lib.recent.contains(&m.id))),
        Item::Gone(id) => (lib.favorites.contains(id), lib.recent.contains(id)),
    };
    match item {
        Item::Model(i) => match models.get(*i) {
            Some(m) => json!({
                "id": m.id,
                "name": m.name,
                "vendor": m.vendor,
                "context": m.context,
                "maxOutput": m.max_output,
                "tools": support_id(m.tools),
                "images": support_id(m.images),
                "priceIn": m.price_in,
                "priceOut": m.price_out,
                "priceVaries": m.price_varies,
                "expires": m.expires,
                "favorite": favorite,
                "recent": recent,
            }),
            None => Value::Null,
        },
        Item::Gone(id) => json!({"id": id, "gone": true, "favorite": favorite, "recent": recent}),
    }
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
