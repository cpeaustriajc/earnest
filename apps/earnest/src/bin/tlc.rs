//! Native TLA+ checker with TLC command-line conventions.
#[path = "../tlc.rs"]
mod tlc;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let run = || tlc::run(&arguments);
    std::thread::scope(
        |scope| match earnest_threads::start(scope, Some(512 * 1024 * 1024), run) {
            Ok(running) => running
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(_) => run(),
        },
    )
}
