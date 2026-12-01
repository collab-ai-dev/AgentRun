//! `#[derive(LabelSet)]`.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Attribute, Data, DataEnum, DataStruct, DeriveInput, Fields, LitStr};

use crate::case::{check_label_name, snake_case};

pub(crate) fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "a label set takes no generic parameters",
        ));
    }
    match &input.data {
        Data::Enum(data) => expand_enum(input, data),
        Data::Struct(data) => expand_struct(input, data),
        Data::Union(_) => Err(syn::Error::new_spanned(
            &input.ident,
            "a label set is an enum of values or a struct of labels",
        )),
    }
}

/// The keys `#[label(...)]` takes on one item.
#[derive(Default)]
struct LabelAttr {
    name: Option<LitStr>,
    value: Option<LitStr>,
}

fn label_attr(attrs: &[Attribute]) -> syn::Result<LabelAttr> {
    let mut out = LabelAttr::default();
    for attr in attrs.iter().filter(|a| a.path().is_ident("label")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                out.name = Some(meta.value()?.parse()?);
                Ok(())
            } else if meta.path.is_ident("value") {
                out.value = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error("#[label] takes `name` or `value`"))
            }
        })?;
    }
    Ok(out)
}

fn checked_name(name: String, span: Span) -> syn::Result<String> {
    check_label_name(&name).map_err(|message| syn::Error::new(span, message))?;
    Ok(name)
}

fn expand_enum(input: &DeriveInput, data: &DataEnum) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    let attr = label_attr(&input.attrs)?;
    if let Some(value) = &attr.value {
        return Err(syn::Error::new_spanned(
            value,
            "`value` names a variant; the enum takes `name`",
        ));
    }
    let label_name = match &attr.name {
        Some(lit) => checked_name(lit.value(), lit.span())?,
        None => checked_name(snake_case(&ident.to_string()), ident.span())?,
    };
    if data.variants.is_empty() {
        return Err(syn::Error::new_spanned(
            ident,
            "a label set has at least one value",
        ));
    }

    let mut values: Vec<String> = Vec::with_capacity(data.variants.len());
    let mut arms = Vec::with_capacity(data.variants.len());
    for (index, variant) in data.variants.iter().enumerate() {
        if !matches!(variant.fields, Fields::Unit) {
            return Err(syn::Error::new_spanned(
                variant,
                "a label value is a variant without fields",
            ));
        }
        let attr = label_attr(&variant.attrs)?;
        if let Some(name) = &attr.name {
            return Err(syn::Error::new_spanned(
                name,
                "`name` names the label; a variant takes `value`",
            ));
        }
        let value = match &attr.value {
            Some(lit) => lit.value(),
            None => snake_case(&variant.ident.to_string()),
        };
        if values.contains(&value) {
            return Err(syn::Error::new_spanned(
                variant,
                format!("the label value `{value}` appears twice"),
            ));
        }
        values.push(value);
        let variant_ident = &variant.ident;
        arms.push(quote! { #ident::#variant_ident => #index });
    }
    let count = values.len();

    Ok(quote! {
        impl ::agentrun_metrics::LabelSet for #ident {
            const CARDINALITY: usize = #count;
            const NAMES: &'static [&'static str] = &[#label_name];

            #[inline]
            fn index(&self) -> usize {
                match self {
                    #(#arms,)*
                }
            }

            fn value(series: usize, label: usize) -> &'static str {
                const VALUES: [&str; #count] = [#(#values),*];
                match (label, VALUES.get(series)) {
                    (0, ::core::option::Option::Some(value)) => value,
                    _ => "",
                }
            }
        }
    })
}

fn expand_struct(input: &DeriveInput, data: &DataStruct) -> syn::Result<TokenStream> {
    let ident = &input.ident;
    let attr = label_attr(&input.attrs)?;
    if attr.name.is_some() || attr.value.is_some() {
        return Err(syn::Error::new_spanned(
            ident,
            "a label set struct names its labels on its fields",
        ));
    }
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new_spanned(
            ident,
            "a label set struct has named fields, one per label",
        ));
    };
    if fields.named.is_empty() {
        return Err(syn::Error::new_spanned(
            ident,
            "a label set struct has at least one field",
        ));
    }

    let mut names: Vec<String> = Vec::with_capacity(fields.named.len());
    let mut idents = Vec::with_capacity(fields.named.len());
    let mut tys = Vec::with_capacity(fields.named.len());
    for field in &fields.named {
        let attr = label_attr(&field.attrs)?;
        if let Some(value) = &attr.value {
            return Err(syn::Error::new_spanned(
                value,
                "`value` names a variant; a field takes `name`",
            ));
        }
        let Some(field_ident) = &field.ident else {
            return Err(syn::Error::new_spanned(field, "a label field has a name"));
        };
        let name = match &attr.name {
            Some(lit) => checked_name(lit.value(), lit.span())?,
            None => checked_name(snake_case(&field_ident.to_string()), field_ident.span())?,
        };
        if names.contains(&name) {
            return Err(syn::Error::new_spanned(
                field,
                format!("the label name `{name}` appears twice"),
            ));
        }
        names.push(name);
        idents.push(field_ident);
        tys.push(&field.ty);
    }

    let set = quote! { ::agentrun_metrics::LabelSet };
    let cards: Vec<TokenStream> = tys
        .iter()
        .map(|ty| quote! { <#ty as #set>::CARDINALITY })
        .collect();
    let value_arms = tys.iter().enumerate().map(|(k, ty)| {
        let after = cards.iter().skip(k + 1);
        let card = &cards[k];
        quote! {
            #k => <#ty as #set>::value((series / (1usize #(* #after)*)) % #card, 0)
        }
    });

    Ok(quote! {
        const _: () = {
            #(::core::assert!(
                <#tys as #set>::NAMES.len() == 1,
                "each field of a label set struct is a set of one label",
            );)*
        };

        impl #set for #ident {
            const CARDINALITY: usize = 1usize #(* #cards)*;
            const NAMES: &'static [&'static str] = &[#(#names),*];

            #[inline]
            fn index(&self) -> usize {
                let mut index = 0usize;
                #(index = index * #cards + #set::index(&self.#idents);)*
                index
            }

            fn value(series: usize, label: usize) -> &'static str {
                match label {
                    #(#value_arms,)*
                    _ => "",
                }
            }
        }
    })
}
