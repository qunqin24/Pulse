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
readers! {
    // VS Code task logs precede the Cline CLI when both supply `cline`.
    amp_session_reader,
    antigravity_cli_reader,
    captured_antigravity_reader,
    copilot_log_reader,
    droid_session_reader,
    gemini_session_reader,
    openclaw_session_reader,
    pi_family_session_reader,
}
