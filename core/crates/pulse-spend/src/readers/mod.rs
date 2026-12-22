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
    // VS Code task logs precede the Cline CLI when both supply `cline`.
    amp_session_reader,
    antigravity_cli_reader,
    augment_usage_reader,
    captured_antigravity_reader,
    captured_cursor,
    captured_hindsight,
    captured_mcode,
    captured_trae,
    captured_warp,
    cherry_studio_reader,
    codebuff_usage_reader,
    command_code_reader,
    copilot_log_reader,
    crush_reader,
    devin_desktop,
    droid_session_reader,
    dsh_usage_reader,
    freebuff_usage_reader,
    fx_usage_reader,
    gemini_session_reader,
    gjc_usage_reader,
    goose_reader,
    hermes_reader,
    jcode_usage_reader,
    junie_usage_reader,
    kiro_reader,
    lm_studio_usage_reader,
    micode,
    minimax_code_session,
    mux_usage_reader,
    open_code_review_reader,
    openclaw_session_reader,
    pi_family_session_reader,
    prime_agent_session,
    qwen_session,
    reasonix_usage_reader,
    tencent_buddy,
    unsloth_reader,
    vscode_task_log_reader,
    zcode,
    zed_reader,
    cline_cli_reader,
}
