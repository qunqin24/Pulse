# Pulse core

Run `cargo fmt --check`, `cargo build --locked`, `cargo clippy --locked --all-targets -- -D warnings`
and `cargo test --locked` here with stable Rust (edition 2024). Commit the workspace lockfile.
The Swift package and release scripts do not depend on Cargo.

Build checks the workspace on Linux, Windows and macOS. For a temporary branch,
use `gh workflow run ci.yml --ref <branch> -f core_only=true` to run just the core checks.
