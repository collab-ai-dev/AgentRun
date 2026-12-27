//! A network's DNS servers: which a node refuses, and the order and budgets a query asks them
//! in.
//!
//! Every query asks the permitted servers in order: an I/O error, the end of an attempt,
//! `SERVFAIL`, `NOTIMP` or `REFUSED` moves it to the next; each attempt has the shorter of
//! 700 ms and its share of the query's bound, and the last server has the rest (its answer, of
//! any code, is the query's; where it gives none, the last answer of another server is). A
//! network with no servers forwards once to the node's resolver.

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use agentrun_network_policy::DenySet;

use crate::dns::rcode;

/// The longest attempt of a server that is not the last.
pub const ATTEMPT_CAP: Duration = Duration::from_millis(700);

/// The most servers a network names.
pub const MAX_SERVERS: usize = 3;

/// Why a node refuses a network's DNS server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServerRefusal {
    /// Inside the deny set, by its address or the IPv4 address a NAT64 prefix embeds.
    Denied,
    /// One of the node's own addresses.
    NodeAddress,
    /// More than three servers.
    TooMany,
}

impl ServerRefusal {
    /// The refusal as an audit record's reason.
    pub const fn reason(self) -> &'static str {
        match self {
            ServerRefusal::Denied => "dns_server_denied",
            ServerRefusal::NodeAddress => "dns_server_node_address",
            ServerRefusal::TooMany => "dns_server_too_many",
        }
    }

    /// The refusal's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            ServerRefusal::Denied => "inside the node's deny set",
            ServerRefusal::NodeAddress => "an address of the node",
            ServerRefusal::TooMany => "a fourth server",
        }
    }
}

/// Checks a network's servers against the node: at most three, none denied, none the node
/// holds (`holds` answers for an address: the server's own, in its canonical form, or the IPv4
/// address a NAT64 prefix embeds).
pub fn check_servers(
    servers: &[SocketAddr],
    denials: &DenySet,
    holds: impl Fn(IpAddr) -> bool,
) -> Result<(), (SocketAddr, ServerRefusal)> {
    if let Some(server) = servers.get(MAX_SERVERS) {
        return Err((*server, ServerRefusal::TooMany));
    }
    for server in servers {
        check_server(*server, denials, &holds).map_err(|refusal| (*server, refusal))?;
    }
    Ok(())
}

/// Checks one server, as [`check_servers`] does.
pub fn check_server(
    server: SocketAddr,
    denials: &DenySet,
    holds: impl Fn(IpAddr) -> bool,
) -> Result<(), ServerRefusal> {
    let address = server.ip();
    if denials.denies(address) {
        return Err(ServerRefusal::Denied);
    }
    match denials.destination(address).addresses().any(holds) {
        true => Err(ServerRefusal::NodeAddress),
        false => Ok(()),
    }
}

/// The budget of each server's attempt, in order, within `total`.
pub fn attempt_budgets(servers: usize, total: Duration) -> Vec<Duration> {
    if servers == 0 {
        return Vec::new();
    }
    let share = total / servers as u32;
    let mut budgets: Vec<Duration> = (0..servers - 1).map(|_| share.min(ATTEMPT_CAP)).collect();
    let spent: Duration = budgets.iter().sum();
    budgets.push(total.saturating_sub(spent));
    budgets
}

/// Whether an answer of code `code` moves a query to the next server.
pub fn moves_on(code: u8) -> bool {
    matches!(code, rcode::SERVFAIL | rcode::NOTIMP | rcode::REFUSED)
}

/// How a query across the servers failed.
#[derive(Debug)]
pub enum AskFailure {
    /// Every server failed or timed out; the last failure.
    Exhausted(io::Error),
}

/// Asks `servers` in order (or `resolver` once where there are none) with `ask`, which sends
/// the query to one server and answers its reply. Answers the reply the query keeps and the
/// server that gave it.
pub async fn ask_in_order<F, Fut>(
    servers: &[SocketAddr],
    resolver: SocketAddr,
    total: Duration,
    mut ask: F,
) -> Result<(Vec<u8>, SocketAddr), AskFailure>
where
    F: FnMut(SocketAddr) -> Fut,
    Fut: Future<Output = io::Result<Vec<u8>>>,
{
    if servers.is_empty() {
        return match tokio::time::timeout(total, ask(resolver)).await {
            Ok(Ok(reply)) => Ok((reply, resolver)),
            Ok(Err(error)) => Err(AskFailure::Exhausted(error)),
            Err(_) => Err(AskFailure::Exhausted(io::ErrorKind::TimedOut.into())),
        };
    }
    let budgets = attempt_budgets(servers.len(), total);
    let mut last = io::Error::from(io::ErrorKind::TimedOut);
    let mut failing = None;
    for (index, (server, budget)) in servers.iter().zip(budgets).enumerate() {
        let final_server = index + 1 == servers.len();
        match tokio::time::timeout(budget, ask(*server)).await {
            Ok(Ok(reply)) => {
                let code = reply.get(3).map_or(rcode::SERVFAIL, |flags| flags & 0x0f);
                if final_server || !moves_on(code) {
                    return Ok((reply, *server));
                }
                failing = Some((reply, *server));
            }
            Ok(Err(error)) => last = error,
            Err(_) => last = io::ErrorKind::TimedOut.into(),
        }
    }
    // What a server said tells the guest more than that the last one is silent.
    failing.ok_or(AskFailure::Exhausted(last))
}

#[cfg(test)]
#[path = "servers.test.rs"]
mod tests;
