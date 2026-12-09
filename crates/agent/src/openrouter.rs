//! OpenRouter's model catalog (RSB-151): what the model picker shows and decides on.
//!
//! Three different things are called "provider" around a model, and this module keeps them apart:
//! the API provider is OpenRouter (the connection, its key, its host), the model provider is the
//! lab or vendor in front of the model id (`deepseek` in `deepseek/deepseek-v4.1-flash`), and the
//! inference provider is whoever OpenRouter routes a request to, which the catalog does not name.
//!
//! The catalog comes from `GET {base}/models` and is read here by pure functions, so a fixture is
//! enough to test them: [`parse_page`], [`search`], [`view`], [`fitness`]. Nothing is built into the
//! app: a count or a price shown to the person comes from the answer. Prices in the answer are US
//! dollars per token; [`CatalogModel`] holds them per million tokens, and a missing or unusable
//! price stays `None` so it never reads as "free".

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::config::Provider;
use crate::http::Http;

/// How long a fetched catalog counts as fresh.
pub const CATALOG_TTL: Duration = Duration::from_secs(300);
/// How long typing must pause before a search is applied.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(150);
/// The most models "Suited" shows besides favorites and recent ones.
pub const SUGGESTED: usize = 6;
/// The most models the history keeps.
pub const HISTORY: usize = 12;
/// Models asked for per request; the catalog is read page by page with `offset`.
const FETCH_LIMIT: usize = 250;
/// A stop for a server that never ends its pages.
const MAX_PAGES: usize = 12;

/// Whether a model has a capability, as far as the catalog says. A catalog entry that does not
/// state it is `Unknown`, which never counts as supported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Yes,
    No,
    Unknown,
}

/// One model of the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogModel {
    /// The stable id, `vendor/name`: what is saved, and what a request names.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The model provider: the part of the id before the first `/`, empty when there is none.
    pub vendor: String,
    /// Unix time the model was added, 0 when not given.
    pub created: i64,
    /// The context window in tokens.
    pub context: Option<u32>,
    /// The most tokens one answer may have.
    pub max_output: Option<u32>,
    pub text_out: Support,
    pub tools: Support,
    pub images: Support,
    /// US dollars per million input and output tokens, after the catalog's own discount.
    pub price_in: Option<f64>,
    pub price_out: Option<f64>,
    /// The catalog lists prices that depend on the context size or the time of day.
    pub price_varies: bool,
    /// The date (`YYYY-MM-DD`) after which the model may be removed.
    pub expires: Option<String>,
}

/// One answer of the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub models: Vec<CatalogModel>,
    /// How many entries the answer held, parsed or not (where the next page starts).
    pub raw: usize,
    /// All matches, when the answer says.
    pub total: Option<usize>,
    /// The answer points to a next page.
    pub more: bool,
}

fn strings(v: &Value) -> Option<Vec<&str>> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect())
}

fn support(list: Option<&[&str]>, want: &str) -> Support {
    match list {
        Some(l) if l.contains(&want) => Support::Yes,
        Some(_) => Support::No,
        None => Support::Unknown,
    }
}

/// US dollars per million tokens from a pricing entry (a string of dollars per token), `None` when
/// it is missing, not a number or negative (the catalog marks a router's variable price that way).
fn per_million(pricing: Option<&Value>, key: &str, discount: f64) -> Option<f64> {
    let per_token = match pricing?.get(key)? {
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    if !per_token.is_finite() || per_token < 0.0 {
        return None;
    }
    Some(per_token * 1_000_000.0 * (1.0 - discount))
}

fn tokens(v: Option<&Value>) -> Option<u32> {
    v.and_then(Value::as_u64).filter(|n| *n > 0).map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// One model of the catalog; `None` for an entry without an id.
pub fn parse_model(v: &Value) -> Option<CatalogModel> {
    let id = v.get("id")?.as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let name = v.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(id);
    let arch = v.get("architecture");
    let inputs = arch.and_then(|a| a.get("input_modalities")).and_then(strings);
    let outputs = arch.and_then(|a| a.get("output_modalities")).and_then(strings).or_else(|| {
        // Older entries only carry "text+image->text".
        let modality = arch.and_then(|a| a.get("modality")).and_then(Value::as_str)?;
        modality.split_once("->").map(|(_, out)| out.split('+').collect())
    });
    let parameters = v.get("supported_parameters").and_then(strings);
    let top = v.get("top_provider");
    let pricing = v.get("pricing");
    let discount = pricing.and_then(|p| p.get("discount")).and_then(Value::as_f64).filter(|d| d.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0);
    let price_varies = pricing.and_then(|p| p.get("overrides")).and_then(Value::as_array).is_some_and(|o| !o.is_empty());
    Some(CatalogModel {
        id: id.to_string(),
        name: name.to_string(),
        vendor: id.split_once('/').map(|(v, _)| v.to_string()).unwrap_or_default(),
        created: v.get("created").and_then(Value::as_i64).unwrap_or(0),
        context: tokens(v.get("context_length")).or_else(|| tokens(top.and_then(|t| t.get("context_length")))),
        max_output: tokens(top.and_then(|t| t.get("max_completion_tokens"))),
        text_out: support(outputs.as_deref(), "text"),
        tools: support(parameters.as_deref(), "tools"),
        images: support(inputs.as_deref(), "image"),
        price_in: per_million(pricing, "prompt", discount),
        price_out: per_million(pricing, "completion", discount),
        price_varies,
        expires: v.get("expiration_date").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()).map(str::to_string),
    })
}

/// One answer of `GET /models`.
pub fn parse_page(v: &Value) -> Result<Page, String> {
    let data = v.get("data").and_then(Value::as_array).ok_or_else(|| "the answer holds no model list".to_string())?;
    Ok(Page {
        models: data.iter().filter_map(parse_model).collect(),
        raw: data.len(),
        total: v.get("total_count").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()),
        more: v.get("links").and_then(|l| l.get("next")).and_then(Value::as_str).is_some_and(|n| !n.is_empty()),
    })
}

/// The address of one page of the catalog: models that answer in text, `FETCH_LIMIT` at a time.
/// Capabilities are not asked for here: the list is filtered by the person's requirements on this
/// side, so changing a filter never needs another request and an unknown capability stays visible.
pub fn page_url(base_url: &str, offset: usize) -> String {
    format!("{}/models?output_modalities=text&limit={FETCH_LIMIT}&offset={offset}", base_url.trim_end_matches('/'))
}

/// Whether `provider` is a connection to OpenRouter (by its host, not its name).
pub fn is_openrouter(provider: &Provider) -> bool {
    let rest = provider.base_url.trim().split_once("://").map_or(provider.base_url.trim(), |(_, r)| r);
    let host = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default().to_ascii_lowercase();
    host == "openrouter.ai" || host.ends_with(".openrouter.ai")
}

/// Read the whole text catalog, page by page. The listing is public: no key is sent, so nothing
/// secret leaves the machine for it, and it describes the catalog, not what this account may use.
pub fn fetch_catalog(base_url: &str) -> Result<Vec<CatalogModel>, String> {
    let http = Http::new();
    let mut models: Vec<CatalogModel> = Vec::new();
    let mut offset = 0usize;
    for _ in 0..MAX_PAGES {
        let page = parse_page(&http.get_json(&page_url(base_url, offset), &[])?)?;
        offset += page.raw;
        models.extend(page.models);
        if !page.more || page.raw == 0 || page.total.is_some_and(|t| offset >= t) {
            break;
        }
    }
    let mut seen = std::collections::HashSet::new();
    models.retain(|m| seen.insert(m.id.clone()));
    if models.is_empty() {
        return Err("OpenRouter listed no models".to_string());
    }
    Ok(models)
}

// ---- Requirements and views ---------------------------------------------------------------

/// What a model must have to be offered. A model that answers in text is always required; the
/// rest is the person's to relax. An unknown capability or an unstated price does not pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Requirements {
    pub tools: bool,
    pub images: bool,
    pub min_context: Option<u32>,
    /// The highest price per million input and output tokens.
    pub max_price_in: Option<f64>,
    pub max_price_out: Option<f64>,
    /// Only this model provider.
    pub vendor: Option<String>,
}

impl Requirements {
    /// What the canvas agent needs: tool calls, and images when it is sent screenshots.
    pub fn agent(images: bool) -> Self {
        Self { tools: true, images, ..Self::default() }
    }

    pub fn matches(&self, m: &CatalogModel) -> bool {
        m.text_out == Support::Yes
            && (!self.tools || m.tools == Support::Yes)
            && (!self.images || m.images == Support::Yes)
            && self.min_context.is_none_or(|c| m.context.is_some_and(|mc| mc >= c))
            && self.max_price_in.is_none_or(|p| m.price_in.is_some_and(|mp| mp <= p))
            && self.max_price_out.is_none_or(|p| m.price_out.is_some_and(|mp| mp <= p))
            && self.vendor.as_deref().is_none_or(|v| m.vendor == v)
    }

    /// Whether any optional filter beyond tools and images is set.
    pub fn has_extra(&self) -> bool {
        self.min_context.is_some() || self.max_price_in.is_some() || self.max_price_out.is_some() || self.vendor.is_some()
    }

    /// The optional filters off, tools and images kept.
    pub fn without_extra(&self) -> Self {
        Self { tools: self.tools, images: self.images, ..Self::default() }
    }
}

/// How many models pass `req`.
pub fn count(models: &[CatalogModel], req: &Requirements) -> usize {
    models.iter().filter(|m| req.matches(m)).count()
}

/// The model providers of the catalog, sorted, for the provider filter.
pub fn vendors(models: &[CatalogModel]) -> Vec<String> {
    let mut v: Vec<String> = models.iter().filter(|m| !m.vendor.is_empty()).map(|m| m.vendor.clone()).collect();
    v.sort();
    v.dedup();
    v
}

/// The models matching `query`, best first (indices into `models`); an empty query is every model
/// in catalog order. Every word must be found in the name, the model provider or the id; an exact
/// id comes first, then ids and names that start with it, then the rest in catalog order.
pub fn search(models: &[CatalogModel], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..models.len()).collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut hits: Vec<(u8, usize)> = models
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let (id, name, vendor) = (m.id.to_lowercase(), m.name.to_lowercase(), m.vendor.to_lowercase());
            if !words.iter().all(|w| id.contains(w) || name.contains(w) || vendor.contains(w)) {
                return None;
            }
            let rank = if id == q {
                0
            } else if name == q {
                1
            } else if id.starts_with(&q) {
                2
            } else if name.starts_with(&q) {
                3
            } else if id.contains(&q) {
                4
            } else if name.contains(&q) {
                5
            } else {
                6
            };
            Some((rank, i))
        })
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// The list's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// A small choice that fits the requirements: matching favorites, then recent models, then the
    /// newest ones.
    #[default]
    Suited,
    Favorites,
    Recent,
    All,
}

/// The order of the "All models" tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// The best match of the search, else the catalog's own order.
    #[default]
    Relevance,
    PriceIn,
    PriceOut,
    Context,
    Newest,
}

/// What the list is asked for.
pub struct Query<'a> {
    pub text: &'a str,
    pub tab: Tab,
    pub req: &'a Requirements,
    pub sort: Sort,
}

/// The person's favorites and recent models, by model id.
pub struct Library<'a> {
    pub favorites: &'a [String],
    pub recent: &'a [String],
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A model of the catalog (index into it).
    Model(usize),
    /// A favorite or recent model the catalog no longer lists.
    Gone(String),
}

fn by_ids(models: &[CatalogModel], ids: &[String], req: &Requirements) -> Vec<Item> {
    ids.iter()
        .filter_map(|id| match models.iter().position(|m| m.id == *id) {
            Some(i) => req.matches(&models[i]).then_some(Item::Model(i)),
            None => Some(Item::Gone(id.clone())),
        })
        .collect()
}

fn newest_first(models: &[CatalogModel], a: usize, b: usize) -> std::cmp::Ordering {
    models[b].created.cmp(&models[a].created).then_with(|| models[a].id.cmp(&models[b].id))
}

/// Cheaper first, a missing price last.
fn cheaper(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// The rows of the list. A search always looks through the whole catalog, with the requirements
/// kept; a favorite or recent model that is no longer listed stays as a `Gone` row so the person
/// sees it went. The order is stable: the same inputs give the same rows.
pub fn view(models: &[CatalogModel], q: &Query, lib: &Library) -> Vec<Item> {
    let text = q.text.trim();
    let tab = if text.is_empty() { q.tab } else { Tab::All };
    match tab {
        Tab::Favorites => by_ids(models, lib.favorites, q.req),
        Tab::Recent => by_ids(models, lib.recent, q.req),
        Tab::Suited => {
            let mut rows: Vec<Item> = Vec::new();
            for item in by_ids(models, lib.favorites, q.req).into_iter().chain(by_ids(models, lib.recent, q.req)) {
                if matches!(item, Item::Model(_)) && !rows.contains(&item) {
                    rows.push(item);
                }
            }
            let mut newest: Vec<usize> = (0..models.len()).filter(|i| q.req.matches(&models[*i])).collect();
            newest.sort_by(|a, b| newest_first(models, *a, *b));
            for i in newest {
                if rows.len() >= SUGGESTED {
                    break;
                }
                if !rows.contains(&Item::Model(i)) {
                    rows.push(Item::Model(i));
                }
            }
            rows
        }
        Tab::All => {
            let mut hits: Vec<usize> = search(models, text).into_iter().filter(|i| q.req.matches(&models[*i])).collect();
            match q.sort {
                Sort::Relevance => {}
                Sort::PriceIn => hits.sort_by(|a, b| cheaper(models[*a].price_in, models[*b].price_in)),
                Sort::PriceOut => hits.sort_by(|a, b| cheaper(models[*a].price_out, models[*b].price_out)),
                Sort::Context => hits.sort_by(|a, b| models[*b].context.cmp(&models[*a].context)),
                Sort::Newest => hits.sort_by(|a, b| newest_first(models, *a, *b)),
            }
            hits.into_iter().map(Item::Model).collect()
        }
    }
}

/// Add `id` to the favorites, or take it out when it is there; whether it is a favorite now.
pub fn toggle_favorite(favorites: &mut Vec<String>, id: &str) -> bool {
    if let Some(i) = favorites.iter().position(|f| f == id) {
        favorites.remove(i);
        false
    } else {
        favorites.push(id.to_string());
        true
    }
}

/// Put `id` first in the history, once, keeping at most [`HISTORY`] entries.
pub fn remember(recent: &mut Vec<String>, id: &str) {
    recent.retain(|r| r != id);
    recent.insert(0, id.to_string());
    recent.truncate(HISTORY);
}

// ---- Checks before use ------------------------------------------------------------------------

/// How a chosen model fares against what the agent needs, by the catalog as last read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fitness {
    Fine,
    /// The catalog no longer lists the model.
    Missing,
    NoText,
    NoTools,
    NoImages,
    /// The catalog does not say whether it calls tools.
    ToolsUnknown,
    /// The catalog does not say whether it reads images.
    ImagesUnknown,
}

impl Fitness {
    /// Whether a request must not go out: the model is gone or lacks something the agent needs.
    /// What the catalog leaves unstated is told to the person but does not stop them.
    pub fn blocks(self) -> bool {
        matches!(self, Fitness::Missing | Fitness::NoText | Fitness::NoTools | Fitness::NoImages)
    }
}

/// Whether `id` can serve the agent: it must be listed, answer in text and call tools, and read
/// images when `images` (the agent is sent canvas screenshots).
pub fn fitness(models: &[CatalogModel], id: &str, images: bool) -> Fitness {
    let Some(m) = models.iter().find(|m| m.id == id) else { return Fitness::Missing };
    if m.text_out == Support::No {
        Fitness::NoText
    } else if m.tools == Support::No {
        Fitness::NoTools
    } else if images && m.images == Support::No {
        Fitness::NoImages
    } else if m.tools == Support::Unknown {
        Fitness::ToolsUnknown
    } else if images && m.images == Support::Unknown {
        Fitness::ImagesUnknown
    } else {
        Fitness::Fine
    }
}

/// Make `model` the one `provider` uses, and remember it in the history. The limits and prices of
/// the connection follow the catalog (a price the catalog does not state clears the estimate rather
/// than keep the last model's); reading images is only ever switched off, never on, so choosing a
/// model never raises what a request costs.
pub fn adopt(provider: &mut Provider, model: &CatalogModel) {
    provider.model = model.id.clone();
    if !provider.models.contains(&model.id) {
        provider.models.insert(0, model.id.clone());
    }
    remember(&mut provider.recent, &model.id);
    if let Some(c) = model.context {
        provider.context_window = c;
    }
    provider.price_in = model.price_in.unwrap_or(0.0);
    provider.price_out = model.price_out.unwrap_or(0.0);
    if model.images == Support::No {
        provider.vision = false;
    }
}

// ---- Text ---------------------------------------------------------------------------------------

/// A price per million tokens in dollars: at least two decimals, four where they matter, and more
/// when a small price would otherwise round to zero (`$0.0503`, `$4.00`, `$0.00001`).
pub fn price_text(per_million: f64) -> String {
    let v = if per_million.is_finite() { per_million.max(0.0) } else { 0.0 };
    let mut decimals = 4usize;
    if v > 0.0 {
        while decimals < 9 && format!("{v:.decimals$}").chars().all(|c| c == '0' || c == '.') {
            decimals += 1;
        }
    }
    let mut s = format!("{v:.decimals$}");
    while s.ends_with('0') && s.split_once('.').is_some_and(|(_, frac)| frac.len() > 2) {
        s.pop();
    }
    format!("${s}")
}

/// A context size for a row: `1M`, `200K`, `8K`.
pub fn context_text(tokens: u32) -> String {
    if tokens >= 1_000_000 {
        let m = (f64::from(tokens) / 100_000.0).round() / 10.0;
        let s = format!("{m:.1}");
        format!("{}M", s.strip_suffix(".0").unwrap_or(&s))
    } else if tokens >= 1000 {
        format!("{}K", (f64::from(tokens) / 1000.0).round())
    } else {
        tokens.to_string()
    }
}

/// A number with thousands separators (`1,048,576`).
pub fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---- Timing and freshness -------------------------------------------------------------------

/// How the catalog stands, for the picker's loading, stale and error states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Nothing asked yet.
    Idle,
    /// Asked, nothing to show yet.
    Loading,
    /// Showing the last list while a new one is on its way.
    Refreshing,
    Fresh,
    /// Older than [`CATALOG_TTL`], not refreshed yet.
    Old,
    /// The last refresh failed; the list shown is the older one.
    StaleAfterError,
    /// The first request failed: there is no list.
    Failed,
}

/// The state from how old the list is (`None`: there is none), whether a request is running and
/// whether the last one failed.
pub fn status(age: Option<Duration>, loading: bool, failed: bool) -> Status {
    match (age, loading, failed) {
        (None, true, _) => Status::Loading,
        (None, false, true) => Status::Failed,
        (None, false, false) => Status::Idle,
        (Some(_), true, _) => Status::Refreshing,
        (Some(_), false, true) => Status::StaleAfterError,
        (Some(a), false, false) if a > CATALOG_TTL => Status::Old,
        (Some(_), false, false) => Status::Fresh,
    }
}

impl Status {
    /// Whether opening the picker should ask for the catalog (a failure waits for Try again).
    pub fn wants_fetch(self) -> bool {
        matches!(self, Status::Idle | Status::Old)
    }
}

/// Numbers requests so an answer that arrives after a newer request was made is dropped.
#[derive(Clone, Copy, Debug, Default)]
pub struct Latest(u64);

impl Latest {
    /// Start a request; its number.
    pub fn begin(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// Whether `request` is still the newest one.
    pub fn is_current(&self, request: u64) -> bool {
        self.0 == request
    }
}

/// A search text that settles only after typing paused for [`SEARCH_DEBOUNCE`].
#[derive(Clone, Debug, Default)]
pub struct Debounce {
    typed: String,
    settled: String,
    changed: Option<Instant>,
}

impl Debounce {
    /// What the person has typed so far.
    pub fn set(&mut self, text: &str, now: Instant) {
        if self.typed != text {
            self.typed = text.to_string();
            self.changed = Some(now);
        }
    }

    /// The text to search for: the typed text once it has rested, else the one before.
    pub fn settled(&mut self, now: Instant) -> &str {
        if let Some(at) = self.changed
            && now.saturating_duration_since(at) >= SEARCH_DEBOUNCE
        {
            self.settled.clone_from(&self.typed);
            self.changed = None;
        }
        &self.settled
    }

    /// How long until typed text settles, `None` when nothing waits.
    pub fn pending(&self, now: Instant) -> Option<Duration> {
        self.changed.map(|at| SEARCH_DEBOUNCE.saturating_sub(now.saturating_duration_since(at)))
    }

    /// Empty the search at once.
    pub fn clear(&mut self) {
        self.typed.clear();
        self.settled.clear();
        self.changed = None;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Three entries in the shape of `GET /models`: a model that does it all with a small price, a
    /// dated variant of it, and an older text-only one whose price is not stated.
    fn catalog() -> Value {
        json!({
            "total_count": 3,
            "links": { "next": null },
            "data": [
                {
                    "id": "deepseek/deepseek-v4.1-flash", "name": "DeepSeek V4.1 Flash", "created": 1_790_000_000,
                    "context_length": 1_048_576,
                    "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] },
                    "pricing": { "prompt": "0.0000000503", "completion": "0.00000048" },
                    "top_provider": { "context_length": 1_048_576, "max_completion_tokens": 65_536 },
                    "supported_parameters": ["max_tokens", "tools", "temperature"]
                },
                {
                    "id": "deepseek/deepseek-v4.1-flash-1017", "name": "DeepSeek V4.1 Flash 1017", "created": 1_791_000_000,
                    "context_length": 1_048_576,
                    "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] },
                    "pricing": { "prompt": "0.00000015", "completion": "0.0000006", "discount": 0.0 },
                    "supported_parameters": ["tools"]
                },
                {
                    "id": "acme/old-chat", "name": "Old Chat", "created": 1_600_000_000,
                    "context_length": 8192,
                    "architecture": { "modality": "text->text" },
                    "pricing": { "prompt": "-1", "completion": "-1" },
                    "supported_parameters": ["temperature"],
                    "expiration_date": "2027-01-31"
                }
            ]
        })
    }

    fn models() -> Vec<CatalogModel> {
        parse_page(&catalog()).expect("a page").models
    }

    fn ids(models: &[CatalogModel], items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Item::Model(n) => models[*n].id.clone(),
                Item::Gone(id) => format!("gone:{id}"),
            })
            .collect()
    }

    fn all(models: &[CatalogModel], text: &str, req: &Requirements) -> Vec<String> {
        let none: Vec<String> = Vec::new();
        let q = Query { text, tab: Tab::All, req, sort: Sort::Relevance };
        ids(models, &view(models, &q, &Library { favorites: &none, recent: &none }))
    }

    #[test]
    fn a_page_gives_prices_per_million_and_capabilities() {
        let page = parse_page(&catalog()).expect("a page");
        assert_eq!((page.raw, page.total, page.more), (3, Some(3), false));
        let m = &page.models[0];
        assert_eq!(m.vendor, "deepseek");
        assert_eq!((m.tools, m.images, m.text_out), (Support::Yes, Support::Yes, Support::Yes));
        assert!((m.price_in.expect("input price") - 0.0503).abs() < 1e-9);
        assert!((m.price_out.expect("output price") - 0.48).abs() < 1e-9);
        assert_eq!(m.context, Some(1_048_576));
        // What the entry does not state is unknown, not unsupported and not supported.
        let old = &page.models[2];
        assert_eq!((old.tools, old.images, old.text_out), (Support::No, Support::Unknown, Support::Yes));
        assert_eq!((old.price_in, old.price_out), (None, None), "a price the catalog marks as variable is not stated");
        assert_eq!(old.expires.as_deref(), Some("2027-01-31"));
    }

    #[test]
    fn a_catalog_without_a_list_is_an_error_and_odd_entries_are_skipped() {
        assert!(parse_page(&json!({"error": {"message": "x"}})).is_err());
        let page = parse_page(&json!({"data": [{"name": "no id"}, {"id": "  "}, {"id": "a/b"}], "links": {"next": "/api/v1/models?offset=3"}}))
            .expect("a page");
        assert_eq!(page.models.len(), 1);
        assert_eq!(page.raw, 3, "the next page starts after every entry, parsed or not");
        assert!(page.more);
    }

    #[test]
    fn a_small_price_never_reads_as_free() {
        assert_eq!(price_text(0.0503), "$0.0503");
        assert_eq!(price_text(4.0), "$4.00");
        assert_eq!(price_text(0.05), "$0.05");
        assert_eq!(price_text(20.0), "$20.00");
        assert_ne!(price_text(0.00001), price_text(0.0), "a price of a hundred-thousandth of a dollar is not zero");
        assert!(price_text(0.00001).ends_with("00001"));
        assert_eq!(price_text(0.0), "$0.00");
    }

    #[test]
    fn contexts_read_short_in_rows_and_whole_in_details() {
        assert_eq!(context_text(1_048_576), "1M");
        assert_eq!(context_text(200_000), "200K");
        assert_eq!(context_text(1_500_000), "1.5M");
        assert_eq!(thousands(1_048_576), "1,048,576");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn requirements_never_pass_what_the_catalog_leaves_unstated() {
        let m = models();
        let both = Requirements::agent(true);
        assert_eq!(count(&m, &both), 2);
        // The old model states no tool support and no input modalities; unknown is not supported.
        assert_eq!(count(&m, &Requirements::default()), 3);
        let cheap = Requirements { max_price_in: Some(0.1), ..Requirements::default() };
        assert_eq!(count(&m, &cheap), 1, "an unstated price does not fit a price limit");
        let big = Requirements { min_context: Some(500_000), ..Requirements::default() };
        assert_eq!(count(&m, &big), 2);
        assert_eq!(vendors(&m), vec!["acme".to_string(), "deepseek".to_string()]);
    }

    #[test]
    fn search_finds_by_name_vendor_and_id_and_ranks_the_exact_id_first() {
        let m = models();
        let any = Requirements::default();
        assert_eq!(all(&m, "deepseek", &any), vec!["deepseek/deepseek-v4.1-flash", "deepseek/deepseek-v4.1-flash-1017"]);
        assert_eq!(all(&m, "flash 1017", &any), vec!["deepseek/deepseek-v4.1-flash-1017"], "every word must match");
        assert_eq!(all(&m, "ACME", &any), vec!["acme/old-chat"], "by model provider");
        assert_eq!(all(&m, "deepseek/deepseek-v4.1-flash-1017", &any), vec!["deepseek/deepseek-v4.1-flash-1017"]);
        let exact = all(&m, "deepseek/deepseek-v4.1-flash", &any);
        assert_eq!(exact.first().map(String::as_str), Some("deepseek/deepseek-v4.1-flash"), "the exact id leads its dated variant");
        // A search looks through the whole catalog but keeps the requirements.
        assert!(all(&m, "old chat", &Requirements::agent(false)).is_empty());
        assert!(all(&m, "nothing like this", &any).is_empty());
    }

    #[test]
    fn suited_puts_matching_favorites_then_recent_first_and_keeps_its_order() {
        let m = models();
        let req = Requirements::agent(true);
        let favorites = vec!["deepseek/deepseek-v4.1-flash-1017".to_string(), "acme/old-chat".to_string(), "gone/model".to_string()];
        let recent = vec!["deepseek/deepseek-v4.1-flash".to_string()];
        let lib = Library { favorites: &favorites, recent: &recent };
        let q = Query { text: "", tab: Tab::Suited, req: &req, sort: Sort::Relevance };
        let rows = ids(&m, &view(&m, &q, &lib));
        // The old model does not match the requirements, the vanished one is not suggested.
        assert_eq!(rows, vec!["deepseek/deepseek-v4.1-flash-1017", "deepseek/deepseek-v4.1-flash"]);
        assert_eq!(rows, ids(&m, &view(&m, &q, &lib)), "the same inputs give the same rows");
        // The favorites tab keeps a model the catalog dropped, marked as gone.
        let q = Query { text: "", tab: Tab::Favorites, req: &req, sort: Sort::Relevance };
        assert_eq!(ids(&m, &view(&m, &q, &lib)), vec!["deepseek/deepseek-v4.1-flash-1017", "gone:gone/model"]);
    }

    #[test]
    fn sorting_by_price_puts_an_unstated_price_last() {
        let m = models();
        let none: Vec<String> = Vec::new();
        let lib = Library { favorites: &none, recent: &none };
        let any = Requirements::default();
        let q = Query { text: "", tab: Tab::All, req: &any, sort: Sort::PriceIn };
        let rows = ids(&m, &view(&m, &q, &lib));
        assert_eq!(rows.last().map(String::as_str), Some("acme/old-chat"));
        assert_eq!(rows.first().map(String::as_str), Some("deepseek/deepseek-v4.1-flash"));
    }

    #[test]
    fn a_chosen_model_is_checked_before_use() {
        let m = models();
        assert_eq!(fitness(&m, "deepseek/deepseek-v4.1-flash", true), Fitness::Fine);
        assert_eq!(fitness(&m, "vendor/retired", false), Fitness::Missing);
        assert!(fitness(&m, "vendor/retired", false).blocks());
        assert_eq!(fitness(&m, "acme/old-chat", false), Fitness::NoTools);
        // Stated unsupported stops a request; unstated is told but does not.
        let mut unknown = m[0].clone();
        unknown.tools = Support::Unknown;
        assert_eq!(fitness(&[unknown], "deepseek/deepseek-v4.1-flash", true), Fitness::ToolsUnknown);
        assert!(!Fitness::ToolsUnknown.blocks());
    }

    #[test]
    fn choosing_a_model_never_turns_images_on_or_keeps_the_last_price() {
        let m = models();
        let mut p = Provider::new("OpenRouter", crate::config::ApiKind::OpenAiCompletions, "https://openrouter.ai/api/v1");
        p.vision = false;
        p.price_in = 9.0;
        adopt(&mut p, &m[0]);
        assert_eq!(p.model, "deepseek/deepseek-v4.1-flash");
        assert!(!p.vision, "a model that reads images does not switch image reading on");
        assert!((p.price_in - 0.0503).abs() < 1e-9);
        assert_eq!(p.recent.first().map(String::as_str), Some("deepseek/deepseek-v4.1-flash"));
        p.vision = true;
        let mut text_only = m[2].clone();
        text_only.images = Support::No;
        adopt(&mut p, &text_only);
        assert!(!p.vision, "a model that cannot read images switches it off");
        assert_eq!((p.price_in, p.price_out), (0.0, 0.0), "an unstated price clears the estimate");
        assert_eq!(p.context_window, 8192);
    }

    #[test]
    fn history_and_favorites_are_by_stable_id() {
        let mut recent = vec!["a/x".to_string(), "b/y".to_string()];
        remember(&mut recent, "b/y");
        assert_eq!(recent, vec!["b/y", "a/x"]);
        for i in 0..30 {
            remember(&mut recent, &format!("v/m{i}"));
        }
        assert_eq!(recent.len(), HISTORY);
        let mut fav = Vec::new();
        assert!(toggle_favorite(&mut fav, "a/x"));
        assert!(!toggle_favorite(&mut fav, "a/x"));
        assert!(fav.is_empty());
    }

    #[test]
    fn typing_settles_only_after_a_pause_and_an_old_answer_is_dropped() {
        let t0 = Instant::now();
        let mut d = Debounce::default();
        d.set("dee", t0);
        assert_eq!(d.settled(t0), "", "still typing");
        d.set("deeps", t0 + Duration::from_millis(100));
        assert_eq!(d.settled(t0 + Duration::from_millis(200)), "", "the pause restarts with every key");
        assert!(d.pending(t0 + Duration::from_millis(200)).is_some());
        assert_eq!(d.settled(t0 + Duration::from_millis(300)), "deeps");
        assert!(d.pending(t0 + Duration::from_millis(300)).is_none());
        let mut latest = Latest::default();
        let first = latest.begin();
        let second = latest.begin();
        assert!(!latest.is_current(first), "the answer to the first request arrives too late");
        assert!(latest.is_current(second));
    }

    #[test]
    fn the_catalog_state_tells_loading_stale_and_failed_apart() {
        let fresh = Some(Duration::from_secs(10));
        let old = Some(CATALOG_TTL + Duration::from_secs(1));
        assert_eq!(status(None, true, false), Status::Loading);
        assert_eq!(status(None, false, true), Status::Failed);
        assert_eq!(status(fresh, true, false), Status::Refreshing, "the list stays while it refreshes");
        assert_eq!(status(fresh, false, true), Status::StaleAfterError);
        assert_eq!(status(fresh, false, false), Status::Fresh);
        assert_eq!(status(old, false, false), Status::Old);
        assert!(Status::Old.wants_fetch() && Status::Idle.wants_fetch());
        assert!(!Status::Failed.wants_fetch(), "a failure waits for the person to try again");
    }

    #[test]
    fn a_connection_is_openrouters_by_its_host() {
        let kind = crate::config::ApiKind::OpenAiCompletions;
        assert!(is_openrouter(&Provider::new("x", kind, "https://openrouter.ai/api/v1")));
        assert!(!is_openrouter(&Provider::new("OpenRouter", kind, "https://openrouter.ai.example.com/v1")));
        assert!(!is_openrouter(&Provider::new("OpenRouter", kind, "http://localhost:11434/v1")));
        assert_eq!(page_url("https://openrouter.ai/api/v1/", 250), "https://openrouter.ai/api/v1/models?output_modalities=text&limit=250&offset=250");
    }
}
