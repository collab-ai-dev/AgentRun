//! The `#[stack_trace_debug]` attribute.
//!
//! Applied to a snafu error enum, it implements `agentrun_error::StackError` and `Debug` for the
//! enum. `Debug` prints the virtual stack: one line per layer, each with the layer's message and
//! the place it was raised. A variant names its cause by a field:
//!
//! - `source`: an internal error, which implements `StackError` and continues the stack;
//! - `error`: an external error, printed with its `Debug` as the last layer;
//! - `location`: the `snafu::Location` of the layer, captured with `#[snafu(implicit)]`.
//!
//! A variant with neither `source` nor `error` ends the stack.

#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{Fields, ItemEnum, Variant, parse_macro_input};

/// Implements `StackError` and `Debug` (the virtual stack) for a snafu error enum.
#[proc_macro_attribute]
pub fn stack_trace_debug(args: TokenStream, input: TokenStream) -> TokenStream {
    if !args.is_empty() {
        let args = TokenStream2::from(args);
        return syn::Error::new_spanned(args, "stack_trace_debug takes no arguments")
            .to_compile_error()
            .into();
    }
    let item = parse_macro_input!(input as ItemEnum);
    match expand(&item) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

struct Layer {
    pattern: TokenStream2,
    debug_fmt: TokenStream2,
    next: TokenStream2,
}

fn expand(item: &ItemEnum) -> syn::Result<TokenStream2> {
    for attr in &item.attrs {
        if attr.path().is_ident("derive") {
            let mut derives_debug = false;
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("Debug") {
                    derives_debug = true;
                }
                Ok(())
            })?;
            if derives_debug {
                return Err(syn::Error::new_spanned(
                    attr,
                    "an error enum with #[stack_trace_debug] must not derive Debug",
                ));
            }
        }
    }

    let name = &item.ident;
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    let layers = item
        .variants
        .iter()
        .map(|variant| layer(name, variant))
        .collect::<syn::Result<Vec<_>>>()?;

    let debug_arms = layers.iter().map(|l| {
        let pattern = &l.pattern;
        let body = &l.debug_fmt;
        quote! { #pattern => { #body } }
    });
    let next_arms = layers.iter().map(|l| {
        let pattern = &l.pattern;
        let body = &l.next;
        quote! { #pattern => { #body } }
    });

    Ok(quote! {
        #item

        impl #impl_generics ::agentrun_error::StackError for #name #ty_generics #where_clause {
            #[allow(unused_variables)]
            fn debug_fmt(&self, layer: usize, buf: &mut ::std::vec::Vec<::std::string::String>) {
                match self {
                    #(#debug_arms)*
                }
            }

            #[allow(unused_variables)]
            fn next(&self) -> ::core::option::Option<&dyn ::agentrun_error::StackError> {
                match self {
                    #(#next_arms)*
                }
            }
        }

        impl #impl_generics ::core::fmt::Debug for #name #ty_generics #where_clause {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                let mut buf = ::std::vec::Vec::new();
                ::agentrun_error::StackError::debug_fmt(self, 0, &mut buf);
                f.write_str(&buf.join("\n"))
            }
        }
    })
}

fn layer(enum_name: &syn::Ident, variant: &Variant) -> syn::Result<Layer> {
    let ident = &variant.ident;
    let fields = match &variant.fields {
        Fields::Named(named) => named,
        Fields::Unit => {
            return Ok(Layer {
                pattern: quote! { #enum_name::#ident },
                debug_fmt: quote! { buf.push(::std::format!("{}: {}", layer, self)); },
                next: quote! { ::core::option::Option::None },
            });
        }
        Fields::Unnamed(_) => {
            return Err(syn::Error::new_spanned(
                variant,
                "an error variant has named fields: `location`, and `source` or `error`",
            ));
        }
    };

    let has = |field: &str| {
        fields
            .named
            .iter()
            .any(|f| f.ident.as_ref().is_some_and(|i| i == field))
    };
    let has_location = has("location");
    let has_source = has("source");
    let has_error = has("error");
    if has_source && has_error {
        return Err(syn::Error::new_spanned(
            variant,
            "an error variant has one cause: `source` (internal) or `error` (external)",
        ));
    }

    let mut bindings = Vec::new();
    if has_location {
        bindings.push(quote! { location });
    }
    if has_source {
        bindings.push(quote! { source });
    }
    if has_error {
        bindings.push(quote! { error });
    }
    let pattern = quote! { #enum_name::#ident { #(#bindings,)* .. } };

    let head = if has_location {
        quote! { buf.push(::std::format!("{}: {}, at {}", layer, self, location)); }
    } else {
        quote! { buf.push(::std::format!("{}: {}", layer, self)); }
    };
    let tail = if has_source {
        quote! { ::agentrun_error::StackError::debug_fmt(source, layer + 1, buf); }
    } else if has_error {
        quote! { buf.push(::std::format!("{}: {:?}", layer + 1, error)); }
    } else {
        quote! {}
    };
    let next = if has_source {
        quote! { ::core::option::Option::Some(source as &dyn ::agentrun_error::StackError) }
    } else {
        quote! { ::core::option::Option::None }
    };

    Ok(Layer {
        pattern,
        debug_fmt: quote! { #head #tail },
        next,
    })
}
