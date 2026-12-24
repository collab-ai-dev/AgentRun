//! What a listener does with a connection before anybody may take it.
//!
//! A place at the handshakes stands for work, not for a wait: the costly part of a handshake begins
//! when the peer's first message is whole. A peer that sends nothing holds one of the many
//! places of those that wait, and no other peer is kept from its handshake.
//!
//! | The connection | Bound |
//! |---|---|
//! | is not handshaken | [`ListenerSettings::waiting`] in all: the next one waits in the kernel's backlog. [`ListenerSettings::waiting_per_address`] of one address: the next one is closed |
//! | waits for the first message, or a permissive listener's first byte | [`ListenerSettings::hello_timeout`] |
//! | waits for a place, one of [`ListenerSettings::handshakes`] | [`ListenerSettings::handshake_timeout`] |
//! | is in its handshake | [`ListenerSettings::handshake_timeout`] |

use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use ahash::AHashMap;
use parking_lot::Mutex;
use rustls::HandshakeKind;
use rustls::server::Acceptor;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::timeout;
use tokio_rustls::{LazyConfigAcceptor, StartHandshake};

use crate::identity::HopIdentity;
use crate::listener::{HopConnection, HopStream, ListenerMode, ListenerSettings};
use crate::metrics::{HandshakeResult, METRICS};
use crate::role::{HopPeer, Transport};

/// The first byte of a TLS handshake record: how a permissive listener tells TLS from cleartext.
const TLS_HANDSHAKE_RECORD: u8 = 0x16;

/// The unhandshaken connections of each address. An IPv6 network of 64 bits is one address: it is
/// what a site gives one host.
#[derive(Debug)]
struct Crowd {
    bound: usize,
    held: Mutex<AHashMap<IpAddr, usize>>,
}

/// One connection in the [`Crowd`], until it drops.
#[derive(Debug)]
struct Member {
    crowd: Arc<Crowd>,
    address: IpAddr,
}

impl Crowd {
    fn new(bound: usize) -> Arc<Self> {
        Arc::new(Crowd {
            bound: if bound == 0 { usize::MAX } else { bound },
            held: Mutex::default(),
        })
    }

    fn enter(self: &Arc<Self>, address: IpAddr) -> Option<Member> {
        let address = match address.to_canonical() {
            IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) >> 64 << 64)),
            v4 => v4,
        };
        let mut held = self.held.lock();
        let count = held.entry(address).or_insert(0);
        if *count >= self.bound {
            return None;
        }
        *count += 1;
        Some(Member {
            crowd: Arc::clone(self),
            address,
        })
    }
}

impl Drop for Member {
    fn drop(&mut self) {
        let mut held = self.crowd.held.lock();
        if let Some(count) = held.get_mut(&self.address) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.address);
            }
        }
    }
}

/// Counted as waiting until it drops.
struct Waits;

impl Waits {
    fn new() -> Self {
        METRICS.waiting.inc();
        Waits
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        METRICS.waiting.dec();
    }
}

/// Accepts connections of `listener` and sends those that may be used, until nobody takes them.
pub(crate) async fn accept_loop(
    listener: TcpListener,
    settings: ListenerSettings,
    identity: Option<HopIdentity>,
    sender: mpsc::Sender<HopConnection>,
) {
    let waiting = Arc::new(Semaphore::new(settings.waiting.max(1)));
    let handshakes = Arc::new(Semaphore::new(settings.handshakes.max(1)));
    let crowd = Crowd::new(settings.waiting_per_address);
    let identity = identity.filter(|_| settings.mode.serves_tls());
    loop {
        // The place comes first: a connection too many waits where it costs nothing here.
        let place = match &identity {
            Some(_) => match Arc::clone(&waiting).acquire_owned().await {
                Ok(place) => Some(place),
                Err(_) => return,
            },
            None => None,
        };
        let (stream, address) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(error = %error, "accept failed; backing off");
                tokio::time::sleep(settings.accept_backoff).await;
                continue;
            }
        };
        if let Err(error) = stream.set_nodelay(true) {
            tracing::warn!(peer = %address, error = %error, "cannot set TCP_NODELAY; keeping the connection");
        }
        let (Some(identity), Some(place)) = (&identity, place) else {
            let connection = HopConnection {
                stream: HopStream::Cleartext(stream),
                peer: HopPeer::cleartext(address),
            };
            if sender.send(connection).await.is_err() {
                return;
            }
            continue;
        };
        let Some(member) = crowd.enter(address.ip()) else {
            METRICS
                .handshakes_total
                .with(HandshakeResult::Crowded)
                .inc();
            tracing::debug!(peer = %address, "an address with too many unhandshaken connections");
            continue;
        };
        let opening = Opening {
            address,
            settings,
            identity: identity.clone(),
            handshakes: Arc::clone(&handshakes),
        };
        let sender = sender.clone();
        tokio::spawn(async move {
            let waits = Waits::new();
            match opening.run(stream, place).await {
                Ok((connection, held)) => {
                    drop((waits, member));
                    // The place is held until the connection is queued, so the places and the
                    // queue together bound what the listener holds.
                    let _ = sender.send(connection).await;
                    drop(held);
                }
                Err(Unopened { result, error }) => {
                    METRICS.handshakes_total.with(result).inc();
                    tracing::debug!(peer = %address, ?result, error, "no handshake");
                }
            }
        });
    }
}

/// Why a connection did not get through its handshake.
struct Unopened {
    result: HandshakeResult,
    error: Option<String>,
}

impl From<HandshakeResult> for Unopened {
    fn from(result: HandshakeResult) -> Self {
        Unopened {
            result,
            error: None,
        }
    }
}

impl From<io::Error> for Unopened {
    fn from(error: io::Error) -> Self {
        Unopened {
            result: HandshakeResult::Failed,
            error: Some(error.to_string()),
        }
    }
}

/// What a peer's first bytes are.
enum First {
    Cleartext(TcpStream),
    Hello(Box<StartHandshake<TcpStream>>),
}

/// The peer's first message, read and not yet answered: no cryptography is done for it.
async fn first(stream: TcpStream, mode: ListenerMode) -> io::Result<First> {
    if mode == ListenerMode::Permissive {
        let mut byte = [0u8; 1];
        if stream.peek(&mut byte).await? == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        if byte[0] != TLS_HANDSHAKE_RECORD {
            return Ok(First::Cleartext(stream));
        }
    }
    let start = LazyConfigAcceptor::new(Acceptor::default(), stream).await?;
    Ok(First::Hello(Box::new(start)))
}

/// One connection on its way through its handshake.
struct Opening {
    address: SocketAddr,
    settings: ListenerSettings,
    identity: HopIdentity,
    handshakes: Arc<Semaphore>,
}

impl Opening {
    /// The connection, and the place to hold until it is queued.
    async fn run(
        self,
        stream: TcpStream,
        place: OwnedSemaphorePermit,
    ) -> Result<(HopConnection, OwnedSemaphorePermit), Unopened> {
        let settings = &self.settings;
        let start = match timeout(settings.hello_timeout, first(stream, settings.mode)).await {
            Err(_) => return Err(HandshakeResult::HelloTimeout.into()),
            Ok(Err(error)) => return Err(error.into()),
            Ok(Ok(First::Cleartext(stream))) => {
                let connection = HopConnection {
                    stream: HopStream::Cleartext(stream),
                    peer: HopPeer::cleartext(self.address),
                };
                return Ok((connection, place));
            }
            Ok(Ok(First::Hello(start))) => start,
        };
        let acquired = Arc::clone(&self.handshakes).acquire_owned();
        let Ok(Ok(work)) = timeout(settings.handshake_timeout, acquired).await else {
            return Err(HandshakeResult::Timeout.into());
        };
        drop(place);
        // Asked for now and not at the accept: a certificate renewed meanwhile is the one served.
        let config = self.identity.server_config(settings.peer_certificates);
        let handshake = start.into_stream(config);
        let tls = match timeout(settings.handshake_timeout, handshake).await {
            Err(_) => return Err(HandshakeResult::Timeout.into()),
            Ok(tls) => tls?,
        };
        let (_, session) = tls.get_ref();
        let result = match session.handshake_kind() {
            Some(HandshakeKind::Resumed) => HandshakeResult::Resumed,
            _ => HandshakeResult::Full,
        };
        METRICS.handshakes_total.with(result).inc();
        let peer = HopPeer {
            address: self.address,
            transport: Transport::Tls,
            certificate: session
                .peer_certificates()
                .and_then(|chain| chain.first())
                .map(|leaf| leaf.clone().into_owned()),
            alpn: session.alpn_protocol().map(<[u8]>::to_vec),
        };
        let stream = HopStream::Tls(Box::new(tls));
        Ok((HopConnection { stream, peer }, work))
    }
}

#[cfg(test)]
#[path = "accept.test.rs"]
mod tests;
