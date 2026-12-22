//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
pub mod antigravity_folders;
readers! {
    copilot_log_reader,
    // VS Code task logs precede the Cline CLI when both supply `cline`.
    antigravity_cli_reader,
    captured_antigravity_reader,
    gemini_session_reader,
}
pub mod copilot_log_reader_desktop;
pub mod copilot_log_reader_otel;
pub mod copilot_log_reader_vscode;
