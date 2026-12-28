//! Folders over a list of files (RSB-36): one tree of folders and, beside it, which folder each
//! item is in. An item is whatever the caller lists: a file's id on a server (where every account
//! has its own tree) or a path on this computer. Folders never touch the items themselves, so
//! moving, renaming or removing a folder changes no file and no id; an item with no entry is at
//! the top level.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Most folders in one tree.
pub const MAX_FOLDERS: usize = 1_000;
/// Deepest nesting (a top-level folder is depth 1).
pub const MAX_DEPTH: usize = 32;
/// Most items placed in folders.
pub const MAX_PLACED: usize = 20_000;
/// Longest folder name (characters).
pub const MAX_NAME: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// The folder it is in (`None`: the top level).
    #[serde(default)]
    pub parent: Option<String>,
    /// Seconds since 1970.
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub updated: u64,
}

/// A tree of folders and where each item is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folders {
    pub folders: Vec<Folder>,
    /// Item → the id of the folder it is in.
    #[serde(rename = "files")]
    pub placed: BTreeMap<String, String>,
}

/// Why a change to a tree wasn't made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderError {
    /// There is no such folder.
    Missing,
    /// The folder holds something: say what becomes of it.
    NotEmpty { folders: usize, files: usize },
    /// The change isn't allowed, for this reason.
    Refused(String),
}

impl std::fmt::Display for FolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FolderError::Missing => f.write_str("there is no such folder"),
            FolderError::NotEmpty { folders, files } => write!(
                f,
                "the folder isn't empty (folders: {folders}, files: {files}): delete it with contents \"move\" to move them to the folder above"
            ),
            FolderError::Refused(why) => f.write_str(why),
        }
    }
}

fn refused(why: &str) -> FolderError {
    FolderError::Refused(why.to_string())
}

/// A folder name as kept: trimmed, without control or text-direction characters.
pub fn clean_name(name: &str) -> String {
    let shown = |c: &char| !c.is_control() && !matches!(c, '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    name.trim().chars().filter(shown).take(MAX_NAME).collect::<String>().trim().to_string()
}

impl Folders {
    /// Nothing is in it: there is nothing to keep.
    pub fn is_unused(&self) -> bool {
        self.folders.is_empty() && self.placed.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// The folder `item` is in (`None`: the top level).
    pub fn folder_of(&self, item: &str) -> Option<&str> {
        self.placed.get(item).map(String::as_str)
    }

    /// The folders directly in `parent` (`None`: the top level).
    pub fn children<'a>(&'a self, parent: Option<&'a str>) -> impl Iterator<Item = &'a Folder> {
        self.folders.iter().filter(move |f| f.parent.as_deref() == parent)
    }

    /// The items directly in folder `id`.
    pub fn items<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a str> {
        self.placed.iter().filter(move |(_, f)| f.as_str() == id).map(|(i, _)| i.as_str())
    }

    /// How deep folder `id` is (1: at the top level).
    fn depth(&self, id: &str) -> usize {
        let mut at = self.get(id);
        let mut depth = 0;
        // Bounded, so a damaged tree with a loop can't hang anything.
        while let Some(f) = at.filter(|_| depth <= MAX_DEPTH) {
            depth += 1;
            at = f.parent.as_deref().and_then(|p| self.get(p));
        }
        depth
    }

    /// How many levels folder `id` and what is in it take.
    fn height(&self, id: &str, left: usize) -> usize {
        if left == 0 {
            return 1;
        }
        1 + self.children(Some(id)).map(|c| self.height(&c.id, left - 1)).max().unwrap_or(0)
    }

    /// `id` is `folder` or somewhere inside it.
    fn within(&self, id: &str, folder: &str) -> bool {
        let mut at = Some(id);
        for _ in 0..=MAX_DEPTH {
            match at {
                Some(a) if a == folder => return true,
                Some(a) => at = self.get(a).and_then(|f| f.parent.as_deref()),
                None => return false,
            }
        }
        false
    }

    /// `parent` as a place to put something `height` levels high.
    fn check_parent(&self, parent: Option<&str>, height: usize) -> Result<(), FolderError> {
        let Some(p) = parent else { return Ok(()) };
        self.get(p).ok_or(FolderError::Missing)?;
        if self.depth(p) + height > MAX_DEPTH {
            return Err(FolderError::Refused(format!("folders nest at most {MAX_DEPTH} deep")));
        }
        Ok(())
    }

    /// A new folder `id` (the caller's, unique) named `name` in `parent`.
    pub fn create(&mut self, id: &str, name: &str, parent: Option<&str>, at: u64) -> Result<Folder, FolderError> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(refused("give the folder a name"));
        }
        if id.is_empty() || self.get(id).is_some() {
            return Err(refused("that folder id is taken"));
        }
        if self.folders.len() >= MAX_FOLDERS {
            return Err(FolderError::Refused(format!("there can be at most {MAX_FOLDERS} folders")));
        }
        self.check_parent(parent, 1)?;
        let made = Folder { id: id.to_string(), name, parent: parent.map(str::to_string), created: at, updated: at };
        self.folders.push(made.clone());
        Ok(made)
    }

    /// Give folder `id` a new name, a new place (`Some(None)`: the top level), or both.
    pub fn update(&mut self, id: &str, name: Option<&str>, parent: Option<Option<&str>>, at: u64) -> Result<Folder, FolderError> {
        self.get(id).ok_or(FolderError::Missing)?;
        let name = name.map(clean_name);
        if name.as_ref().is_some_and(String::is_empty) {
            return Err(refused("give the folder a name"));
        }
        if let Some(p) = parent {
            if p.is_some_and(|p| self.within(p, id)) {
                return Err(refused("a folder can't be moved into itself or a folder inside it"));
            }
            self.check_parent(p, self.height(id, MAX_DEPTH))?;
        }
        let folder = self.folders.iter_mut().find(|f| f.id == id).ok_or(FolderError::Missing)?;
        if let Some(name) = name {
            folder.name = name;
        }
        if let Some(parent) = parent {
            folder.parent = parent.map(str::to_string);
        }
        folder.updated = at;
        Ok(folder.clone())
    }

    /// Put `item` in `folder` (`None`: the top level).
    pub fn place(&mut self, item: &str, folder: Option<&str>) -> Result<(), FolderError> {
        match folder {
            Some(f) => {
                self.get(f).ok_or(FolderError::Missing)?;
                if item.is_empty() {
                    return Err(refused("say which file"));
                }
                if self.placed.len() >= MAX_PLACED && !self.placed.contains_key(item) {
                    return Err(FolderError::Refused(format!("folders hold at most {MAX_PLACED} files")));
                }
                self.placed.insert(item.to_string(), f.to_string());
            }
            None => {
                self.placed.remove(item);
            }
        }
        Ok(())
    }

    /// Remove folder `id`. One that holds something is only removed with `move_contents`: its
    /// folders and items go to the folder above (no item is ever removed). The folders and items
    /// moved.
    pub fn remove(&mut self, id: &str, move_contents: bool) -> Result<(usize, usize), FolderError> {
        let parent = self.get(id).ok_or(FolderError::Missing)?.parent.clone();
        let folders = self.children(Some(id)).count();
        let files = self.items(id).count();
        if (folders > 0 || files > 0) && !move_contents {
            return Err(FolderError::NotEmpty { folders, files });
        }
        for f in &mut self.folders {
            if f.parent.as_deref() == Some(id) {
                f.parent.clone_from(&parent);
            }
        }
        match parent {
            Some(p) => self.placed.values_mut().filter(|f| f.as_str() == id).for_each(|f| f.clone_from(&p)),
            None => self.placed.retain(|_, f| f != id),
        }
        self.folders.retain(|f| f.id != id);
        Ok((folders, files))
    }

    /// Make a tree read from disk or a server sound: ids are unique, every parent is a folder of
    /// the tree and no folder is inside itself (what isn't goes to the top level), and nothing is
    /// placed in a folder that isn't there.
    pub fn repair(&mut self) {
        let mut seen = BTreeSet::new();
        self.folders.retain(|f| !f.id.is_empty() && seen.insert(f.id.clone()));
        self.folders.truncate(MAX_FOLDERS);
        let ids: BTreeSet<String> = self.folders.iter().map(|f| f.id.clone()).collect();
        for f in &mut self.folders {
            if f.parent.as_ref().is_some_and(|p| !ids.contains(p)) {
                f.parent = None;
            }
        }
        for i in 0..self.folders.len() {
            let (id, parent) = (self.folders[i].id.clone(), self.folders[i].parent.clone());
            if parent.is_some_and(|p| self.within(&p, &id)) || self.depth(&id) > MAX_DEPTH {
                self.folders[i].parent = None;
            }
        }
        let ids: BTreeSet<&str> = self.folders.iter().map(|f| f.id.as_str()).collect();
        self.placed.retain(|_, f| ids.contains(f.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a ▸ b ▸ c, with one file in b.
    fn tree() -> Folders {
        let mut t = Folders::default();
        t.create("a", "Apps", None, 1).unwrap();
        t.create("b", "Mobile", Some("a"), 2).unwrap();
        t.create("c", "Screens", Some("b"), 3).unwrap();
        t.place("file-1", Some("b")).unwrap();
        t
    }

    #[test]
    fn folders_nest_rename_and_move_and_keep_their_ids() {
        let mut t = tree();
        t.update("b", Some("  Phone\u{202E} "), None, 9).unwrap();
        assert_eq!(t.get("b").unwrap().name, "Phone");
        t.update("c", None, Some(None), 9).unwrap();
        assert_eq!(t.get("c").unwrap().parent, None);
        assert_eq!((t.folder_of("file-1"), t.get("b").unwrap().parent.as_deref()), (Some("b"), Some("a")));
        t.place("file-1", None).unwrap();
        assert_eq!(t.folder_of("file-1"), None);
        assert_eq!(t.create("d", " \u{7} ", None, 1), Err(refused("give the folder a name")));
        assert_eq!(t.create("d", "x", Some("nowhere"), 1), Err(FolderError::Missing));
        assert_eq!(t.place("file-1", Some("nowhere")), Err(FolderError::Missing));
    }

    #[test]
    fn a_folder_never_moves_into_itself_and_nesting_is_bounded() {
        let mut t = tree();
        for into in ["a", "b", "c"] {
            assert!(matches!(t.update("a", None, Some(Some(into)), 9), Err(FolderError::Refused(_))), "{into}");
        }
        assert_eq!(t, tree(), "a refused move changes nothing");
        let mut deep = Folders::default();
        deep.create("0", "0", None, 0).unwrap();
        for i in 1..MAX_DEPTH {
            deep.create(&i.to_string(), "x", Some(&(i - 1).to_string()), 0).unwrap();
        }
        let last = (MAX_DEPTH - 1).to_string();
        assert!(matches!(deep.create("z", "x", Some(&last), 0), Err(FolderError::Refused(_))));
        deep.create("pair", "x", None, 0).unwrap();
        deep.create("under", "x", Some("pair"), 0).unwrap();
        let one_above = (MAX_DEPTH - 2).to_string();
        assert!(matches!(deep.update("pair", None, Some(Some(&one_above)), 0), Err(FolderError::Refused(_))), "the subtree counts");
    }

    #[test]
    fn removing_a_folder_that_holds_something_needs_a_decision_and_loses_no_file() {
        let mut t = tree();
        assert_eq!(t.remove("b", false), Err(FolderError::NotEmpty { folders: 1, files: 1 }));
        assert_eq!(t, tree());
        assert_eq!(t.remove("b", true), Ok((1, 1)));
        assert_eq!((t.folder_of("file-1"), t.get("c").unwrap().parent.as_deref()), (Some("a"), Some("a")));
        assert_eq!(t.remove("a", true), Ok((1, 1)));
        assert_eq!((t.folder_of("file-1"), t.get("c").unwrap().parent.as_deref()), (None, None));
        assert_eq!(t.remove("c", false), Ok((0, 0)));
        assert!(t.folders.is_empty());
    }

    #[test]
    fn a_damaged_tree_is_made_sound() {
        let mut t = tree();
        t.folders[0].parent = Some("c".into());
        t.folders.push(Folder { id: "d".into(), name: "d".into(), parent: Some("gone".into()), created: 0, updated: 0 });
        t.placed.insert("file-2".into(), "gone".into());
        t.repair();
        assert_eq!(t.get("d").unwrap().parent, None);
        assert_eq!(t.folder_of("file-2"), None);
        assert!(t.folders.iter().all(|f| t.depth(&f.id) <= 3), "the loop is broken: {t:?}");
    }
}
