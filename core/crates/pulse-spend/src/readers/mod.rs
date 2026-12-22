//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
readers! {
    // VS Code task logs precede the Cline CLI when both supply `cline`.
    cherry_studio_reader,
    hermes_reader,
    lm_studio_usage_reader,
    unsloth_reader,
}
