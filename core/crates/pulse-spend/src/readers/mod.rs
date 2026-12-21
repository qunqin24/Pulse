//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
pub mod dsh_zstd_decoder;
readers! {
    // VS Code task logs precede the Cline CLI when both supply `cline`.
    dsh_usage_reader,
    fx_usage_reader,
    gjc_usage_reader,
    jcode_usage_reader,
    reasonix_usage_reader,
}
