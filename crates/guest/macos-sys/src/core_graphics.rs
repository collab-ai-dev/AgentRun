//! Core Graphics: keyboard and wheel events posted at the HID event tap, the geometry an `AXValue` wraps,
//! the windows on the screen, and the process's PostEvent grant.

use core::ffi::c_ulong;

use crate::core_foundation::{__CFType, CFArrayRef};

/// A coordinate.
pub type CGFloat = f64;
/// A virtual key code.
pub type CGKeyCode = u16;
/// The modifier flags of an event.
pub type CGEventFlags = u64;
/// Where an event is posted.
pub type CGEventTapLocation = u32;
/// The state an event source keeps.
pub type CGEventSourceStateID = i32;
/// What a turn of the wheel is counted in.
pub type CGScrollEventUnit = u32;
/// A UTF-16 unit.
pub type UniChar = u16;
/// A count of UTF-16 units.
pub type UniCharCount = c_ulong;

/// A window's number.
pub type CGWindowID = u32;
/// Which windows a list holds.
pub type CGWindowListOption = u32;

/// An event.
pub type CGEventRef = *const __CFType;
/// An event source.
pub type CGEventSourceRef = *const __CFType;

/// A point, in screen points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGPoint {
    pub x: CGFloat,
    pub y: CGFloat,
}

/// A size, in screen points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CGSize {
    pub width: CGFloat,
    pub height: CGFloat,
}

/// Events enter where the HID system posts them.
pub const kCGHIDEventTap: CGEventTapLocation = 0;
/// A source whose state is the HID system's.
pub const kCGEventSourceStateHIDSystemState: CGEventSourceStateID = 1;

/// A turn of the wheel in pixels.
pub const kCGScrollEventUnitPixel: CGScrollEventUnit = 0;

/// No window: a list is relative to none.
pub const kCGNullWindowID: CGWindowID = 0;
/// The windows on the screen, front to back.
pub const kCGWindowListOptionOnScreenOnly: CGWindowListOption = 1 << 0;
/// Without the desktop's own windows.
pub const kCGWindowListExcludeDesktopElements: CGWindowListOption = 1 << 4;

pub const kCGEventFlagMaskShift: CGEventFlags = 0x0002_0000;
pub const kCGEventFlagMaskControl: CGEventFlags = 0x0004_0000;
pub const kCGEventFlagMaskAlternate: CGEventFlags = 0x0008_0000;
pub const kCGEventFlagMaskCommand: CGEventFlags = 0x0010_0000;
pub const kCGEventFlagMaskNumericPad: CGEventFlags = 0x0020_0000;
pub const kCGEventFlagMaskSecondaryFn: CGEventFlags = 0x0080_0000;

#[allow(unsafe_code)]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    /// Whether this process holds the PostEvent grant; asks no one.
    pub safe fn CGPreflightPostEventAccess() -> bool;

    /// An event source (Create rule); null where none can be made.
    pub safe fn CGEventSourceCreate(stateID: CGEventSourceStateID) -> CGEventSourceRef;
    /// A key event (Create rule); `source` may be null.
    pub fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtualKey: CGKeyCode,
        keyDown: bool,
    ) -> CGEventRef;
    pub fn CGEventKeyboardSetUnicodeString(
        event: CGEventRef,
        stringLength: UniCharCount,
        unicodeString: *const UniChar,
    );
    /// An event of `wheelCount` wheels where the pointer is (Create rule); `source` may be null.
    /// The first wheel's positive turn is towards the top, the second's towards the left.
    pub fn CGEventCreateScrollWheelEvent2(
        source: CGEventSourceRef,
        units: CGScrollEventUnit,
        wheelCount: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> CGEventRef;
    pub fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
    pub fn CGEventPost(tap: CGEventTapLocation, event: CGEventRef);

    /// A dictionary for each window of `option` (Copy rule); null without a window server.
    pub safe fn CGWindowListCopyWindowInfo(
        option: CGWindowListOption,
        relativeToWindow: CGWindowID,
    ) -> CFArrayRef;
}
