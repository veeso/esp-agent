//! Produces the constant `RawModel` expression used by `model!` to construct a `Model`.

use std::path::Path;

use esp_agent_pack::{CompiledModel, Encoding, PackError, compile, encode_table};
use proc_macro2::{Literal, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::{Ident, LitStr, Token};

/// The arguments of `model!`: a folder and, optionally, `encoding = "..."`.
struct Input {
    folder: LitStr,
    encoding: Option<LitStr>,
}

impl Parse for Input {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let folder = input.parse()?;
        if input.is_empty() {
            return Ok(Self {
                folder,
                encoding: None,
            });
        }
        input.parse::<Token![,]>()?;
        let name: Ident = input.parse()?;
        if name != "encoding" {
            return Err(syn::Error::new(
                name.span(),
                format!("unknown argument `{name}`, expected `encoding`"),
            ));
        }
        input.parse::<Token![=]>()?;
        Ok(Self {
            folder,
            encoding: Some(input.parse()?),
        })
    }
}

/// Expands the arguments of `model!` into a constant `RawModel` expression.
///
/// A relative path is resolved against `manifest_dir`. Every failure becomes a
/// `compile_error!` spanning the offending argument.
pub(crate) fn expand(input: TokenStream, manifest_dir: &Path) -> TokenStream {
    try_expand(input, manifest_dir).unwrap_or_else(|error| error.to_compile_error())
}

fn try_expand(input: TokenStream, manifest_dir: &Path) -> syn::Result<TokenStream> {
    let Input {
        folder: literal,
        encoding,
    } = syn::parse2(input)?;
    let encoding = match &encoding {
        Some(name) => name
            .value()
            .parse()
            .map_err(|error| syn::Error::new(name.span(), error))?,
        None => Encoding::F32,
    };
    let model = compile(&manifest_dir.join(literal.value()))
        .map_err(|error| syn::Error::new(literal.span(), error))?;

    let utf8 = |path: &Path| {
        path.to_str().map(str::to_owned).ok_or_else(|| {
            syn::Error::new(
                literal.span(),
                format!("the path {path} is not valid UTF-8", path = path.display()),
            )
        })
    };
    let model_path = utf8(&model.model_path)?;
    let tokenizer_path = utf8(&model.tokenizer_path)?;
    let Table {
        items,
        tensor_start,
        tensor_end,
        scales,
        encoding,
    } = table(&model, encoding, &model_path)
        .map_err(|error| syn::Error::new(literal.span(), error))?;
    let vocab = Literal::byte_string(&model.vocab_blob);
    let tensor_start = Literal::usize_suffixed(tensor_start);
    let tensor_end = Literal::usize_suffixed(tensor_end);
    let vocab_size = Literal::usize_suffixed(model.vocab_size);
    let dim = Literal::usize_suffixed(model.dim);
    let unk_id = Literal::u32_suffixed(model.unk_id);
    let max_chars_per_word = Literal::usize_suffixed(model.max_chars_per_word);

    Ok(quote! {
        {
            #[repr(C, align(4))]
            struct Aligned<T>(T)
            where
                T: ?::core::marker::Sized;
            #items
            static VOCAB: &Aligned<[::core::primitive::u8]> = &Aligned(*#vocab);
            const _: &[::core::primitive::u8] = ::core::include_bytes!(#tokenizer_path);
            RawModel {
                file: &TABLE.0,
                tensor_start: #tensor_start,
                tensor_end: #tensor_end,
                scales: #scales,
                encoding: Encoding::#encoding,
                vocab: &VOCAB.0,
                vocab_size: #vocab_size,
                dim: #dim,
                unk_id: #unk_id,
                max_chars_per_word: #max_chars_per_word,
            }
        }
    })
}

/// The parts of the expansion that depend on how the table is stored.
struct Table {
    /// Declares `TABLE`, the bytes that hold the table, and whatever else it needs.
    items: TokenStream,
    tensor_start: usize,
    tensor_end: usize,
    /// The expression of the scales.
    scales: TokenStream,
    /// The variant of `Encoding`.
    encoding: Ident,
}

/// Includes the model file as it is for `f32`, and embeds the quantized table otherwise.
fn table(model: &CompiledModel, encoding: Encoding, model_path: &str) -> Result<Table, PackError> {
    let (variant, feature) = match encoding {
        Encoding::F32 => ("F32", None),
        Encoding::F16 => ("F16", Some("f16")),
        Encoding::Int8PerTable => ("Int8PerTable", Some("int8")),
        Encoding::Int8PerRow => ("Int8PerRow", Some("int8")),
    };
    let variant = format_ident!("{variant}");
    let Some(feature) = feature else {
        return Ok(Table {
            items: quote! {
                static TABLE: &Aligned<[::core::primitive::u8]> =
                    &Aligned(*::core::include_bytes!(#model_path));
            },
            tensor_start: model.tensor_start,
            tensor_end: model.tensor_end,
            scales: quote!(&[]),
            encoding: variant,
        });
    };
    let encoded = encode_table(model, encoding)?;
    let weights = Literal::byte_string(&encoded.weights);
    let scales = Literal::byte_string(&encoded.scales);
    let message = format!("enable the `{feature}` feature of esp-agent-model");
    Ok(Table {
        // The assertion fails the build even where the model is not built in a constant.
        // The model file is still included, so that a change to it rebuilds the firmware.
        items: quote! {
            const _: () = ::core::assert!(Encoding::#variant.is_enabled(), #message);
            const _: &[::core::primitive::u8] = ::core::include_bytes!(#model_path);
            static TABLE: &Aligned<[::core::primitive::u8]> = &Aligned(*#weights);
            static SCALES: &Aligned<[::core::primitive::u8]> = &Aligned(*#scales);
        },
        tensor_start: 0,
        tensor_end: encoded.weights.len(),
        scales: quote!(&SCALES.0),
        encoding: variant,
    })
}

#[cfg(test)]
mod tests {
    use esp_agent_pack::compile;
    use esp_agent_pack::test_util::{valid, write_model};
    use quote::quote;

    use super::expand;

    fn valid_folder(name: &str) -> tempfile::TempDir {
        let (tokenizer, header, data) = valid();
        write_model(name, tokenizer, header, &data)
    }

    #[test]
    fn expand_resolves_paths_against_the_manifest_dir() {
        let dir = valid_folder("expand-relative");
        let dir = dir.path();
        let parent = dir.parent().expect("the folder has a parent");
        let name = dir
            .file_name()
            .expect("the folder has a name")
            .to_string_lossy()
            .into_owned();

        let output = expand(quote!(#name), parent).to_string();

        let model_path = dir.join("model.safetensors").display().to_string();
        let inclusion = quote!(::core::include_bytes!(#model_path)).to_string();
        assert!(output.contains(&inclusion), "{output}");
        assert!(output.contains("RawModel"), "{output}");
    }

    #[test]
    #[cfg(unix)]
    #[cfg_attr(target_vendor = "apple", ignore = "APFS requires UTF-8 filenames")]
    fn expand_reports_non_utf8_model_paths() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let model = valid_folder("expand-non-utf8");
        let root = tempfile::tempdir().unwrap();
        let manifest = root.path().join(OsStr::from_bytes(b"manifest-\xff"));
        std::fs::create_dir(&manifest).unwrap();
        symlink(model.path(), manifest.join("model")).unwrap();

        let output = expand(quote!("model"), &manifest).to_string();
        assert!(output.contains("compile_error"), "{output}");
        assert!(output.contains("model.safetensors"), "{output}");
        assert!(output.contains("not valid UTF-8"), "{output}");
    }

    #[test]
    fn expand_tracks_the_tokenizer_file() {
        let dir = valid_folder("expand-tracks");
        let dir = dir.path();
        let name = dir.display().to_string();

        let output = expand(quote!(#name), std::path::Path::new("/unused")).to_string();

        let tokenizer_path = dir.join("tokenizer.json").display().to_string();
        let inclusion = quote!(::core::include_bytes!(#tokenizer_path)).to_string();
        assert!(output.contains(&inclusion), "{output}");
    }

    #[test]
    fn expand_reports_compile_errors() {
        let dir = std::env::temp_dir().join(format!(
            "esp-agent-model-macros-expand-missing-{pid}",
            pid = std::process::id()
        ));
        let message = compile(&dir)
            .expect_err("the folder does not exist")
            .to_string();
        let name = dir.display().to_string();

        let output = expand(quote!(#name), std::path::Path::new("/unused")).to_string();

        assert!(output.contains("compile_error"), "{output}");
        assert!(output.contains(&quote!(#message).to_string()), "{output}");
    }

    #[test]
    fn expand_quantizes_the_table_for_an_encoding() {
        let dir = valid_folder("expand-encoding");
        let name = dir.path().display().to_string();
        let unused = std::path::Path::new("/unused");

        let output = expand(quote!(#name, encoding = "int8-row"), unused).to_string();
        for expected in ["Int8PerRow", "scales"] {
            assert!(output.contains(expected), "{expected} in {output}");
        }

        for (input, token) in [
            (quote!(#name, encoding = "int4"), "int4"),
            (quote!(#name, encode = "f16"), "encode"),
        ] {
            let output = expand(input, unused).to_string();
            assert!(output.contains("compile_error"), "{output}");
            assert!(output.contains(token), "{output}");
        }
    }

    #[test]
    fn expand_rejects_non_string_input() {
        let output = expand(quote!(42), std::path::Path::new("/unused")).to_string();

        assert!(output.contains("compile_error"), "{output}");
        assert!(output.contains("expected string literal"), "{output}");
    }

    #[test]
    fn expand_reports_a_weight_that_overflows_f16() {
        let (tokenizer, header, mut data) = valid();
        data[8..12].copy_from_slice(&65_520.0_f32.to_le_bytes());
        let dir = write_model("expand-f16-overflow", tokenizer, header, &data);
        let name = dir.path().display().to_string();

        let output = expand(
            quote!(#name, encoding = "f16"),
            std::path::Path::new("/unused"),
        )
        .to_string();
        assert!(output.contains("compile_error"), "{output}");
        assert!(output.contains("row 1, column 0"), "{output}");
    }
}
