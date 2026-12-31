//! The bounds of the desktop protocol. Both ends check them: a sender before it writes a frame, a
//! receiver when it decodes one.

use std::ops::RangeInclusive;
use std::time::Duration;

/// The RDP port a desktop guest listens on.
pub const RDP_PORT: u16 = 3389;

/// The one destination a browser's first frame may name.
pub const RDP_DESTINATION: &str = "agentrun-desktop:3389";

/// The path of the gateway's WebSocket, on the page's own origin.
pub const SOCKET_PATH: &str = "/connect";

/// The largest first frame a browser sends the gateway: one RDCleanPath request.
pub const MAX_FIRST_FRAME_BYTES: usize = 16 << 10;

/// The sizes an X.224 connection request in a first frame may have.
pub const X224_REQUEST_BYTES: RangeInclusive<usize> = 11..=4_096;

/// The largest WebSocket message, and frame, either end of the gateway's socket sends.
pub const MAX_SOCKET_MESSAGE_BYTES: usize = 1 << 20;

/// The largest launch fragment a page accepts.
pub const MAX_LAUNCH_FRAGMENT_BYTES: usize = 16 << 10;

/// The largest request a helper reads from standard input.
pub const MAX_HELPER_REQUEST_BYTES: usize = 8_192;

/// The largest answer a helper writes.
pub const MAX_HELPER_ANSWER_BYTES: usize = 8 << 20;

/// The deepest tree read.
pub const MAX_TREE_DEPTH: u8 = 64;

/// The most elements a tree read answers; it asks for one at least.
pub const MAX_TREE_ELEMENTS: u16 = 4_096;

/// The characters a text an element reports is cut to.
pub const MAX_ELEMENT_TEXT_CHARS: usize = 512;

/// The most characters a `keys` request types.
pub const MAX_TYPED_CHARS: usize = 1_024;

/// The most chords a `keys` request presses.
pub const MAX_CHORDS: usize = 64;

/// The pause after each key a macOS helper posts.
pub const KEY_INTERVAL: Duration = Duration::from_millis(30);

/// How many actions one pointer request carries.
pub const POINTER_ACTIONS: RangeInclusive<usize> = 1..=32;

/// The most notches one wheel action turns, either way.
pub const MAX_WHEEL_NOTCHES: i8 = 20;

/// The display of a desktop guest, in pixels (one pixel a point).
pub const DISPLAY_WIDTH: u16 = 1_920;

/// The display of a desktop guest, in pixels (one pixel a point).
pub const DISPLAY_HEIGHT: u16 = 1_080;

/// The revoked grants a Windows desktop remembers; past them it takes no new grant.
pub const MAX_REVOKED_GRANTS: usize = 64;

/// The sections of the Windows diagnostics, in their order; from the sixth on, each is the event
/// channel of its name.
pub const WINDOWS_DIAGNOSTIC_SECTIONS: [&str; 12] = [
    "os",
    "services",
    "sessions",
    "network",
    "devices",
    "System",
    "Application",
    "Microsoft-Windows-Winlogon/Operational",
    "Microsoft-Windows-User Profile Service/Operational",
    "Microsoft-Windows-TerminalServices-LocalSessionManager/Operational",
    "Microsoft-Windows-TerminalServices-RemoteConnectionManager/Operational",
    "Microsoft-Windows-RemoteDesktopServices-RdpCoreTS/Operational",
];

/// The characters a section's output is cut to.
pub const MAX_SECTION_OUTPUT_CHARS: usize = 32_768;

/// The characters a section's error is cut to.
pub const MAX_SECTION_ERROR_CHARS: usize = 2_048;

/// The macOS accessibility helper.
pub const MACOS_HELPER_PATH: &str = "/usr/local/libexec/agentrun/agentrun-desktop-macos";

/// The Windows desktop helper.
pub const WINDOWS_HELPER_PATH: &str =
    r"C:\Program Files\AgentRun\agent\agentrun-desktop-windows.exe";
