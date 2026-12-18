//! Compile-time corpus packing for `esp-agent`.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

mod expand;
mod input;

use std::path::PathBuf;

use proc_macro::TokenStream;
use quote::quote;

/// Packs documents into a corpus artifact while the firmware compiles and expands to the
/// expression that loads it.
#[proc_macro]
pub fn pack_corpus(input: TokenStream) -> TokenStream {
    let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") else {
        return quote!(compile_error!(
            "pack_corpus! must be invoked from a Cargo build"
        ))
        .into();
    };
    expand::expand(input.into(), &PathBuf::from(manifest_dir)).into()
}
