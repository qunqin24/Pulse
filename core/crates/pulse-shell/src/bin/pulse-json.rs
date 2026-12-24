//! Prints what Pulse has saved, for scripts. A console program of its own,
//! because `Pulse.exe` has no console to print to.
use std::{io::Write, process::ExitCode};

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_none_or(|first| first != "--json") || arguments.next().is_some() {
        eprintln!("usage: pulse-json --json");
        return ExitCode::from(2);
    }
    match pulse_shell::json_report() {
        Ok(mut report) => {
            report.push(b'\n');
            match std::io::stdout().lock().write_all(&report) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            }
        }
        Err(problem) => {
            eprintln!("pulse-json: {problem}");
            ExitCode::FAILURE
        }
    }
}
