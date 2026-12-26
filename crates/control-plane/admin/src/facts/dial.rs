//! Whether anything answers at a node's addresses, on a connection of its own: the evidence about a
//! node that this worker holds no stream of. A host that is gone answers no stream for long, since
//! the pool closes a connection whose pings stay unanswered.
//!
//! Whatever answers counts for the node: a process that shows another certificate, or one that ends
//! the handshake. Only a peer that does not take the connection, or that takes it and stays silent,
//! gave no answer; and a failure of this process says nothing.

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::NodeRecord;
use agentrun_tls::{ConnectorSettings, Error, HopConnector, HopIdentity, PeerGuard};
use http::Uri;

use crate::addresses::NodeAddresses;
use crate::join::join_limited;

/// What a dial found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialled {
    /// Something is there.
    Answered,
    /// Nothing took the connection, or what took it did not go on.
    Silent,
    /// Nothing could be dialled.
    Unknown,
}

/// The URLs a node is reached at over TLS.
fn addresses(record: &NodeRecord) -> Vec<String> {
    let facts = record.fact_address.as_ref();
    let facts = facts.map(|address| format!("https://{address}"));
    let control = Some(&record.control_address).filter(|url| url.starts_with("https://"));
    facts.into_iter().chain(control.cloned()).collect()
}

fn verdict(dialled: Result<(), Error>) -> Dialled {
    match dialled {
        Ok(()) | Err(Error::Handshake { .. } | Error::PeerName { .. }) => Dialled::Answered,
        Err(Error::TimedOut { .. }) => Dialled::Silent,
        Err(Error::Connect { error, .. }) => match error.kind() {
            ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::TimedOut => Dialled::Silent,
            // A name that does not resolve, or no file left to open.
            _ => Dialled::Unknown,
        },
        Err(_) => Dialled::Unknown,
    }
}

/// Dials every address of `record` that `nodes` admits for at most `within`. The node answered where
/// one did; it is silent where none did and each was dialled.
pub async fn dial(
    identity: &HopIdentity,
    nodes: Option<&NodeAddresses>,
    record: &NodeRecord,
    within: Duration,
) -> Dialled {
    let settings = ConnectorSettings {
        connect_timeout: within,
        dial_timeout: within,
        ..ConnectorSettings::default()
    };
    let addresses = addresses(record);
    if addresses.is_empty() {
        return Dialled::Unknown;
    }
    let dials = addresses.iter().map(|address| {
        // Whether anything is there is the question here, and not whose certificate it has.
        let guard = nodes.map(|nodes| nodes.guard() as Arc<dyn PeerGuard>);
        let connector = HopConnector::new(identity.clone(), settings).guarded(guard);
        async move {
            match address.parse::<Uri>() {
                Ok(uri) => verdict(connector.dial(&uri).await.map(drop)),
                Err(_) => Dialled::Unknown,
            }
        }
    });
    let found = join_limited(dials, addresses.len()).await;
    if found.contains(&Dialled::Answered) {
        Dialled::Answered
    } else if found.contains(&Dialled::Unknown) {
        Dialled::Unknown
    } else {
        Dialled::Silent
    }
}
