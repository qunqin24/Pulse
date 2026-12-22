//! Register one module per line between the braces. Helper-only modules use
//! `pub mod ...;` outside the macro. Each reader defines `pub const READER`.
macro_rules! readers {
    ($($module:ident,)*) => {
        $(pub mod $module;)*
        pub const ALL: &[crate::Reader] = &[$($module::READER,)*];
    };
}
readers! {
    captured_cursor,
    captured_hindsight,
    captured_mcode,
    captured_trae,
    captured_warp,
    devin_desktop,
    // VS Code task logs precede the Cline CLI when both supply `cline`.
}
