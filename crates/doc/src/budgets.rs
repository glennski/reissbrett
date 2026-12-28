//! How much memory a process lets its caches and histories keep.
//!
//! Every cache and history in the workspace had a fixed size picked for a desktop: 512 MiB for
//! decoded images twice over, 256 MiB for animations, 2 GiB of layers per render thread, a thousand
//! undo steps. A server that opens many files for many people can't afford that, and a desktop with
//! 64 GiB can afford more. So the numbers are one [`Budget`] that the process sets once at startup
//! ([`set`]), before the first render: a server from its own settings ([`Budget::server`]), the
//! desktop app from the machine's memory ([`Budget::machine`]). Until then the defaults hold, which
//! are the values the code had before (a 16 GiB desktop).
//!
//! Only budgets are here, the sizes that decide how much a process keeps over time. The limits that
//! protect against one hostile input (the largest image decoded, the largest font file) stay with
//! the code they guard.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// What a process keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Bytes of pixels each of the two decoded-image caches holds.
    pub image_cache: u64,
    /// Bytes of decoded frames the animated GIFs in the cache hold together.
    pub animation_cache: u64,
    /// Bytes the glass shape cache holds.
    pub glass_cache: u64,
    /// Bytes of nested layers one render thread holds at once.
    pub layer: u64,
    /// Text layouts kept before the cache starts over.
    pub text_layouts: usize,
    /// Undo steps each open document keeps.
    pub history_steps: usize,
    /// Threads that render bands of a page in parallel (0: one for each processor).
    pub render_threads: usize,
}

impl Budget {
    /// What the code kept before budgets existed.
    pub const DEFAULT: Budget = Budget {
        image_cache: 512 * MIB,
        animation_cache: 256 * MIB,
        glass_cache: if cfg!(target_arch = "wasm32") { 32 * MIB } else { 128 * MIB },
        layer: 2 * GIB,
        text_layouts: 4096,
        history_steps: 1000,
        render_threads: 0,
    };

    /// A desktop with `ram` bytes of memory: the caches scale with it, between what a small laptop
    /// can spare and what is worth keeping (a 16 GiB machine gets the default image and glass caches).
    pub fn machine(ram: u64) -> Budget {
        let image_cache = (ram / 32).clamp(128 * MIB, GIB);
        Budget {
            image_cache,
            animation_cache: image_cache / 2,
            glass_cache: (ram / 128).clamp(32 * MIB, 256 * MIB),
            // Never below the largest single layer there is (16 384 px square, 1 GiB): a smaller budget
            // would leave nested layers of a big export out.
            layer: (ram / 8).clamp(GIB, 2 * GIB),
            ..Budget::DEFAULT
        }
    }

    /// A server that may use `memory` bytes in all, on `cpus` processors. Everything else it keeps
    /// (open files, workspaces) is counted by the server itself; these are the caches and histories
    /// of the engine sessions it runs for agents.
    pub fn server(memory: u64, cpus: usize) -> Budget {
        Budget {
            image_cache: (memory / 48).clamp(16 * MIB, 128 * MIB),
            animation_cache: 32 * MIB,
            glass_cache: 16 * MIB,
            layer: 128 * MIB,
            text_layouts: 1024,
            history_steps: 200,
            render_threads: cpus.clamp(1, 4),
        }
    }
}

impl Default for Budget {
    fn default() -> Self {
        Budget::DEFAULT
    }
}

static IMAGE_CACHE: AtomicU64 = AtomicU64::new(Budget::DEFAULT.image_cache);
static ANIMATION_CACHE: AtomicU64 = AtomicU64::new(Budget::DEFAULT.animation_cache);
static GLASS_CACHE: AtomicU64 = AtomicU64::new(Budget::DEFAULT.glass_cache);
static LAYER: AtomicU64 = AtomicU64::new(Budget::DEFAULT.layer);
static TEXT_LAYOUTS: AtomicUsize = AtomicUsize::new(Budget::DEFAULT.text_layouts);
static HISTORY_STEPS: AtomicUsize = AtomicUsize::new(Budget::DEFAULT.history_steps);
static RENDER_THREADS: AtomicUsize = AtomicUsize::new(Budget::DEFAULT.render_threads);

/// Use `b` from now on. Call it once at startup, before anything renders: caches and the render
/// threads read it when they are made.
pub fn set(b: Budget) {
    IMAGE_CACHE.store(b.image_cache, Relaxed);
    ANIMATION_CACHE.store(b.animation_cache, Relaxed);
    GLASS_CACHE.store(b.glass_cache, Relaxed);
    LAYER.store(b.layer, Relaxed);
    TEXT_LAYOUTS.store(b.text_layouts, Relaxed);
    HISTORY_STEPS.store(b.history_steps, Relaxed);
    RENDER_THREADS.store(b.render_threads, Relaxed);
}

/// The budget in force.
pub fn get() -> Budget {
    Budget {
        image_cache: image_cache(),
        animation_cache: animation_cache(),
        glass_cache: glass_cache(),
        layer: layer(),
        text_layouts: text_layouts(),
        history_steps: history_steps(),
        render_threads: render_threads(),
    }
}

/// Bytes of pixels each decoded-image cache holds.
pub fn image_cache() -> u64 {
    IMAGE_CACHE.load(Relaxed)
}

/// Bytes the cached animations' frames take together.
pub fn animation_cache() -> u64 {
    ANIMATION_CACHE.load(Relaxed)
}

/// Bytes the glass shape cache holds.
pub fn glass_cache() -> u64 {
    GLASS_CACHE.load(Relaxed)
}

/// Bytes of nested layers one render thread holds at once.
pub fn layer() -> u64 {
    LAYER.load(Relaxed)
}

/// Text layouts kept before the cache starts over.
pub fn text_layouts() -> usize {
    TEXT_LAYOUTS.load(Relaxed)
}

/// Undo steps each open document keeps.
pub fn history_steps() -> usize {
    HISTORY_STEPS.load(Relaxed)
}

/// Threads that render bands in parallel (0: one for each processor).
pub fn render_threads() -> usize {
    RENDER_THREADS.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_grow_with_the_machine_and_a_server_keeps_far_less_than_a_desktop() {
        let (small, big) = (Budget::machine(4 * GIB), Budget::machine(64 * GIB));
        assert!(small.image_cache < big.image_cache && small.layer < big.layer);
        assert_eq!(Budget::machine(16 * GIB).image_cache, Budget::DEFAULT.image_cache, "a 16 GiB desktop keeps what it always kept");
        let server = Budget::server(3500 * MIB, 16);
        assert!(server.image_cache < small.image_cache && server.layer < small.layer && server.history_steps < small.history_steps);
        assert!(server.render_threads <= 4, "a server renders on a few threads, not on every processor");
    }
}
