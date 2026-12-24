// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// Sandbox : A sandbox the SDK connects to. `trafficAccessToken` is never set.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sandbox {
    /// The template version's artifact ID.
    #[serde(rename = "templateID")]
    pub template_id: String,
    #[serde(rename = "sandboxID")]
    pub sandbox_id: String,
    /// The `templateID` as the create sent it.
    #[serde(rename = "alias", skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// Always empty.
    #[serde(rename = "clientID")]
    pub client_id: String,
    /// The SDK daemon release.
    #[serde(rename = "envdVersion")]
    pub envd_version: String,
    /// A data-plane ticket for port 49983; it expires after 24 h.
    #[serde(rename = "envdAccessToken")]
    pub envd_access_token: String,
    /// The SDK domain.
    #[serde(rename = "domain")]
    pub domain: String,
}

impl std::fmt::Debug for Sandbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sandbox")
            .field("template_id", &self.template_id)
            .field("sandbox_id", &self.sandbox_id)
            .field("alias", &self.alias)
            .field("client_id", &self.client_id)
            .field("envd_version", &self.envd_version)
            .field("envd_access_token", &"(secret)")
            .field("domain", &self.domain)
            .finish()
    }
}

impl Sandbox {
    /// A sandbox the SDK connects to. `trafficAccessToken` is never set.
    pub fn new(
        template_id: String,
        sandbox_id: String,
        client_id: String,
        envd_version: String,
        envd_access_token: String,
        domain: String,
    ) -> Sandbox {
        Sandbox {
            template_id,
            sandbox_id,
            alias: None,
            client_id,
            envd_version,
            envd_access_token,
            domain,
        }
    }
}
