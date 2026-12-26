//! The E2B facade: an E2B-compatible REST surface, compatible with the public E2B Python SDK release
//! `e2b==2.26.0`, that an API server mounts under its configured path prefix on its public listener.
//!
//! The facade holds no state but the creates that a client named, and adds no network hop: each served call runs native operations in process
//! through the API server's service layer, which implements [`FacadeBackend`] (authorization, the rate check,
//! the tools and template catalogs, and the sandbox operations). The facade translates E2B fields into native
//! requests, native records into E2B answers ([`state`]), and native errors into the E2B statuses of the
//! error matrix ([`matrix`]).
//!
//! - [`wire`]: the generated models of `specs/openapi/e2b.yaml` and the boundary every body passes.
//! - [`router`]: the axum router: body limit, authentication by E2B API key, the `501` fallback, the rate
//!   check, then the served routes ([`E2bRoute`]).
//! - [`create`], [`egress`], [`mounts`], [`template`]: the create translation.
//! - [`list`]: the list query and its page token.
//! - `named`: the creates that a client named by an `Idempotency-Key`.
//! - [`auth`]: the key format and the constant-time key ring.

#![forbid(unsafe_code)]

pub mod auth;
pub mod backend;
pub mod config;
pub mod create;
pub mod egress;
mod error;
pub mod list;
pub mod matrix;
pub mod mounts;
mod named;
mod ops;
pub mod route;
mod router;
pub mod state;
pub mod template;
pub mod time;
pub mod wire;

// The generated code names its models `crate::models`.
use wire::models;

/// The release of the E2B Python SDK the facade is qualified with. A later release may send a field the
/// facade does not know, and a refusal of one names this release, so its reader knows what to install.
pub const QUALIFIED_SDK: &str = "2.26.0";

pub use auth::{E2bKey, KEY_HEADER, KEYS_PER_TENANT_MAX};
pub use backend::{
    Caller, FacadeBackend, ImageDaemon, NativeListQuery, PauseOutcome, RateDecision, RateGroup,
    RateHeaders, RateVerdict, ResolvedTemplate, Size, Startup,
};
pub use config::{FacadeConfig, PathPrefix, SdkDomain, WaitPolicy};
pub use error::{E2bAnswer, FacadeError, NativeError, Result};
pub use named::{IDEMPOTENCY_KEY_HEADER, KEPT_FOR, NAMED_PER_TENANT_MAX};
pub use ops::mint_key;
pub use route::E2bRoute;
pub use router::{NEXT_TOKEN_HEADER, SHOULD_RETRY_HEADER, router};
