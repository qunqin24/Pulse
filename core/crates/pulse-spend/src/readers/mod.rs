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
    tencent_buddy,
    zcode,
    qwen_session,
    minimax_code_session,
    micode,
    prime_agent_session,
}
