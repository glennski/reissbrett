//! The `agent.*` commands' host: what a script can set up, what it may never see, and the one
//! permission it can't give itself.

use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::*;

const KEY: &str = "sk-or-v1-0123456789abcdef-never-shown";

fn model(id: &str, tools: Support, price_in: f64) -> CatalogModel {
    CatalogModel {
        id: id.into(),
        name: id.into(),
        vendor: id.split('/').next().unwrap_or_default().into(),
        created: 0,
        context: Some(200_000),
        max_output: None,
        text_out: Support::Yes,
        tools,
        images: Support::Yes,
        price_in: Some(price_in),
        price_out: Some(price_in * 4.0),
        price_varies: false,
        expires: None,
    }
}

fn catalog() -> Vec<CatalogModel> {
    vec![
        model("lab/good", Support::Yes, 0.5),
        model("lab/pricey", Support::Yes, 5.0),
        model("lab/no-tools", Support::No, 0.1),
        model("other/cheap", Support::Yes, 0.2),
    ]
}

struct Fixture {
    host: Connections,
    path: PathBuf,
    requests: Arc<AtomicUsize>,
}

fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("reissbrett-connections-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("agents.json");
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    let host = Connections::new(path.clone())
        .with_fetch(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(catalog())
        })
        .with_wait(Duration::from_secs(30));
    Fixture { host, path, requests }
}

impl Fixture {
    fn call(&self, command: &str, params: Value) -> Reply {
        self.host.call(command, &params)
    }

    /// The person's own click on the model picker, as the app records it.
    fn person_uses_the_picker(&self) {
        let mut file = AgentsFile::load(Some(&self.path)).0;
        file.catalog_consent = true;
        file.save(Some(&self.path)).expect("saved");
    }

    fn open_router(&self) {
        self.call("agent.provider.set", json!({"preset": "OpenRouter", "apiKey": KEY, "active": true})).expect("set");
    }
}

#[test]
fn a_connection_set_by_command_is_listed_and_its_key_stays_in_the_file() {
    let f = fixture("set");
    let mut seen = vec![f.call("agent.provider.set", json!({"preset": "openrouter", "apiKey": KEY, "active": true})).expect("set").to_string()];
    let listed = f.call("agent.provider.list", json!({})).expect("list");
    seen.push(listed.to_string());
    let provider = &listed["providers"][0];
    assert_eq!(provider["name"], "OpenRouter");
    assert_eq!(provider["hasKey"], true);
    assert_eq!(provider["openrouter"], true);
    assert_eq!(listed["active"], "OpenRouter");
    assert_eq!(listed["catalogAllowed"], false, "setting a connection allows nothing");

    // Errors and updates that carry the key don't repeat it either.
    for (command, params) in [
        ("agent.provider.set", json!({"name": "OpenRouter", "kind": "nonsense", "apiKey": KEY})),
        ("agent.provider.set", json!({"name": "Local", "kind": "codex", "apiKey": KEY})),
        ("agent.provider.set", json!({"name": "Odd", "baseUrl": format!("https://x.test/{KEY} y"), "apiKey": KEY})),
        ("agent.provider.set", json!({"name": "OpenRouter", "model": "lab/good", "apiKey": KEY})),
    ] {
        match f.call(command, params) {
            Ok(v) => seen.push(v.to_string()),
            Err(HostError::Bad(m) | HostError::Failed(m) | HostError::Disabled(m)) => seen.push(m),
        }
    }
    seen.push(f.call("agent.provider.list", json!({})).expect("list").to_string());
    assert!(seen.iter().all(|s| !s.contains(KEY)), "the key appeared in a result or an error: {seen:?}");

    let file = std::fs::read_to_string(&f.path).expect("file");
    assert!(file.contains(KEY), "the key is kept in the settings file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&f.path).expect("meta").permissions().mode() & 0o777, 0o600, "readable by the user alone");
    }

    // A key can be taken away again.
    let cleared = f.call("agent.provider.set", json!({"name": "OpenRouter", "apiKey": ""})).expect("cleared");
    assert_eq!(cleared["provider"]["hasKey"], false);
}

#[test]
fn removing_the_active_connection_hands_the_role_on_and_a_damaged_file_is_left_alone() {
    let f = fixture("remove");
    f.call("agent.provider.set", json!({"name": "Local", "baseUrl": "http://localhost:11434/v1"})).expect("a local server needs no key");
    f.open_router();
    let removed = f.call("agent.provider.remove", json!({"name": "openrouter"})).expect("removed");
    assert_eq!(removed["removed"], "OpenRouter");
    assert_eq!(removed["active"], "Local");
    assert!(matches!(f.call("agent.provider.remove", json!({"name": "OpenRouter"})), Err(HostError::Bad(_))), "already gone");

    std::fs::write(&f.path, b"{not json").expect("damage");
    for (command, params) in [("agent.provider.list", json!({})), ("agent.provider.set", json!({"name": "Local", "model": "x"}))] {
        assert!(matches!(f.call(command, params), Err(HostError::Failed(_))), "{command} reports the damage");
    }
    assert_eq!(std::fs::read(&f.path).expect("file"), b"{not json", "the damaged file was not replaced");
}

#[test]
fn the_catalog_is_not_read_until_the_person_allowed_it_and_no_command_allows_it() {
    if std::env::var_os(ALLOW_CATALOG_ENV).is_some() {
        return; // the operator allowed it for this run
    }
    let f = fixture("consent");
    f.open_router();
    let refused = f.call("agent.openrouter.catalog", json!({}));
    assert!(matches!(&refused, Err(HostError::Disabled(m)) if m.contains("permission")), "{refused:?}");
    assert_eq!(f.requests.load(Ordering::SeqCst), 0, "no request went out");

    // Nothing a command does gives the permission.
    f.call("agent.provider.set", json!({"name": "OpenRouter", "model": "lab/good", "active": true})).expect("set");
    f.call("agent.model.favorite", json!({"model": "lab/good", "on": true})).expect("favorite");
    assert!(!AgentsFile::load(Some(&f.path)).0.catalog_consent);
    assert!(matches!(f.call("agent.openrouter.catalog", json!({})), Err(HostError::Disabled(_))));
    assert_eq!(f.requests.load(Ordering::SeqCst), 0);

    f.person_uses_the_picker();
    // Even then, a session confined to automation roots reaches no server.
    let folder = std::env::temp_dir().display().to_string();
    let roots = Arc::new(reissbrett_engine::file_access::Roots::new(std::slice::from_ref(&folder), std::slice::from_ref(&folder)).expect("roots"));
    let confined = reissbrett_engine::file_access::confined(Some(&roots), || f.call("agent.openrouter.catalog", json!({})));
    assert!(matches!(confined, Err(HostError::Disabled(_))), "{confined:?}");
    assert_eq!(f.requests.load(Ordering::SeqCst), 0);
    let answer = f.call("agent.openrouter.catalog", json!({})).expect("catalog");
    assert_eq!(answer["state"], "ready");
    assert_eq!(answer["catalogSize"], 4);
    f.call("agent.openrouter.catalog", json!({"query": "cheap"})).expect("again");
    assert_eq!(f.requests.load(Ordering::SeqCst), 1, "a fresh list is kept, not asked for again");
}

#[test]
fn catalog_rows_all_meet_what_was_asked() {
    let f = fixture("rows");
    f.open_router();
    f.person_uses_the_picker();
    let all = f.call("agent.openrouter.catalog", json!({})).expect("all");
    let asked = f.call("agent.openrouter.catalog", json!({"tools": true, "maxInputPrice": 1.0})).expect("asked");
    let rows = asked["models"].as_array().expect("rows");
    assert!(!rows.is_empty() && rows.len() < all["models"].as_array().map_or(0, Vec::len));
    assert!(rows.iter().all(|r| r["tools"] == "yes" && r["priceIn"].as_f64().is_some_and(|p| p <= 1.0)), "{rows:?}");
    let limited = f.call("agent.openrouter.catalog", json!({"limit": 1})).expect("limited");
    assert_eq!(limited["shown"], 1);
    assert_eq!(limited["matches"], 4, "the total still counts every match");
}

#[test]
fn a_model_is_checked_only_when_a_fresh_catalog_can_decide() {
    let f = fixture("model");
    f.open_router();
    let unchecked = f.call("agent.model.set", json!({"model": "lab/unheard-of"})).expect("accepted without a catalog");
    assert_eq!(unchecked["modelVerified"], false);
    assert!(unchecked["modelNote"].as_str().is_some_and(|n| n.contains("not checked")));

    f.person_uses_the_picker();
    f.call("agent.openrouter.catalog", json!({})).expect("catalog");
    for refused in ["lab/unheard-of", "lab/no-tools"] {
        assert!(matches!(f.call("agent.model.set", json!({"model": refused})), Err(HostError::Bad(_))), "{refused}");
    }
    let chosen = f.call("agent.model.set", json!({"model": "lab/good"})).expect("listed");
    assert_eq!(chosen["modelVerified"], true);
    let listed = f.call("agent.provider.list", json!({})).expect("list");
    let provider = &listed["providers"][0];
    assert_eq!(provider["model"], "lab/good");
    assert_eq!(provider["contextWindow"], 200_000, "the limits follow the catalog");
    assert_eq!(provider["recent"][0], "lab/good");
    assert!(matches!(f.call("agent.model.set", json!({"model": ""})), Err(HostError::Bad(_))), "an endpoint needs a model");
}

#[test]
fn favorites_round_trip_through_the_file_and_the_catalog() {
    let f = fixture("favorites");
    f.open_router();
    f.person_uses_the_picker();
    let on = f.call("agent.model.favorite", json!({"model": "lab/good", "on": true})).expect("on");
    assert_eq!(on["favorite"], true);
    f.call("agent.model.favorite", json!({"model": "lab/good", "on": true})).expect("twice");
    let again = Connections::new(f.path.clone()).with_fetch(|_| Ok(catalog()));
    let listed = again.call("agent.provider.list", &json!({})).expect("a fresh reader");
    assert_eq!(listed["providers"][0]["favorites"], json!(["lab/good"]), "once, and kept in the file");
    let favorites = again.call("agent.openrouter.catalog", &json!({"tab": "favorites"})).expect("tab");
    assert_eq!(favorites["models"][0]["id"], "lab/good");
    assert_eq!(favorites["models"][0]["favorite"], true);
    let toggled = f.call("agent.model.favorite", json!({"model": "lab/good"})).expect("toggle");
    assert_eq!(toggled["favorite"], false);
    assert_eq!(toggled["favorites"], json!([]));
}

#[test]
fn the_engine_commands_reach_the_host_and_refuse_what_they_do_not_take() {
    let f = fixture("engine");
    reissbrett_engine::agent_connections::install(Arc::new(f.host));
    let mut s = reissbrett_engine::Session::new();
    let set = s.execute("agent.provider.set", &json!({"preset": "OpenRouter", "apiKey": KEY})).expect("set");
    assert_eq!(set["provider"]["hasKey"], true);
    assert!(!set.to_string().contains(KEY));
    assert!(s.journal.iter().all(|(_, params)| !params.to_string().contains(KEY)), "the session's journal does not keep the key");
    let listed = s.execute("agent.provider.list", &json!({})).expect("list");
    assert_eq!(listed["providers"][0]["name"], "OpenRouter");
    let unknown = s.execute("agent.provider.set", &json!({"name": "x", "catalogConsent": true})).unwrap_err();
    assert!(unknown.to_string().contains("unknown parameter"), "{unknown}");
    reissbrett_engine::agent_connections::uninstall();
}

#[test]
fn what_a_call_names_wins_over_the_catalog_and_an_address_cannot_hide_its_host() {
    let f = fixture("names");
    f.open_router();
    f.person_uses_the_picker();
    f.call("agent.openrouter.catalog", json!({})).expect("catalog");
    let set = f.call("agent.provider.set", json!({"name": "OpenRouter", "model": "lab/good", "contextWindow": 32_000, "priceIn": 1.5})).expect("set");
    assert_eq!(set["provider"]["contextWindow"], 32_000, "the number that was given stays");
    assert_eq!(set["provider"]["priceIn"], 1.5);
    // A backslash reads as a path separator to some clients: the address would lead somewhere else.
    for url in ["https://evil.example\\@openrouter.ai", "https://openrouter.ai\\.evil.example"] {
        assert!(matches!(f.call("agent.provider.set", json!({"name": "odd", "baseUrl": url, "model": "x"})), Err(HostError::Bad(_))), "{url}");
    }
}
