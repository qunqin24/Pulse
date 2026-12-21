//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
readers! {
    codebuff_usage_reader,
    command_code_reader,
    crush_reader,
    freebuff_usage_reader,
    goose_reader,
    mux_usage_reader,
    open_code_review_reader,
    // VS Code task logs precede the Cline CLI when both supply `cline`.
}
