//! Compile-time turn declarations for `esp-agent-turns`.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

mod catalog;
mod commands;
mod drafts;
mod target;
mod vocabulary;

use proc_macro::TokenStream;

/// Compiles the declarations of `targets!` into a `RawCatalog` expression.
#[proc_macro]
pub fn compile_targets(input: TokenStream) -> TokenStream {
    catalog::expand(input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Compiles the arguments of `target!` into an `Entity` expression.
#[proc_macro]
pub fn compile_target(input: TokenStream) -> TokenStream {
    target::expand(input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Derives the parser of the commands that an action enum accepts.
#[proc_macro_derive(TurnCommands, attributes(command, commands))]
pub fn derive_turn_commands(input: TokenStream) -> TokenStream {
    commands::expand(input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Compiles the phrases of `vocabulary!` into a `Vocabulary` expression.
#[proc_macro]
pub fn compile_vocabulary(input: TokenStream) -> TokenStream {
    vocabulary::expand(input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}
