// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

//! The models of the document, one module per model.

#![forbid(unsafe_code)]
#![allow(
    clippy::too_many_arguments,
    clippy::large_enum_variant,
    clippy::derivable_impls
)]

pub mod connect_sandbox;
pub use self::connect_sandbox::ConnectSandbox;
pub mod connect_sandbox_v2;
pub use self::connect_sandbox_v2::ConnectSandboxV2;
pub mod error;
pub use self::error::Error;
pub mod listed_sandbox;
pub use self::listed_sandbox::ListedSandbox;
pub mod new_sandbox;
pub use self::new_sandbox::NewSandbox;
pub mod new_sandbox_v2;
pub use self::new_sandbox_v2::NewSandboxV2;
pub mod pause_sandbox;
pub use self::pause_sandbox::PauseSandbox;
pub mod sandbox;
pub use self::sandbox::Sandbox;
pub mod sandbox_auto_resume_config;
pub use self::sandbox_auto_resume_config::SandboxAutoResumeConfig;
pub mod sandbox_detail;
pub use self::sandbox_detail::SandboxDetail;
pub mod sandbox_lifecycle;
pub use self::sandbox_lifecycle::SandboxLifecycle;
pub mod sandbox_metric;
pub use self::sandbox_metric::SandboxMetric;
pub mod sandbox_network_config;
pub use self::sandbox_network_config::SandboxNetworkConfig;
pub mod sandbox_on_timeout;
pub use self::sandbox_on_timeout::SandboxOnTimeout;
pub mod sandbox_state;
pub use self::sandbox_state::SandboxState;
pub mod sandbox_timeout;
pub use self::sandbox_timeout::SandboxTimeout;
pub mod sandbox_volume_mount;
pub use self::sandbox_volume_mount::SandboxVolumeMount;
