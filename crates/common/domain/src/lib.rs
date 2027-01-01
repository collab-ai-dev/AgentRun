//! The validated vocabulary shared by the API server, the control store, the node and the public
//! ingress.
//!
//! Each type checks every bound of its value in its constructor, and its serde goes through that
//! constructor, so a value of the type is valid wherever it is held. A refusal answers
//! `invalid_request` (a field rule) or `unsupported_combination` (valid values that cannot go
//! together). The crate is pure: it reads no clock (time is a parameter), performs no I/O, and
//! decides nothing; it validates and converts.

#![forbid(unsafe_code)]

mod budget;
mod class;
mod convert;
mod disk_version;
mod error;
mod idempotency;
mod idle_reclaim;
mod limits;
mod mount;
mod network;
mod node_capability;
mod placement;
mod shape;
mod template;
mod template_start;
mod text;
mod toolkit;
mod warm;

#[cfg(test)]
mod test_support;

pub use budget::{Budget, NotAfter, ReturnMargin};
pub use class::{
    BURST_SECS_MAX, FlowLimits, NEW_FLOWS_PER_SEC_MAX, OPEN_FLOWS_CEILING, SandboxClass,
    SandboxLimits, TokenRate,
};
pub use disk_version::{
    DiskVersionsSpec, ROOT_NEVER_DURABLE, VERSION_EXPIRES_MAX_SECS, VERSION_LABEL_MAX_CHARS,
    VERSION_LABELS_MAX, VERSION_PAGE_DEFAULT, VERSION_PAGE_MAX, VERSIONED_DISK_MAX_GIB,
    VersionRules, check_version_labels, check_versioned_disk_bytes, parse_version_cursor,
    version_expiry_ms, version_page_limit,
};
pub use error::{DomainError, Result};
pub use idempotency::{IDEMPOTENCY_KEY_MAX_BYTES, IDEMPOTENCY_KEY_MIN_BYTES, IdempotencyKey};
pub use idle_reclaim::IdleReclaimAsk;
pub use limits::{
    DEADLINE_BUCKET_SECS, ENV_BYTES_MAX, ENV_ENCODED_BYTES_MAX, ENV_NAME_BYTES_MAX, ENV_NAMES_MAX,
    ENV_VALUE_BYTES_MAX, LABEL_BYTES_MAX, LABEL_FILTERS_MAX, LABELS_MAX, PAGE_LIMIT_DEFAULT,
    PAGE_LIMIT_MAX, PAGE_LIMIT_MIN, PageLimit, RESERVED_ENV_PREFIX, TEMPLATE_START_BYTES_MAX,
    TOOLKIT_MOUNTS_MAX, TTL_SECS_MAX, TTL_SECS_MIN, TtlSecs, WORKLOAD_BYTES_MAX, check_env,
    check_env_name, check_label_filters, check_labels, check_toolkit_mounts, narrowed,
};
pub use mount::{
    BoundSlot, GUEST_PATH_MAX_BYTES, GuestPath, MOUNT_SLOTS_MAX, MountAccess, MountSlot,
    MountSlots, ProviderName, RESERVED_GUEST_PATHS, SCRATCH_UNIT_BYTES, SUBPATH_MAX_BYTES,
    SlotName, SlotRequest, VOLUME_MAX_BYTES, Volume, beside_root_mib, check_guest_paths,
    check_subpath, scratch_charge_mib,
};
pub use network::{
    ADAPTER_PROFILE_VERSION, DNS_SERVERS_MAX, GuestNetworkShape, check_dns_servers,
    parse_egress_mode,
};
pub use node_capability::{NodeCapability, turn_of};
pub use placement::{BUSY_RETRY_AFTER_MS, NODE_BEAT, TicketBounds};
pub use shape::{
    BootShape, MEMORY_STEP_MIB, MemResize, MemResizeMode, RESIZABLE_VCPUS_MAX, Size, VcpusResize,
};
pub use template::{
    LOCAL_TEMPLATE_NAME_MAX_BYTES, LocalTemplateName, RegisteredPin, TEMPLATE_REF_MAX_BYTES,
    TemplatePin, template_readable,
};
pub use template_start::check_template_start;
pub use toolkit::{
    SourceScheme, SourceUrl, TOOLKIT_IMAGE_MAX_BYTES, check_export_name, fetch_host, host_allowed,
};
pub use warm::{
    RunningWarmKey, StartDigest, WARM_KEY_MAX_BYTES, WARM_PROFILE_ID_MAX_BYTES, WarmKey,
    WarmKeyForm, WarmProfileId, WarmScope, WarmSource,
};
