//! `#[derive(Collection)]`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Data, DeriveInput, Expr, ExprLit, Fields, Lit, LitStr, Meta};

pub(crate) fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "a collection takes no generic parameters",
        ));
    }
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            ident,
            "a collection is a struct of families",
        ));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            ident,
            "a collection has named fields, one per family",
        ));
    };
    let prefix = prefix(&input.attrs)?;

    let mut inits = Vec::with_capacity(fields.named.len());
    let mut idents = Vec::with_capacity(fields.named.len());
    for field in &fields.named {
        let Some(field_ident) = &field.ident else {
            return Err(syn::Error::new_spanned(field, "a family field has a name"));
        };
        let attr = metric_attr(&field.attrs)?;
        let name = match &attr.name {
            Some(lit) => lit.value(),
            None => format!(
                "{prefix}{}",
                field_ident.to_string().trim_start_matches("r#")
            ),
        };
        let help = match &attr.help {
            Some(lit) => lit.value(),
            None => doc_text(&field.attrs),
        };
        if help.is_empty() {
            return Err(syn::Error::new_spanned(
                field,
                "a family has help text: a doc comment or #[metric(help = \"...\")]",
            ));
        }
        let ty = &field.ty;
        let mut descriptor = quote! { ::agentrun_metrics::Descriptor::new(#name, #help) };
        if let Some(scale) = &attr.scale {
            descriptor = quote! { #descriptor.with_scale(#scale) };
        }
        let init = match &attr.buckets {
            Some(buckets) => quote! { <#ty>::new(#descriptor, &#buckets) },
            None => quote! { <#ty>::new(#descriptor) },
        };
        inits.push(quote! { #field_ident: const { #init } });
        idents.push(field_ident);
    }

    Ok(quote! {
        impl #ident {
            /// The collection with every family at zero. Each family's descriptor is checked at
            /// compile time.
            pub const fn new() -> Self {
                Self {
                    #(#inits,)*
                }
            }
        }

        impl ::core::default::Default for #ident {
            fn default() -> Self {
                Self::new()
            }
        }

        impl ::agentrun_metrics::Collection for #ident {
            fn visit<'a>(
                &'a self,
                visitor: &mut dyn FnMut(&'a dyn ::agentrun_metrics::MetricFamily),
            ) {
                #(visitor(&self.#idents);)*
            }
        }
    })
}

fn prefix(attrs: &[Attribute]) -> syn::Result<String> {
    let mut prefix = String::new();
    for attr in attrs.iter().filter(|a| a.path().is_ident("metrics")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("prefix") {
                let lit: LitStr = meta.value()?.parse()?;
                prefix = lit.value();
                Ok(())
            } else {
                Err(meta.error("#[metrics] takes `prefix`"))
            }
        })?;
    }
    Ok(prefix)
}

/// The keys `#[metric(...)]` takes on a field.
#[derive(Default)]
struct MetricAttr {
    name: Option<LitStr>,
    help: Option<LitStr>,
    buckets: Option<Expr>,
    scale: Option<Expr>,
}

fn metric_attr(attrs: &[Attribute]) -> syn::Result<MetricAttr> {
    let mut out = MetricAttr::default();
    for attr in attrs.iter().filter(|a| a.path().is_ident("metric")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                out.name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("help") {
                out.help = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("buckets") {
                out.buckets = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("scale") {
                out.scale = Some(meta.value()?.parse()?);
            } else {
                return Err(meta.error("#[metric] takes `name`, `help`, `buckets` or `scale`"));
            }
            Ok(())
        })?;
    }
    Ok(out)
}

/// The field's doc comment as one line: each line trimmed, joined by single spaces.
fn doc_text(attrs: &[Attribute]) -> String {
    let mut words: Vec<String> = Vec::new();
    for attr in attrs {
        if let Meta::NameValue(nv) = &attr.meta
            && nv.path.is_ident("doc")
            && let Expr::Lit(ExprLit {
                lit: Lit::Str(lit), ..
            }) = &nv.value
        {
            let line = lit.value();
            let line = line.trim();
            if !line.is_empty() {
                words.push(line.to_owned());
            }
        }
    }
    words.join(" ")
}
