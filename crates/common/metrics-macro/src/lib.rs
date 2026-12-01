//! The label and collection derives of `agentrun-metrics`.
//!
//! - `#[derive(LabelSet)]` makes a closed label set. On a fieldless enum it is one label whose
//!   values are the variants; on a struct it is one label per field, each field an enum that
//!   derives `LabelSet` itself. A labelled family is an array indexed by the set, so the derive
//!   numbers every combination of values from zero.
//! - `#[derive(Collection)]` makes a struct of families a collection: a `const fn new()` that
//!   builds every family from its descriptor, checked at compile time, and the visit a registry
//!   uses to register the families.
//!
//! Both derives name the run-time crate as `::agentrun_metrics`.

#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

mod case;
mod collection;
mod label;

/// Derives `agentrun_metrics::LabelSet`.
///
/// On a fieldless enum: one label, named by `#[label(name = "...")]` on the enum or else the
/// enum's name in snake case; each variant is a value, named by `#[label(value = "...")]` or else
/// the variant's name in snake case.
///
/// On a struct with named fields: one label per field, in field order, named by
/// `#[label(name = "...")]` on the field or else the field's name. Each field's type is a label
/// set of one label.
#[proc_macro_derive(LabelSet, attributes(label))]
pub fn derive_label_set(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    label::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Derives `agentrun_metrics::Collection` and a `const fn new()` for a struct of families.
///
/// The struct may carry `#[metrics(prefix = "agentrun_<area>_")]`. Each field is a family; its
/// name is `#[metric(name = "...")]` or else the prefix followed by the field's name, and its
/// help is `#[metric(help = "...")]` or else the field's doc comment. A histogram names its
/// bucket edges with `#[metric(buckets = EDGES)]`; `#[metric(scale = N)]` sets the raw units per
/// rendered unit.
#[proc_macro_derive(Collection, attributes(metrics, metric))]
pub fn derive_collection(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    collection::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
