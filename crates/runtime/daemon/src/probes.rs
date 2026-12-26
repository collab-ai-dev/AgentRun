//! Whether the node reaches the network over IPv4 and over IPv6, looked at from the host's
//! namespace, where the egress workers dial.
//!
//! A family with a configured endpoint is reached while a connection to it opens. One with none is
//! reached while the host has a route out over it, which asks nobody anything. The answer of a
//! look holds until the next one; where no look ends any more it lapses, and the node states
//! neither family.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_internal_api::models::NodeNetworkRequirement;
use agentrun_node_api::NetworkReach;
use agentrun_node_config::ProbeSettings;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

/// The time from one look to the next.
const INTERVAL: Duration = Duration::from_secs(30);

/// How long an answer holds without another.
const HOLDS: Duration = Duration::from_secs(90);

/// How long a connection to an endpoint may take to open.
const CONNECT: Duration = Duration::from_secs(5);

/// An address of each family that a host with a way out has a route to. Nothing is sent to it.
const OUT_V4: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 53);
const OUT_V6: SocketAddr = SocketAddr::new(
    IpAddr::V6(Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888)),
    53,
);

/// What the last look found, and when it ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Look {
    reached: Vec<NodeNetworkRequirement>,
    ended: Option<Instant>,
}

/// The families the node reaches now.
#[derive(Debug, Default)]
pub struct NetworkProbe {
    last: Mutex<Look>,
}

impl NetworkProbe {
    fn found(&self, reached: Vec<NodeNetworkRequirement>, now: Instant) {
        let before = std::mem::replace(
            &mut *self.last.lock(),
            Look {
                reached: reached.clone(),
                ended: Some(now),
            },
        );
        if before.ended.is_none() || before.reached != reached {
            tracing::info!(
                ?reached,
                "the address families the node reaches the network over"
            );
        }
    }

    fn at(&self, now: Instant) -> Vec<NodeNetworkRequirement> {
        let last = self.last.lock();
        match last.ended {
            Some(ended) if now.saturating_duration_since(ended) <= HOLDS => last.reached.clone(),
            _ => Vec::new(),
        }
    }

    /// Looks once.
    pub async fn look(&self, endpoints: &ProbeSettings) {
        let (v4, v6) = tokio::join!(
            reaches(endpoints.ipv4_endpoint, OUT_V4),
            reaches(endpoints.ipv6_endpoint, OUT_V6),
        );
        let mut reached = Vec::with_capacity(2);
        if v4 {
            reached.push(NodeNetworkRequirement::EgressConnectV4);
        }
        if v6 {
            reached.push(NodeNetworkRequirement::EgressConnectV6);
        }
        self.found(reached, Instant::now());
    }

    /// Looks every interval until the node stops.
    pub async fn keep(self: Arc<Self>, endpoints: ProbeSettings, stopping: CancellationToken) {
        while !stopping.is_cancelled() {
            tokio::select! {
                () = stopping.cancelled() => return,
                () = tokio::time::sleep(INTERVAL) => self.look(&endpoints).await,
            }
        }
    }
}

impl NetworkReach for NetworkProbe {
    fn reached(&self) -> Vec<NodeNetworkRequirement> {
        self.at(Instant::now())
    }
}

/// Whether a connection to `endpoint` opens; with none, whether the host has a route to `out`.
async fn reaches(endpoint: Option<SocketAddr>, out: SocketAddr) -> bool {
    match endpoint {
        Some(endpoint) => {
            let opens = tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect(endpoint));
            matches!(opens.await, Ok(Ok(_)))
        }
        None => has_route(out),
    }
}

/// Whether the host has a route to `out`: a datagram socket takes it as its peer, which sends
/// nothing.
fn has_route(out: SocketAddr) -> bool {
    let any: IpAddr = match out {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    UdpSocket::bind((any, 0))
        .and_then(|socket| socket.connect(out))
        .is_ok()
}

#[cfg(test)]
#[path = "probes.test.rs"]
mod tests;
