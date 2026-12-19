//! The arguments of `pack_corpus!`.

use esp_agent_chunker::ChunkConfig;
use proc_macro2::Span;
use syn::parse::{Parse, ParseStream};
use syn::{Expr, Ident, LitBool, LitFloat, LitInt, LitStr, Token, braced, bracketed};

/// A parsed value and the span of the tokens that hold it.
pub(crate) struct Spanned<T> {
    pub(crate) value: T,
    pub(crate) span: Span,
}

/// The embedder settings that the packer overrides.
#[derive(Default)]
pub(crate) struct EmbedderArg {
    pub(crate) max_length: Option<usize>,
    pub(crate) normalize: Option<bool>,
}

/// The strategy-specific part of a `chunker` argument.
pub(crate) enum Strategy {
    Recursive { separators: Vec<String> },
    Semantic { threshold: f32 },
}

/// A `chunker` argument.
pub(crate) struct ChunkerArg {
    pub(crate) min_tokens: usize,
    pub(crate) max_tokens: usize,
    pub(crate) overlap_tokens: usize,
    pub(crate) strategy: Strategy,
}

impl ChunkerArg {
    /// The separators of the recursive strategy, or none.
    pub(crate) fn separators(&self) -> Vec<&str> {
        match &self.strategy {
            Strategy::Recursive { separators } => separators.iter().map(String::as_str).collect(),
            Strategy::Semantic { .. } => Vec::new(),
        }
    }

    /// The chunk configuration, borrowing the separators that [`separators`](Self::separators) returned.
    pub(crate) fn config<'a>(&self, separators: &'a [&'a str]) -> ChunkConfig<'a> {
        let (min_tokens, max_tokens, overlap_tokens) =
            (self.min_tokens, self.max_tokens, self.overlap_tokens);
        match self.strategy {
            Strategy::Recursive { .. } => ChunkConfig::Recursive {
                min_tokens,
                max_tokens,
                overlap_tokens,
                separators,
            },
            Strategy::Semantic { threshold } => ChunkConfig::Semantic {
                min_tokens,
                max_tokens,
                overlap_tokens,
                threshold,
            },
        }
    }
}

/// A `lexical` argument.
pub(crate) enum LexicalArg {
    Off,
    On,
    Candidates(usize),
}

/// The arguments of `pack_corpus!`: an embedder expression and `key = value` pairs.
pub(crate) struct Input {
    pub(crate) embedder: Expr,
    pub(crate) model: LitStr,
    pub(crate) sources: Vec<LitStr>,
    pub(crate) encoding: Option<LitStr>,
    pub(crate) settings: Option<Spanned<EmbedderArg>>,
    pub(crate) chunker: Option<Spanned<ChunkerArg>>,
    pub(crate) lexical: Option<LexicalArg>,
}

impl Parse for Input {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let embedder = input.parse()?;
        let mut model = None;
        let mut sources = None;
        let mut encoding = None;
        let mut settings = None;
        let mut chunker = None;
        let mut lexical = None;
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match key.to_string().as_str() {
                "model" => set(&mut model, &key, input.parse()?)?,
                "sources" => set(&mut sources, &key, parse_sources(input)?)?,
                "encoding" => set(&mut encoding, &key, input.parse()?)?,
                "embedder" => set(&mut settings, &key, parse_embedder(input)?)?,
                "chunker" => set(&mut chunker, &key, parse_chunker(input)?)?,
                "lexical" => set(&mut lexical, &key, parse_lexical(input)?)?,
                _ => {
                    return Err(syn::Error::new(
                        key.span(),
                        format!("unknown argument `{key}`"),
                    ));
                }
            }
        }
        Ok(Self {
            embedder,
            model: required(model, "model")?,
            sources: required(sources, "sources")?,
            encoding,
            settings,
            chunker,
            lexical,
        })
    }
}

/// Stores the value of an argument, which may appear once.
fn set<T>(slot: &mut Option<T>, key: &Ident, value: T) -> syn::Result<()> {
    if slot.is_some() {
        return Err(syn::Error::new(
            key.span(),
            format!("duplicate argument `{key}`"),
        ));
    }
    *slot = Some(value);
    Ok(())
}

/// Returns the value of a required argument or field, reported at the macro call.
fn required<T>(value: Option<T>, name: &str) -> syn::Result<T> {
    value.ok_or_else(|| syn::Error::new(Span::call_site(), format!("missing `{name}`")))
}

/// Parses `"path"` or `["path", ...]` with at least one path.
fn parse_sources(input: ParseStream<'_>) -> syn::Result<Vec<LitStr>> {
    if !input.peek(syn::token::Bracket) {
        return Ok(vec![input.parse()?]);
    }
    let content;
    let bracket = bracketed!(content in input);
    let sources = parse_strings(&content)?;
    if sources.is_empty() {
        return Err(syn::Error::new(
            bracket.span.join(),
            "`sources` needs at least one source",
        ));
    }
    Ok(sources)
}

/// Parses comma-separated string literals until the end of the stream.
fn parse_strings(input: ParseStream<'_>) -> syn::Result<Vec<LitStr>> {
    syn::punctuated::Punctuated::<LitStr, Token![,]>::parse_terminated(input)
        .map(|strings| strings.into_iter().collect())
}

/// Parses `{ name: value, ... }`, handing each field to `field`, which returns `false` for a
/// name it does not know. Returns the span of the braces.
fn parse_fields(
    input: ParseStream<'_>,
    mut field: impl FnMut(&str, ParseStream<'_>) -> syn::Result<bool>,
) -> syn::Result<Span> {
    let content;
    let brace = braced!(content in input);
    let mut seen = Vec::new();
    while !content.is_empty() {
        let name: Ident = content.parse()?;
        content.parse::<Token![:]>()?;
        if seen.contains(&name) {
            return Err(syn::Error::new(
                name.span(),
                format!("duplicate field `{name}`"),
            ));
        }
        if !field(&name.to_string(), &content)? {
            return Err(syn::Error::new(
                name.span(),
                format!("unknown field `{name}`"),
            ));
        }
        seen.push(name);
        if content.is_empty() {
            break;
        }
        content.parse::<Token![,]>()?;
    }
    Ok(brace.span.join())
}

fn parse_embedder(input: ParseStream<'_>) -> syn::Result<Spanned<EmbedderArg>> {
    let mut value = EmbedderArg::default();
    let span = parse_fields(input, |name, content| {
        match name {
            "max_length" => value.max_length = Some(content.parse::<LitInt>()?.base10_parse()?),
            "normalize" => value.normalize = Some(content.parse::<LitBool>()?.value),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Spanned { value, span })
}

fn parse_chunker(input: ParseStream<'_>) -> syn::Result<Spanned<ChunkerArg>> {
    let kind: Ident = input.parse()?;
    if kind != "recursive" && kind != "semantic" {
        return Err(syn::Error::new(
            kind.span(),
            "expected `recursive` or `semantic`",
        ));
    }
    let recursive = kind == "recursive";
    let (mut min_tokens, mut max_tokens, mut overlap_tokens) = (None, None, None);
    let (mut separators, mut threshold) = (None, None);
    parse_fields(input, |name, content| {
        match name {
            "min_tokens" => min_tokens = Some(content.parse::<LitInt>()?.base10_parse()?),
            "max_tokens" => max_tokens = Some(content.parse::<LitInt>()?.base10_parse()?),
            "overlap_tokens" => overlap_tokens = Some(content.parse::<LitInt>()?.base10_parse()?),
            "separators" if recursive => {
                let list;
                bracketed!(list in content);
                separators = Some(
                    parse_strings(&list)?
                        .iter()
                        .map(LitStr::value)
                        .collect::<Vec<_>>(),
                );
            }
            "threshold" if !recursive => threshold = Some(parse_float(content)?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let (min_tokens, max_tokens, overlap_tokens) = (
        required(min_tokens, "min_tokens")?,
        required(max_tokens, "max_tokens")?,
        required(overlap_tokens, "overlap_tokens")?,
    );
    let strategy = if recursive {
        Strategy::Recursive {
            separators: required(separators, "separators")?,
        }
    } else {
        Strategy::Semantic {
            threshold: required(threshold, "threshold")?,
        }
    };
    Ok(Spanned {
        value: ChunkerArg {
            min_tokens,
            max_tokens,
            overlap_tokens,
            strategy,
        },
        span: kind.span(),
    })
}

/// Parses a float or integer literal with an optional minus sign.
fn parse_float(input: ParseStream<'_>) -> syn::Result<f32> {
    let negative = input.parse::<Option<Token![-]>>()?.is_some();
    let lookahead = input.lookahead1();
    let value: f32 = if lookahead.peek(LitFloat) {
        input.parse::<LitFloat>()?.base10_parse()?
    } else if lookahead.peek(LitInt) {
        input.parse::<LitInt>()?.base10_parse()?
    } else {
        return Err(lookahead.error());
    };
    Ok(if negative { -value } else { value })
}

fn parse_lexical(input: ParseStream<'_>) -> syn::Result<LexicalArg> {
    if input.peek(LitBool) {
        return Ok(if input.parse::<LitBool>()?.value {
            LexicalArg::On
        } else {
            LexicalArg::Off
        });
    }
    let mut candidates = None;
    parse_fields(input, |name, content| {
        if name != "candidates" {
            return Ok(false);
        }
        candidates = Some(content.parse::<LitInt>()?.base10_parse()?);
        Ok(true)
    })?;
    Ok(candidates.map_or(LexicalArg::On, LexicalArg::Candidates))
}

#[cfg(test)]
mod tests {
    use quote::quote;

    use super::Input;

    #[test]
    fn parses_every_argument_form() {
        for input in [
            quote!(e, model = "m", sources = "a.md"),
            quote!(
                e,
                sources = ["a.md", "b.md"],
                model = "m",
                encoding = "int8-row",
            ),
            quote!(e, model = "m", sources = "a.md", embedder = { max_length: 128, normalize: false }),
            quote!(e, model = "m", sources = "a.md", embedder = { normalize: false }),
            quote!(
                e,
                model = "m",
                sources = "a.md",
                chunker = recursive {
                    min_tokens: 32,
                    max_tokens: 128,
                    overlap_tokens: 16,
                    separators: ["\n\n", "\n", " "]
                }
            ),
            quote!(
                e,
                model = "m",
                sources = "a.md",
                chunker = semantic {
                    min_tokens: 8,
                    max_tokens: 64,
                    overlap_tokens: 0,
                    threshold: 0.4
                }
            ),
            quote!(e, model = "m", sources = "a.md", lexical = false),
            quote!(e, model = "m", sources = "a.md", lexical = { candidates: 8 }),
        ] {
            syn::parse2::<Input>(input.clone()).unwrap_or_else(|error| panic!("{input}: {error}"));
        }
    }

    #[test]
    fn reports_argument_errors() {
        for (input, message) in [
            (quote!(e, sources = "a.md"), "missing `model`"),
            (quote!(e, model = "m"), "missing `sources`"),
            (quote!(e, model = "m", sources = []), "at least one source"),
            (
                quote!(e, model = "m", sources = "a.md", encode = "f16"),
                "unknown argument `encode`",
            ),
            (
                quote!(e, model = "m", model = "n", sources = "a.md"),
                "duplicate argument `model`",
            ),
            (
                quote!(
                    e,
                    model = "m",
                    sources = "a.md",
                    chunker = fixed { max_tokens: 8 }
                ),
                "expected `recursive` or `semantic`",
            ),
            (
                quote!(
                    e,
                    model = "m",
                    sources = "a.md",
                    chunker = recursive { max_tokens: 8 }
                ),
                "missing `min_tokens`",
            ),
            (
                quote!(
                    e,
                    model = "m",
                    sources = "a.md",
                    chunker = recursive {
                        min_tokens: 1,
                        max_tokens: 8,
                        overlap_tokens: 0,
                        separators: [],
                        size: 1
                    }
                ),
                "unknown field `size`",
            ),
            (
                quote!(e, model = "m", sources = "a.md", lexical = { size: 8 }),
                "unknown field `size`",
            ),
        ] {
            let error = syn::parse2::<Input>(input)
                .err()
                .expect("the input is invalid")
                .to_string();
            assert!(
                error.contains(message),
                "{error} does not contain {message}"
            );
        }
    }
}
