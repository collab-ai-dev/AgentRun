//! The keyboard: each stroke's key down and key up, posted at the HID event tap from an event
//! source of the HID system's state. The flags are set on every event, none included: one that
//! says nothing begins with those of the last event that any program posted. The wheel is posted
//! the same way.

use agentrun_macos_sys::core_graphics::{
    CGEventCreateKeyboardEvent, CGEventCreateScrollWheelEvent2, CGEventFlags,
    CGEventKeyboardSetUnicodeString, CGEventPost, CGEventSetFlags, CGEventSourceCreate,
    CGEventSourceRef, CGPreflightPostEventAccess, UniCharCount, kCGEventFlagMaskAlternate,
    kCGEventFlagMaskCommand, kCGEventFlagMaskControl, kCGEventFlagMaskNumericPad,
    kCGEventFlagMaskSecondaryFn, kCGEventFlagMaskShift, kCGEventSourceStateHIDSystemState,
    kCGHIDEventTap, kCGScrollEventUnitPixel,
};

use super::cf::CfObject;
use crate::error::{ElementSnafu, Error};
use crate::keys::{Marks, Modifiers, Stroke, StrokeKey};
use crate::serve::Keyboard;

/// The event flags of `modifiers` and a key's own `marks`.
pub(crate) fn flags((modifiers, marks): (Modifiers, Marks)) -> CGEventFlags {
    let mut flags = 0;
    for (held, mask) in [
        (modifiers.command, kCGEventFlagMaskCommand),
        (modifiers.shift, kCGEventFlagMaskShift),
        (modifiers.option, kCGEventFlagMaskAlternate),
        (modifiers.control, kCGEventFlagMaskControl),
        (marks.keypad, kCGEventFlagMaskNumericPad),
        (marks.function, kCGEventFlagMaskSecondaryFn),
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
            StrokeKey::Code(code) | StrokeKey::Text { code, .. } => *code,
        };
        // SAFETY: the source is null or live; the event answered is owned under the Create
        // rule.
        let event =
            unsafe { CfObject::take(CGEventCreateKeyboardEvent(self.source(), code, down).cast()) }
                .ok_or_else(|| unmade("a key event"))?;
        if let StrokeKey::Text { units, .. } = &stroke.key {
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
        unsafe { CGEventSetFlags(event.as_ptr().cast(), flags(stroke.flags(down))) };
        Ok(event)
    }

    /// The event source, or null.
    fn source(&self) -> CGEventSourceRef {
        self.source
            .as_ref()
            .map_or(std::ptr::null(), |source| source.as_ptr().cast())
    }

    /// The event of a turn of the wheel where the pointer is, made and not posted.
    #[allow(unsafe_code)]
    pub(crate) fn turn(&self, up: i32, right: i32) -> Result<CfObject, Error> {
        // The second wheel's positive turn is towards the left.
        // SAFETY: the source is null or live, and two wheels take two values; the event answered
        // is owned under the Create rule.
        let event = unsafe {
            let unit = kCGScrollEventUnitPixel;
            CfObject::take(
                CGEventCreateScrollWheelEvent2(self.source(), unit, 2, up, -right, 0).cast(),
            )
        }
        .ok_or_else(|| unmade("a turn of the wheel"))?;
        // SAFETY: the event is live.
        unsafe { CGEventSetFlags(event.as_ptr().cast(), 0) };
        Ok(event)
    }
}

fn unmade(what: &str) -> Error {
    ElementSnafu {
        reason: format!("cannot make {what}"),
    }
    .build()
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

    #[allow(unsafe_code)]
    fn scroll(&self, up: i32, right: i32) -> Result<(), Error> {
        let event = self.turn(up, right)?;
        // SAFETY: the event is live for the call.
        unsafe { CGEventPost(kCGHIDEventTap, event.as_ptr().cast()) };
        Ok(())
    }

    fn pause(&self, interval: std::time::Duration) {
        std::thread::sleep(interval);
    }
}

#[cfg(test)]
#[path = "keyboard.test.rs"]
mod tests;
