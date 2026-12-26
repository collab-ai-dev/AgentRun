//! Which addresses a client dials, asked of the address a name resolved to and not of the name:
//! who answers for a name may answer twice, and only the address that was checked is dialled.

use std::fmt;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use http::Uri;
use hyper_util::client::legacy::connect::dns::Name;

use crate::error::{AddressDeniedSnafu, OriginError, Result};

type Cause = Box<dyn std::error::Error + Send + Sync>;
type Admits = dyn Fn(IpAddr) -> bool + Send + Sync;
type Found = Pin<Box<dyn Future<Output = io::Result<Vec<SocketAddr>>> + Send>>;
type Lookup = dyn Fn(String) -> Found + Send + Sync;

/// The addresses a client may dial.
#[derive(Clone)]
pub struct AddressFilter(Arc<Admits>);

impl AddressFilter {
    /// The filter that admits what `admits` says.
    pub fn new(admits: impl Fn(IpAddr) -> bool + Send + Sync + 'static) -> Self {
        AddressFilter(Arc::new(admits))
    }

    /// Whether `address` may be dialled, an IPv4 one inside IPv6 as itself.
    pub fn admits(&self, address: IpAddr) -> bool {
        (self.0)(address.to_canonical())
    }

    /// Refuses a URI whose host is an address the filter does not admit: a connector asks its
    /// resolver nothing about one.
    pub(crate) fn check(&self, uri: &Uri) -> Result<()> {
        let host = uri.host().unwrap_or_default();
        let literal = host.trim_start_matches('[').trim_end_matches(']');
        match literal.parse::<IpAddr>() {
            Ok(address) if !self.admits(address) => AddressDeniedSnafu { host }.fail(),
            _ => Ok(()),
        }
    }
}

impl fmt::Debug for AddressFilter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AddressFilter(..)")
    }
}

/// The host's resolver, answering only what a filter admits.
#[derive(Clone)]
pub struct Resolver {
    lookup: Arc<Lookup>,
    filter: Option<AddressFilter>,
}

impl Resolver {
    pub(crate) fn new(filter: Option<AddressFilter>) -> Self {
        Resolver::over(
            Arc::new(|host| {
                Box::pin(async move {
                    // The connector puts the port of its request in place of this one.
                    Ok(tokio::net::lookup_host((host, 0)).await?.collect())
                })
            }),
            filter,
        )
    }

    pub(crate) fn over(lookup: Arc<Lookup>, filter: Option<AddressFilter>) -> Self {
        Resolver { lookup, filter }
    }
}

impl fmt::Debug for Resolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolver")
            .field("filter", &self.filter)
            .finish_non_exhaustive()
    }
}

impl tower::Service<Name> for Resolver {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = Cause;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Cause>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Cause>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let found = (self.lookup)(name.as_str().to_owned());
        let filter = self.filter.clone();
        Box::pin(async move {
            let mut found = found.await?;
            if let Some(filter) = filter {
                found.retain(|found| filter.admits(found.ip()));
                if found.is_empty() {
                    let denied = AddressDeniedSnafu {
                        host: name.as_str(),
                    };
                    return Err(denied.build().into());
                }
            }
            Ok(found.into_iter())
        })
    }
}

/// The host that a failed connection was refused for: the resolver's answer is under the HTTP
/// client's.
pub(crate) fn denied_host<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a str> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(OriginError::AddressDenied { host, .. }) = error.downcast_ref() {
            return Some(host);
        }
        next = error.source();
    }
    None
}

#[cfg(test)]
#[path = "filter.test.rs"]
mod tests;
