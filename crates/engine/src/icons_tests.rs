//! Icon libraries without the network: an archive shaped like the real one is unpacked into this
//! crate's own icons folder, where downloading was never turned on.

use std::sync::{Arc, OnceLock};

use reissbrett_color::PaintKind;
use reissbrett_doc::NodeKind;
use serde_json::json;

use sha2::{Digest, Sha256};

use super::{
    LIBRARIES, Library, NETWORK_ATTEMPTS, dir, disallow_in, downloads_allowed, install, installed_in, marker_in, remove_in, run_job, unpack,
    up_to_date_in,
};
use crate::automation::file_access as fa;
use crate::fonts::Download;
use crate::{EngineError, Session};

/// An icon no primitive matches (a plain square would import as a rectangle layer, not a vector).
const POINTED: &str =
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="currentColor"><path d="M128,0L256,256Q128,200 0,256Z"/></svg>"#;

/// A gzipped tar of `files` (path, contents), as npm packs one.
fn tgz(files: &[(&str, &str)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (path, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, path, text.as_bytes()).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

#[test]
fn archive_paths_map_to_variants_and_names_and_nothing_else_gets_out() {
    let [phosphor, bootstrap, material] = &LIBRARIES;
    assert_eq!((phosphor.place)("package/assets/regular/star.svg").as_deref(), Some("regular/star.svg"));
    assert_eq!((phosphor.place)("package/assets/bold/star-four-bold.svg").as_deref(), Some("bold/star-four.svg"));
    assert_eq!((bootstrap.place)("package/icons/heart.svg").as_deref(), Some("regular/heart.svg"));
    assert_eq!((bootstrap.place)("package/icons/heart-fill.svg").as_deref(), Some("fill/heart.svg"));
    assert_eq!((material.place)("package/rounded/arrow_back-fill.svg").as_deref(), Some("rounded-fill/arrow-back.svg"));
    assert_eq!((material.place)("package/outlined/home.svg").as_deref(), Some("outlined/home.svg"));
    assert_eq!((material.place)("package/twotone/home.svg").or((material.place)("package/package.json")), None);
    for outside in [
        "package/assets/bold/../../evil-bold.svg",
        "package/assets/heavy/star-heavy.svg",
        "package/assets/bold/star.svg",
        "package/dist/index.mjs",
        "package/icons/sub/x.svg",
        "package/icons/Upper.svg",
    ] {
        assert_eq!((phosphor.place)(outside).or((bootstrap.place)(outside)), None, "{outside}");
    }
}

#[test]
fn a_downloaded_library_is_searched_and_its_icons_placed_at_any_size_colour_and_variant() {
    let lib = &LIBRARIES[0];
    let archive = tgz(&[
        ("package/LICENSE", "MIT"),
        ("package/assets/regular/star.svg", POINTED),
        ("package/assets/regular/star-four.svg", POINTED),
        ("package/assets/regular/house.svg", POINTED),
        ("package/assets/bold/star-bold.svg", POINTED),
        ("package/dist/index.mjs", "export {}"),
    ]);
    assert_eq!(unpack(lib, &archive, &dir().unwrap()), Ok(4));
    assert!(fa::exists(dir().unwrap().join("phosphor/LICENSE")), "the licence travels with the icons");

    let mut s = Session::new();
    let found = s.execute("icons.search", &json!({"library": "phosphor", "query": "Star"})).unwrap();
    assert_eq!(found["total"], 2, "{found}");
    let bold = s.execute("icons.search", &json!({"library": "phosphor", "variant": "bold", "query": "star"})).unwrap();
    assert_eq!(bold["icons"], json!([{"library": "phosphor", "variant": "bold", "name": "star"}]));
    let one = s.execute("icons.search", &json!({"library": "phosphor", "limit": 1})).unwrap();
    assert!(one["icons"].as_array().unwrap().len() < one["total"].as_u64().unwrap() as usize, "a limit shortens the list, not the total");

    let r = s
        .execute("icons.insert", &json!({"library": "phosphor", "name": "star", "variant": "bold", "size": 48, "color": "red", "x": 100, "y": 100}))
        .unwrap();
    let id = serde_json::from_value(r["id"].clone()).unwrap();
    assert_eq!(s.selection(), [id]);
    let doc = s.doc().unwrap();
    let icon = doc.node(id).unwrap();
    assert_eq!((icon.width, icon.height), (48.0, 48.0));
    assert_eq!(icon.name, "star");
    let red = doc
        .subtree(id)
        .iter()
        .filter_map(|i| doc.node(*i)?.fills.first().cloned())
        .any(|p| matches!(p.kind, PaintKind::Solid { color } if color.r > 0.99 && color.g < 0.01 && color.b < 0.01));
    assert!(red, "drawn in the colour asked for");

    // The icon is editable vector layers inside a frame, not a picture.
    let vectors = doc.subtree(id).iter().filter(|i| matches!(doc.node(**i).map(|n| &n.kind), Some(NodeKind::Vector { .. }))).count();
    assert!(vectors > 0, "an icon is vector layers");

    // Offline: once downloaded, the library works under automation roots (no network there) and
    // nothing reached for the network.
    let quiet = dir().unwrap().join("offline-roots");
    fa::app_owned(|| fa::create_dir_all(&quiet)).unwrap();
    let roots = Arc::new(fa::Roots::new(&[], &[quiet.to_string_lossy().into_owned()]).unwrap());
    let offline = fa::confined(Some(&roots), || {
        let found = s.execute("icons.search", &json!({"library": "phosphor", "query": "house"}));
        let placed = s.execute("icons.insert", &json!({"library": "phosphor", "name": "house"}));
        let again = s.execute("icons.download", &json!({"library": "phosphor"}));
        (found, placed, again)
    });
    assert_eq!(offline.0.unwrap()["total"], 1);
    assert!(offline.1.is_ok(), "{:?}", offline.1);
    assert_eq!(offline.2.unwrap()["installed"], true, "an installed library needs no download");
    assert_eq!(NETWORK_ATTEMPTS.load(std::sync::atomic::Ordering::Relaxed), 0, "no network access");

    icons_dropped_on_frames_and_icons_land_beside(&mut s);
    inserts_with_bad_parameters_are_refused(&mut s);
}

/// Dropped on a frame, an icon is a layer of it; beside it, it stays on the page; dropped on another icon, it goes beside it.
fn icons_dropped_on_frames_and_icons_land_beside(s: &mut Session) {
    // Dropped on a frame, the icon is a layer of it, centred where it was dropped; beside it, it stays on the page.
    let frame = s.execute("frame.create", &json!({"x": 1000, "y": 1000, "width": 200, "height": 200})).unwrap();
    let frame: reissbrett_doc::NodeId = serde_json::from_value(frame["id"].clone()).unwrap();
    let inside = s.execute("icons.insert", &json!({"library": "phosphor", "name": "star", "size": 20, "x": 1050, "y": 1050})).unwrap();
    let outside = s.execute("icons.insert", &json!({"library": "phosphor", "name": "star", "size": 20, "x": 2000, "y": 2000})).unwrap();
    let (inside, outside): (reissbrett_doc::NodeId, reissbrett_doc::NodeId) =
        (serde_json::from_value(inside["id"].clone()).unwrap(), serde_json::from_value(outside["id"].clone()).unwrap());
    let doc = s.doc().unwrap();
    assert_eq!(doc.node(inside).unwrap().parent, Some(frame), "dropped on the frame: a layer of it");
    assert_ne!(doc.node(outside).unwrap().parent, Some(frame), "dropped beside it: on the page");
    let b = doc.world_bounds(inside).unwrap();
    assert!(b.contains(reissbrett_geom::Point::new(1050.0, 1050.0)), "still where it was dropped after moving into the frame");

    // An icon is a picture, not a container: dropped on one that is already there, an icon goes
    // beside it, in the same parent, never inside it (on the page and in a frame alike).
    for (x, y, parent) in [(3000.0, 3000.0, None), (1150.0, 1150.0, Some(frame))] {
        let first = s.execute("icons.insert", &json!({"library": "phosphor", "name": "house", "size": 40, "x": x, "y": y})).unwrap();
        let second = s.execute("icons.insert", &json!({"library": "phosphor", "name": "star", "size": 20, "x": x + 5.0, "y": y})).unwrap();
        let (first, second): (reissbrett_doc::NodeId, reissbrett_doc::NodeId) =
            (serde_json::from_value(first["id"].clone()).unwrap(), serde_json::from_value(second["id"].clone()).unwrap());
        let doc = s.doc().unwrap();
        assert_ne!(doc.node(second).unwrap().parent, Some(first), "not inside the icon it was dropped on");
        assert_eq!(doc.node(second).unwrap().parent, doc.node(first).unwrap().parent, "beside it");
        if let Some(parent) = parent {
            assert_eq!(doc.node(second).unwrap().parent, Some(parent));
        }
    }
}

/// An insert with a parameter that cannot be right says so as bad parameters.
fn inserts_with_bad_parameters_are_refused(s: &mut Session) {
    for bad in [
        json!({"library": "phosphor", "name": "../../secret"}),
        json!({"library": "phosphor", "name": "missing"}),
        json!({"library": "phosphor", "name": "star", "variant": "heavy"}),
        json!({"library": "phosphor", "name": "star", "size": 0}),
        json!({"library": "phosphor", "name": "star", "color": "not a colour"}),
        json!({"library": "nope", "name": "star"}),
        json!({"name": "star"}),
    ] {
        assert!(matches!(s.execute("icons.insert", &bad), Err(EngineError::BadParams { .. })), "{bad}");
    }
}

#[test]
fn nothing_downloads_until_the_user_turns_downloading_on() {
    let mut s = Session::new();
    assert!(!downloads_allowed(), "off by default");
    let refused = s.execute("icons.download", &json!({"library": "bootstrap"})).unwrap_err();
    assert!(matches!(&refused, EngineError::Disabled(cmd, _) if cmd == "icons.download"), "{refused}");
    let listed = s.execute("icons.libraries", &json!({})).unwrap();
    assert_eq!(listed["allowed"], false);
    assert!(listed["libraries"].as_array().unwrap().iter().all(|l| l.get("state").is_none()), "no download started: {listed}");
    assert_eq!(NETWORK_ATTEMPTS.load(std::sync::atomic::Ordering::Relaxed), 0, "no network access");
}

#[test]
fn taking_the_permission_back_removes_only_the_marker_and_keeps_the_libraries() {
    let folder = dir().unwrap().join("revoke-permission");
    let library = folder.join("phosphor");
    let marker = folder.join(super::ALLOWED);
    fa::app_owned(|| {
        fa::create_dir_all(&library).and_then(|()| fa::write(library.join("star.svg"), b"<svg/>")).and_then(|()| fa::write(&marker, b""))
    })
    .unwrap();
    assert!(fa::app_owned(|| fa::exists(&marker)), "allowed before");
    disallow_in(&folder).unwrap();
    assert!(!fa::app_owned(|| fa::exists(&marker)), "off after");
    assert!(fa::app_owned(|| fa::exists(library.join("star.svg"))), "what was downloaded stays");
    disallow_in(&folder).expect("taking back what is not given is not an error");
    fa::app_owned(|| fa::remove_dir_all(&folder)).unwrap();
}

#[test]
fn a_library_that_is_not_there_is_refused_with_how_to_get_it() {
    let mut s = Session::new();
    // Bootstrap is never installed in this crate's tests' icons folder.
    for (cmd, p) in
        [("icons.search", json!({"library": "bootstrap", "query": "heart"})), ("icons.insert", json!({"library": "bootstrap", "name": "heart"}))]
    {
        let refused = s.execute(cmd, &p).unwrap_err();
        assert!(matches!(&refused, EngineError::Disabled(c, _) if c == cmd), "{cmd}: {refused}");
        let said = refused.to_string();
        assert!(said.contains("Icons tab") && said.contains("Bootstrap"), "it says who can allow it and where: {said}");
        assert!(!said.contains("icons.allow"), "no command turns downloads on: {said}");
    }
    // An update of a library that isn't there is a mistake in the call, not a download.
    let update = s.execute("icons.update", &json!({"library": "bootstrap"})).unwrap_err();
    assert!(matches!(update, EngineError::BadParams { .. }), "{update}");
    assert_eq!(NETWORK_ATTEMPTS.load(std::sync::atomic::Ordering::Relaxed), 0, "no network access");
}

#[test]
fn downloading_is_refused_under_automation_roots_and_says_where_the_user_can() {
    let mut s = Session::new();
    let quiet = dir().unwrap().join("download-roots");
    fa::app_owned(|| fa::create_dir_all(&quiet)).unwrap();
    let roots = Arc::new(fa::Roots::new(&[], &[quiet.to_string_lossy().into_owned()]).unwrap());
    let refused = fa::confined(Some(&roots), || s.execute("icons.download", &json!({"library": "bootstrap"}))).unwrap_err();
    assert!(matches!(&refused, EngineError::Disabled(..)), "{refused}");
    assert!(refused.to_string().contains("Icons tab"), "{refused}");
    assert_eq!(NETWORK_ATTEMPTS.load(std::sync::atomic::Ordering::Relaxed), 0, "no network access");
}

#[test]
fn an_archive_without_icons_installs_nothing() {
    let into = dir().unwrap().join("empty-archive");
    let refused = unpack(&LIBRARIES[1], &tgz(&[("package/README.md", "hi")]), &into);
    assert!(refused.is_err());
    assert!(!fa::exists(into.join("bootstrap")));
}

/// A library pinned to exactly `archive`.
fn pinned_to(archive: &[u8]) -> Library {
    pinned_as("pinned", archive)
}

fn pinned_as(id: &'static str, archive: &[u8]) -> Library {
    Library {
        id,
        name: "Pinned",
        licence: "MIT",
        credit: "Tests",
        homepage: "",
        version: "1.0.0",
        variants: &["regular"],
        url: "",
        size: archive.len() as u64,
        sha256: Box::leak(format!("{:x}", Sha256::digest(archive)).into_boxed_str()),
        place: |path| path.strip_prefix("package/icons/").and_then(|f| f.strip_suffix(".svg")).map(|n| format!("regular/{n}.svg")),
    }
}

#[test]
fn an_archive_that_is_not_the_pinned_file_is_refused_and_installs_nothing() {
    let archive = tgz(&[("package/icons/star.svg", POINTED)]);
    let lib = pinned_to(&archive);
    let into = dir().unwrap().join("pinned-check");

    // One byte changed (the same size) and a truncated copy both fail the check.
    let mut flipped = archive.clone();
    *flipped.last_mut().unwrap() ^= 1;
    let truncated = &archive[..archive.len() - 1];
    for wrong in [&flipped[..], truncated] {
        let refused = install(&lib, wrong, &into).unwrap_err();
        assert!(refused.contains("checksum"), "{refused}");
        assert!(!fa::exists(into.join("pinned")), "nothing was unpacked");
        assert!(!fa::exists(into.join("pinned.part")), "no half-installed folder is left");
    }

    // The pinned file itself installs.
    assert_eq!(install(&lib, &archive, &into), Ok(1));
    assert!(fa::exists(into.join("pinned/regular/star.svg")));
}

#[test]
fn the_pinned_archives_of_the_shipped_libraries_name_a_version_and_a_digest() {
    for lib in &LIBRARIES {
        assert!(lib.url.starts_with("https://registry.npmjs.org/"), "{}", lib.id);
        assert!(lib.url.ends_with(".tgz") && lib.url.contains(|c: char| c.is_ascii_digit()), "{}: a pinned version", lib.id);
        assert_eq!(lib.sha256.len(), 64, "{}", lib.id);
        assert!(lib.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "{}", lib.id);
        assert!(lib.size > 0);
    }
}

/// A pinned library whose archive is `archive()`, under an id of its own.
fn archive() -> &'static [u8] {
    static A: OnceLock<Vec<u8>> = OnceLock::new();
    A.get_or_init(|| tgz(&[("package/LICENSE", "MIT"), ("package/icons/star.svg", POINTED)]))
}

fn managed() -> &'static Library {
    static L: OnceLock<Library> = OnceLock::new();
    L.get_or_init(|| pinned_as("managed", archive()))
}

/// Another library, so tests that run side by side never share a download's state.
fn removable() -> &'static Library {
    static L: OnceLock<Library> = OnceLock::new();
    L.get_or_init(|| pinned_as("removable", archive()))
}

fn good(_: &'static Library) -> Result<Vec<u8>, String> {
    Ok(archive().to_vec())
}

/// One byte off, as a damaged or swapped download would be.
fn tampered(_: &'static Library) -> Result<Vec<u8>, String> {
    let mut bytes = archive().to_vec();
    *bytes.last_mut().unwrap() ^= 1;
    Ok(bytes)
}

#[test]
fn an_update_replaces_the_copy_only_with_the_pinned_archive() {
    let (lib, root) = (managed(), dir().unwrap().join("update-root"));
    run_job(lib, &root, good);
    assert_eq!(super::download_state(lib), Some(Download::Installed));
    assert!(installed_in(&root, lib) && up_to_date_in(&root, lib), "installed from the pinned archive");

    // A copy from an older pin (or a file edited since) isn't current, so an update has work to do.
    fa::app_owned(|| fa::write(root.join("managed/INSTALLED"), b"0.9.0 00\n")).unwrap();
    assert!(!up_to_date_in(&root, lib));
    let stray = root.join("managed/regular/stray.svg");
    fa::app_owned(|| fa::write(&stray, POINTED.as_bytes())).unwrap();

    // A download that isn't the pinned file changes nothing: the old copy stays, the failure shows.
    run_job(lib, &root, tampered);
    assert!(matches!(super::download_state(lib), Some(Download::Failed(why)) if why.contains("checksum")));
    assert!(fa::exists(&stray) && installed_in(&root, lib), "the old copy is kept");
    assert!(!fa::exists(root.join("managed.part")), "no half-installed folder is left");

    run_job(lib, &root, good);
    assert_eq!(super::download_state(lib), Some(Download::Installed));
    assert!(up_to_date_in(&root, lib), "the update re-verified and installed the pinned archive");
    assert!(!fa::exists(&stray), "the copy was replaced as a whole");
    assert!(!fa::exists(root.join("managed.old")));
}

#[test]
fn removing_a_library_deletes_it_and_a_second_remove_finds_nothing() {
    let (lib, root) = (removable(), dir().unwrap().join("remove-root"));
    run_job(lib, &root, good);
    assert!(installed_in(&root, lib) && marker_in(&root, lib).is_some());
    assert_eq!(remove_in(&root, lib), Ok(true));
    assert!(!installed_in(&root, lib) && !fa::exists(root.join("removable")), "everything of it is gone");
    assert_eq!(remove_in(&root, lib), Ok(false));
}

#[test]
fn the_remove_command_says_it_cannot_be_undone() {
    let mut s = Session::new();
    let r = s.execute("icons.remove", &json!({"library": "bootstrap"})).unwrap();
    assert_eq!((r["removed"].as_bool(), r["undoable"].as_bool()), (Some(false), Some(false)), "{r}");
    assert!(matches!(s.execute("icons.remove", &json!({"library": "nope"})), Err(EngineError::BadParams { .. })));
}
