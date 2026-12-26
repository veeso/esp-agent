//! Emits the draft types of `#[commands(drafts)]` and the conversions they need.

use std::collections::HashSet;

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::{DeriveInput, GenericParam, Generics, Ident, Lifetime, parse_quote};

use crate::commands::{Action, fresh_names};

/// The variant of the field enum that stands for the target.
const TARGET_FIELD: &str = "Target";

/// Generates the field enum, the draft alias, the typed arguments, and `DraftCommands`.
///
/// `source` is the text of `input`, and `names` are the variant names of `actions`, in the same
/// order.
pub(crate) fn expand(
    library: &TokenStream,
    input: &DeriveInput,
    source: &str,
    names: &[String],
    actions: &[Action<'_>],
) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    let visibility = &input.vis;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    let base = ident.unraw();
    let field_ty = format_ident!("{base}Field", span = Span::call_site());
    let draft_ty = format_ident!("{base}Draft", span = Span::call_site());
    // The prefix keeps a firmware type such as `ActionPending` usable in the fields.
    let pending_ty = format_ident!("__{base}Pending", span = Span::call_site());
    let line = line_lifetime(&input.generics);
    let draft_generics = draft_generics(&input.generics, &line);
    let (draft_impl, draft_arguments, _) = draft_generics.split_for_impl();

    let fields = field_variants(names, actions)?;
    let field_docs = fields
        .iter()
        .zip(names)
        .zip(actions)
        .map(|((row, name), action)| {
            row.iter()
                .zip(&action.fields)
                .map(move |(variant, (field, _))| {
                    let doc = format!("The `{}` field of `{name}`.", field.unraw());
                    quote!(#[doc = #doc] #variant,)
                })
        });
    let field_docs = field_docs.flatten();

    // Named by index, because the name of an action can be a keyword, as in `r#type`.
    let variants = (0..actions.len())
        .map(|index| format_ident!("Action{index}", span = Span::call_site()))
        .collect::<Vec<_>>();
    let pending_variants = variants.iter().zip(actions).map(|(variant, action)| {
        let types = action.fields.iter().map(|(_, ty)| ty);
        quote!(#variant(#(::core::option::Option<#types>),*),)
    });
    // The arguments of a generic action name its parameters, even when no field does.
    let marker = (!input.generics.params.is_empty()).then(|| {
        quote! {
            __Marker(
                ::core::marker::PhantomData<fn() -> #ident #type_generics>,
                ::core::convert::Infallible,
            ),
        }
    });

    // The function aliases of these names keep patterns from resolving to caller constants.
    // The first two are the documented parameters of `parse_draft`, so they get no prefix.
    let [line_arg, limits_arg] = fresh_names(source, "", ["input", "limits"]);
    let [
        action_arg,
        field_arg,
        pending_arg,
        text_arg,
        slot_name,
        never,
        value,
    ] = fresh_names(
        source,
        "__",
        [
            "action", "field", "pending", "text", "slot", "never", "value",
        ],
    );
    let most_fields = actions.iter().map(|action| action.fields.len()).max();
    let values = (0..most_fields.unwrap_or_default())
        .map(|field| format_ident!("{value}_{field}"))
        .collect::<Vec<_>>();
    let aliases = [
        &line_arg,
        &limits_arg,
        &action_arg,
        &field_arg,
        &pending_arg,
        &text_arg,
        &slot_name,
        &never,
    ]
    .into_iter()
    .chain(&values);

    let mut field_arms = Vec::new();
    let mut locate_arms = Vec::new();
    let mut start_arms = Vec::new();
    let mut action_arms = Vec::new();
    let mut missing_arms = Vec::new();
    let mut set_arms = Vec::new();
    let mut finish_arms = Vec::new();
    for (index, ((action, variant), row)) in actions.iter().zip(&variants).zip(&fields).enumerate()
    {
        let bindings = &values[..action.fields.len()];
        let nones = action
            .fields
            .iter()
            .map(|_| quote!(::core::option::Option::None));
        start_arms.push(quote!(#index => #pending_ty::#variant(#(#nones),*),));
        action_arms.push(quote!(#pending_ty::#variant(..) => #index,));
        for (position, ((_, ty), name)) in action.fields.iter().zip(row).enumerate() {
            field_arms.push(quote!((#index, #position) => #field_ty::#name,));
            locate_arms.push(
                quote!(#field_ty::#name => ::core::option::Option::Some((#index, #position)),),
            );
            let slot = (0..action.fields.len()).map(|other| {
                if other == position {
                    quote!(#slot_name)
                } else {
                    quote!(_)
                }
            });
            let slot = slot.collect::<Vec<_>>();
            missing_arms.push(quote! {
                (#pending_ty::#variant(#(#slot),*), #position) => {
                    ::core::option::Option::Some(#slot_name.is_none())
                }
            });
            set_arms.push(quote! {
                (#pending_ty::#variant(#(#slot),*), #position) if #slot_name.is_none() => {
                    *#slot_name = <#ty as ::core::str::FromStr>::from_str(#text_arg).ok();
                    #slot_name.is_some()
                }
            });
        }
        let constructor = &action.constructor;
        let names = action.fields.iter().map(|(name, _)| name);
        finish_arms.push(quote! {
            #pending_ty::#variant(#(#bindings),*) => {
                ::core::option::Option::Some(#constructor { #(#names: #bindings?),* })
            }
        });
    }
    if marker.is_some() {
        action_arms.push(quote!(#pending_ty::__Marker(_, #never) => match #never {},));
        finish_arms.push(quote!(#pending_ty::__Marker(_, #never) => match #never {},));
    }

    let field_doc = format!("The values that a draft of [`{base}`] can miss.");
    let draft_doc = format!("An unfinished command of [`{base}`].");
    let pending_doc = format!("The typed arguments of an unfinished command of [`{base}`].");
    let target_doc = "The target of the command.";
    let target = format_ident!("{TARGET_FIELD}");
    Ok(quote! {
        #[doc = #field_doc]
        #[derive(
            ::core::clone::Clone,
            ::core::marker::Copy,
            ::core::fmt::Debug,
            ::core::cmp::Eq,
            ::core::cmp::PartialEq,
        )]
        #visibility enum #field_ty {
            #[doc = #target_doc]
            #target,
            #(#field_docs)*
        }

        #[doc = #draft_doc]
        #visibility type #draft_ty #draft_impl =
            #library::CommandDraft<#line, #ident #type_generics>;

        const _: () = {
            #(
                #[allow(unused_imports)]
                use ::core::mem::drop as #aliases;
            )*

            #[doc = #pending_doc]
            #[doc(hidden)]
            #visibility enum #pending_ty #impl_generics #where_clause {
                #(#pending_variants)*
                #marker
            }

            impl #impl_generics #ident #type_generics #where_clause {
                /// Reads `input` with the command patterns without running anything.
                ///
                /// # Errors
                ///
                /// Returns the error of a limit that the line exceeds.
                #visibility fn parse_draft<#line>(
                    #line_arg: &#line ::core::primitive::str,
                    #limits_arg: &#library::DraftLimits,
                ) -> ::core::result::Result<
                    #library::ParseOutcome<#line, Self, #draft_ty #draft_arguments, #field_ty>,
                    #library::DraftError,
                > {
                    #library::_private::parse_draft::<Self>(#line_arg, #limits_arg)
                }
            }

            #[automatically_derived]
            #[allow(unreachable_code, unused_variables, clippy::match_single_binding)]
            impl #impl_generics #library::DraftCommands for #ident #type_generics #where_clause {
                type Field = #field_ty;
                type Pending = #pending_ty #type_generics;

                const TARGET: #field_ty = #field_ty::#target;

                fn field(
                    #action_arg: ::core::primitive::usize,
                    #field_arg: ::core::primitive::usize,
                ) -> #field_ty {
                    match (#action_arg, #field_arg) {
                        #(#field_arms)*
                        _ => #field_ty::#target,
                    }
                }

                fn locate(
                    #field_arg: #field_ty,
                ) -> ::core::option::Option<(::core::primitive::usize, ::core::primitive::usize)> {
                    match #field_arg {
                        #field_ty::#target => ::core::option::Option::None,
                        #(#locate_arms)*
                    }
                }

                fn start(#action_arg: ::core::primitive::usize) -> Self::Pending {
                    match #action_arg {
                        #(#start_arms)*
                        _ => ::core::unreachable!("no action has this index"),
                    }
                }

                fn action(#pending_arg: &Self::Pending) -> ::core::primitive::usize {
                    // Without the dereference, an enum without commands would need an arm.
                    match *#pending_arg {
                        #(#action_arms)*
                    }
                }

                fn missing(
                    #pending_arg: &Self::Pending,
                    #field_arg: ::core::primitive::usize,
                ) -> ::core::option::Option<::core::primitive::bool> {
                    match (#pending_arg, #field_arg) {
                        #(#missing_arms)*
                        _ => ::core::option::Option::None,
                    }
                }

                fn set(
                    #pending_arg: &mut Self::Pending,
                    #field_arg: ::core::primitive::usize,
                    #text_arg: &::core::primitive::str,
                ) -> ::core::primitive::bool {
                    match (#pending_arg, #field_arg) {
                        #(#set_arms)*
                        _ => false,
                    }
                }

                fn finish(#pending_arg: Self::Pending) -> ::core::option::Option<Self> {
                    match #pending_arg {
                        #(#finish_arms)*
                    }
                }
            }
        };
    })
}

/// Names the lifetime of the line, which no lifetime of the enum may share.
fn line_lifetime(generics: &Generics) -> Lifetime {
    let mut name = String::from("draft");
    while generics
        .lifetimes()
        .any(|parameter| parameter.lifetime.ident.unraw() == name)
    {
        name.push('_');
    }
    Lifetime::new(&format!("'{name}"), Span::call_site())
}

/// The parameters of the draft alias: the lifetime `line`, then those of the enum.
///
/// They have no bounds, which a type alias does not enforce.
fn draft_generics(generics: &Generics, line: &Lifetime) -> Generics {
    let mut generics = generics.clone();
    generics.where_clause = None;
    for parameter in &mut generics.params {
        match parameter {
            GenericParam::Lifetime(lifetime) => {
                lifetime.colon_token = None;
                lifetime.bounds.clear();
            }
            GenericParam::Type(ty) => {
                ty.colon_token = None;
                ty.bounds.clear();
            }
            GenericParam::Const(_) => {}
        }
    }
    generics.params.insert(0, parse_quote!(#line));
    generics
}

/// Names one variant of the field enum for each field of each action.
fn field_variants(names: &[String], actions: &[Action<'_>]) -> syn::Result<Vec<Vec<Ident>>> {
    let mut seen = HashSet::from([TARGET_FIELD.to_owned()]);
    names
        .iter()
        .zip(actions)
        .map(|(variant, action)| {
            action
                .fields
                .iter()
                .map(|(field, _)| {
                    let mut name = variant.clone();
                    for word in field.unraw().to_string().split('_') {
                        let mut letters = word.chars();
                        name.extend(letters.next().into_iter().flat_map(char::to_uppercase));
                        name.extend(letters);
                    }
                    if !seen.insert(name.clone()) {
                        return Err(syn::Error::new(
                            field.span(),
                            format!("duplicate draft field name `{name}`"),
                        ));
                    }
                    Ok(format_ident!("{name}", span = Span::call_site()))
                })
                .collect()
        })
        .collect()
}
