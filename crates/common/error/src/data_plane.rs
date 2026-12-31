//! The codes the public ingress and owner ingress answer a client, and no other.

use std::fmt;
use std::str::FromStr;

use crate::public::{HttpStatus, UnknownCode};

macro_rules! data_plane_codes {
    ($($variant:ident => $text:literal, $status:literal, $retryable:literal;)*) => {
        /// A closed data-plane error code.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum DataPlaneCode {
            $($variant,)*
        }

        impl DataPlaneCode {
            /// Every data-plane code.
            pub const ALL: &'static [DataPlaneCode] = &[$(DataPlaneCode::$variant,)*];

            /// The code's text on the wire.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(DataPlaneCode::$variant => $text,)*
                }
            }

            /// The HTTP status of the code.
            pub const fn status(self) -> HttpStatus {
                match self {
                    $(DataPlaneCode::$variant => HttpStatus($status),)*
                }
            }

            /// Whether the same request may succeed later.
            pub const fn retryable(self) -> bool {
                match self {
                    $(DataPlaneCode::$variant => $retryable,)*
                }
            }
        }

        impl FromStr for DataPlaneCode {
            type Err = UnknownCode;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($text => Ok(DataPlaneCode::$variant),)*
                    _ => Err(UnknownCode),
                }
            }
        }
    };
}

data_plane_codes! {
    InvalidIngressRequest => "invalid_ingress_request", 400, false;
    InvalidCapability => "invalid_capability", 401, false;
    CapabilityExpired => "capability_expired", 401, false;
    UnsupportedCapabilityVersion => "unsupported_capability_version", 401, false;
    CapabilityScopeDenied => "capability_scope_denied", 403, false;
    SdkPortNeedsSdkOrigin => "sdk_port_needs_sdk_origin", 403, false;
    NotFound => "not_found", 404, false;
    ExplicitResumeRequired => "explicit_resume_required", 409, false;
    OwnerUnresolved => "owner_unresolved", 409, false;
    Unsupported => "unsupported", 409, false;
    GuestRefused => "guest_refused", 409, false;
    Gone => "gone", 410, false;
    ConnectionLimit => "connection_limit", 429, true;
    Restoring => "restoring", 503, true;
    OwnerUnavailable => "owner_unavailable", 503, true;
    RouteClosed => "route_closed", 503, true;
    OutcomeUnknown => "outcome_unknown", 504, false;
}

impl DataPlaneCode {
    /// Whether the same request may succeed later, for a request whose method has no effect by
    /// contract (`safe_method`): an unknown outcome of such a request is safe to ask for again.
    pub const fn retryable_for(self, safe_method: bool) -> bool {
        self.retryable() || (safe_method && matches!(self, DataPlaneCode::OutcomeUnknown))
    }

    /// The `Retry-After` seconds a code always carries, where its row fixes one.
    pub const fn fixed_retry_after_secs(self) -> Option<u32> {
        match self {
            DataPlaneCode::OwnerUnavailable | DataPlaneCode::RouteClosed => Some(1),
            _ => None,
        }
    }
}

impl fmt::Display for DataPlaneCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
