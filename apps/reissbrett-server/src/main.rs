//! `reissbrett-server`: see `docs/server.md`, or run it with `--help`.

use std::process::ExitCode;

use reissbrett_server::cli::{self, Command};

// Freed memory goes back to the system (see Cargo.toml); the memory report names the allocator.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    reissbrett_text::userfonts::move_fonts_out_of_cache();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match cli::parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("reissbrett-server: {e}\n(reissbrett-server --help lists what it takes)");
            return ExitCode::from(2);
        }
    };
    if cli.command != Command::Serve {
        return match cli::run(&cli) {
            Ok(out) => {
                print!("{out}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("reissbrett-server: {e}");
                ExitCode::FAILURE
            }
        };
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).target(env_logger::Target::Stdout).init();
    let mut running = match reissbrett_server::start(&cli.config) {
        Ok(r) => r,
        Err(e) => {
            log::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    // Serves until SIGTERM, SIGINT or SIGHUP (Ctrl+C or closing the console on Windows), then stops
    // gracefully: open files are saved and compacted, and everyone is told the server is
    // restarting (their apps reconnect once it runs again).
    let (stop, stopped) = std::sync::mpsc::channel();
    if let Err(e) = ctrlc::set_handler(move || {
        let _ = stop.send(());
    }) {
        // Still safe to kill: what was confirmed is on disk already.
        log::warn!("can't watch for stop signals ({e}); stopping won't save open files first");
        loop {
            std::thread::park();
        }
    }
    // Between stop signals, now and then write what the process holds to the log (memory.rs).
    loop {
        running.log_memory();
        running.guard_memory();
        running.back_up();
        match stopped.recv_timeout(std::time::Duration::from_secs(30)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            _ => break,
        }
    }
    log::info!("stopping: saving open files and telling everyone the server is restarting");
    running.stop();
    log::info!("stopped");
    ExitCode::SUCCESS
}
