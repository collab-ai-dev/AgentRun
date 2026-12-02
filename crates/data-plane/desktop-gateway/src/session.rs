//! One browser session: the first frame, the guest's port, its X.224 negotiation and pinned TLS,
//! the RDCleanPath answer, then the relay of bytes both ways until either side ends.
//!
//! Before the negotiation completes, a refusal is an RDCleanPath error followed by a close; after
//! it, a relay end closes the WebSocket with a fixed reason and sends no further RDP byte. The
//! gateway decodes no RDP frame past the X.224 negotiation, and logs only at an end, with a fixed
//! category and never a credential.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_desktop_protocol::{
    CleanPathAnswer, CleanPathRequest, CleanPathResponse, GatewayClose, RDP_DESTINATION,
};
use agentrun_metrics::LabelSet;
use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, MissedTickBehavior, timeout, timeout_at};
use tokio_rustls::client::TlsStream;
use tokio_util::sync::CancellationToken;

use crate::capability::{OwnerEndpoints, PortCapability};
use crate::config::Limits;
use crate::connector::{OwnerRefusal, PortConnector};
use crate::metrics::{Direction, METRICS};
use crate::refusal::Refusal;
use crate::tls::{HandshakeBudget, PinnedRdpTls};
use crate::x224::{self, X224Refusal};

/// The address the RDCleanPath response names: the guest's RDP listener on its loopback, which
/// the owner's port forwarder reaches.
pub const GUEST_ADDRESS: &str = "127.0.0.1:3389";

/// The most bytes one read of the guest relays as one message.
const RELAY_CHUNK: usize = 64 << 10;

/// How a relay ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "cause")]
pub enum RelayEnd {
    /// The browser closed its WebSocket, or went away.
    BrowserClosed,
    /// The guest ended its transport: a close, a logoff, or a fork's revocation.
    GuestClosed,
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

/// What a session needs of its gateway.
pub(crate) struct Context<'a, C> {
    pub connector: &'a C,
    pub owners: &'a OwnerEndpoints,
    pub limits: Limits,
    pub stopping: &'a CancellationToken,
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
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Failure {
            refusal,
            owner_status: None,
            confirm: None,
            answer: true,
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

/// The negotiated session, ready to relay.
struct Established<S> {
    sandbox: String,
    guest: TlsStream<HandshakeBudget<S>>,
    answer: Vec<u8>,
}

/// Runs one browser session to its end.
pub(crate) async fn run<C: PortConnector>(socket: WebSocket, context: Context<'_, C>) {
    let (mut sink, mut stream) = socket.split();
    let limits = context.limits;
    let negotiated = tokio::select! {
        outcome = negotiate(&context, &mut stream) => Some(outcome),
        () = context.stopping.cancelled() => None,
    };
    match negotiated {
        None => {
            close(&mut sink, GatewayClose::GatewayStopping, limits.io_timeout).await;
        }
        Some(Err(failure)) => {
            METRICS.refusals_total.with(failure.refusal).inc();
            tracing::info!(reason = failure.refusal.as_str(), "desktop session refused");
            if failure.answer {
                let answer = failure.into_answer().encode();
                let sent = timeout(
                    limits.io_timeout,
                    sink.send(Message::Binary(Bytes::from(answer))),
                )
                .await;
                if matches!(sent, Ok(Ok(()))) {
                    close(&mut sink, GatewayClose::Refused, limits.io_timeout).await;
                }
            }
        }
        Some(Ok(established)) => {
            let sandbox = established.sandbox.clone();
            let (end, up, down) = relay(
                &mut sink,
                &mut stream,
                established,
                limits,
                context.stopping,
            )
            .await;
            METRICS.relay_ends_total.with(end).inc();
            tracing::info!(
                sandbox_id = %sandbox,
                cause = end.as_str(),
                bytes_to_guest = up,
                bytes_to_browser = down,
                "desktop session ended"
            );
            if let Some(reason) = end.close() {
                close(&mut sink, reason, limits.io_timeout).await;
            }
        }
    }
    let _ = timeout(limits.io_timeout, sink.close()).await;
}

async fn close(sink: &mut Sink, reason: GatewayClose, deadline: Duration) {
    let frame = CloseFrame {
        code: reason.code(),
        reason: reason.reason().into(),
    };
    let _ = timeout(deadline, sink.send(Message::Close(Some(frame)))).await;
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

/// Checks the first frame, opens the guest's port, relays the X.224 negotiation and runs the
/// pinned TLS handshake.
async fn negotiate<C: PortConnector>(
    context: &Context<'_, C>,
    stream: &mut Stream,
) -> Result<Established<C::Stream>, Failure> {
    let limits = context.limits;
    let frame = first_frame(stream, limits.io_timeout).await?;
    let request = CleanPathRequest::decode(&frame).map_err(|_| Refusal::FirstFrame)?;
    if request.destination != RDP_DESTINATION {
        return Err(Refusal::Destination.into());
    }
    let access = request.access().map_err(|_| Refusal::Access)?;
    let capability = PortCapability::admit(access, context.owners)?;
    let asked =
        x224::check_request(&request.x224_connection_request).map_err(|_| Refusal::X224Request)?;

    let port = match timeout(limits.io_timeout, context.connector.connect(&capability)).await {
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
    let mut guest = HandshakeBudget::new(port, limits.handshake_bytes);
    let sent = timeout(limits.io_timeout, async {
        guest.write_all(&request.x224_connection_request).await?;
        guest.flush().await
    })
    .await;
    step(sent)?;
    let confirm = step(
        timeout(
            limits.io_timeout,
            x224::read_tpkt(&mut guest, limits.handshake_bytes),
        )
        .await,
    )?;
    if let Err(refused) = x224::check_confirm(&confirm, asked) {
        // A well-formed confirm that refused goes back to the browser's RDP client, which reads
        // the reason in it; a malformed one does not.
        let readable = matches!(refused, X224Refusal::Failure(_) | X224Refusal::NoNla);
        return Err(Failure {
            confirm: readable.then_some(confirm),
            ..Refusal::X224Response.into()
        });
    }

    let tls = PinnedRdpTls::new(capability.pin)?;
    let mut guest = match timeout(limits.io_timeout, tls.connect(guest)).await {
        Err(_) => return Err(Refusal::Timeout.into()),
        Ok(Err(refusal)) => return Err(refusal.into()),
        Ok(Ok(guest)) => guest,
    };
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

fn browser_error(error: &axum::Error) -> RelayEnd {
    // The WebSocket's own words for a message or frame over its bound.
    if error.to_string().contains("Space limit exceeded") {
        RelayEnd::MessageTooLarge
    } else {
        RelayEnd::BrowserProtocol
    }
}

/// Sends the RDCleanPath response, then relays both ways until one side ends. Answers how it
/// ended and the bytes relayed each way.
async fn relay<S: AsyncRead + AsyncWrite + Unpin>(
    sink: &mut Sink,
    stream: &mut Stream,
    established: Established<S>,
    limits: Limits,
    stopping: &CancellationToken,
) -> (RelayEnd, u64, u64) {
    let Established { guest, answer, .. } = established;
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
    let heard = AtomicBool::new(true);
    let mut to_guest = 0u64;
    let mut to_browser = 0u64;

    let up = async {
        loop {
            let message = match stream.next().await {
                None | Some(Ok(Message::Close(_))) => return RelayEnd::BrowserClosed,
                Some(Err(error)) => return browser_error(&error),
                Some(Ok(message)) => message,
            };
            heard.store(true, Ordering::Relaxed);
            match message {
                Message::Binary(bytes) => {
                    let written = timeout(limits.io_timeout, async {
                        guest_write.write_all(&bytes).await?;
                        guest_write.flush().await
                    })
                    .await;
                    match written {
                        Err(_) => return RelayEnd::WriteStalled,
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
        let mut buffer = vec![0u8; RELAY_CHUNK];
        let mut heartbeat =
            tokio::time::interval_at(Instant::now() + limits.heartbeat, limits.heartbeat);
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                read = guest_read.read(&mut buffer) => {
                    let read = match read {
                        Ok(0) => return RelayEnd::GuestClosed,
                        // A transport the guest cut without a TLS close is still its end.
                        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                            return RelayEnd::GuestClosed;
                        }
                        Err(_) => return RelayEnd::GuestFailed,
                        Ok(read) => read,
                    };
                    let message = Message::Binary(Bytes::copy_from_slice(&buffer[..read]));
                    match timeout(limits.io_timeout, sink.send(message)).await {
                        Err(_) => return RelayEnd::WriteStalled,
                        Ok(Err(_)) => return RelayEnd::BrowserClosed,
                        Ok(Ok(())) => {
                            let len = u64::try_from(read).unwrap_or(u64::MAX);
                            to_browser += len;
                            METRICS.relay_bytes_total.with(Direction::ToBrowser).add(len);
                        }
                    }
                }
                _ = heartbeat.tick() => {
                    if !heard.swap(false, Ordering::Relaxed) {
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
        () = stopping.cancelled() => RelayEnd::GatewayStopping,
    };
    // End the guest's TLS with its close; the transport closes with it.
    let mut guest = guest_read.unsplit(guest_write);
    let _ = timeout(limits.io_timeout, guest.shutdown()).await;
    (end, to_guest, to_browser)
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
