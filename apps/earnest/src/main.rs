//! The `earnest` command line: checks models written in TypeScript, Rust or Quint.

mod arguments;
mod cache;
mod changes;
mod changes_quint;
mod checks;
mod commands;
mod confirm;
mod confirm_quint;
mod confirm_reach;
mod discovery;
mod marks;
mod migrate;
mod places;
mod plan;
mod print;
mod quint;
mod reading;
mod run;
mod select;
#[cfg(test)]
mod sources;
mod tla_check;
mod tlc;
mod typecheck;
mod unchanged;
mod verify;
mod view_marks;
mod workers;

use arguments::{Arguments, Command};
use clap::Parser;
use commands::Exit;
use std::process::ExitCode;

const MAIN_STACK: usize = 512 * 1024 * 1024;

fn main() -> ExitCode {
    std::thread::scope(
        |scope| match earnest_threads::start(scope, Some(MAIN_STACK), run) {
            Ok(running) => running
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(_) => run(),
        },
    )
}

fn run() -> ExitCode {
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(error) => {
            let code = if error.use_stderr() {
                Exit::Misused
            } else {
                Exit::Passed
            };
            drop(error.print());
            return code.into();
        }
    };
    let ended = match &arguments.command {
        Command::Check(check) => tla_check::run(check),
        Command::Tlc { arguments } => return tlc::run(arguments),
        Command::Verify(verify) => verify::verify(verify),
        Command::Chart(chart) => commands::chart_command(chart),
        Command::Report(report) => commands::report_command(report),
        Command::Tla(tla) => commands::tla_command(tla),
        Command::Confirm(confirm) => commands::confirm_command(confirm),
    };
    match ended {
        Ok(exit) => exit.into(),
        Err(misuse) => {
            print::to_stderr(&format!("error: {misuse}"));
            Exit::Misused.into()
        }
    }
}
