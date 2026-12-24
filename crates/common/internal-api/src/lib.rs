//! Generated models of the internal API: the node control verbs, the node-to-cell calls and the store API.
//!
//! [`models`] and [`validate`] are generated from `specs/openapi/internal.yaml` by `npm run codegen`, and
//! the build checks them against `generated-files.sha256`. [`boundary`] is the one way a body enters:
//! it checks the JSON against the model's schema, then decodes the model. A UUID field is an
//! [`agentrun_identity::Uuid`], so a model reads and writes UUID text in its one spelling only.
//! [`path`] builds the path of a call from its parts, so no value in one can move another.
//! [`seal`] is the codec of the one field no reader but its key's holders may read: a toolkit
//! build's sealed source.
//! [`start_vm`] derives what a version's start makes of its VM.

#![forbid(unsafe_code)]

pub mod boundary;
pub mod feed;

#[path = "generated/models/mod.rs"]
pub mod models;

pub mod path;

pub mod seal;

pub mod start_vm;

#[path = "generated/validate.rs"]
pub mod validate;
