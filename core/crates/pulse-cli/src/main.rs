use std::process::ExitCode;
mod report;
#[cfg(target_os = "macos")]
mod smoke;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args == ["--json"] {
        return report::run();
    }
    #[cfg(target_os = "macos")]
    if let [command, id] = args.as_slice() {
        if command == "smoke" {
            return smoke::run(id.to_str().unwrap_or_default()).await;
        }
    }
    if args != ["parity"] {
        eprintln!("usage: pulse-core parity | --json");
        return ExitCode::from(2);
    }
    match pulse_parity::run_all().await {
        Ok((cases, steps)) => {
            println!("{cases} scenarios, {steps} steps");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
