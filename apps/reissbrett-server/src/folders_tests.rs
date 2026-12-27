//! Folders of an account's files (RSB-36) through the real server: the JSON API, who sees what,
//! persistence over a restart and in a backup, data from before folders, and the server MCP's
//! store.

use serde_json::{Value, json};

use crate::account_files_tests::{Auth, Fixture, api};

fn ok(f: &Fixture, auth: &Auth, method: &str, path: &str, body: Option<Value>) -> Value {
    let r = api(f.addr(), method, path, auth, body);
    assert!((200..300).contains(&r.status), "{method} {path}: {} {}", r.status, String::from_utf8_lossy(&r.body));
    if r.body.is_empty() { Value::Null } else { r.json() }
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_string()
}

#[test]
fn folders_hold_files_move_and_are_removed_without_losing_one() {
    let f = Fixture::new(|_| {});
    let ada = Auth::Bearer(f.ada());
    // A file from before there is any folder is at the top level: nothing is migrated.
    let old = id(&ok(&f, &ada, "POST", "/files", Some(json!({"name": "Old"}))));
    assert_eq!(ok(&f, &ada, "GET", "/folders", None), json!({"folders": [], "files": {}}));

    let apps = id(&ok(&f, &ada, "POST", "/folders", Some(json!({"name": "Apps"}))));
    let mobile = id(&ok(&f, &ada, "POST", "/folders", Some(json!({"name": "Mobile", "parent": apps}))));
    let inside = id(&ok(&f, &ada, "POST", "/files", Some(json!({"name": "Inside", "folder": mobile}))));
    assert_eq!(ok(&f, &ada, "PATCH", &format!("/files/{old}"), Some(json!({"folder": apps}))), json!({"id": old, "folder": apps}));
    let renamed = ok(&f, &ada, "PATCH", &format!("/folders/{mobile}"), Some(json!({"name": "Phone"})));
    assert_eq!((renamed["name"].as_str(), renamed["parent"].as_str()), (Some("Phone"), Some(apps.as_str())));
    let tree = ok(&f, &ada, "GET", "/folders", None);
    assert_eq!(tree["files"], json!({old.clone(): apps, inside.clone(): mobile}));
    // The list of files is as it was before folders.
    let listed = ok(&f, &ada, "GET", "/files", None);
    assert_eq!(listed.as_array().unwrap().len(), 2);
    assert!(listed[0].get("folder").is_none(), "{listed}");

    // Not into itself or below.
    for into in [&apps, &mobile] {
        let r = api(f.addr(), "PATCH", &format!("/folders/{apps}"), &ada, Some(json!({"parent": into})));
        assert_eq!((r.status, r.error()), (400, "refused".into()));
    }
    // A folder that holds something needs a decision, and no decision deletes a file.
    let r = api(f.addr(), "DELETE", &format!("/folders/{apps}"), &ada, None);
    assert_eq!((r.status, r.error()), (409, "not_empty".into()));
    assert_eq!((r.json()["folders"].as_u64(), r.json()["files"].as_u64()), (Some(1), Some(1)));
    assert_eq!(api(f.addr(), "DELETE", &format!("/folders/{apps}?contents=delete"), &ada, None).status, 400);
    let gone = ok(&f, &ada, "DELETE", &format!("/folders/{apps}?contents=move"), None);
    assert_eq!((gone["movedFolders"].as_u64(), gone["movedFiles"].as_u64()), (Some(1), Some(1)));
    let tree = ok(&f, &ada, "GET", "/folders", None);
    assert_eq!(tree["files"], json!({inside.clone(): mobile}));
    assert_eq!(tree["folders"][0]["parent"], Value::Null);
    assert_eq!(ok(&f, &ada, "GET", "/files", None).as_array().unwrap().len(), 2);

    // A removed file leaves its folder with it.
    ok(&f, &ada, "DELETE", &format!("/files/{inside}"), None);
    assert_eq!(ok(&f, &ada, "GET", "/folders", None)["files"], json!({}));
    ok(&f, &ada, "DELETE", &format!("/folders/{mobile}"), None);
    // What isn't there.
    for (method, path, body) in [
        ("PATCH", "/folders/nothing".to_string(), Some(json!({"name": "x"}))),
        ("DELETE", "/folders/nothing".to_string(), None),
        ("POST", "/folders".to_string(), Some(json!({"name": "x", "parent": "nothing"}))),
    ] {
        assert_eq!(api(f.addr(), method, &path, &ada, body).status, 404, "{method} {path}");
    }
    let r = api(f.addr(), "POST", "/files", &ada, Some(json!({"name": "Lost", "folder": "nothing"})));
    assert_eq!(r.status, 400);
    assert_eq!(ok(&f, &ada, "GET", "/files", None).as_array().unwrap().len(), 1, "no file was made");
}

#[test]
fn folders_are_the_account_s_own_and_give_no_access() {
    let f = Fixture::new(|_| {});
    let (ada, bo) = (Auth::Bearer(f.ada()), Auth::Bearer(f.token("bo")));
    let hers = id(&ok(&f, &ada, "POST", "/folders", Some(json!({"name": "Private"}))));
    let file = id(&ok(&f, &ada, "POST", "/files", Some(json!({"name": "Plan", "folder": hers}))));
    assert_eq!(ok(&f, &bo, "GET", "/folders", None), json!({"folders": [], "files": {}}));
    for (method, path, body) in [
        ("PATCH", format!("/folders/{hers}"), Some(json!({"name": "mine"}))),
        ("DELETE", format!("/folders/{hers}?contents=move"), None),
        ("PATCH", format!("/files/{file}"), Some(json!({"folder": null}))),
    ] {
        assert_eq!(api(f.addr(), method, &path, &bo, body).status, 404, "{method} {path}");
    }
    // Shared with him, it is in his list; he arranges it for himself, and hers stays.
    ok(&f, &ada, "POST", &format!("/files/{file}/invitations"), Some(json!({"email": "bo@example.com", "role": "view"})));
    ok(&f, &bo, "GET", "/files", None);
    let his = id(&ok(&f, &bo, "POST", "/folders", Some(json!({"name": "From Ada"}))));
    ok(&f, &bo, "PATCH", &format!("/files/{file}"), Some(json!({"folder": his})));
    assert_eq!(ok(&f, &bo, "GET", "/folders", None)["files"][&file], json!(his));
    assert_eq!(ok(&f, &ada, "GET", "/folders", None)["files"][&file], json!(hers));
    // Renaming the file stays the owner's.
    assert_eq!(api(f.addr(), "PATCH", &format!("/files/{file}"), &bo, Some(json!({"name": "Bo's"}))).status, 404);
}

#[test]
fn folders_stay_over_a_restart_and_in_a_backup_and_a_damaged_file_is_not_written_over() {
    use crate::store::Store;
    use crate::test_util::TempDir;

    let dir = TempDir::new("folders-store");
    let data = dir.path().join("data");
    let store = |root: &std::path::Path| Store::open(root, crate::config::Config::default().store()).unwrap();
    let (file, folder);
    {
        let mut s = store(&data);
        file = s.create_account_file("ada", "Plan").unwrap().id;
        folder = s.create_folder("ada", "Apps", None).unwrap().id;
        s.place_file("ada", &file, Some(&folder)).unwrap();
    }
    let s = store(&data);
    assert_eq!(s.account_folders("ada").unwrap().folder_of(&file), Some(folder.as_str()));
    drop(s);

    let plan = crate::backup::Plan { data: data.clone(), dir: dir.path().join("backups"), every: std::time::Duration::from_secs(3600), keep: 1 };
    let made = crate::backup::run(&plan, chrono::Utc::now()).unwrap();
    let restored = store(&plan.dir.join(made.name));
    assert_eq!(restored.account_folders("ada").unwrap().folder_of(&file), Some(folder.as_str()));

    std::fs::write(data.join("folders/ada.json"), b"{ not json").unwrap();
    let mut s = store(&data);
    assert!(s.account_folders("ada").is_err());
    assert!(s.create_folder("ada", "New", None).is_err());
    assert_eq!(std::fs::read(data.join("folders/ada.json")).unwrap(), b"{ not json");
    assert_eq!(s.account_files("ada").len(), 1, "the files are listed all the same");
}
