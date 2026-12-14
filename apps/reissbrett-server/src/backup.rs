//! Backups the server makes of its own data directory while it runs: `reissbrett-YYYYMMDD-HHMMSS`
//! folders in `backup_dir`, the newest `backup_keep` kept, one every `backup_every_hours`.
//!
//! The copy is taken without stopping the server, so it is as good as a plain copy of a running
//! directory (`docs/server.md`, Backups): it restores, but may lose a file's changes since its last
//! compaction. A copy is built in a `.partial-` folder and renamed when it is whole, so a folder
//! with the prefix is always complete.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDateTime, Utc};

use crate::disk;

const PREFIX: &str = "reissbrett-";
const PARTIAL: &str = ".partial-";
const STAMP: &str = "%Y%m%d-%H%M%S";
/// The free space a copy needs beyond the data's size, as a share of it (so a full disk isn't filled).
const HEADROOM_PERCENT: u64 = 10;
/// How long after a failed copy the next is tried.
const RETRY: Duration = Duration::from_secs(3600);

/// When and where to back up.
#[derive(Clone, Debug)]
pub struct Plan {
    pub data: PathBuf,
    pub dir: PathBuf,
    pub every: Duration,
    pub keep: usize,
}

/// What a finished copy came to.
#[derive(Debug, PartialEq, Eq)]
pub struct Made {
    pub name: String,
    pub files: u64,
    pub bytes: u64,
}

fn name_at(at: DateTime<Utc>) -> String {
    format!("{PREFIX}{}", at.format(STAMP))
}

fn time_of(name: &str) -> Option<DateTime<Utc>> {
    let stamp = name.strip_prefix(PREFIX)?;
    NaiveDateTime::parse_from_str(stamp, STAMP).ok().map(|t| t.and_utc())
}

/// The finished backups in `dir`, oldest first.
fn backups(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| time_of(n).is_some()).collect();
    names.sort();
    names
}

/// Copy `from` into `to` (made here), leaving out `skip` and unfinished `.tmp` files. Returns the
/// files and bytes copied.
fn copy_tree(from: &Path, to: &Path, skip: &Path) -> io::Result<(u64, u64)> {
    fs::create_dir_all(to)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(to, fs::Permissions::from_mode(0o700))?;
    }
    let (mut files, mut bytes) = (0, 0);
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        if path == skip || path.extension().is_some_and(|e| e == "tmp") {
            continue;
        }
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let (f, b) = copy_tree(&path, &target, skip)?;
            files += f;
            bytes += b;
        } else if kind.is_file() {
            match fs::copy(&path, &target) {
                Ok(n) => {
                    files += 1;
                    bytes += n;
                }
                // A file removed since the listing (a compaction's leftovers, an unpublished file).
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok((files, bytes))
}

fn size_of(path: &Path, skip: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .filter(|e| e.path() != skip)
        .map(|e| match e.file_type() {
            Ok(k) if k.is_dir() => size_of(&e.path(), skip),
            Ok(k) if k.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// Make one backup now, then drop the oldest beyond `plan.keep`.
pub fn run(plan: &Plan, at: DateTime<Utc>) -> Result<Made, String> {
    let name = name_at(at);
    fs::create_dir_all(&plan.dir).map_err(|e| format!("can't make the backup folder {}: {e}", plan.dir.display()))?;
    // What an earlier, interrupted copy left.
    for e in fs::read_dir(&plan.dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(PARTIAL) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let need = size_of(&plan.data, &plan.dir);
    if let Some(free) = disk::free_bytes(&plan.dir)
        && free < need + need / 100 * HEADROOM_PERCENT
    {
        return Err(format!("not enough room for a backup: {} MiB free, {} MiB of data", free >> 20, need >> 20));
    }
    let partial = plan.dir.join(format!("{PARTIAL}{name}"));
    let (files, bytes) = match copy_tree(&plan.data, &partial, &plan.dir) {
        Ok(done) => done,
        Err(e) => {
            let _ = fs::remove_dir_all(&partial);
            return Err(format!("the backup of {} failed: {e}", plan.data.display()));
        }
    };
    fs::rename(&partial, plan.dir.join(&name)).map_err(|e| format!("can't finish the backup {name}: {e}"))?;
    let all = backups(&plan.dir);
    for old in all.iter().take(all.len().saturating_sub(plan.keep.max(1))) {
        if let Err(e) = fs::remove_dir_all(plan.dir.join(old)) {
            log::warn!("can't remove the old backup {old}: {e}");
        }
    }
    Ok(Made { name, files, bytes })
}

/// Starts a backup when one is due; call [`Schedule::tick`] now and then.
pub struct Schedule {
    plan: Option<Plan>,
    job: Option<JoinHandle<()>>,
    /// When the last one was started by this process; before that, the newest folder's own time.
    last: Option<Instant>,
    /// The last copy failed (set by its thread): it is tried again after [`RETRY`], not after a whole interval.
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Schedule {
    pub fn new(plan: Option<Plan>) -> Schedule {
        Schedule { plan, job: None, last: None, failed: Default::default() }
    }

    /// Whether a backup is due at `now` given the newest one's time.
    fn due(&self, newest: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
        let Some(plan) = &self.plan else { return false };
        match (self.last, newest) {
            (Some(at), _) => at.elapsed() >= plan.every,
            (None, Some(t)) => now.signed_duration_since(t).to_std().is_ok_and(|age| age >= plan.every),
            (None, None) => true,
        }
    }

    /// Start a backup on its own thread when one is due and none is running.
    pub fn tick(&mut self) {
        if self.job.as_ref().is_some_and(|j| !j.is_finished()) {
            return;
        }
        self.job = None;
        let Some(plan) = self.plan.clone() else { return };
        if self.failed.swap(false, std::sync::atomic::Ordering::Relaxed) {
            // As if the last one had been made `RETRY` before it is due.
            self.last = Instant::now().checked_sub(plan.every.saturating_sub(RETRY));
        }
        let newest = backups(&plan.dir).last().and_then(|n| time_of(n));
        let now = Utc::now();
        if !self.due(newest, now) {
            return;
        }
        self.last = Some(Instant::now());
        let failed = self.failed.clone();
        self.job = Some(std::thread::spawn(move || {
            let began = Instant::now();
            match run(&plan, now) {
                Ok(m) => log::info!(
                    "event=backup ok name={} files={} mb={} secs={:.1} dir={}",
                    m.name,
                    m.files,
                    m.bytes >> 20,
                    began.elapsed().as_secs_f32(),
                    plan.dir.display()
                ),
                Err(e) => {
                    log::error!("event=backup failed: {e}");
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TempDir;

    fn plan(dir: &TempDir, keep: usize) -> Plan {
        let data = dir.path().join("data");
        fs::create_dir_all(data.join("files/abc")).unwrap();
        fs::write(data.join("server.key"), b"key").unwrap();
        fs::write(data.join("files/abc/snapshot"), vec![7u8; 4096]).unwrap();
        fs::write(data.join("files/abc/snapshot.tmp"), b"half").unwrap();
        Plan { data, dir: dir.path().join("backups"), every: Duration::from_secs(3600), keep }
    }

    fn at(minutes: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + minutes * 60, 0).unwrap()
    }

    #[test]
    fn a_backup_holds_the_data_but_not_unfinished_writes_and_is_never_half_made() {
        let dir = TempDir::new("backup-copy");
        let plan = plan(&dir, 3);
        let made = run(&plan, at(0)).unwrap();
        let copy = plan.dir.join(&made.name);
        assert_eq!(fs::read(copy.join("files/abc/snapshot")).unwrap().len(), 4096);
        assert_eq!(fs::read(copy.join("server.key")).unwrap(), b"key");
        assert!(!copy.join("files/abc/snapshot.tmp").exists());
        assert_eq!(made.files, 2);
        assert!(fs::read_dir(&plan.dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(PARTIAL)));
    }

    #[test]
    fn only_the_newest_few_are_kept_and_a_backup_folder_inside_the_data_is_not_copied_into_itself() {
        let dir = TempDir::new("backup-prune");
        let mut plan = plan(&dir, 2);
        plan.dir = plan.data.join("backups");
        for m in 0..4 {
            run(&plan, at(m)).unwrap();
        }
        let kept = backups(&plan.dir);
        assert_eq!(kept, [name_at(at(2)), name_at(at(3))], "the oldest were removed");
        assert!(!plan.dir.join(&kept[1]).join("backups").exists(), "no copy of the backups inside a backup");
    }

    #[test]
    fn a_backup_is_due_when_the_newest_is_older_than_the_interval_or_there_is_none() {
        let dir = TempDir::new("backup-due");
        let s = Schedule::new(Some(plan(&dir, 3)));
        assert!(s.due(None, at(0)), "the first one");
        assert!(!s.due(Some(at(0)), at(30)), "half an hour after the last");
        assert!(s.due(Some(at(0)), at(61)), "an hour and a minute after");
        assert!(!Schedule::new(None).due(None, at(0)), "turned off");
    }
}
