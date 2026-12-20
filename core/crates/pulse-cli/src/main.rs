use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args_os().skip(1).ne(["parity"]) {
        eprintln!("usage: pulse-core parity");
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
