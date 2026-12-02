//! Compile-time model embedding for `esp-agent`.

mod catalog;
mod commands;
mod expand;
mod target;
mod vocabulary;

use std::path::PathBuf;

use proc_macro::TokenStream;
use quote::quote;

/// Compiles the declarations of `targets!` into a `RawCatalog` expression.
#[proc_macro]
pub fn compile_targets(input: TokenStream) -> TokenStream {
    catalog::expand(input.into())
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

/// Compiles the arguments of `target!` into a `DynamicTarget` expression.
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

/// Compiles the fields of the embedding model for the library macro.
#[proc_macro]
pub fn compile_model(input: TokenStream) -> TokenStream {
    let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return quote!(compile_error!("model! must be invoked from a Cargo build")).into();
    };
    expand::expand(input.into(), &PathBuf::from(manifest_dir)).into()
}
