//! The browser client's session: from the launch fragment to the relay, with no I/O of its own.
//!
//! The page drives it: it hands each browser event in (the fragment, the socket opening, each
//! binary message, the close) and does each [`Action`] it gets back. The RDP client (IronRDP)
//! builds the X.224 connection request, takes the gateway's [`Negotiated`] answer and runs CredSSP
//! with the [`Credentials`]; every byte after that is relayed as is.
//!
//! ```text
//! Launched --fragment erased--> Opening --socket open--> Negotiating --response, pin ok--> Connected
//!     (any) --refusal or close--> Closed --reconnect, ticket unexpired--> Opening
//! ```

use std::fmt;

use agentrun_desktop_protocol::bounds::MAX_SOCKET_MESSAGE_BYTES;
use agentrun_desktop_protocol::{
    BrowserDesktop, BrowserOrigin, CleanPathAnswer, CleanPathError, CleanPathRequest, GatewayClose,
    NEGOTIATION_ERROR,
};
use snafu::{ResultExt, ensure};

use crate::error::{ExpiredSnafu, MessageTooLargeSnafu, PhaseSnafu, ProtocolSnafu, Result};

/// Where a session is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    /// The launch data is in memory; the page has not erased its fragment yet.
    Launched,
    /// The socket is opening.
    Opening,
    /// The first frame is sent; the gateway's answer is awaited.
    Negotiating,
    /// The guest's TLS is up and its certificate is the pinned one; bytes are relayed.
    Connected,
    /// The socket is closed, or the session was refused.
    Closed,
}

/// What the page does next.
#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    /// Replace the page's URL with one without its fragment, keeping no history entry of it.
    EraseFragment,
    /// Open a WebSocket to `url`, with binary messages as array buffers.
    OpenSocket { url: String },
    /// Send one binary message.
    Send(Vec<u8>),
    /// Close the socket.
    CloseSocket { code: u16, reason: &'static str },
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::EraseFragment => f.write_str("EraseFragment"),
            Action::OpenSocket { url } => f.debug_struct("OpenSocket").field("url", url).finish(),
            // The first frame holds the ticket: print only its size.
            Action::Send(bytes) => write!(f, "Send({} bytes)", bytes.len()),
            Action::CloseSocket { code, reason } => f
                .debug_struct("CloseSocket")
                .field("code", code)
                .field("reason", reason)
                .finish(),
        }
    }
}

/// The gateway's answer once the guest's TLS is up: what the RDP client needs to run CredSSP.
#[derive(Clone, PartialEq, Eq)]
pub struct Negotiated {
    /// The guest's X.224 connection confirm.
    pub x224_connection_response: Vec<u8>,
    /// The guest's certificate chain, its own first; its public key binds CredSSP.
    pub server_cert_chain: Vec<Vec<u8>>,
}

impl fmt::Debug for Negotiated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Negotiated")
            .field(
                "x224_connection_response",
                &self.x224_connection_response.len(),
            )
            .field("server_cert_chain", &self.server_cert_chain.len())
            .finish()
    }
}

/// Why a session was refused before it connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The gateway or the owner refused with this HTTP status (403 an origin or endpoint the
    /// gateway does not serve, 401 an invalid or expired ticket, 503 an unreachable desktop).
    Http(u16),
    /// The guest's TLS failed with this alert; 42 (`bad_certificate`) is a certificate that is not
    /// the pinned one, as after a close or a fork revoked the grant.
    Tls(u8),
    /// The guest refused the RDP negotiation (no network-level authentication), or the browser's
    /// request did not ask for it.
    Negotiation,
    /// The gateway refused for another reason.
    General,
    /// The gateway's answer named a certificate that is not the pinned one.
    CertificateMismatch,
    /// The gateway's answer did not decode.
    Malformed,
}

impl Refusal {
    /// What an error says; its code matters only for a negotiation, since the detail fields
    /// carry the rest (a standard reason such as an unreachable target comes with them, and a
    /// code this client does not know is a general refusal).
    fn of(error: &CleanPathError) -> Self {
        if error.error_code == NEGOTIATION_ERROR {
            Refusal::Negotiation
        } else if let Some(alert) = error.tls_alert_code {
            Refusal::Tls(alert)
        } else if let Some(status) = error.http_status_code {
            Refusal::Http(status)
        } else {
            Refusal::General
        }
    }
}

/// How the socket closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Closure {
    /// The close code the page saw.
    pub code: u16,
    /// The gateway's reason, where the code is one of the gateway's.
    pub cause: Option<GatewayClose>,
    /// Whether a reconnect may reach the retained session: the transport failed, not the
    /// desktop, and the ticket has not expired yet.
    pub reconnectable: bool,
}

/// What a step tells the page.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    /// The guest's TLS is up: start the RDP client's CredSSP with these and the credentials.
    Negotiated(Negotiated),
    /// Bytes of the guest for the RDP client.
    Rdp(Vec<u8>),
    /// The session was refused; do `close` and show why.
    Refused { refusal: Refusal, close: Action },
    /// The socket closed.
    Closed(Closure),
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::Negotiated(negotiated) => f.debug_tuple("Negotiated").field(negotiated).finish(),
            Event::Rdp(bytes) => write!(f, "Rdp({} bytes)", bytes.len()),
            Event::Refused { refusal, close } => f
                .debug_struct("Refused")
                .field("refusal", refusal)
                .field("close", close)
                .finish(),
            Event::Closed(closure) => f.debug_tuple("Closed").field(closure).finish(),
        }
    }
}

/// The RDP login, lent to the RDP client for CredSSP once the guest's certificate is the pinned
/// one; never printed.
#[derive(Clone, Copy)]
pub struct Credentials<'a> {
    pub username: &'a str,
    pub password: &'a str,
}

impl fmt::Debug for Credentials<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// The close the page sends when the user ends the session.
const USER_CLOSE: Action = Action::CloseSocket {
    code: 1000,
    reason: "user closed",
};

/// The close the page sends after a refusal.
const REFUSED_CLOSE: Action = Action::CloseSocket {
    code: 1000,
    reason: "refused",
};

/// One desktop session of the page. It keeps the launch data only in memory, for reconnects
/// while the ticket lasts; it never stores it.
pub struct BrowserClient {
    launch: BrowserDesktop,
    socket_url: String,
    phase: Phase,
    last_close: Option<GatewayClose>,
}

impl fmt::Debug for BrowserClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrowserClient")
            .field("launch", &self.launch)
            .field("socket_url", &self.socket_url)
            .field("phase", &self.phase)
            .finish()
    }
}

impl BrowserClient {
    /// A session from the page's URL fragment, for a page served from `page_origin`, at `now`
    /// (Unix seconds). The page's first action is to erase the fragment.
    pub fn launch(fragment: &str, page_origin: &str, now: i64) -> Result<(Self, Action)> {
        let launch = BrowserDesktop::from_fragment(fragment).context(ProtocolSnafu)?;
        check_unexpired(&launch, now)?;
        let client = BrowserClient {
            socket_url: BrowserOrigin::parse(page_origin)
                .context(ProtocolSnafu)?
                .socket_url(),
            launch,
            phase: Phase::Launched,
            last_close: None,
        };
        Ok((client, Action::EraseFragment))
    }

    /// Where the session is.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The sandbox the session reaches.
    pub fn sandbox_id(&self) -> &str {
        &self.launch.access.sandbox_id
    }

    /// When the ticket expires, in Unix seconds.
    pub fn ticket_expires_at(&self) -> i64 {
        self.launch.ticket_expires_at
    }

    /// The page erased its fragment: open the socket. No socket opens while the fragment, with
    /// its credentials, is still in the URL.
    pub fn fragment_erased(&mut self, now: i64) -> Result<Action> {
        self.expect(Phase::Launched, "opening the socket")?;
        self.open(now)
    }

    /// The socket opened: send the first frame, with the RDP client's X.224 connection request.
    pub fn socket_opened(&mut self, x224_connection_request: Vec<u8>) -> Result<Action> {
        self.expect(Phase::Opening, "sending the first frame")?;
        let request = CleanPathRequest::new(&self.launch.access, x224_connection_request)
            .context(ProtocolSnafu)?;
        self.phase = Phase::Negotiating;
        Ok(Action::Send(request.encode()))
    }

    /// A binary message arrived.
    pub fn socket_message(&mut self, bytes: &[u8]) -> Result<Event> {
        match self.phase {
            Phase::Negotiating => Ok(self.answer(bytes)),
            Phase::Connected => Ok(Event::Rdp(bytes.to_vec())),
            phase => PhaseSnafu {
                step: "a message",
                phase,
            }
            .fail(),
        }
    }

    fn answer(&mut self, bytes: &[u8]) -> Event {
        let refusal = match CleanPathAnswer::decode(bytes) {
            Ok(CleanPathAnswer::Response(response)) => {
                if response.matches(&self.launch.access.certificate_sha256) {
                    self.phase = Phase::Connected;
                    return Event::Negotiated(Negotiated {
                        x224_connection_response: response.x224_connection_response,
                        server_cert_chain: response.server_cert_chain,
                    });
                }
                Refusal::CertificateMismatch
            }
            Ok(CleanPathAnswer::NegotiationRefused { .. }) => Refusal::Negotiation,
            Ok(CleanPathAnswer::Error(error)) => Refusal::of(&error),
            Err(_) => Refusal::Malformed,
        };
        self.phase = Phase::Closed;
        self.last_close = Some(GatewayClose::Refused);
        Event::Refused {
            refusal,
            close: REFUSED_CLOSE,
        }
    }

    /// The RDP client's bytes for the guest.
    pub fn send_rdp(&self, bytes: Vec<u8>) -> Result<Action> {
        self.expect(Phase::Connected, "sending RDP bytes")?;
        ensure!(
            bytes.len() <= MAX_SOCKET_MESSAGE_BYTES,
            MessageTooLargeSnafu {
                bytes: bytes.len(),
                limit: MAX_SOCKET_MESSAGE_BYTES,
            }
        );
        Ok(Action::Send(bytes))
    }

    /// The login, for the RDP client's CredSSP: lent only once the guest's certificate proved to
    /// be the pinned one.
    pub fn credentials(&self) -> Option<Credentials<'_>> {
        (self.phase == Phase::Connected).then(|| Credentials {
            username: &self.launch.username,
            password: self.launch.password.expose(),
        })
    }

    /// The socket closed with `code`, at `now`.
    pub fn socket_closed(&mut self, code: u16, now: i64) -> Event {
        let cause = GatewayClose::from_code(code).or(self.last_close);
        // A close without a gateway code (1006, the network) is a transport failure.
        let transport = cause.is_none_or(GatewayClose::reconnectable);
        let was_refused = self.last_close == Some(GatewayClose::Refused);
        self.phase = Phase::Closed;
        Event::Closed(Closure {
            code,
            cause,
            reconnectable: transport && !was_refused && !self.launch.expired_at(now),
        })
    }

    /// The user ends the session.
    pub fn disconnect(&mut self) -> Action {
        self.phase = Phase::Closed;
        self.last_close = Some(GatewayClose::GuestClosed);
        USER_CLOSE
    }

    /// Opens another socket to the retained session, while the ticket lasts.
    pub fn reconnect(&mut self, now: i64) -> Result<Action> {
        self.expect(Phase::Closed, "reconnecting")?;
        self.last_close = None;
        self.open(now)
    }

    fn open(&mut self, now: i64) -> Result<Action> {
        check_unexpired(&self.launch, now)?;
        self.phase = Phase::Opening;
        Ok(Action::OpenSocket {
            url: self.socket_url.clone(),
        })
    }

    fn expect(&self, phase: Phase, step: &'static str) -> Result<()> {
        ensure!(
            self.phase == phase,
            PhaseSnafu {
                step,
                phase: self.phase,
            }
        );
        Ok(())
    }
}

fn check_unexpired(launch: &BrowserDesktop, now: i64) -> Result<()> {
    ensure!(
        !launch.expired_at(now),
        ExpiredSnafu {
            expires_at: launch.ticket_expires_at,
            now,
        }
    );
    Ok(())
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
