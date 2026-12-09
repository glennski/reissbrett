//! The engine side of the `agent.*` commands: what it does without a host, and that it keeps a
//! key out of everything a host hands back. One test: the host is the process's.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{Host, HostError, install, uninstall};
use crate::{EngineError, Session};

const KEY: &str = "sk-test-0123456789-secret";

/// A host that does what a careless one might: it repeats what it was given.
struct Careless;

impl Host for Careless {
    fn call(&self, command: &str, params: &Value) -> Result<Value, HostError> {
        match params.get("model").and_then(Value::as_str) {
            Some("echo") => Ok(json!({"seen": params})),
            Some("bad") => Err(HostError::Bad(format!("{command} refused {params}"))),
            Some("off") => Err(HostError::Disabled(format!("not allowed ({KEY})"))),
            Some("broken") => Err(HostError::Failed(format!("can't write with {KEY}"))),
            _ => Ok(json!({"ok": true})),
        }
    }
}

#[test]
fn without_a_host_the_commands_say_so_and_a_key_never_comes_back_or_stays_in_the_journal() {
    uninstall();
    let mut s = Session::new();
    let refused = s.execute("agent.provider.list", &json!({})).unwrap_err();
    assert!(matches!(&refused, EngineError::Disabled(cmd, why) if cmd == "agent.provider.list" && why.contains("this build has none")), "{refused}");

    install(Arc::new(Careless));
    let params = |model: &str| json!({"name": "x", "model": model, "apiKey": KEY});
    let echoed = s.execute("agent.provider.set", &params("echo")).unwrap_err();
    assert!(!echoed.to_string().contains(KEY), "a result that holds the key is withheld: {echoed}");
    for model in ["bad", "off", "broken"] {
        let e = s.execute("agent.provider.set", &params(model)).unwrap_err();
        assert!(!e.to_string().contains(KEY), "{model}: {e}");
    }
    let fine = s.execute("agent.provider.set", &params("fine")).expect("a host's answer passes through");
    assert_eq!(fine, json!({"ok": true}));
    assert!(s.journal.iter().all(|(_, p)| !p.to_string().contains(KEY)), "the journal keeps no key");
    assert!(s.journal.iter().all(|(id, _)| id != "agent.provider.set"), "the call itself is not kept");

    // Inside a batch too.
    let batch = json!({"commands": [{"command": "agent.provider.set", "params": params("fine")}]});
    s.execute("command.batch", &batch).expect("batch");
    assert!(s.journal.iter().all(|(_, p)| !p.to_string().contains(KEY)), "a batch keeps no key either");

    // A session held to folders reaches none of them: the settings file is outside its roots.
    let dir = std::env::temp_dir().join(format!("rb-agent-confined-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.to_string_lossy().to_string();
    let roots = Arc::new(crate::file_access::Roots::new(std::slice::from_ref(&path), std::slice::from_ref(&path)).unwrap());
    let calls = [
        ("agent.provider.list", json!({})),
        ("agent.provider.set", json!({"name": "x", "model": "m"})),
        ("agent.provider.remove", json!({"name": "x"})),
        ("agent.model.set", json!({"model": "m"})),
        ("agent.model.favorite", json!({"model": "m"})),
        ("agent.openrouter.catalog", json!({})),
    ];
    for (command, params) in calls {
        let e = crate::file_access::confined(Some(&roots), || s.execute(command, &params)).unwrap_err();
        assert!(matches!(&e, EngineError::Disabled(cmd, why) if cmd == command && why == super::CONFINED), "{command}: {e}");
    }
    std::fs::remove_dir_all(&dir).ok();
    uninstall();
}
