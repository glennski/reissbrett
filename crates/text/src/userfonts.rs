//! Where Reißbrett keeps fonts and which font files and folders the user added (RSB-112, RSB-113).
//! Desktop only: the browser has no folders.
//!
//! - The **font folder** holds the fonts the font store downloaded: `Reissbrett/Fonts` in the
//!   per-user data folder (`~/Library/Application Support` on macOS, `%LOCALAPPDATA%` on Windows,
//!   `$XDG_DATA_HOME` or `~/.local/share` elsewhere). The scan reads it with the system's font
//!   folders. It is not a cache: earlier versions kept it in the operating system's cache folder,
//!   which the system and cleaning tools may empty (RSB-68); [`move_fonts_out_of_cache`] moves it.
//! - The user's **own fonts** stay where they are: a font file or folder the user added is only
//!   *listed* here, in a file of its own beside the app's data, and the scan reads it too. Nothing
//!   is copied into the font folder, and nothing the user owns is ever deleted.

use std::path::{Path, PathBuf};
use std::sync::{OnceLock, PoisonError, RwLock};

use craft_font_catalog::{FontEnv, Os, font_store_dir};

/// The file name of the list of the user's font files and folders.
const LIST_FILE: &str = "user-fonts.txt";

/// Set by [`use_font_dir`].
static FONT_DIR: OnceLock<PathBuf> = OnceLock::new();
/// The user's font files and folders, read from the list file on first use.
static PATHS: RwLock<Option<Vec<PathBuf>>> = RwLock::new(None);

/// Use `dir` as the font folder instead of the user's, for this process (a Nightly's profile,
/// tests: they never touch the user's folders). The list of the user's fonts goes inside it. The
/// first call wins.
pub fn use_font_dir(dir: PathBuf) {
    if FONT_DIR.set(dir).is_ok() {
        // Whatever was read before came from the real list.
        *PATHS.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Where earlier versions kept the downloaded fonts, under `env`'s platform: `reissbrett/Fonts` in
/// the cache folder. `xdg_cache_home` is `$XDG_CACHE_HOME`; a relative one is ignored, as the XDG
/// specification says.
pub fn font_cache_dir_in(env: &FontEnv, xdg_cache_home: Option<&Path>) -> Option<PathBuf> {
    let base = match env.os {
        Os::MacOs => env.home.as_ref()?.join("Library/Caches"),
        Os::Windows => env.local_app_data.clone()?,
        Os::Unix | Os::Haiku => {
            xdg_cache_home.filter(|p| p.is_absolute()).map(Path::to_path_buf).or_else(|| env.home.as_ref().map(|h| h.join(".cache")))?
        }
        Os::None => return None,
    };
    Some(base.join("reissbrett").join("Fonts"))
}

/// The folder the downloaded fonts are kept in, under `env`'s platform: `Reissbrett/Fonts` in the
/// data folder. On Windows that is where they were already (`%LOCALAPPDATA%` is not a cache).
pub fn font_data_dir_in(env: &FontEnv) -> Option<PathBuf> {
    if env.os == Os::Windows {
        return font_cache_dir_in(env, None);
    }
    font_store_dir(env).map(|d| d.with_file_name("Reissbrett").join("Fonts"))
}

/// The old cache folder of this process's user.
fn cache_dir() -> Option<PathBuf> {
    font_cache_dir_in(&FontEnv::from_process(), std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).as_deref())
}

/// `data`, unless the fonts are still in `cache` (nothing moved them, or they couldn't be moved:
/// a volume mounted there): then they stay in use where they are.
fn chosen(data: PathBuf, cache: Option<PathBuf>) -> PathBuf {
    match cache {
        Some(old) if !data.is_dir() && old.is_dir() => old,
        _ => data,
    }
}

/// Move folder `from` to `to` in one step; nothing happens when there is nothing to move, `to` is
/// there already, or the system can't rename it (another volume).
fn move_dir(from: &Path, to: &Path) {
    if !from.is_dir() || to.exists() {
        return;
    }
    if to.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) {
        // A failure leaves the fonts where they are, and [`chosen`] keeps using them there.
        let _ = std::fs::rename(from, to);
    }
}

/// Move the fonts an earlier version downloaded out of the system's cache folder. The programs call
/// it once, first thing; libraries never move the user's folders.
pub fn move_fonts_out_of_cache() {
    if FONT_DIR.get().is_some() {
        return;
    }
    if let (Some(from), Some(to)) = (cache_dir(), font_data_dir_in(&FontEnv::from_process())) {
        move_dir(&from, &to);
    }
}

/// The folder the fonts the font store downloads go into; `None` where there is none.
pub fn font_dir() -> Option<PathBuf> {
    if let Some(dir) = FONT_DIR.get() {
        return Some(dir.clone());
    }
    font_data_dir_in(&FontEnv::from_process()).map(|data| chosen(data, cache_dir()))
}

/// The folders the scan reads downloaded fonts from: [`font_dir`], and the old cache folder while
/// it is still there, so no font goes unlisted.
pub fn downloaded_font_dirs() -> Vec<PathBuf> {
    let old = if FONT_DIR.get().is_none() { cache_dir() } else { None };
    font_dir().into_iter().chain(old).collect()
}

/// The list of the user's fonts. It is user data, not cache: beside the app's own data folder
/// (where the icons are), or inside the folder [`use_font_dir`] names.
fn list_file() -> Option<PathBuf> {
    if let Some(dir) = FONT_DIR.get() {
        return Some(dir.join(LIST_FILE));
    }
    font_store_dir(&FontEnv::from_process()).map(|d| d.with_file_name("Reissbrett").join(LIST_FILE))
}

fn read_list() -> Vec<PathBuf> {
    let Some(text) = list_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return Vec::new() };
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute()).collect()
}

/// The font files and folders the user added, in the order added.
pub fn user_font_paths() -> Vec<PathBuf> {
    if let Some(paths) = PATHS.read().unwrap_or_else(PoisonError::into_inner).as_ref() {
        return paths.clone();
    }
    let mut guard = PATHS.write().unwrap_or_else(PoisonError::into_inner);
    guard.get_or_insert_with(read_list).clone()
}

/// Whether `path` is a user's font file or inside a user's font folder.
pub fn is_user_font(path: &Path) -> bool {
    user_font_paths().iter().any(|p| path.starts_with(p))
}

/// The entry of the user's list that holds the font file `path`.
pub fn user_entry_of(path: &Path) -> Option<PathBuf> {
    user_font_paths().into_iter().find(|p| path.starts_with(p))
}

fn write_list(paths: &[PathBuf]) -> Result<(), String> {
    let file = list_file().ok_or("this system has no folder for app data")?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut text = String::new();
    for p in paths {
        text.push_str(&p.to_string_lossy());
        text.push('\n');
    }
    std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))
}

/// Add the font file or folder `path` (absolute) to the user's list; false when it is listed
/// already, or is inside a listed folder. The list is saved.
pub fn add_user_font_path(path: &Path) -> Result<bool, String> {
    if !path.is_absolute() {
        return Err(format!("{} isn't an absolute path", path.display()));
    }
    if path.to_string_lossy().contains('\n') {
        return Err("a path with a line break can't be listed".into());
    }
    let mut paths = user_font_paths();
    if paths.iter().any(|p| path.starts_with(p)) {
        return Ok(false);
    }
    // A folder that holds entries listed before takes them over.
    paths.retain(|p| !p.starts_with(path));
    paths.push(path.to_path_buf());
    write_list(&paths)?;
    *PATHS.write().unwrap_or_else(PoisonError::into_inner) = Some(paths);
    Ok(true)
}

/// Take `path` off the user's list (the file or folder itself stays); false when it isn't listed.
pub fn remove_user_font_path(path: &Path) -> Result<bool, String> {
    let mut paths = user_font_paths();
    let before = paths.len();
    paths.retain(|p| p != path);
    if paths.len() == before {
        return Ok(false);
    }
    write_list(&paths)?;
    *PATHS.write().unwrap_or_else(PoisonError::into_inner) = Some(paths);
    Ok(true)
}

#[cfg(test)]
#[path = "userfonts_tests.rs"]
mod tests;
