// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxSdkDaemon : The sandbox runs the SDK daemon (its template's start says `envd: true`), whose defaults are the user and the directory that the start names. A node that restores the sandbox runs the daemon by it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSdkDaemon {
    #[serde(rename = "user", skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(rename = "cwd", skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

impl SandboxSdkDaemon {
    /// The sandbox runs the SDK daemon (its template's start says `envd: true`), whose defaults are the user and the directory that the start names. A node that restores the sandbox runs the daemon by it.
    pub fn new() -> SandboxSdkDaemon {
        SandboxSdkDaemon {
            user: None,
            cwd: None,
        }
    }
}
