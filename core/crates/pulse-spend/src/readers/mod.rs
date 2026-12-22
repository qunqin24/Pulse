//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
pub mod antigravity_folders;
pub mod copilot_log_reader_desktop;
pub mod copilot_log_reader_otel;
pub mod copilot_log_reader_vscode;
pub mod dsh_zstd_decoder;
readers! {
    codebuff_usage_reader,
    command_code_reader,
    crush_reader,
    freebuff_usage_reader,
    goose_reader,
    mux_usage_reader,
    open_code_review_reader,
    // VS Code task logs precede the Cline CLI when both supply `cline`.
    amp_session_reader,
    antigravity_cli_reader,
    captured_antigravity_reader,
    copilot_log_reader,
    droid_session_reader,
    dsh_usage_reader,
    fx_usage_reader,
    gemini_session_reader,
    gjc_usage_reader,
    jcode_usage_reader,
    openclaw_session_reader,
    pi_family_session_reader,
    reasonix_usage_reader,
}
