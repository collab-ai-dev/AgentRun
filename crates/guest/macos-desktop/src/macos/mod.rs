//! The macOS implementations: the system's Accessibility API over its elements, and the HID
//! event tap's keyboard.

// The framework's constants keep their C spelling, also where a match names them.
#[allow(non_upper_case_globals)]
mod ax;
mod cf;
mod keyboard;

pub(crate) use ax::MacAccessibility;
pub(crate) use keyboard::MacKeyboard;
