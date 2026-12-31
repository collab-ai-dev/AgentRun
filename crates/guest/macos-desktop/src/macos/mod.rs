//! The macOS implementations: the system's Accessibility API over its elements, the HID event
//! tap's keyboard, and the login sessions.

// The framework's constants keep their C spelling, also where a match names them.
#[allow(non_upper_case_globals)]
mod ax;
mod cf;
mod keyboard;
mod session;

pub(crate) use ax::MacAccessibility;
pub(crate) use keyboard::MacKeyboard;
