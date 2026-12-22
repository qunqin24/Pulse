//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
readers! {
    zed_reader,
    kiro_reader,
    vscode_task_log_reader,
    junie_usage_reader,
    augment_usage_reader,
    // VS Code task logs precede the Cline CLI when both supply `cline`.
}
