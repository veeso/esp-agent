//! Packs the corpus and produces the expression that `pack_corpus!` expands to.

use std::path::Path;

use esp_agent_chunker::ChunkError;
use esp_agent_corpus_packer::{
    CorpusPackError, CorpusPackerConfig, Encoding, SourceDocument, pack_corpus,
};
use esp_agent_model::EmbedderConfig;
use esp_agent_ranking::LexicalConfig;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, Literal, Span, TokenStream};
use quote::quote;
use syn::LitStr;

use crate::input::{Input, LexicalArg};

/// The files of a model folder that `compile_model!` reads and that the artifact depends on.
const MODEL_FILES: [&str; 2] = ["model.safetensors", "tokenizer.json"];

/// Expands the arguments of `pack_corpus!` into an expression that loads the packed corpus.
///
/// A relative path is resolved against `manifest_dir`. Every failure becomes a
/// `compile_error!` spanning the offending argument.
pub(crate) fn expand(input: TokenStream, manifest_dir: &Path) -> TokenStream {
    try_expand(input, manifest_dir).unwrap_or_else(|error| error.to_compile_error())
}

/// A source document read from disk.
struct Source {
    /// The path as written, which is the name of the document.
    name: String,
    /// The absolute path that the build tracks.
    path: String,
    text: String,
}

fn try_expand(input: TokenStream, manifest_dir: &Path) -> syn::Result<TokenStream> {
    let input: Input = syn::parse2(input)?;
    let model_dir = manifest_dir.join(input.model.value());
    let sources = input
        .sources
        .iter()
        .map(|literal| read_source(literal, manifest_dir))
        .collect::<syn::Result<Vec<_>>>()?;

    let mut config = CorpusPackerConfig::default();
    if let Some(name) = &input.encoding {
        config.encoding = name
            .value()
            .parse::<Encoding>()
            .map_err(|error| syn::Error::new(name.span(), error))?;
    }
    if let Some(settings) = &input.settings {
        let mut embedder = EmbedderConfig::default();
        if let Some(max_length) = settings.value.max_length {
            embedder.max_length = max_length;
        }
        if let Some(normalize) = settings.value.normalize {
            embedder.normalize = normalize;
        }
        config.embedder = embedder;
    }
    config.lexical = match input.lexical {
        None | Some(LexicalArg::On) => config.lexical,
        Some(LexicalArg::Off) => None,
        Some(LexicalArg::Candidates(candidates)) => Some(LexicalConfig { candidates }),
    };
    let separators = input
        .chunker
        .as_ref()
        .map(|chunker| chunker.value.separators())
        .unwrap_or_default();
    if let Some(chunker) = &input.chunker {
        config.chunker = chunker.value.config(&separators);
    }

    let documents = sources
        .iter()
        .map(|source| SourceDocument {
            name: &source.name,
            text: &source.text,
        })
        .collect::<Vec<_>>();
    let artifact = pack_corpus(&model_dir, &documents, &config).map_err(|error| {
        let span = match &error {
            CorpusPackError::Chunk {
                document,
                error: ChunkError::Unsplittable { .. } | ChunkError::InvalidSection { .. },
            } => input.sources.get(*document).map(LitStr::span),
            CorpusPackError::Chunk { .. } => input.chunker.as_ref().map(|chunker| chunker.span),
            _ => Some(input.model.span()),
        };
        syn::Error::new(span.unwrap_or_else(Span::call_site), error)
    })?;

    let mut tracked = MODEL_FILES
        .iter()
        .map(|file| utf8(&model_dir.join(file), &input.model))
        .collect::<syn::Result<Vec<_>>>()?;
    tracked.extend(sources.iter().map(|source| source.path.clone()));
    let embedder = &input.embedder;
    let library = library_path();
    let bytes = Literal::byte_string(&artifact);

    Ok(quote! {
        #library::PackedCorpus::from_bytes(#embedder, {
            #[repr(C, align(4))]
            struct Aligned<T>(T)
            where
                T: ?::core::marker::Sized;
            #(const _: &[::core::primitive::u8] = ::core::include_bytes!(#tracked);)*
            static CORPUS: &Aligned<[::core::primitive::u8]> = &Aligned(*#bytes);
            &CORPUS.0
        })
    })
}

/// Reads a source file as UTF-8 text.
fn read_source(literal: &LitStr, manifest_dir: &Path) -> syn::Result<Source> {
    let name = literal.value();
    let path = manifest_dir.join(&name);
    let text = std::fs::read(&path)
        .map_err(|error| format!("cannot read {path}: {error}", path = path.display()))
        .and_then(|bytes| {
            String::from_utf8(bytes).map_err(|_| {
                format!(
                    "the source {path} is not valid UTF-8",
                    path = path.display()
                )
            })
        })
        .map_err(|message| syn::Error::new(literal.span(), message))?;
    Ok(Source {
        name,
        path: utf8(&path, literal)?,
        text,
    })
}

/// Returns a path as text for `include_bytes!`, or an error at `literal`.
fn utf8(path: &Path, literal: &LitStr) -> syn::Result<String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        syn::Error::new(
            literal.span(),
            format!("the path {path} is not valid UTF-8", path = path.display()),
        )
    })
}

/// Returns the path of the module that holds `PackedCorpus`, from the point of view of the
/// crate being compiled.
///
/// A firmware that depends on the `esp-agent` facade reaches it through its `search` module.
/// Otherwise the crate depends on `esp-agent-retrieval` directly.
fn library_path() -> TokenStream {
    resolve(
        crate_name("esp-agent").ok(),
        crate_name("esp-agent-retrieval").ok(),
    )
}

/// Chooses the path from what `Cargo.toml` says about the facade and the retrieval crate.
///
/// `FoundCrate::Itself` is the package that holds the integration tests and doctests, which
/// name it with its external name.
fn resolve(facade: Option<FoundCrate>, retrieval: Option<FoundCrate>) -> TokenStream {
    let ident = |name: &str| {
        // A dependency alias can be a Rust keyword in the caller's edition.
        let name = Ident::new_raw(name, Span::call_site());
        quote!(::#name)
    };
    match (facade, retrieval) {
        (Some(FoundCrate::Name(name)), _) => {
            let facade = ident(&name);
            quote!(#facade::search)
        }
        (Some(FoundCrate::Itself), _) => quote!(::esp_agent::search),
        (None, Some(FoundCrate::Name(name))) => ident(&name),
        (None, _) => quote!(::esp_agent_retrieval),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use esp_agent_corpus_packer::{CorpusPackerConfig, SourceDocument, pack_corpus};
    use esp_agent_pack::test_util::{valid, write_model};
    use proc_macro_crate::FoundCrate;
    use proc_macro2::Literal;
    use quote::quote;

    use super::{expand, library_path, resolve};

    /// Writes `root/model`, `root/a.md`, and `root/b.md`.
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let (tokenizer, header, data) = valid();
        let source = write_model("pack-corpus-model", tokenizer, header, &data);
        let root = tempfile::tempdir().unwrap();
        let model = root.path().join("model");
        std::fs::create_dir(&model).unwrap();
        for file in ["model.safetensors", "tokenizer.json"] {
            std::fs::copy(source.path().join(file), model.join(file)).unwrap();
        }
        std::fs::write(root.path().join("a.md"), "pump seal").unwrap();
        std::fs::write(root.path().join("b.md"), "valve stroke").unwrap();
        (root, model)
    }

    #[test]
    fn expand_tracks_every_source_and_model_file() {
        let (dir, model) = fixture();
        let output = expand(
            quote!(e, model = "model", sources = ["a.md", "b.md"]),
            dir.path(),
        )
        .to_string();
        for file in [
            model.join("model.safetensors"),
            model.join("tokenizer.json"),
            dir.path().join("a.md"),
            dir.path().join("b.md"),
        ] {
            let path = file.display().to_string();
            assert!(
                output.contains(&quote!(::core::include_bytes!(#path)).to_string()),
                "{path} in {output}"
            );
        }
        assert!(output.contains("PackedCorpus :: from_bytes"), "{output}");
    }

    #[test]
    fn expand_embeds_the_artifact_of_the_host_packer() {
        let (dir, model) = fixture();
        let output = expand(
            quote!(e, model = "model", sources = "a.md", lexical = false),
            dir.path(),
        )
        .to_string();
        let text = std::fs::read_to_string(dir.path().join("a.md")).unwrap();
        let config = CorpusPackerConfig {
            lexical: None,
            ..CorpusPackerConfig::default()
        };
        let bytes = pack_corpus(
            &model,
            &[SourceDocument {
                name: "a.md",
                text: &text,
            }],
            &config,
        )
        .unwrap();
        assert!(
            output.contains(&Literal::byte_string(&bytes).to_string()),
            "{output}"
        );
    }

    #[test]
    fn expand_reports_packing_errors_at_the_argument() {
        let (dir, _) = fixture();
        for (input, message) in [
            (quote!(e, model = "missing", sources = "a.md"), "missing"),
            (
                quote!(e, model = "model", sources = "absent.md"),
                "absent.md",
            ),
            (
                quote!(e, model = "model", sources = "a.md", encoding = "int4"),
                "int4",
            ),
            (
                quote!(
                    e,
                    model = "model",
                    sources = "a.md",
                    chunker = recursive {
                        min_tokens: 0,
                        max_tokens: 0,
                        overlap_tokens: 0,
                        separators: []
                    }
                ),
                "the token limit is zero",
            ),
            (
                quote!(
                    e,
                    model = "model",
                    sources = "a.md",
                    chunker = semantic {
                        min_tokens: 1,
                        max_tokens: 8,
                        overlap_tokens: 0,
                        threshold: 2.0
                    }
                ),
                "threshold",
            ),
        ] {
            let output = expand(input, dir.path()).to_string();
            assert!(
                output.contains("compile_error") && output.contains(message),
                "{message} in {output}"
            );
        }
    }

    #[test]
    fn expand_reports_a_source_that_is_not_utf8() {
        let (dir, _) = fixture();
        std::fs::write(dir.path().join("binary.md"), [0xff, 0xfe]).unwrap();
        let output = expand(
            quote!(e, model = "model", sources = "binary.md"),
            dir.path(),
        )
        .to_string();
        assert!(
            output.contains("compile_error") && output.contains("not valid UTF-8"),
            "{output}"
        );
    }

    #[test]
    fn expand_names_the_library_with_absolute_paths() {
        let (dir, _) = fixture();
        let output = expand(quote!(e, model = "model", sources = "a.md"), dir.path()).to_string();
        for part in [
            ":: core :: include_bytes !",
            ":: core :: primitive :: u8",
            ":: esp_agent_retrieval :: PackedCorpus :: from_bytes (e ,",
        ] {
            assert!(output.contains(part), "{part} in {output}");
        }
    }

    #[test]
    fn library_path_prefers_the_facade_then_the_retrieval_crate() {
        let name = |name: &str| Some(FoundCrate::Name(name.to_owned()));
        for (facade, retrieval, expected) in [
            (name("esp_agent"), None, ":: r#esp_agent :: search"),
            (
                name("agent"),
                name("esp_agent_retrieval"),
                ":: r#agent :: search",
            ),
            (Some(FoundCrate::Itself), None, ":: esp_agent :: search"),
            (
                None,
                name("esp_agent_retrieval"),
                ":: r#esp_agent_retrieval",
            ),
            (None, name("retrieval"), ":: r#retrieval"),
            (None, None, ":: esp_agent_retrieval"),
        ] {
            assert_eq!(
                resolve(facade.clone(), retrieval.clone()).to_string(),
                expected,
                "{facade:?} {retrieval:?}"
            );
        }
    }

    #[test]
    fn library_path_falls_back_to_the_retrieval_crate_without_either_dependency() {
        assert_eq!(library_path().to_string(), ":: esp_agent_retrieval");
    }
}
