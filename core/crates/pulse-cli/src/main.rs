use std::process::ExitCode;
mod live;
mod report;
#[cfg(target_os = "macos")]
mod smoke;
mod summary;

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
    let words: Vec<_> = args.iter().filter_map(|arg| arg.to_str()).collect();
    if words.len() == args.len() {
        match words.as_slice() {
            ["key", action, account] => return live::key(action, account),
            ["read", account, options @ ..] => return live::read(account, options).await,
            _ => {}
        }
    }
    if args != ["parity"] {
        eprintln!("usage: pulse-core parity | --json | {}", live::USAGE);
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
