use std::path::{Path, PathBuf};

use craft_font_catalog::{FontEnv, Os};

use super::*;

fn env(os: Os) -> FontEnv {
    FontEnv { os, home: Some("/home/u".into()), local_app_data: Some("/win/local".into()), ..FontEnv::default() }
}

#[test]
fn the_font_cache_is_a_reissbrett_folder_in_the_systems_cache_folder() {
    let under = |os, xdg: Option<&str>| font_cache_dir_in(&env(os), xdg.map(Path::new));
    let reissbrett = PathBuf::from("reissbrett").join("Fonts");
    assert_eq!(under(Os::MacOs, None), Some(PathBuf::from("/home/u/Library/Caches").join(&reissbrett)));
    assert_eq!(under(Os::Windows, None), Some(PathBuf::from("/win/local").join(&reissbrett)));
    assert_eq!(under(Os::Unix, None), Some(PathBuf::from("/home/u/.cache").join(&reissbrett)));
    assert_eq!(under(Os::Unix, Some("/xdg/cache")), Some(PathBuf::from("/xdg/cache").join(&reissbrett)));
    assert_eq!(under(Os::Unix, Some("relative")), Some(PathBuf::from("/home/u/.cache").join(&reissbrett)), "a relative XDG_CACHE_HOME is ignored");
    assert_eq!(under(Os::None, None), None);
}

#[test]
fn downloaded_fonts_are_kept_in_the_data_folder_not_in_a_cache() {
    let under = |os| font_data_dir_in(&env(os));
    let reissbrett = PathBuf::from("Reissbrett").join("Fonts");
    assert_eq!(under(Os::MacOs), Some(PathBuf::from("/home/u/Library/Application Support").join(&reissbrett)));
    assert_eq!(under(Os::Unix), Some(PathBuf::from("/home/u/.local/share").join(&reissbrett)));
    assert_eq!(under(Os::Windows), font_cache_dir_in(&env(Os::Windows), None), "where they were: not a cache there");
    assert_eq!(under(Os::None), None);
}

/// The fonts an earlier version put into the cache move to the data folder once, with everything
/// beside them; while they can't move they stay in use where they are.
#[test]
fn fonts_in_the_cache_move_to_the_data_folder_and_are_never_lost() {
    let root = std::env::temp_dir().join(format!("reissbrett-fontmove-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (cache, data) = (root.join("cache/reissbrett/Fonts"), root.join("data/Reissbrett/Fonts"));
    assert_eq!(chosen(data.clone(), Some(cache.clone())), data, "nothing yet: the data folder");
    std::fs::create_dir_all(cache.join("ofl/one")).unwrap();
    std::fs::write(cache.join("ofl/one/One.ttf"), b"font").unwrap();
    std::fs::write(cache.join("manifest.json"), b"{}").unwrap();
    assert_eq!(chosen(data.clone(), Some(cache.clone())), cache, "not moved yet: still read where they are");

    move_dir(&cache, &data);
    assert_eq!(std::fs::read(data.join("ofl/one/One.ttf")).unwrap(), b"font");
    assert!(data.join("manifest.json").is_file() && !cache.exists());
    assert_eq!(chosen(data.clone(), Some(cache.clone())), data);

    // An older version downloads into the cache again: the data folder is not overwritten.
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("manifest.json"), b"old").unwrap();
    move_dir(&cache, &data);
    assert_eq!(std::fs::read(data.join("manifest.json")).unwrap(), b"{}");
    assert!(cache.join("manifest.json").is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_users_font_list_keeps_paths_where_they_are() {
    // The list is process-wide: this is the only test that uses it, in a folder of its own.
    let dir = std::env::temp_dir().join(format!("reissbrett-userfonts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    use_font_dir(dir.clone());
    if font_dir().as_deref() != Some(dir.as_path()) {
        return eprintln!("skipped: another test chose the cache folder first");
    }
    let (file, folder) = (PathBuf::from("/fonts/a/One.ttf"), PathBuf::from("/fonts/b"));

    assert_eq!(add_user_font_path(&file), Ok(true));
    assert_eq!(add_user_font_path(&file), Ok(false), "listed once");
    assert_eq!(add_user_font_path(&folder), Ok(true));
    assert_eq!(add_user_font_path(&folder.join("Two.otf")), Ok(false), "a folder already holds its files");
    assert!(add_user_font_path(Path::new("relative/Three.ttf")).is_err());
    assert!(is_user_font(&folder.join("deep/Two.otf")) && is_user_font(&file));
    assert_eq!(user_entry_of(&folder.join("Two.otf")), Some(folder.clone()));
    assert!(!is_user_font(Path::new("/fonts/c/Four.ttf")));

    // What was added is there after a restart: the list is a file, read again.
    *PATHS.write().unwrap() = None;
    assert_eq!(user_font_paths(), vec![file.clone(), folder.clone()]);

    // A folder added over listed files takes them over.
    assert_eq!(add_user_font_path(Path::new("/fonts")), Ok(true));
    assert_eq!(user_font_paths(), vec![PathBuf::from("/fonts")]);
    assert_eq!(remove_user_font_path(Path::new("/fonts")), Ok(true));
    assert_eq!(remove_user_font_path(Path::new("/fonts")), Ok(false));
    assert!(user_font_paths().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
