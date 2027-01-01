//! Raw macOS bindings of the desktop helper, hand-written and linked from the system's
//! frameworks. The crate is empty off macOS.
//!
//! - [`core_foundation`]: the reference-counted types every other call passes (`CFTypeRef`,
//!   strings, arrays, booleans, numbers), with the calls that make, read and release them.
//! - [`accessibility`]: the Accessibility API of `ApplicationServices` (HIServices): an
//!   application's or the system's `AXUIElement`, its attributes and actions, `AXValue`, and
//!   whether this process holds the Accessibility grant.
//! - [`core_graphics`]: keyboard events posted at the HID event tap, their flags, and whether
//!   this process holds the PostEvent grant.
//! - [`io_kit`]: a property of the I/O registry's root, which holds the login sessions.
//!
//! Every name keeps its C spelling. The crate states no ownership rule: a binding answers what
//! the framework answers, and the caller follows the framework's Create and Get rules.

#![deny(unsafe_code)]
#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]

#[cfg(target_os = "macos")]
pub mod accessibility;
#[cfg(target_os = "macos")]
pub mod core_foundation;
#[cfg(target_os = "macos")]
pub mod core_graphics;
#[cfg(target_os = "macos")]
pub mod io_kit;

#[cfg(all(test, target_os = "macos"))]
#[path = "lib.test.rs"]
mod tests;
