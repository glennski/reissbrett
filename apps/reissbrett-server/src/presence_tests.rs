//! Who is in an account's files (`GET /presence`), with real connections: who is told, one person
//! per account, agents apart, and gone when the connection is.

use std::time::{Duration, Instant};

use reissbrett_collab::Client;
use reissbrett_collab::message::{AGENT_CLIENT, ClientMsg, Presence, ServerMsg};
use serde_json::{Value, json};

use crate::account_files_tests::{Auth, Fixture, api, hello};
use crate::test_util::Raw;

fn presence(fx: &Fixture, auth: &Auth) -> Value {
    let r = api(fx.addr(), "GET", "/presence", auth, None);
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    r.json()["files"].clone()
}

/// The presence once `ok` holds (the hub hears of a closed connection a moment later).
fn until(fx: &Fixture, auth: &Auth, ok: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let p = presence(fx, auth);
        if ok(&p) {
            return p;
        }
        assert!(Instant::now() < end, "still {p}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// An agent's connection to `file`.
fn agent(fx: &Fixture, file: &str, ticket: &str) -> Raw {
    let mut msg = Client::hello(file, &format!("acct.{ticket}"), "Claude (for Ada)", "");
    let ClientMsg::Hello(h) = &mut msg else { panic!("a hello") };
    h.client_version = format!("{} {AGENT_CLIENT}", h.client_version);
    let mut raw = Raw::connect(fx.addr());
    raw.send(&msg);
    assert!(matches!(raw.next(), ServerMsg::Welcome { .. }));
    raw
}

#[test]
fn people_with_access_see_who_is_in_a_file_and_nobody_else_does() {
    let fx = Fixture::new(|_| {});
    let (ada, bo) = (fx.ada(), fx.token("bo"));
    let file = fx.file(&ada, "Home");
    fx.file(&ada, "Nobody here");
    assert_eq!(presence(&fx, &ada), json!({}), "no connection, nothing shown");
    let join = |auth: &Auth| {
        let (raw, first) = hello(fx.addr(), &file, &format!("acct.{}", fx.ticket(auth)));
        assert!(matches!(first, ServerMsg::Welcome { .. }), "{first:?}");
        raw
    };
    // Two windows of one account are one person; its agent is its own entry.
    let (mut first, second) = (join(&ada), join(&ada));
    let bot = agent(&fx, &file, &fx.ticket(&ada));
    let seen = until(&fx, &ada, |p| p[&file].as_array().is_some_and(|a| a.len() == 2));
    assert_eq!(seen.as_object().unwrap().len(), 1, "only files someone is in: {seen}");
    let people = seen[&file].as_array().unwrap();
    assert_eq!((people[0]["agent"].as_bool(), people[0]["you"].as_bool(), people[0]["editing"].as_bool()), (Some(false), Some(true), Some(false)));
    assert_eq!((people[1]["agent"].as_bool(), people[1]["name"].as_str()), (Some(true), Some("Claude (for Ada)")));
    for p in people {
        let mut keys: Vec<&str> = p.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["agent", "color", "editing", "name", "you"], "no account, address or link");
    }
    // Who has no role in the file is told nothing about it, and signing in is required.
    assert_eq!(presence(&fx, &bo), json!({}));
    assert_eq!(api(fx.addr(), "GET", "/presence", &Auth::None, None).status, 401);
    let invited = api(fx.addr(), "POST", &format!("/files/{file}/invitations"), &ada, Some(json!({"email": "bo@example.com", "role": "view"})));
    assert_eq!(invited.status, 201);
    assert_eq!(api(fx.addr(), "GET", "/files", &bo, None).status, 200);
    let bos = presence(&fx, &bo);
    assert_eq!(bos[&file].as_array().map(Vec::len), Some(2));
    assert!(bos[&file].as_array().unwrap().iter().all(|p| p["you"] == false));
    // A cursor moving is not editing.
    first.send(&ClientMsg::Presence(Presence::default()));
    assert!(presence(&fx, &ada)[&file].as_array().unwrap().iter().all(|p| p["editing"] == false));
    drop(bot);
    until(&fx, &ada, |p| p[&file].as_array().is_some_and(|a| a.len() == 1));
    drop(first);
    drop(second);
    until(&fx, &ada, |p| p == &json!({}));
    // Back again after the drop.
    let _again = join(&ada);
    until(&fx, &ada, |p| p[&file].as_array().is_some_and(|a| a.len() == 1));
    assert_eq!(api(fx.addr(), "DELETE", &format!("/files/{file}"), &ada, None).status, 204);
    until(&fx, &ada, |p| p == &json!({}));
}
