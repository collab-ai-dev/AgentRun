// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// NetworkDns : The DNS servers the node asks for the guest, in order, fixed for the run. Absent means the node's own resolver. The guest's configuration is not changed: the node answers every guest query to port 53 and forwards it over the transport the guest used, UDP or TCP. A query goes to the server that answered last and moves to the next on an error, a timeout, SERVFAIL or REFUSED. A server must lie outside the addresses the node denies to every guest; the sandbox's own policy does not need to allow it. The policy still judges each query name and each answer address.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkDns {
    #[serde(rename = "servers")]
    pub servers: Vec<models::NetworkDnsServer>,
}

impl NetworkDns {
    /// The DNS servers the node asks for the guest, in order, fixed for the run. Absent means the node's own resolver. The guest's configuration is not changed: the node answers every guest query to port 53 and forwards it over the transport the guest used, UDP or TCP. A query goes to the server that answered last and moves to the next on an error, a timeout, SERVFAIL or REFUSED. A server must lie outside the addresses the node denies to every guest; the sandbox's own policy does not need to allow it. The policy still judges each query name and each answer address.
    pub fn new(servers: Vec<models::NetworkDnsServer>) -> NetworkDns {
        NetworkDns { servers }
    }
}
