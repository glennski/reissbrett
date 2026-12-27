//! Each account's folders (RSB-36): `<data>/folders/<account>.json`, a
//! [`Folders`] tree and which of the account's files is in which folder.
//!
//! Folders are one account's own way of arranging its list. They grant and take away nothing: who
//! may open a file is `meta.account` and its members, as before, and a file someone shared with the
//! account can be arranged like its own without its owner or anyone else seeing where. A file
//! without an entry (every file from before folders) is at the top level, so there is nothing to
//! migrate. Removing a folder never removes a file.

use std::fs;
use std::path::PathBuf;

use reissbrett_collab::folders::{Folder, FolderError, Folders};
use reissbrett_collab_net::token;

use super::{AccountError, FOLDERS, Store, disk, now, valid_id, write_json};

/// Largest folders file read.
const MAX_FILE: u64 = 4 << 20;

impl From<FolderError> for AccountError {
    fn from(e: FolderError) -> Self {
        match e {
            FolderError::Missing => AccountError::Missing,
            FolderError::NotEmpty { folders, files } => AccountError::NotEmpty { folders, files },
            FolderError::Refused(why) => AccountError::Refused(why),
        }
    }
}

impl Store {
    fn folders_path(&self, account: &str) -> Result<PathBuf, String> {
        if !valid_id(account) {
            return Err("that isn't an account".into());
        }
        Ok(self.root.join(FOLDERS).join(format!("{account}.json")))
    }

    /// `account`'s tree, holding only the files it has a role in now. `Err`: the kept file can't
    /// be read (it is left as it is).
    pub fn account_folders(&self, account: &str) -> Result<Folders, String> {
        let path = self.folders_path(account)?;
        if !path.exists() {
            return Ok(Folders::default());
        }
        let mut tree: Folders =
            serde_json::from_slice(&disk::read_capped(&path, MAX_FILE)?).map_err(|e| format!("this account's folders are damaged ({e})"))?;
        tree.repair();
        tree.placed.retain(|file, _| self.role_of(account, file).is_some());
        Ok(tree)
    }

    /// Change `account`'s tree and keep it. A tree that can't be read isn't written over.
    fn change_folders<R>(&mut self, account: &str, change: impl FnOnce(&mut Folders) -> Result<R, FolderError>) -> Result<R, AccountError> {
        let mut tree = self.account_folders(account).map_err(AccountError::Refused)?;
        let before = tree.clone();
        let done = change(&mut tree)?;
        if tree != before {
            if let Some(why) = self.low_disk() {
                return Err(AccountError::Refused(why));
            }
            let path = self.folders_path(account).map_err(AccountError::Refused)?;
            fs::create_dir_all(self.root.join(FOLDERS))
                .map_err(|e| e.to_string())
                .and_then(|()| write_json(&path, &tree))
                .map_err(|e| AccountError::Refused(format!("couldn't keep the folders: {e}")))?;
        }
        Ok(done)
    }

    /// A new folder of `account` in `parent` (`None`: the top level).
    pub fn create_folder(&mut self, account: &str, name: &str, parent: Option<&str>) -> Result<Folder, AccountError> {
        let id = token::file_id().map_err(AccountError::Refused)?;
        self.change_folders(account, |t| t.create(&id, name, parent, now()))
    }

    /// Rename folder `id` of `account`, move it (`Some(None)`: to the top level), or both.
    pub fn update_folder(&mut self, account: &str, id: &str, name: Option<&str>, parent: Option<Option<&str>>) -> Result<Folder, AccountError> {
        self.change_folders(account, |t| t.update(id, name, parent, now()))
    }

    /// Remove folder `id` of `account`; one that holds something only with `move_contents` (into
    /// the folder above). The folders and files moved.
    pub fn remove_folder(&mut self, account: &str, id: &str, move_contents: bool) -> Result<(usize, usize), AccountError> {
        self.change_folders(account, |t| t.remove(id, move_contents))
    }

    /// Put `file` (one `account` has a role in) into its folder `folder` (`None`: the top level).
    pub fn place_file(&mut self, account: &str, file: &str, folder: Option<&str>) -> Result<(), AccountError> {
        if self.role_of(account, file).is_none() {
            return Err(AccountError::Missing);
        }
        if let Some(f) = folder
            && self.account_folders(account).map_err(AccountError::Refused)?.get(f).is_none()
        {
            return Err(AccountError::Refused("there is no such folder".into()));
        }
        self.change_folders(account, |t| t.place(file, folder))
    }
}
