//! Compile-time model embedding for `esp-agent-model`.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

mod expand;

use std::path::PathBuf;

use proc_macro::TokenStream;
use quote::quote;

/// Compiles the fields of the embedding model for the library macro.
#[proc_macro]
pub fn compile_model(input: TokenStream) -> TokenStream {
    let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return quote!(compile_error!("model! must be invoked from a Cargo build")).into();
    };
    expand::expand(input.into(), &PathBuf::from(manifest_dir)).into()
}
