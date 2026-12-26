//! Expands `#[derive(TurnCommands)]` into a whole-input command parser.

use std::collections::HashSet;

use esp_agent_patterns::{
    MAX_CAPTURES, Normalization, Pattern, PatternError, Piece, TARGET, TargetRule, cancel_phrase,
    parse_pieces, validate,
};
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::{Data, DeriveInput, Fields, Ident, LitStr, Token, Type, Variant};

/// One action variant with the patterns that spell it.
pub(crate) struct Action<'a> {
    /// The expression that names the variant, such as `Self::TurnOn`.
    pub(crate) constructor: TokenStream,
    pub(crate) fields: Vec<(&'a Ident, &'a Type)>,
    pub(crate) patterns: Vec<Pattern>,
}

/// The generated locals shared by a parser and its alternatives.
pub(crate) struct Bindings {
    pub(crate) input: Ident,
    pub(crate) operations: Ident,
    found: Ident,
    pub(crate) target: Ident,
    index: Ident,
    part: Ident,
    fields: [Ident; MAX_CAPTURES],
}

impl Bindings {
    pub(crate) fn new(prefix: &str) -> Self {
        let ident = |name: &str| format_ident!("{prefix}{name}", span = Span::mixed_site());
        Self {
            input: ident("input"),
            operations: ident("operations"),
            found: ident("found"),
            target: ident("target"),
            index: ident("index"),
            part: ident("part"),
            fields: core::array::from_fn(|i| ident(&format!("field_{i}"))),
        }
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &Ident> {
        [
            &self.input,
            &self.operations,
            &self.found,
            &self.target,
            &self.index,
            &self.part,
        ]
        .into_iter()
        .chain(&self.fields)
    }
}

/// Expands the derive input into the `TurnCommands` implementation.
///
/// Every problem is an error that points at the offending attribute or field.
pub(crate) fn expand(input: proc_macro2::TokenStream) -> syn::Result<TokenStream> {
    let source = input.to_string();
    let input: DeriveInput = syn::parse2(input)?;
    let input_item = &input;
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new(
            input.ident.span(),
            "TurnCommands can only be derived for an enum",
        ));
    };
    let Attributes {
        previous,
        cancel,
        library,
        drafts,
    } = commands_attributes(&input)?;

    let mut seen = HashSet::new();
    let mut actions = Vec::new();
    let mut names = Vec::new();
    for variant in &data.variants {
        if let Some(action) = parse_action(variant, &mut seen)? {
            actions.push(action);
            names.push(variant.ident.unraw().to_string());
        }
    }

    let library = library.map_or_else(library_path, |path| quote!(#path));
    let ident = &input.ident;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    let previous = previous.map_or_else(
        || quote!(::core::option::Option::None),
        |word| quote!(::core::option::Option::Some(#word)),
    );
    let bindings = Bindings::new("__");
    let Bindings { input, target, .. } = &bindings;
    let target = quote!(#library::_private::selector(#target, #previous));
    let alternatives = actions
        .iter()
        .flat_map(|action| {
            action
                .patterns
                .iter()
                .map(|pattern| alternative(&library, action, pattern, &target, &bindings, None))
        })
        .collect::<Vec<_>>();
    let body = parser_body(
        &library,
        &quote!(Self),
        &alternatives,
        &bindings,
        Normalization::Derive,
    );
    // These function aliases keep argument patterns from resolving to caller constants.
    let parameters = fresh_names(
        &source,
        "__",
        ["action", "fields", "field", "text", "matcher"],
    );
    let named_actions = named_actions(&library, &names, &actions, &parameters);
    let cancel = (!cancel.is_empty()).then(|| {
        quote! {
            const CANCEL: &'static [&'static ::core::primitive::str] = &[#(#cancel),*];
        }
    });

    let phrases = actions.iter().enumerate().flat_map(|(index, action)| {
        let library = &library;
        action
            .patterns
            .iter()
            .map(move |pattern| phrase_spec(library, index, action, pattern))
    });
    let [action, values, field, text, _] = &parameters;
    let drafts = drafts
        .then(|| crate::drafts::expand(&library, input_item, &source, &names, &actions))
        .transpose()?;

    Ok(quote! {
        #drafts

        const _: () = {
            #(use ::core::mem::drop as #parameters;)*
            #[automatically_derived]
            impl #impl_generics #library::TurnCommands for #ident #type_generics #where_clause {
                #cancel

                const PREVIOUS: ::core::option::Option<&'static ::core::primitive::str> =
                    #previous;

                const PHRASES: &'static [#library::_private::PhraseSpec] = &[#(#phrases),*];

                fn parse_command(
                    #input: &::core::primitive::str,
                ) -> ::core::option::Option<#library::Command<'_, Self>> {
                    <Self as #library::TurnCommands>::parse_exact(#input).into_option()
                }

                fn parse_exact(
                    #input: &::core::primitive::str,
                ) -> #library::_private::ExactParse<'_, Self> {
                    #body
                }

                fn build_action(
                    #action: ::core::primitive::usize,
                    #values: &[&::core::primitive::str],
                ) -> ::core::option::Option<Self> {
                    <Self as #library::NamedActions>::build(#action, #values)
                }

                fn accepts_action(
                    #action: ::core::primitive::usize,
                    #field: ::core::primitive::usize,
                    #text: &::core::primitive::str,
                ) -> ::core::primitive::bool {
                    <Self as #library::NamedActions>::accepts_field(#action, #field, #text)
                }
            }

            #[automatically_derived]
            impl #impl_generics #library::NamedActions for #ident #type_generics #where_clause {
                #named_actions
            }
        };
    })
}

/// Names generated bindings, with underscores added to `prefix` until `source` holds none.
///
/// The expansion declares each name as a function alias, so the name must differ from those
/// that the enum and its generic bounds refer to.
pub(crate) fn fresh_names<const N: usize>(
    source: &str,
    prefix: &str,
    names: [&str; N],
) -> [Ident; N] {
    let mut prefix = prefix.to_owned();
    while names
        .iter()
        .any(|name| source.contains(&format!("{prefix}{name}")))
    {
        prefix.push('_');
    }
    names.map(|name| format_ident!("{prefix}{name}", span = Span::mixed_site()))
}

/// Generates the declaration of one phrase that a turn can rank.
pub(crate) fn phrase_spec(
    library: &TokenStream,
    action_index: usize,
    action: &Action<'_>,
    pattern: &Pattern,
) -> TokenStream {
    let literals = &pattern.literals;
    let slots = pattern.captures.iter().map(|capture| {
        if capture == TARGET {
            return quote!(#library::_private::TARGET_SLOT);
        }
        let field = action
            .fields
            .iter()
            .position(|(name, _)| *name == capture.as_str())
            .expect("a validated capture names a field");
        quote!(#field)
    });
    quote! {
        #library::_private::PhraseSpec {
            action: #action_index,
            literals: &[#(#literals),*],
            slots: &[#(#slots),*],
        }
    }
}

/// Generates the items of `NamedActions`: the table of the actions and their constructor.
fn named_actions(
    library: &TokenStream,
    names: &[String],
    actions: &[Action<'_>],
    parameters: &[Ident; 5],
) -> TokenStream {
    let [action, values, field, text, matcher] = parameters;
    let specs = names.iter().zip(actions).map(|(name, action)| {
        let fields = action.fields.iter().map(|(field, _)| field.to_string());
        quote!(#library::ActionSpec { name: #name, fields: &[#(#fields),*] })
    });
    let arms = actions.iter().enumerate().map(|(index, variant)| {
        let constructor = &variant.constructor;
        let count = variant.fields.len();
        let fields = variant.fields.iter().enumerate().map(|(i, (name, ty))| {
            quote!(#name: <#ty as ::core::str::FromStr>::from_str(#values[#i]).ok()?)
        });
        quote! {
            #index if #values.len() == #count => {
                ::core::option::Option::Some(#constructor { #(#fields),* })
            }
        }
    });
    let validators = actions.iter().enumerate().flat_map(|(index, variant)| {
        variant.fields.iter().enumerate().map(move |(position, (_, ty))| {
            quote!((#index, #position) => <#ty as ::core::str::FromStr>::from_str(#text).is_ok(),)
        })
    });
    let matchers = actions.iter().enumerate().map(|(index, variant)| {
        let constructor = &variant.constructor;
        let slots = variant
            .fields
            .iter()
            .map(|(_, ty)| quote!(::core::option::Option::<#ty>::None));
        let parsers = variant.fields.iter().enumerate().map(|(i, (_, ty))| {
            let slot = syn::Index::from(i);
            quote!(#i => {
                #values.#slot = <#ty as ::core::str::FromStr>::from_str(#text).ok();
                #values.#slot.is_some()
            })
        });
        let fields = variant.fields.iter().enumerate().map(|(i, (name, _))| {
            let slot = syn::Index::from(i);
            quote!(#name: #values.#slot.take().expect("matched field"))
        });
        quote!(#index => #matcher.typed(
            (#(#slots,)*),
            |#values, #field, #text| match #field { #(#parsers,)* _ => false },
            |#values| #constructor { #(#fields),* },
        ),)
    });
    quote! {
        const ACTIONS: &'static [#library::ActionSpec] = &[#(#specs),*];

        fn accepts_field(
            #action: ::core::primitive::usize,
            #field: ::core::primitive::usize,
            #text: &::core::primitive::str,
        ) -> ::core::primitive::bool {
            match (#action, #field) {
                #(#validators)*
                _ => false,
            }
        }

        fn match_phrase(
            #action: ::core::primitive::usize,
            #matcher: #library::_private::RuntimeMatch<'_, '_, Self>,
        ) -> ::core::primitive::bool {
            match #action {
                #(#matchers)*
                _ => false,
            }
        }

        fn build(
            #action: ::core::primitive::usize,
            #values: &[&::core::primitive::str],
        ) -> ::core::option::Option<Self> {
            match #action {
                #(#arms)*
                _ => ::core::option::Option::None,
            }
        }
    }
}

/// Generates the body of a parser that tries every alternative against the whole input.
///
/// Each alternative returns `None` when the input is ambiguous and otherwise records its
/// command in the parser's result binding.
pub(crate) fn parser_body(
    library: &TokenStream,
    action_ty: &TokenStream,
    alternatives: &[TokenStream],
    bindings: &Bindings,
    normalization: Normalization,
) -> TokenStream {
    let Bindings { input, found, .. } = bindings;
    let trim = match normalization {
        Normalization::Derive => quote!(trim_sentence),
        Normalization::Vocabulary => quote!(trim_vocabulary),
    };
    quote! {
        let #input = #library::_private::#trim(#input);
        let mut #found: ::core::option::Option<#library::_private::ExactParse<'_, #action_ty>> =
            ::core::option::Option::None;
        #(#alternatives)*
        #found.unwrap_or(#library::_private::ExactParse::Missing)
    }
}

/// Generates the matching of one pattern against the whole input.
///
/// `selector` is the expression of the command's selector. It can read the text that the
/// `{target}` capture matched through `locals.target`.
/// `operations`, when present, is a tuple of the constructor and field converters resolved
/// outside the parser body.
pub(crate) fn alternative(
    library: &TokenStream,
    action: &Action<'_>,
    pattern: &Pattern,
    selector: &TokenStream,
    locals: &Bindings,
    operations: Option<&TokenStream>,
) -> TokenStream {
    let Bindings {
        input,
        found,
        target,
        index,
        part,
        ..
    } = locals;
    let constructor = &action.constructor;
    let fields = &action.fields;
    let bindings = &locals.fields[..fields.len()];
    let names = fields.iter().map(|(name, _)| name);
    let capture_match = quote!(#library::_private::CaptureMatch);
    let conversions = pattern
        .captures
        .iter()
        .enumerate()
        .map(|(position, capture)| {
            if capture == TARGET {
                return quote!(#position => #target = #part);
            }
            let i = fields
                .iter()
                .position(|(name, _)| *name == capture.as_str())
                .expect("a validated capture names a field");
            let ty = fields[i].1;
            let binding = &bindings[i];
            let parse = operations.map_or_else(
                || quote!(<#ty as ::core::str::FromStr>::from_str(#part)),
                |operations| {
                    let i = syn::Index::from(i + 1);
                    quote!((#operations.#i)(#part))
                },
            );
            quote! {
                #position => {
                    #binding = #parse.ok();
                    if #binding.is_none() {
                        return #capture_match::Reject;
                    }
                }
            }
        });
    let values = bindings
        .iter()
        .map(|binding| quote!(#binding.take().expect("matched field")));
    let action = if let Some(operations) = operations {
        quote!((#operations.0)((#(#values,)*)))
    } else {
        quote!(#constructor { #(#names: #values),* })
    };
    let literals = &pattern.literals;
    if pattern.captures.is_empty() {
        // A phrase without captures matches the whole trimmed input.
        let [literal] = literals.as_slice() else {
            unreachable!("a pattern without captures has one literal")
        };
        return quote! {
            if #input.eq_ignore_ascii_case(#literal) {
                if #found.is_some() {
                    return #library::_private::ExactParse::Ambiguous;
                }
                #found = ::core::option::Option::Some(#library::_private::ExactParse::Unique(#library::Command {
                    action: #action,
                    target: #selector,
                }));
            }
        };
    }
    let last = pattern.captures.len() - 1;
    let target_binding = pattern
        .captures
        .iter()
        .any(|capture| capture == TARGET)
        .then(|| quote!(let mut #target = "";));
    let command = quote!(#library::Command { action: #action, target: #selector });
    let exact = if target_binding.is_some() {
        quote!(#library::_private::ExactParse::captured(#command, #target))
    } else {
        quote!(#library::_private::ExactParse::Unique(#command))
    };
    quote! {
        {
            #target_binding
            #(let mut #bindings = ::core::option::Option::None;)*
            if #library::_private::split(#input, &[#(#literals),*], |#index, #part| {
                match #index {
                    #(#conversions,)*
                    _ => ::core::unreachable!(),
                }
                if #index == #last {
                    if #found.is_some() {
                        return #capture_match::Ambiguous;
                    }
                    // Every field was accepted along this path. Only the first match needs
                    // to move the values, so shared prefixes never require Clone.
                    #found = ::core::option::Option::Some(#exact);
                }
                #capture_match::Accept
            }) {
                return #library::_private::ExactParse::Ambiguous;
            }
        }
    }
}

/// What the `#[commands(..)]` attributes of the enum declare.
struct Attributes {
    /// An explicit path to the turn API in the consuming crate.
    library: Option<syn::Path>,
    /// The word that refers to the previous target.
    previous: Option<LitStr>,
    /// The normalized cancel phrases, empty when there is no `cancel` clause.
    cancel: Vec<String>,
    /// Whether the enum emits typed drafts.
    drafts: bool,
}

/// Reads the library path, previous-target word, and cancel phrases on the enum.
fn commands_attributes(input: &DeriveInput) -> syn::Result<Attributes> {
    let mut library = None;
    let mut previous = None;
    let mut cancel = None;
    let mut drafts = false;
    for attribute in input
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("commands"))
    {
        attribute.parse_nested_meta(|meta| {
            if meta.path.is_ident("crate") {
                if library.is_some() {
                    return Err(meta.error("repeated `crate` clause"));
                }
                library = Some(meta.value()?.parse()?);
                Ok(())
            } else if meta.path.is_ident("previous") {
                previous = Some(meta.value()?.parse::<LitStr>()?);
                Ok(())
            } else if meta.path.is_ident("cancel") {
                if cancel.is_some() {
                    return Err(meta.error("repeated `cancel` clause"));
                }
                let content;
                syn::parenthesized!(content in meta.input);
                let phrases = content.call(Punctuated::<LitStr, Token![,]>::parse_terminated)?;
                if phrases.is_empty() {
                    return Err(meta.error("`cancel` needs at least one phrase"));
                }
                cancel = Some(cancel_phrases(&phrases)?);
                Ok(())
            } else if meta.path.is_ident("drafts") {
                if drafts {
                    return Err(meta.error("repeated `drafts` clause"));
                }
                drafts = true;
                Ok(())
            } else {
                Err(meta.error(
                    "expected `crate = path`, `previous = \"word\"`, `cancel(\"phrase\", ..)` \
                     or `drafts`",
                ))
            }
        })?;
    }
    Ok(Attributes {
        library,
        previous,
        cancel: cancel.unwrap_or_default(),
        drafts,
    })
}

/// Normalizes and checks the phrases of one `cancel` clause.
///
/// Two phrases are the same when they differ only in ASCII case after normalization.
pub(crate) fn cancel_phrases<'a>(
    phrases: impl IntoIterator<Item = &'a LitStr>,
) -> syn::Result<Vec<String>> {
    let mut normalized: Vec<String> = Vec::new();
    for string in phrases {
        let value = string.value();
        let phrase = cancel_phrase(&value).map_err(|error| {
            let reason = match error {
                PatternError::CaptureInCancel => CAPTURE_IN_CANCEL.to_owned(),
                _ => "empty phrase".to_owned(),
            };
            syn::Error::new(string.span(), reason)
        })?;
        if normalized
            .iter()
            .any(|known| known.eq_ignore_ascii_case(phrase))
        {
            return Err(syn::Error::new(
                string.span(),
                format!("duplicate cancel phrase \"{value}\""),
            ));
        }
        normalized.push(phrase.to_owned());
    }
    Ok(normalized)
}

/// The message for a cancel phrase that holds a capture.
const CAPTURE_IN_CANCEL: &str = "a cancel phrase cannot hold a capture";

/// Reads the patterns of a variant, or `None` for a variant that has no `#[command]`.
fn parse_action<'a>(
    variant: &'a Variant,
    seen: &mut HashSet<Vec<Piece>>,
) -> syn::Result<Option<Action<'a>>> {
    let mut strings = Vec::new();
    for attribute in variant
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("command"))
    {
        let patterns =
            attribute.parse_args_with(Punctuated::<LitStr, Token![,]>::parse_terminated)?;
        if patterns.is_empty() {
            return Err(syn::Error::new_spanned(
                attribute,
                "a command needs at least one pattern",
            ));
        }
        strings.extend(patterns);
    }
    if strings.is_empty() {
        return Ok(None);
    }
    let fields = match &variant.fields {
        Fields::Unit => Vec::new(),
        Fields::Named(named) => named
            .named
            .iter()
            .map(|field| {
                let name = field.ident.as_ref().expect("a named field has a name");
                if name == TARGET {
                    return Err(syn::Error::new(
                        name.span(),
                        "the field name `target` is reserved for the {target} capture",
                    ));
                }
                Ok((name, &field.ty))
            })
            .collect::<syn::Result<Vec<_>>>()?,
        Fields::Unnamed(_) => {
            return Err(syn::Error::new(
                variant.ident.span(),
                "a variant with commands must be a unit or have named fields",
            ));
        }
    };
    let mut patterns = Vec::new();
    for string in &strings {
        patterns.push(parse_pattern(
            string,
            &fields,
            &variant.ident,
            TargetRule::Required,
            Normalization::Derive,
            seen,
        )?);
    }
    Ok(Some(Action {
        constructor: {
            let variant = &variant.ident;
            quote!(Self::#variant)
        },
        fields,
        patterns,
    }))
}

/// Parses and validates one pattern string, and rejects a pattern that `seen` already holds.
///
/// Two patterns are the same when they differ only in the ASCII case of their literals.
pub(crate) fn parse_pattern(
    string: &LitStr,
    fields: &[(&Ident, &Type)],
    variant: &Ident,
    target: TargetRule,
    normalization: Normalization,
    seen: &mut HashSet<Vec<Piece>>,
) -> syn::Result<Pattern> {
    let value = string.value();
    // The build host reads the whole pattern, so that the first broken rule is reported.
    let pieces = match parse_pieces(&value, normalization, usize::MAX) {
        Ok(pieces) => pieces,
        Err(error) => {
            return Err(syn::Error::new(
                string.span(),
                message(&error, &value, variant),
            ));
        }
    };
    let names = fields
        .iter()
        .map(|(name, _)| name.to_string())
        .collect::<Vec<_>>();
    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
    let pattern = validate(&pieces, &names, target).map_err(|error| {
        // A field that no capture names is reported where it is declared.
        let span = match error {
            PatternError::MissingField(missing) => fields
                .iter()
                .find(|(name, _)| *name == missing)
                .map_or_else(|| string.span(), |(name, _)| name.span()),
            _ => string.span(),
        };
        syn::Error::new(span, message(&error, &value, variant))
    })?;
    let key = pieces
        .iter()
        .map(|piece| match piece {
            Piece::Literal(text) => Piece::Literal(text.to_ascii_lowercase()),
            capture @ Piece::Capture(_) => capture.clone(),
        })
        .collect::<Vec<_>>();
    if !seen.insert(key) {
        return Err(syn::Error::new(
            string.span(),
            format!("duplicate pattern \"{value}\""),
        ));
    }
    Ok(pattern)
}

/// Words a refused pattern as a compile error.
///
/// # Panics
///
/// Panics when the build host runs out of memory while checking a pattern.
fn message(error: &PatternError<'_>, pattern: &str, variant: &Ident) -> String {
    match error {
        PatternError::UnclosedCapture => "unclosed capture `{`".to_owned(),
        PatternError::EmptyCapture => "empty capture `{}`".to_owned(),
        PatternError::UnmatchedBrace => "unmatched `}`, write `}}` for a literal brace".to_owned(),
        PatternError::OutOfMemory => {
            panic!("the build host ran out of memory while checking a command pattern")
        }
        PatternError::AdjacentCaptures => {
            format!("adjacent captures in \"{pattern}\" need a literal between them")
        }
        PatternError::UnknownField(name) => {
            format!("unknown field `{name}` in \"{pattern}\"")
        }
        PatternError::TargetInPrevious => {
            "a previous phrase refers to the previous target and cannot hold {target}".to_owned()
        }
        PatternError::RepeatedCapture(name) => format!("repeated capture `{{{name}}}`"),
        PatternError::MissingTarget => format!("\"{pattern}\" needs a {{target}} capture"),
        PatternError::MissingField(field) => {
            format!("missing field `{field}` in \"{pattern}\" of `{variant}`")
        }
        PatternError::EmptyPhrase => "empty phrase".to_owned(),
        PatternError::TooManyCaptures => {
            format!("a pattern holds at most {MAX_CAPTURES} captures")
        }
        PatternError::CaptureInCancel => CAPTURE_IN_CANCEL.to_owned(),
    }
}

/// Returns the path of the turns library from the point of view of the crate being compiled.
///
/// A crate that depends on `esp-agent-turns` names it directly. A firmware that depends only
/// on the `esp-agent` facade reaches the same items through its `turns` module, which
/// re-exports the turns crate's items and its `_private` module.
fn library_path() -> TokenStream {
    let ident = |name: &str| {
        let name = format_ident!("{name}", span = Span::call_site());
        quote!(::#name)
    };
    match crate_name("esp-agent-turns") {
        Ok(FoundCrate::Itself)
            if std::env::var("CARGO_CRATE_NAME").is_ok_and(|name| name == "esp_agent_turns") =>
        {
            quote!(crate)
        }
        Ok(FoundCrate::Itself) => quote!(::esp_agent_turns),
        Ok(FoundCrate::Name(name)) => ident(&name),
        Err(_) => match crate_name("esp-agent") {
            Ok(FoundCrate::Name(name)) => {
                let facade = ident(&name);
                quote!(#facade::turns)
            }
            _ => quote!(::esp_agent_turns),
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn commands_report_invalid_patterns() {
        for (patterns, reason) in [
            ("", "at least one pattern"),
            ("\"dim {target} {missing}\"", "unknown field"),
            ("\"dim {target}\"", "missing field"),
            ("\"dim {target}{level}\"", "adjacent"),
            ("\"dim {level}\"", "target"),
            ("\"dim {target} {level} {level}\"", "repeated"),
            (
                "\"dim {target} {level}\", \"DIM {target} {level}\"",
                "duplicate",
            ),
        ] {
            let source = format!("enum Op {{ #[command({patterns})] Dim {{ level: u8 }} }}");
            assert!(
                super::expand(source.parse().unwrap())
                    .unwrap_err()
                    .to_string()
                    .contains(reason)
            );
        }
    }

    /// Pins every pattern message byte for byte, so that the shared rules cannot reword them.
    #[test]
    fn commands_keep_the_exact_pattern_messages() {
        for (pattern, expected) in [
            ("dim {target", "unclosed capture `{`"),
            ("dim {}", "empty capture `{}`"),
            (
                "dim } {target}",
                "unmatched `}`, write `}}` for a literal brace",
            ),
            (
                "{target}{level}",
                "adjacent captures in \"{target}{level}\" need a literal between them",
            ),
            (
                " {nope} {target}!",
                "unknown field `nope` in \" {nope} {target}!\"",
            ),
            ("{target} {level} {level}", "repeated capture `{level}`"),
            ("dim {level}", "\"dim {level}\" needs a {target} capture"),
            (
                "dim {target}",
                "missing field `level` in \"dim {target}\" of `Dim`",
            ),
        ] {
            let source = format!("enum Op {{ #[command({pattern:?})] Dim {{ level: u8 }} }}");
            let error = super::expand(source.parse().unwrap()).unwrap_err();
            assert_eq!(error.to_string(), expected, "{pattern}");
        }
        let error = super::expand(
            "enum Op { #[command(\"{target} {a} {b} {c} {d} {e} {f} {g} {h}\")] \
             Pick { a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8 } }"
                .parse()
                .unwrap(),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "a pattern holds at most 8 captures");
    }

    #[test]
    fn cancel_attribute_reports_each_invalid_phrase() {
        for (attribute, expected) in [
            ("cancel()", "`cancel` needs at least one phrase"),
            (
                r#"cancel("stop {target}")"#,
                "a cancel phrase cannot hold a capture",
            ),
            (r#"cancel(" ! ")"#, "empty phrase"),
            (
                r#"cancel("stop", "STOP!")"#,
                "duplicate cancel phrase \"STOP!\"",
            ),
            ("crate = a, crate = b", "repeated `crate` clause"),
            (r#"cancel("a"), cancel("b")"#, "repeated `cancel` clause"),
            ("drafts, drafts", "repeated `drafts` clause"),
            (
                r#"other = "x""#,
                "expected `crate = path`, `previous = \"word\"`, `cancel(\"phrase\", ..)` \
                 or `drafts`",
            ),
        ] {
            let source = format!("#[commands({attribute})] enum Op {{}}");
            let error = super::expand(source.parse().unwrap()).unwrap_err();
            assert_eq!(error.to_string(), expected, "{attribute}");
        }
    }

    #[test]
    fn drafts_report_colliding_field_names() {
        let error = super::expand(
            "#[commands(drafts)] enum Op { \
             #[command(\"a {target} {b_c}\")] A { b_c: u8 }, \
             #[command(\"b {target} {c}\")] AB { c: u8 } }"
                .parse()
                .unwrap(),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "duplicate draft field name `ABC`");
    }

    #[test]
    fn commands_report_invalid_variant_declarations() {
        for (variant, reason) in [
            (
                r#"#[command("pick {target}")] Pick { target: u8 }"#,
                "the field name `target` is reserved",
            ),
            (
                r#"#[command("pick {target}")] Pick(u8)"#,
                "a variant with commands must be a unit or have named fields",
            ),
            (
                r#"#[command("{target} {a} {b} {c} {d} {e} {f} {g} {h}")]
                   Pick { a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8 }"#,
                "a pattern holds at most 8 captures",
            ),
        ] {
            let source = format!("enum Op {{ {variant} }}");
            let error = super::expand(source.parse().unwrap()).unwrap_err();
            assert!(error.to_string().contains(reason), "{variant}: {error}");
        }
    }
}
