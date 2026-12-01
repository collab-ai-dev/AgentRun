//! Generated models of the public API `/v1`: one document for a cell and a standalone node.
//!
//! Both modules are generated from `specs/openapi/public.yaml` by `npm run codegen`, and the build checks
//! them against `generated-files.sha256`. Nothing in them is written by hand.
//!
//! - [`models`]: one type per model of the document. A request model refuses unknown fields.
//! - [`validate`]: the document's schemas as checks of a JSON value, for every pattern, length, bound,
//!   count and closed value the models do not carry. A boundary validates a body before it decodes it.

#![forbid(unsafe_code)]

#[path = "generated/models/mod.rs"]
pub mod models;

#[path = "generated/validate.rs"]
pub mod validate;
