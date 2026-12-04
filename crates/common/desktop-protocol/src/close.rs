//! How the gateway closes a browser's WebSocket once the relay runs: a fixed code and reason, and
//! no RDP byte after them.

/// Why the gateway closed a browser's WebSocket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GatewayClose {
    /// The guest ended the desktop's transport: a close, a logoff, or a fork's revocation.
    GuestClosed,
    /// The gateway is stopping; another replica serves a reconnect.
    GatewayStopping,
    /// The browser broke the WebSocket protocol.
    BrowserProtocol,
    /// The browser sent a text message; the relay carries binary messages only.
    UnsupportedMessage,
    /// The handshake was refused; the RDCleanPath error before this says why.
    Refused,
    /// A message was over the bound.
    MessageTooLarge,
    /// The guest's stream failed.
    GuestFailed,
    /// The browser answered no heartbeat.
    BrowserSilent,
    /// A write to the browser or the guest stalled past its deadline.
    WriteStalled,
}

impl GatewayClose {
    /// Every close.
    pub const ALL: [GatewayClose; 9] = [
        GatewayClose::GuestClosed,
        GatewayClose::GatewayStopping,
        GatewayClose::BrowserProtocol,
        GatewayClose::UnsupportedMessage,
        GatewayClose::Refused,
        GatewayClose::MessageTooLarge,
        GatewayClose::GuestFailed,
        GatewayClose::BrowserSilent,
        GatewayClose::WriteStalled,
    ];

    /// The WebSocket close code.
    pub const fn code(self) -> u16 {
        match self {
            GatewayClose::GuestClosed => 1000,
            GatewayClose::GatewayStopping => 1001,
            GatewayClose::BrowserProtocol => 1002,
            GatewayClose::UnsupportedMessage => 1003,
            GatewayClose::Refused => 1008,
            GatewayClose::MessageTooLarge => 1009,
            GatewayClose::GuestFailed => 1011,
            GatewayClose::BrowserSilent => 4000,
            GatewayClose::WriteStalled => 4001,
        }
    }

    /// The fixed reason the close frame carries.
    pub const fn reason(self) -> &'static str {
        match self {
            GatewayClose::GuestClosed => "guest closed",
            GatewayClose::GatewayStopping => "gateway stopping",
            GatewayClose::BrowserProtocol => "browser protocol error",
            GatewayClose::UnsupportedMessage => "binary messages only",
            GatewayClose::Refused => "refused",
            GatewayClose::MessageTooLarge => "message too large",
            GatewayClose::GuestFailed => "guest stream failed",
            GatewayClose::BrowserSilent => "browser silent",
            GatewayClose::WriteStalled => "write stalled",
        }
    }

    /// The close a code stands for.
    pub fn from_code(code: u16) -> Option<Self> {
        GatewayClose::ALL
            .into_iter()
            .find(|close| close.code() == code)
    }

    /// Whether a page may reconnect at once (with an unexpired ticket) and reach the retained
    /// session: the transport failed, not the desktop.
    pub const fn reconnectable(self) -> bool {
        matches!(
            self,
            GatewayClose::GatewayStopping
                | GatewayClose::GuestFailed
                | GatewayClose::BrowserSilent
                | GatewayClose::WriteStalled
        )
    }
}

#[cfg(test)]
#[path = "close.test.rs"]
mod tests;
