//! The Accessibility API (HIServices, part of `ApplicationServices`): elements, their attributes
//! and actions, `AXValue`, and the process's Accessibility grant.

use core::ffi::c_void;

use crate::core_foundation::{__CFType, Boolean, CFArrayRef, CFStringRef, CFTypeID, CFTypeRef};

/// An accessibility element: an application, a window, a control, or the system-wide element.
pub type AXUIElementRef = *const __CFType;
/// A wrapped C value an attribute answers (a point, a size, a range, an error).
pub type AXValueRef = *const __CFType;
/// An Accessibility API status.
pub type AXError = i32;
/// The C type an `AXValue` wraps.
pub type AXValueType = u32;
/// Options of a batched attribute read.
pub type AXCopyMultipleAttributeOptions = u32;
/// A process ID.
pub type pid_t = i32;

pub const kAXErrorSuccess: AXError = 0;
pub const kAXErrorFailure: AXError = -25200;
pub const kAXErrorIllegalArgument: AXError = -25201;
pub const kAXErrorInvalidUIElement: AXError = -25202;
pub const kAXErrorInvalidUIElementObserver: AXError = -25203;
/// The application did not answer its accessibility message in time.
pub const kAXErrorCannotComplete: AXError = -25204;
pub const kAXErrorAttributeUnsupported: AXError = -25205;
pub const kAXErrorActionUnsupported: AXError = -25206;
pub const kAXErrorNotificationUnsupported: AXError = -25207;
pub const kAXErrorNotImplemented: AXError = -25208;
pub const kAXErrorNotificationAlreadyRegistered: AXError = -25209;
pub const kAXErrorNotificationNotRegistered: AXError = -25210;
/// This process holds no Accessibility grant.
pub const kAXErrorAPIDisabled: AXError = -25211;
pub const kAXErrorNoValue: AXError = -25212;
pub const kAXErrorParameterizedAttributeUnsupported: AXError = -25213;
pub const kAXErrorNotEnoughPrecision: AXError = -25214;

pub const kAXValueTypeIllegal: AXValueType = 0;
/// A `CGPoint`.
pub const kAXValueTypeCGPoint: AXValueType = 1;
/// A `CGSize`.
pub const kAXValueTypeCGSize: AXValueType = 2;
/// A `CGRect`.
pub const kAXValueTypeCGRect: AXValueType = 3;
/// A `CFRange`.
pub const kAXValueTypeCFRange: AXValueType = 4;
/// An `AXError`: what a batched read answers for an attribute it could not read.
pub const kAXValueTypeAXError: AXValueType = 5;

/// A batched read stops at the first attribute it cannot read.
pub const kAXCopyMultipleAttributeOptionStopOnError: AXCopyMultipleAttributeOptions = 0x1;

#[allow(unsafe_code)]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Whether this process holds the Accessibility grant; asks no one.
    pub safe fn AXIsProcessTrusted() -> Boolean;

    pub safe fn AXUIElementGetTypeID() -> CFTypeID;
    /// The application element of process `pid` (Create rule).
    pub safe fn AXUIElementCreateApplication(pid: pid_t) -> AXUIElementRef;
    /// The system-wide element (Create rule).
    pub safe fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    pub fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
    pub fn AXUIElementCopyMultipleAttributeValues(
        element: AXUIElementRef,
        attributes: CFArrayRef,
        options: AXCopyMultipleAttributeOptions,
        values: *mut CFArrayRef,
    ) -> AXError;
    pub fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> AXError;
    pub fn AXUIElementCopyActionNames(element: AXUIElementRef, names: *mut CFArrayRef) -> AXError;
    pub fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> AXError;
    pub fn AXUIElementCopyElementAtPosition(
        application: AXUIElementRef,
        x: f32,
        y: f32,
        element: *mut AXUIElementRef,
    ) -> AXError;
    pub fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut pid_t) -> AXError;
    pub fn AXUIElementSetMessagingTimeout(
        element: AXUIElementRef,
        timeoutInSeconds: f32,
    ) -> AXError;

    pub safe fn AXValueGetTypeID() -> CFTypeID;
    pub fn AXValueGetType(value: AXValueRef) -> AXValueType;
    pub fn AXValueGetValue(
        value: AXValueRef,
        theType: AXValueType,
        valuePtr: *mut c_void,
    ) -> Boolean;
}
