//! The memory report: `event=memory` lines in the log, so an operator can see what the process
//! holds, and which of it grows, before the host runs short (RSS, then what the server itself keeps:
//! connections and their queues, open files, agent workspaces, and the process-wide caches that
//! never shrink by themselves).
//!
//! A line is written when the server starts, every [`EVERY`] and whenever the resident size moved by
//! [`STEP`] since the last one (so a burst shows up when it happens, not minutes later).

use std::time::{Duration, Instant};

use reissbrett_collab_net::hub::Hosting;

use crate::web::mcp::Mcp;

/// Longest the log goes without a memory line.
pub const EVERY: Duration = Duration::from_secs(300);
/// A change of the resident size (bytes) that is reported at once.
pub const STEP: u64 = 128 << 20;
/// Files and workspaces named in a report (the largest, then the longest idle).
const LISTED: usize = 5;

/// What the operating system says the process holds, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub rss: u64,
    /// The most the resident size has been.
    pub peak: u64,
    pub swap: u64,
}

/// Read `VmRSS`, `VmHWM` and `VmSwap` from the text of `/proc/<pid>/status`.
pub fn parse_status(text: &str) -> Option<Process> {
    let kib = |key: &str| -> Option<u64> {
        let line = text.lines().find(|l| l.starts_with(key))?;
        let n: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        n.checked_mul(1024)
    };
    Some(Process { rss: kib("VmRSS:")?, peak: kib("VmHWM:").unwrap_or(0), swap: kib("VmSwap:").unwrap_or(0) })
}

/// This process's memory (Linux; `None` elsewhere, where the report leaves it out).
pub fn process() -> Option<Process> {
    parse_status(&std::fs::read_to_string("/proc/self/status").ok()?)
}

/// How the resident size stands against the memory the server may use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Fine,
    /// Close to the limit: the server frees what it can and starts no new agent workspace.
    Short,
}

/// The level at resident size `rss` of `limit` bytes, given the one before: from 80% of the limit
/// the server is short of memory, and it is fine again below 65% (so it doesn't flap).
pub fn level(rss: u64, limit: u64, was: Level) -> Level {
    let percent = |p: u64| limit / 100 * p;
    match was {
        Level::Fine if rss >= percent(80) => Level::Short,
        Level::Short if rss < percent(65) => Level::Fine,
        was => was,
    }
}

/// The first number of a cgroup limit file (`max` and unreadable values mean no limit).
fn parse_limit(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// `MemTotal` of `/proc/meminfo`, in bytes.
fn parse_meminfo_total(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    line.split_whitespace().nth(1)?.parse::<u64>().ok()?.checked_mul(1024)
}

/// The memory this process may use: the container's limit when there is one (cgroup v2, then v1),
/// else the machine's (Linux; `None` elsewhere).
pub fn available_bytes() -> Option<u64> {
    let machine = std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| parse_meminfo_total(&t));
    let cgroup = ["/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/memory/memory.limit_in_bytes"]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok().and_then(|t| parse_limit(&t)));
    match (cgroup, machine) {
        (Some(c), Some(m)) => Some(c.min(m)),
        (c, m) => c.or(m),
    }
}

/// When the next line is due.
pub struct Watch {
    at: Instant,
    rss: Option<u64>,
    started: bool,
}

impl Default for Watch {
    fn default() -> Self {
        Watch { at: Instant::now(), rss: None, started: false }
    }
}

impl Watch {
    /// Whether a line is due now, given the resident size `rss` (when known). Calling it with
    /// `true` result means the line is written: the watch starts counting again from it.
    pub fn due(&mut self, rss: Option<u64>) -> bool {
        let moved = matches!((rss, self.rss), (Some(now), Some(then)) if now.abs_diff(then) >= STEP);
        if self.started && !moved && self.at.elapsed() < EVERY {
            return false;
        }
        self.started = true;
        self.at = Instant::now();
        self.rss = rss;
        true
    }
}

fn mb(bytes: impl TryInto<u64>) -> u64 {
    bytes.try_into().unwrap_or(u64::MAX) >> 20
}

/// The report lines for `hosting` (and the agent workspaces `mcp` keeps, when it has any), at
/// second `now` since 1970.
pub fn lines(hosting: &Hosting, mcp: Option<&Mcp>, now: u64) -> Vec<String> {
    let rooms = hosting.rooms();
    let workspaces = mcp.map(|m| m.workspaces(now)).unwrap_or_default();
    let images = reissbrett_render::images::cache_bytes();
    let text = reissbrett_text::memory();
    let mut head = String::from("event=memory");
    if let Some(p) = process() {
        head += &format!(" rss_mb={} peak_mb={} swap_mb={}", mb(p.rss), mb(p.peak), mb(p.swap));
    }
    head += &format!(
        " conns={} queued_mb={} in_flight_mb={} reading_mb={} rooms={} room_log_mb={} workspaces={} workspace_files={}",
        hosting.connections(),
        mb(hosting.queued_bytes()),
        mb(hosting.in_flight_bytes()),
        mb(hosting.reading_bytes()),
        rooms.len(),
        mb(rooms.iter().map(|r| r.log_bytes).sum::<usize>()),
        workspaces.len(),
        workspaces.iter().map(|w| w.open_files).sum::<usize>(),
    );
    head += &format!(
        " img_decoded_mb={} img_padded_mb={} img_anim_mb={} glass_mb={} text_layouts={} fonts={} font_heap_mb={}",
        mb(images.decoded),
        mb(images.padded),
        mb(images.animations),
        mb(reissbrett_render::glass::cache_bytes()),
        text.layouts,
        text.faces,
        mb(text.font_bytes),
    );
    let mut out = vec![head];
    for r in rooms.iter().take(LISTED) {
        let file: String = r.file.chars().take(8).collect();
        out.push(format!(
            "event=memory_room file={file} people={} seq={} log_mb={} nodes={} images={}",
            r.people,
            r.seq,
            mb(r.log_bytes),
            r.nodes,
            r.images
        ));
    }
    let mut idle = workspaces;
    idle.sort_by(|a, b| b.open_files.cmp(&a.open_files).then(a.idle_secs.cmp(&b.idle_secs)));
    for w in idle.iter().take(LISTED) {
        out.push(format!("event=memory_workspace account={} dev={} open_files={} idle_s={}", w.account, w.dev, w.open_files, w.idle_secs));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_text_gives_the_three_sizes_in_bytes() {
        let text = "Name:\treissbrett-serv\nVmHWM:\t 3302776 kB\nVmRSS:\t 2824848 kB\nVmSwap:\t  388044 kB\nThreads:\t21\n";
        let p = parse_status(text).unwrap();
        assert_eq!((p.rss, p.peak, p.swap), (2_824_848 << 10, 3_302_776 << 10, 388_044 << 10));
        assert!(parse_status("Name:\tx\n").is_none(), "no VmRSS: nothing to report");
    }

    #[test]
    fn a_line_is_due_first_then_only_when_memory_moves() {
        let mut w = Watch::default();
        assert!(w.due(Some(100 << 20)), "the first report is due at once");
        assert!(!w.due(Some(150 << 20)), "a small change waits for the next interval");
        assert!(w.due(Some(300 << 20)), "a big jump is reported when it happens");
        assert!(!w.due(Some(301 << 20)), "and counts from there");
        assert!(w.due(Some(100 << 20)), "a big drop is reported too");
    }

    #[test]
    fn the_server_is_short_of_memory_near_its_limit_and_fine_again_well_below_it() {
        let gib = 1u64 << 30;
        assert_eq!(level(gib, 4 * gib, Level::Fine), Level::Fine);
        assert_eq!(level(7 * gib / 2, 4 * gib, Level::Fine), Level::Short);
        assert_eq!(level(3 * gib, 4 * gib, Level::Fine), Level::Fine, "75% is not yet short");
        // In between, it stays as it was: no flapping around one value.
        assert_eq!(level(3 * gib, 4 * gib, Level::Short), Level::Short);
        assert_eq!(level(11 * gib / 4, 4 * gib, Level::Fine), Level::Fine);
        assert_eq!(level(2 * gib, 4 * gib, Level::Short), Level::Fine);
    }

    #[test]
    fn a_container_limit_reads_as_a_number_and_unlimited_as_none() {
        assert_eq!(parse_limit("3670016000\n"), Some(3_670_016_000));
        assert_eq!(parse_limit("max\n"), None);
        assert_eq!(parse_meminfo_total("MemTotal:       16318464 kB\nMemFree: 1 kB\n"), Some(16_318_464 << 10));
    }
}
