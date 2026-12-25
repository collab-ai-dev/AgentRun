//! One browser session: the first frame, the guest's port, its X.224 negotiation and pinned TLS,
//! the RDCleanPath answer, then the relay of bytes both ways until either side ends.
//!
//! Before the negotiation completes, a refusal is an RDCleanPath error followed by a close; after
//! it, a relay end closes the WebSocket with a fixed reason and sends no further RDP byte. The
//! gateway decodes no RDP frame past the X.224 negotiation, and logs only at an end, with a fixed
//! category and never a credential.
//!
//! While the guest is opened the browser's socket is watched: a browser that leaves wakes no
//! sandbox for nobody.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Poll;
use std::time::Duration;

use agentrun_desktop_protocol::{
    CleanPathAnswer, CleanPathRequest, CleanPathResponse, GatewayClose, RDP_DESTINATION,
};
use agentrun_identity::RequestId;
use agentrun_metrics::LabelSet;
use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use bytes::{BufMut, BytesMut};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::time::{Instant, MissedTickBehavior, timeout, timeout_at};
use tokio_rustls::client::TlsStream;

use crate::admission::{Negotiating, Session};
use crate::capability::PortCapability;
use crate::config::Limits;
use crate::connector::{OwnerRefusal, PortConnector};
use crate::metrics::{Direction, METRICS, Step};
use crate::refusal::Refusal;
use crate::server::Gateway;
use crate::tls::{HandshakeBudget, PinnedRdpTls};
use crate::x224::{self, ConnectionRequest, X224Refusal};

/// The address the RDCleanPath response names: the guest's RDP listener on its loopback, which
/// the owner's port forwarder reaches.
pub const GUEST_ADDRESS: &str = "127.0.0.1:3389";

/// What one read of the guest's port takes: two TLS records.
const READ_BYTES: usize = 32 << 10;

/// The most bytes of the guest that go to the browser as one message.
const BATCH_BYTES: usize = 64 << 10;

/// What a session relays before it lets the others of its thread run.
const TURN_BYTES: u64 = 256 << 10;

/// How a relay ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "cause")]
pub enum RelayEnd {
    /// The browser closed its WebSocket, or went away.
    BrowserClosed,
    /// The guest ended its transport: a close, a logoff, or a fork's revocation.
    GuestClosed,
    /// The guest's stream was cut without a word of the guest: the desktop is still there.
    TransportEnded,
    /// The guest's stream ended just after the same desktop was opened again.
    Replaced,
    /// The gateway is stopping.
    GatewayStopping,
    /// The browser broke the WebSocket protocol.
    BrowserProtocol,
    /// The browser sent a text message.
    UnsupportedMessage,
    /// The browser sent a message over the bound.
    MessageTooLarge,
    /// The guest's stream failed.
    GuestFailed,
    /// The browser answered no heartbeat.
    BrowserSilent,
    /// A write stalled past its deadline.
    WriteStalled,
}

impl RelayEnd {
    /// The close the gateway sends, where it sends one; a browser's own close is answered by the
    /// WebSocket itself.
    pub const fn close(self) -> Option<GatewayClose> {
        match self {
            RelayEnd::BrowserClosed => None,
            RelayEnd::GuestClosed => Some(GatewayClose::GuestClosed),
            RelayEnd::TransportEnded => Some(GatewayClose::TransportEnded),
            RelayEnd::Replaced => Some(GatewayClose::Replaced),
            RelayEnd::GatewayStopping => Some(GatewayClose::GatewayStopping),
            RelayEnd::BrowserProtocol => Some(GatewayClose::BrowserProtocol),
            RelayEnd::UnsupportedMessage => Some(GatewayClose::UnsupportedMessage),
            RelayEnd::MessageTooLarge => Some(GatewayClose::MessageTooLarge),
            RelayEnd::GuestFailed => Some(GatewayClose::GuestFailed),
            RelayEnd::BrowserSilent => Some(GatewayClose::BrowserSilent),
            RelayEnd::WriteStalled => Some(GatewayClose::WriteStalled),
        }
    }

    /// The cause's name, as logs write it.
    pub fn as_str(self) -> &'static str {
        // The label's value is the variant's name in snake case.
        <RelayEnd as LabelSet>::value(self.index(), 0)
    }
}

/// Who a session is for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Visit {
    /// The session's ID in this process's log and in the owner's.
    pub request_id: RequestId,
    /// The browser's address, where a trusted proxy named it.
    pub client: Option<IpAddr>,
    /// When the socket was upgraded.
    pub began: Instant,
}

impl Visit {
    /// A part of `whole` that differs from session to session.
    fn share_of(&self, whole: Duration) -> Duration {
        let bytes = self.request_id.as_bytes();
        // The last bytes of an ID are random.
        let [.., high, low] = *bytes;
        whole.mul_f64(f64::from(u16::from_be_bytes([high, low])) / f64::from(u16::MAX))
    }
}

type Sink = SplitSink<WebSocket, Message>;
type Stream = SplitStream<WebSocket>;

/// A refusal before the relay.
#[derive(Clone, Debug)]
struct Failure {
    refusal: Refusal,
    owner_status: Option<u16>,
    /// The guest's X.224 connection confirm, where it refused the negotiation.
    confirm: Option<Vec<u8>>,
    /// Whether the browser can still read an answer.
    answer: bool,
    /// The sandbox, once a first frame named it.
    sandbox: Option<String>,
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Failure {
            refusal,
            owner_status: None,
            confirm: None,
            answer: true,
            sandbox: None,
        }
    }
}

impl Failure {
    /// The RDCleanPath answer the browser receives: the guest's refusing confirm beside a
    /// negotiation error, or the refusal's error.
    fn into_answer(self) -> CleanPathAnswer {
        match self.confirm {
            Some(x224_connection_response) => CleanPathAnswer::NegotiationRefused {
                x224_connection_response,
            },
            None => CleanPathAnswer::Error(self.refusal.answer(self.owner_status)),
        }
    }
}

/// How long a browser has to answer the gateway's close.
const CLOSE_ANSWER: Duration = Duration::from_secs(2);

/// The guest's TLS. Its bound on a handshake counts what the TLS took, so the buffer below it is
/// inside that bound too.
type GuestTls<S> = TlsStream<HandshakeBudget<BufReader<S>>>;

/// The negotiated session, ready to relay.
struct Established<S> {
    sandbox: String,
    session: Session,
    guest: GuestTls<S>,
    answer: Vec<u8>,
}

/// Runs one browser session to its end. `place` is the socket's among those that negotiate.
pub(crate) async fn run<C: PortConnector>(
    socket: WebSocket,
    gateway: Arc<Gateway<C>>,
    visit: Visit,
    place: Negotiating,
) {
    let (mut sink, mut stream) = socket.split();
    let limits = gateway.limits();
    let request_id = visit.request_id;
    let negotiated = tokio::select! {
        outcome = negotiate(&gateway, &mut stream, visit) => Some(outcome),
        () = gateway.closing().cancelled() => None,
    };
    METRICS
        .negotiation_seconds
        .with(Step::Total)
        .observe_duration(visit.began.elapsed());
    // Whoever stops the process waits for the places: this socket's goes when it was closed.
    match negotiated {
        None => {
            let reason = GatewayClose::GatewayStopping;
            close(&mut sink, &mut stream, reason, limits.io_timeout).await;
        }
        Some(Err(failure)) => {
            METRICS.refusals_total.with(failure.refusal).inc();
            tracing::info!(
                %request_id,
                reason = failure.refusal.as_str(),
                sandbox_id = failure.sandbox.as_deref(),
                client = visit.client.map(tracing::field::display),
                "desktop session refused"
            );
            if failure.answer {
                let answer = failure.into_answer().encode();
                let sent = timeout(
                    limits.io_timeout,
                    sink.send(Message::Binary(Bytes::from(answer))),
                )
                .await;
                if matches!(sent, Ok(Ok(()))) {
                    let reason = GatewayClose::Refused;
                    close(&mut sink, &mut stream, reason, limits.io_timeout).await;
                }
            }
        }
        Some(Ok(established)) => {
            drop(place);
            let Established {
                sandbox,
                session,
                guest,
                answer,
            } = established;
            let stop = async {
                gateway.closing().cancelled().await;
                // All of them at one moment would come back to the other replicas as one crowd.
                tokio::time::sleep(visit.share_of(gateway.stop_phases().spread)).await;
            };
            let began = Instant::now();
            let ends = Ends {
                limits,
                session: &session,
                stop,
            };
            let (end, up, down) = relay(&mut sink, &mut stream, guest, answer, ends).await;
            METRICS.relay_ends_total.with(end).inc();
            tracing::info!(
                %request_id,
                sandbox_id = %sandbox,
                cause = end.as_str(),
                client = visit.client.map(tracing::field::display),
                duration_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
                bytes_to_guest = up,
                bytes_to_browser = down,
                "desktop session ended"
            );
            if let Some(reason) = end.close() {
                close(&mut sink, &mut stream, reason, limits.io_timeout).await;
            }
        }
    }
    let _ = timeout(limits.io_timeout, sink.close()).await;
}

/// Sends the close, and reads on until the browser answered it. A socket closed over what it did
/// not read is reset, and a browser that was sending would get the reset and not the code, which
/// tells it whether to come back.
async fn close(sink: &mut Sink, stream: &mut Stream, reason: GatewayClose, deadline: Duration) {
    let frame = CloseFrame {
        code: reason.code(),
        reason: reason.reason().into(),
    };
    let sent = timeout(deadline, sink.send(Message::Close(Some(frame)))).await;
    // One that was silent for so long answers no close either.
    if matches!(sent, Ok(Ok(()))) && reason != GatewayClose::BrowserSilent {
        let answered = async { while let Some(Ok(_)) = stream.next().await {} };
        let _ = timeout(CLOSE_ANSWER, answered).await;
    }
}

/// The first binary message, within the read deadline; pings and pongs before it are skipped.
async fn first_frame(stream: &mut Stream, deadline: Duration) -> Result<Bytes, Failure> {
    let end = Instant::now() + deadline;
    loop {
        let message = match timeout_at(end, stream.next()).await {
            Err(_) => return Err(Refusal::Timeout.into()),
            Ok(None) | Ok(Some(Ok(Message::Close(_)))) => {
                return Err(Failure {
                    answer: false,
                    ..Refusal::FirstFrame.into()
                });
            }
            Ok(Some(Err(_))) | Ok(Some(Ok(Message::Text(_)))) => {
                return Err(Refusal::FirstFrame.into());
            }
            Ok(Some(Ok(message))) => message,
        };
        if let Message::Binary(bytes) = message {
            return Ok(bytes);
        }
    }
}

/// Checks the first frame, then opens the guest while the browser stays.
async fn negotiate<C: PortConnector>(
    gateway: &Gateway<C>,
    stream: &mut Stream,
    visit: Visit,
) -> Result<Established<C::Stream>, Failure> {
    let limits = gateway.limits();
    let frame = first_frame(stream, limits.first_frame).await?;
    observe(Step::FirstFrame, visit.began);
    let request = CleanPathRequest::decode(&frame).map_err(|_| Refusal::FirstFrame)?;
    if request.destination != RDP_DESTINATION {
        return Err(Refusal::Destination.into());
    }
    let access = request.access().map_err(|_| Refusal::Access)?;
    let sandbox = access.sandbox_id.clone();
    let named = |refusal: Failure| Failure {
        sandbox: Some(sandbox.clone()),
        ..refusal
    };
    let capability =
        PortCapability::admit(access, &gateway.owners().now()).map_err(|r| named(r.into()))?;
    let asked = x224::check_request(&request.x224_connection_request)
        .map_err(|_| named(Refusal::X224Request.into()))?;
    let spent = visit.began.elapsed();
    let opened = tokio::select! {
        opened = open_guest(gateway, &capability, &request, asked, visit, spent) => opened,
        left = watch(stream) => Err(left),
    };
    opened.map_err(named)
}

/// Waits while a correct browser does: it sends nothing until it has the answer.
async fn watch(stream: &mut Stream) -> Failure {
    loop {
        match stream.next().await {
            None | Some(Err(_)) | Some(Ok(Message::Close(_))) => {
                return Failure {
                    answer: false,
                    ..Refusal::BrowserLeft.into()
                };
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(Message::Binary(_) | Message::Text(_))) => return Refusal::FirstFrame.into(),
        }
    }
}

fn observe(step: Step, began: Instant) {
    METRICS
        .negotiation_seconds
        .with(step)
        .observe_duration(began.elapsed());
}

/// Opens the guest's port, relays the X.224 negotiation and runs the pinned TLS handshake. The
/// owner has a time of its own, for its answer may come after a wake; `spent` is what the
/// negotiation took so far.
async fn open_guest<C: PortConnector>(
    gateway: &Gateway<C>,
    capability: &PortCapability,
    request: &CleanPathRequest,
    asked: ConnectionRequest,
    visit: Visit,
    spent: Duration,
) -> Result<Established<C::Stream>, Failure> {
    let limits = gateway.limits();
    let began = Instant::now();
    let connected = gateway.connector().connect(capability, visit.request_id);
    let port = match timeout(limits.owner, connected).await {
        Err(_) | Ok(Err(OwnerRefusal::Timeout)) => return Err(Refusal::Timeout.into()),
        Ok(Err(OwnerRefusal::Unreachable)) => return Err(Refusal::OwnerUnreachable.into()),
        Ok(Err(OwnerRefusal::Status(status))) => {
            return Err(Failure {
                owner_status: Some(status),
                ..Refusal::Owner.into()
            });
        }
        Ok(Ok(port)) => port,
    };
    observe(Step::Owner, began);
    // The owner accepted the ticket: from here on this is a session.
    let session = gateway.admit(capability.sandbox_id, capability.pin)?;

    let deadline = Instant::now() + limits.negotiation.saturating_sub(spent);
    let began = Instant::now();
    let port = BufReader::with_capacity(READ_BYTES, port);
    let mut guest = HandshakeBudget::new(port, limits.handshake_bytes);
    let exchanged = timeout_at(deadline, async {
        guest.write_all(&request.x224_connection_request).await?;
        guest.flush().await?;
        x224::read_tpkt(&mut guest, limits.handshake_bytes).await
    });
    let confirm = step(exchanged.await)?;
    if let Err(refused) = x224::check_confirm(&confirm, asked) {
        // A well-formed confirm that refused goes back to the browser's RDP client, which reads
        // the reason in it; a malformed one does not.
        let readable = matches!(refused, X224Refusal::Failure(_) | X224Refusal::NoNla);
        return Err(Failure {
            confirm: readable.then_some(confirm),
            ..Refusal::X224Response.into()
        });
    }
    observe(Step::X224, began);

    let began = Instant::now();
    let tls = PinnedRdpTls::new(capability.pin)?;
    let mut guest = match timeout_at(deadline, tls.connect(guest)).await {
        Err(_) => return Err(Refusal::Timeout.into()),
        Ok(Err(refusal)) => return Err(refusal.into()),
        Ok(Ok(guest)) => guest,
    };
    observe(Step::Tls, began);
    guest.get_mut().0.lift();
    let chain: Vec<Vec<u8>> = guest
        .get_ref()
        .1
        .peer_certificates()
        .map(|chain| chain.iter().map(|cert| cert.as_ref().to_vec()).collect())
        .unwrap_or_default();
    if chain.is_empty() {
        return Err(Refusal::Tls.into());
    }
    let answer = CleanPathAnswer::Response(CleanPathResponse {
        x224_connection_response: confirm,
        server_cert_chain: chain,
        server_addr: GUEST_ADDRESS.to_string(),
    })
    .encode();
    Ok(Established {
        sandbox: capability.sandbox_id.to_string(),
        session,
        guest,
        answer,
    })
}

/// The value of a guest step within its deadline.
fn step<T>(outcome: Result<std::io::Result<T>, tokio::time::error::Elapsed>) -> Result<T, Failure> {
    match outcome {
        Err(_) => Err(Refusal::Timeout.into()),
        Ok(Err(_)) => Err(Refusal::Guest.into()),
        Ok(Ok(value)) => Ok(value),
    }
}

/// Whether the connection to the guest ended, rather than the guest's TLS failed in it.
fn is_cut(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(
        error.kind(),
        UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe
    )
}

/// What an error of the browser's socket means, by the type of the WebSocket library's error.
fn browser_error(error: axum::Error) -> RelayEnd {
    match error.into_inner().downcast_ref::<tungstenite::Error>() {
        Some(tungstenite::Error::Capacity(_)) => RelayEnd::MessageTooLarge,
        // The connection broke, or ended without a close.
        Some(
            tungstenite::Error::Io(_)
            | tungstenite::Error::ConnectionClosed
            | tungstenite::Error::AlreadyClosed
            | tungstenite::Error::Protocol(
                tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
            ),
        ) => RelayEnd::BrowserClosed,
        _ => RelayEnd::BrowserProtocol,
    }
}

/// What ends a relay beside its two sides.
struct Ends<'a, F> {
    limits: Limits,
    session: &'a Session,
    stop: F,
}

/// Reads what the guest has ready, at most [`BATCH_BYTES`]. It waits for the first byte alone, so a
/// small answer leaves at once. An end or an error behind some bytes comes with the next call.
async fn batch<R: AsyncRead + Unpin>(
    guest: &mut R,
    buffer: &mut BytesMut,
) -> std::io::Result<usize> {
    buffer.reserve(BATCH_BYTES);
    std::future::poll_fn(|cx| {
        loop {
            let room = BATCH_BYTES.saturating_sub(buffer.len());
            if room == 0 {
                return Poll::Ready(Ok(buffer.len()));
            }
            let mut space = (&mut *buffer).limit(room);
            match tokio_util::io::poll_read_buf(Pin::new(&mut *guest), cx, &mut space) {
                Poll::Ready(Ok(read)) if read > 0 => {}
                _ if !buffer.is_empty() => return Poll::Ready(Ok(buffer.len())),
                other => return other,
            }
        }
    })
    .await
}

/// Sends the RDCleanPath response, then relays both ways until one side ends. Answers how it
/// ended and the bytes relayed each way.
async fn relay<S: AsyncRead + AsyncWrite + Unpin>(
    sink: &mut Sink,
    stream: &mut Stream,
    guest: GuestTls<S>,
    answer: Vec<u8>,
    ends: Ends<'_, impl Future<Output = ()>>,
) -> (RelayEnd, u64, u64) {
    let Ends {
        limits,
        session,
        stop,
    } = ends;
    match timeout(
        limits.io_timeout,
        sink.send(Message::Binary(Bytes::from(answer))),
    )
    .await
    {
        Err(_) => return (RelayEnd::WriteStalled, 0, 0),
        Ok(Err(_)) => return (RelayEnd::BrowserClosed, 0, 0),
        Ok(Ok(())) => {}
    }
    let (mut guest_read, mut guest_write) = tokio::io::split(guest);
    session.relays();
    let began = Instant::now();
    // The browser's last word, a pong included, in milliseconds since then.
    let heard = AtomicU64::new(0);
    let now = || u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut to_guest = 0u64;
    let mut to_browser = 0u64;

    let up = async {
        loop {
            let message = match stream.next().await {
                None | Some(Ok(Message::Close(_))) => return RelayEnd::BrowserClosed,
                Some(Err(error)) => return browser_error(error),
                Some(Ok(message)) => message,
            };
            heard.store(now(), Ordering::Relaxed);
            match message {
                Message::Binary(bytes) => {
                    let written = timeout(limits.io_timeout, async {
                        guest_write.write_all(&bytes).await?;
                        guest_write.flush().await
                    })
                    .await;
                    match written {
                        Err(_) => return RelayEnd::WriteStalled,
                        Ok(Err(error)) if is_cut(&error) => return RelayEnd::TransportEnded,
                        Ok(Err(_)) => return RelayEnd::GuestFailed,
                        Ok(Ok(())) => {
                            let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                            to_guest += len;
                            METRICS.relay_bytes_total.with(Direction::ToGuest).add(len);
                        }
                    }
                }
                Message::Text(_) => return RelayEnd::UnsupportedMessage,
                Message::Ping(_) | Message::Pong(_) | Message::Close(_) => {}
            }
        }
    };

    let down = async {
        let mut buffer = BytesMut::new();
        let mut turn = 0u64;
        let mut heartbeat =
            tokio::time::interval_at(Instant::now() + limits.heartbeat, limits.heartbeat);
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                read = batch(&mut guest_read, &mut buffer) => {
                    let read = match read {
                        Ok(0) => return RelayEnd::GuestClosed,
                        // The guest closes its TLS when it ends a session. A stream that ends
                        // without was cut on its way: by the node's bound on silence, by a pause.
                        Err(error) if is_cut(&error) => return RelayEnd::TransportEnded,
                        Err(_) => return RelayEnd::GuestFailed,
                        Ok(read) => read,
                    };
                    let message = Message::Binary(buffer.split().freeze());
                    match timeout(limits.io_timeout, sink.send(message)).await {
                        Err(_) => return RelayEnd::WriteStalled,
                        Ok(Err(_)) => return RelayEnd::BrowserClosed,
                        Ok(Ok(())) => {
                            let len = u64::try_from(read).unwrap_or(u64::MAX);
                            to_browser += len;
                            METRICS.relay_bytes_total.with(Direction::ToBrowser).add(len);
                            turn += len;
                            if turn >= TURN_BYTES {
                                turn = 0;
                                tokio::task::yield_now().await;
                            }
                        }
                    }
                }
                _ = heartbeat.tick() => {
                    let silent = now().saturating_sub(heard.load(Ordering::Relaxed));
                    if Duration::from_millis(silent) > limits.silence {
                        return RelayEnd::BrowserSilent;
                    }
                    match timeout(limits.io_timeout, sink.send(Message::Ping(Bytes::new()))).await {
                        Err(_) => return RelayEnd::WriteStalled,
                        Ok(Err(_)) => return RelayEnd::BrowserClosed,
                        Ok(Ok(())) => {}
                    }
                }
            }
        }
    };

    let end = tokio::select! {
        end = up => end,
        end = down => end,
        () = stop => RelayEnd::GatewayStopping,
    };
    let is_guests = matches!(
        end,
        RelayEnd::GuestClosed | RelayEnd::TransportEnded | RelayEnd::GuestFailed
    );
    let end = match is_guests && session.is_replaced() {
        true => RelayEnd::Replaced,
        false => end,
    };
    // End the guest's TLS with its close; the transport closes with it.
    let mut guest = guest_read.unsplit(guest_write);
    let _ = timeout(limits.io_timeout, guest.shutdown()).await;
    (end, to_guest, to_browser)
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
