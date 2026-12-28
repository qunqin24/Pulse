//! Prints what Pulse has saved, for scripts, and is what Claude Code runs as
//! its status line. A console program of its own, because `Pulse.exe` has no
//! console to print to.
use std::{
    io::{Read, Write},
    process::ExitCode,
};

fn print(text: &[u8]) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(text).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let wanted = arguments.next();
    match wanted.as_ref().and_then(|wanted| wanted.to_str()) {
        _ if arguments.next().is_some() => {}
        Some("--statusline") => {
            let mut input = Vec::new();
            // Whatever goes wrong, the user's terminal shows no error.
            let _ = std::io::stdin().lock().read_to_end(&mut input);
            let _ = print(&pulse_shell::status_line(&input));
            return ExitCode::SUCCESS;
        }
        Some("--disconnect-statusline") => {
            return if pulse_shell::leave_status_line() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        Some("--json") => {
            return match pulse_shell::json_report() {
                Ok(mut report) => {
                    report.push(b'\n');
                    print(&report)
                }
                Err(problem) => {
                    eprintln!("pulse-json: {problem}");
                    ExitCode::FAILURE
                }
            };
        }
        _ => {}
    }
    eprintln!("usage: pulse-json --json");
    ExitCode::from(2)
}
