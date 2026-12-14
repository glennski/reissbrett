//! What this computer has, so the app sizes its caches to it: a design app on a 64 GiB workstation
//! may keep more decoded images than one on an 8 GiB laptop, and neither may fill the memory.

use reissbrett_doc::budgets::{self, Budget};

/// The installed memory in bytes, when the system says (`None`: the defaults stay).
fn installed_ram() -> Option<u64> {
    #[cfg(windows)]
    {
        winsafe::GlobalMemoryStatusEx().ok().map(|m| m.ullTotalPhys)
    }
    #[cfg(target_os = "macos")]
    {
        Some(objc2_foundation::NSProcessInfo::processInfo().physicalMemory())
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
        line.split_whitespace().nth(1)?.parse::<u64>().ok()?.checked_mul(1024)
    }
    #[cfg(target_os = "freebsd")]
    {
        let out = std::process::Command::new("sysctl").args(["-n", "hw.physmem"]).output().ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "freebsd")))]
    {
        None
    }
}

/// Size the process-wide caches and the undo history to this machine. Call it once at start.
pub fn size_budgets() {
    if let Some(ram) = installed_ram() {
        let b = Budget::machine(ram);
        log::info!("{} MiB of memory: image cache {} MiB, history {} steps", ram >> 20, b.image_cache >> 20, b.history_steps);
        budgets::set(b);
    }
}
