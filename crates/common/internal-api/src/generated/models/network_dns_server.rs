// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkDnsServer {
    #[serde(rename = "address")]
    pub address: String,
    #[serde(rename = "port", skip_serializing_if = "Option::is_none")]
    pub port: Option<u32>,
}

impl NetworkDnsServer {
    pub fn new(address: String) -> NetworkDnsServer {
        NetworkDnsServer {
            address,
            port: None,
        }
    }
}
