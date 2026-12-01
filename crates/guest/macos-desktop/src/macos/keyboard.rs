//! The keyboard: each stroke's key down and key up, posted at the HID event tap from an event
//! source of the HID system's state. A stroke's flags are set on both events, so no modifier is
//! left held.

use agentrun_macos_sys::core_graphics::{
    CGEventCreateKeyboardEvent, CGEventFlags, CGEventKeyboardSetUnicodeString, CGEventPost,
    CGEventSetFlags, CGEventSourceCreate, CGPreflightPostEventAccess, UniCharCount,
    kCGEventFlagMaskAlternate, kCGEventFlagMaskCommand, kCGEventFlagMaskControl,
    kCGEventFlagMaskShift, kCGEventSourceStateHIDSystemState, kCGHIDEventTap,
};

use super::cf::CfObject;
use crate::error::{ElementSnafu, Error};
use crate::keys::{Modifiers, Stroke, StrokeKey};
use crate::serve::Keyboard;

/// The key code a Unicode key event carries: its string is what the application reads.
const UNICODE_KEY_CODE: u16 = 0;

/// The event flags of `modifiers`.
pub(crate) fn flags(modifiers: Modifiers) -> CGEventFlags {
    let mut flags = 0;
    for (held, mask) in [
        (modifiers.command, kCGEventFlagMaskCommand),
        (modifiers.shift, kCGEventFlagMaskShift),
        (modifiers.option, kCGEventFlagMaskAlternate),
        (modifiers.control, kCGEventFlagMaskControl),
    ] {
        if held {
            flags |= mask;
        }
    }
    flags
}

/// The HID event tap's keyboard.
#[derive(Debug)]
pub(crate) struct MacKeyboard {
    source: Option<CfObject>,
}

impl MacKeyboard {
    /// The keyboard, with an event source of the HID system's state where one can be made.
    pub(crate) fn new() -> MacKeyboard {
        // SAFETY: the source answered is null or owned under the Create rule.
        #[allow(unsafe_code)]
        let source = unsafe {
            CfObject::take(CGEventSourceCreate(kCGEventSourceStateHIDSystemState).cast())
        };
        MacKeyboard { source }
    }

    /// One event of `stroke`, its key down or up, made and not posted.
    #[allow(unsafe_code)]
    pub(crate) fn event(&self, stroke: &Stroke, down: bool) -> Result<CfObject, Error> {
        let code = match &stroke.key {
            StrokeKey::Code(code) => *code,
            StrokeKey::Text(_) => UNICODE_KEY_CODE,
        };
        let source = self
            .source
            .as_ref()
            .map_or(std::ptr::null(), |source| source.as_ptr().cast());
        // SAFETY: the source is null or live; the event answered is owned under the Create
        // rule.
        let event =
            unsafe { CfObject::take(CGEventCreateKeyboardEvent(source, code, down).cast()) }
                .ok_or_else(|| {
                    ElementSnafu {
                        reason: "cannot make a key event",
                    }
                    .build()
                })?;
        if let StrokeKey::Text(units) = &stroke.key {
            // SAFETY: the event is live and the units are readable for their stated count.
            unsafe {
                CGEventKeyboardSetUnicodeString(
                    event.as_ptr().cast(),
                    units.len() as UniCharCount,
                    units.as_ptr(),
                );
            }
        }
        // SAFETY: the event is live.
        unsafe { CGEventSetFlags(event.as_ptr().cast(), flags(stroke.modifiers)) };
        Ok(event)
    }
}

impl Keyboard for MacKeyboard {
    fn allowed(&self) -> bool {
        CGPreflightPostEventAccess()
    }

    #[allow(unsafe_code)]
    fn post(&self, stroke: &Stroke) -> Result<(), Error> {
        for down in [true, false] {
            let event = self.event(stroke, down)?;
            // SAFETY: the event is live for the call.
            unsafe { CGEventPost(kCGHIDEventTap, event.as_ptr().cast()) };
        }
        Ok(())
    }

    fn pause(&self, interval: std::time::Duration) {
        std::thread::sleep(interval);
    }
}

#[cfg(test)]
#[path = "keyboard.test.rs"]
mod tests;
