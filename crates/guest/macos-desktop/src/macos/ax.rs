//! The system's Accessibility API. Every message to an application waits at most the messaging
//! timeout, set once on the system-wide element; an application that does not answer in time is
//! busy, and the helper exits with its retry status.

use std::time::{Duration, Instant};

use agentrun_desktop_protocol::Frame;
use agentrun_desktop_protocol::bounds::MAX_ELEMENT_TEXT_CHARS;
use agentrun_macos_sys::accessibility::{
    AXError, AXIsProcessTrusted, AXUIElementCopyActionNames, AXUIElementCopyAttributeValue,
    AXUIElementCopyElementAtPosition, AXUIElementCopyMultipleAttributeValues,
    AXUIElementCreateApplication, AXUIElementCreateSystemWide, AXUIElementGetPid,
    AXUIElementGetTypeID, AXUIElementPerformAction, AXUIElementSetAttributeValue,
    AXUIElementSetMessagingTimeout, AXValueGetType, AXValueGetTypeID, AXValueGetValue, AXValueType,
    kAXErrorAPIDisabled, kAXErrorActionUnsupported, kAXErrorAttributeUnsupported,
    kAXErrorCannotComplete, kAXErrorNoValue, kAXErrorSuccess, kAXValueTypeAXError,
    kAXValueTypeCGPoint, kAXValueTypeCGSize,
};
use agentrun_macos_sys::core_graphics::{
    CGPoint, CGSize, CGWindowListCopyWindowInfo, kCGNullWindowID,
    kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly,
};

use super::cf::{self, CfObject};
use super::session;
use crate::error::{AccessibilitySnafu, BusySnafu, ElementSnafu, Error, NoGrantSnafu};
use crate::serve::{Accessibility, Attributes, Window};

/// How long one accessibility message waits for its application.
const MESSAGING_TIMEOUT_SECONDS: f32 = 3.0;

/// The attributes of an element's batched read, in the order [`MacAccessibility::read`] takes
/// them.
const BATCH: [&str; 11] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXValue",
    "AXPosition",
    "AXSize",
    "AXEnabled",
    "AXFocused",
    "AXChildren",
    "AXIdentifier",
];

/// The names the helper passes, made once.
struct Names {
    batch: CfObject,
    role: CfObject,
    children: CfObject,
    parent: CfObject,
    value: CfObject,
    frontmost: CfObject,
    focused: CfObject,
    press: CfObject,
    // The keys of a window's description are strings whose text is their own name.
    window_owner: CfObject,
    window_owner_name: CfObject,
    window_layer: CfObject,
}

/// The system's Accessibility API.
pub(crate) struct MacAccessibility {
    system_wide: CfObject,
    names: Names,
    yes: CfObject,
    made: Instant,
}

impl std::fmt::Debug for MacAccessibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacAccessibility").finish_non_exhaustive()
    }
}

fn unmade(what: &str) -> Error {
    ElementSnafu {
        reason: format!("cannot make {what}"),
    }
    .build()
}

/// The refusal of a status other than success.
fn check(status: AXError, action: &str) -> Result<(), Error> {
    match status {
        kAXErrorSuccess => Ok(()),
        kAXErrorCannotComplete => BusySnafu { action }.fail(),
        kAXErrorAPIDisabled => NoGrantSnafu {
            grant: "Accessibility",
        }
        .fail(),
        code => AccessibilitySnafu { action, code }.fail(),
    }
}

impl MacAccessibility {
    /// The API, with the system-wide element's messaging timeout set. Making it asks for no
    /// grant.
    pub(crate) fn new() -> Result<MacAccessibility, Error> {
        // SAFETY: the element answered is owned under the Create rule.
        #[allow(unsafe_code)]
        let system_wide = unsafe { CfObject::take(AXUIElementCreateSystemWide().cast()) }
            .ok_or_else(|| unmade("the system-wide element"))?;
        let batch: Vec<CfObject> = BATCH
            .iter()
            .map(|name| cf::string(name))
            .collect::<Result<_, _>>()?;
        let names = Names {
            batch: cf::array(&batch).ok_or_else(|| unmade("the attribute list"))?,
            role: cf::string("AXRole")?,
            children: cf::string("AXChildren")?,
            parent: cf::string("AXParent")?,
            value: cf::string("AXValue")?,
            frontmost: cf::string("AXFrontmost")?,
            focused: cf::string("AXFocused")?,
            press: cf::string("AXPress")?,
            window_owner: cf::string("kCGWindowOwnerPID")?,
            window_owner_name: cf::string("kCGWindowOwnerName")?,
            window_layer: cf::string("kCGWindowLayer")?,
        };
        // SAFETY: the element is live. Set on the system-wide element, the timeout holds for
        // every element; a failure leaves the system's default.
        #[allow(unsafe_code)]
        let _ = unsafe {
            AXUIElementSetMessagingTimeout(system_wide.as_ptr().cast(), MESSAGING_TIMEOUT_SECONDS)
        };
        Ok(MacAccessibility {
            system_wide,
            names,
            yes: cf::true_value().ok_or_else(|| unmade("a boolean"))?,
            made: Instant::now(),
        })
    }

    /// One attribute of `element`; `None` where the element lacks it.
    #[allow(unsafe_code)]
    fn copy(&self, element: &CfObject, attribute: &CfObject) -> Result<Option<CfObject>, Error> {
        let mut value = std::ptr::null();
        // SAFETY: the element and the name are live; `value` is writable and the object
        // answered is owned under the Copy rule.
        let status = unsafe {
            AXUIElementCopyAttributeValue(
                element.as_ptr().cast(),
                attribute.as_ptr().cast(),
                &raw mut value,
            )
        };
        match status {
            kAXErrorNoValue | kAXErrorAttributeUnsupported => Ok(None),
            status => {
                check(status, "read an attribute")?;
                // SAFETY: on success `value` is null or an object this call owns.
                Ok(unsafe { CfObject::take(value) })
            }
        }
    }

    /// Sets one attribute of `element`.
    #[allow(unsafe_code)]
    fn set(
        &self,
        element: &CfObject,
        attribute: &CfObject,
        value: &CfObject,
        action: &str,
    ) -> Result<(), Error> {
        // SAFETY: the element, the name and the value are live for the call.
        let status = unsafe {
            AXUIElementSetAttributeValue(
                element.as_ptr().cast(),
                attribute.as_ptr().cast(),
                value.as_ptr(),
            )
        };
        check(status, action)
    }

    /// An element from an attribute's value; `None` for any other object.
    fn element(object: CfObject) -> Option<CfObject> {
        (object.type_id() == AXUIElementGetTypeID()).then_some(object)
    }

    /// The elements of an array value, each in its place.
    fn elements(object: Option<CfObject>) -> Vec<Option<CfObject>> {
        object
            .and_then(|object| cf::items(&object))
            .map(|items| items.into_iter().map(Self::element).collect())
            .unwrap_or_default()
    }

    /// A window from its description; `None` for one that names no owner.
    fn window(&self, description: &CfObject) -> Option<Window> {
        let entry = |key: &CfObject| cf::entry(description, key);
        Some(Window {
            pid: i32::try_from(cf::integer(&entry(&self.names.window_owner)?)?).ok()?,
            layer: cf::integer(&entry(&self.names.window_layer)?)?,
            owner: entry(&self.names.window_owner_name)
                .and_then(|name| cf::text(&name, MAX_ELEMENT_TEXT_CHARS)),
        })
    }
}

/// The C value an `AXValue` of type `kind` wraps.
#[allow(unsafe_code)]
fn wrapped<T: Default>(object: &CfObject, kind: AXValueType) -> Option<T> {
    if object.type_id() != AXValueGetTypeID() {
        return None;
    }
    let value = object.as_ptr().cast();
    // SAFETY: the object is a live AXValue.
    if unsafe { AXValueGetType(value) } != kind {
        return None;
    }
    let mut out = T::default();
    // SAFETY: the value wraps a `T` (its type was checked) and `out` is writable for one.
    (unsafe { AXValueGetValue(value, kind, (&raw mut out).cast()) } != 0).then_some(out)
}

/// The error an entry of a batched read stands for, where it could not be read.
fn entry_error(object: &CfObject) -> Option<AXError> {
    wrapped::<AXError>(object, kAXValueTypeAXError)
}

fn value_text(object: &CfObject) -> Option<String> {
    cf::text(object, MAX_ELEMENT_TEXT_CHARS)
        .or_else(|| cf::number_text(object))
        .or_else(|| cf::boolean(object).map(|value| value.to_string()))
}

impl Accessibility for MacAccessibility {
    type Node = CfObject;

    fn trusted(&self) -> bool {
        AXIsProcessTrusted() != 0
    }

    fn application(&self, pid: i32) -> Result<CfObject, Error> {
        // SAFETY: the element answered is owned under the Create rule.
        #[allow(unsafe_code)]
        let element = unsafe { CfObject::take(AXUIElementCreateApplication(pid).cast()) };
        element.ok_or_else(|| unmade("an application's element"))
    }

    /// Owners and layers need no grant; a window's title would need the one for recording the
    /// screen, and is not read.
    fn windows(&self) -> Result<Vec<Window>, Error> {
        // SAFETY: the array answered is null or owned under the Copy rule.
        #[allow(unsafe_code)]
        let list = unsafe {
            CfObject::take(
                CGWindowListCopyWindowInfo(
                    kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements,
                    kCGNullWindowID,
                )
                .cast(),
            )
        };
        let windows = list.and_then(|list| cf::items(&list)).ok_or_else(|| {
            ElementSnafu {
                reason: "the window server answers no list of windows",
            }
            .build()
        })?;
        Ok(windows
            .iter()
            .filter_map(|window| self.window(window))
            .collect())
    }

    fn locked(&self) -> bool {
        session::on_screen_is_locked()
    }

    fn elapsed(&self) -> Duration {
        self.made.elapsed()
    }

    #[allow(unsafe_code)]
    fn read(&self, node: &CfObject) -> Result<Attributes<CfObject>, Error> {
        let mut values = std::ptr::null();
        // SAFETY: the element and the attribute list are live; `values` is writable and the
        // array answered is owned under the Copy rule. Options 0: an attribute that cannot be
        // read answers its error in its place.
        let status = unsafe {
            AXUIElementCopyMultipleAttributeValues(
                node.as_ptr().cast(),
                self.names.batch.as_ptr().cast(),
                0,
                &raw mut values,
            )
        };
        check(status, "read an element")?;
        // SAFETY: on success `values` is null or an array this call owns.
        let values = unsafe { CfObject::take(values.cast()) }
            .and_then(|array| cf::items(&array))
            .unwrap_or_default();
        let mut entries: Vec<Option<CfObject>> = Vec::with_capacity(BATCH.len());
        for value in values {
            match entry_error(&value) {
                Some(kAXErrorCannotComplete) => {
                    return BusySnafu {
                        action: "read an element",
                    }
                    .fail();
                }
                Some(_) => entries.push(None),
                None => entries.push(Some(value)),
            }
        }
        entries.resize(BATCH.len(), None);
        let text = |index: usize| {
            entries[index]
                .as_ref()
                .and_then(|value| cf::text(value, MAX_ELEMENT_TEXT_CHARS))
        };
        let position = entries[5]
            .as_ref()
            .and_then(|value| wrapped::<CGPoint>(value, kAXValueTypeCGPoint));
        let size = entries[6]
            .as_ref()
            .and_then(|value| wrapped::<CGSize>(value, kAXValueTypeCGSize));
        Ok(Attributes {
            role: text(0),
            identifier: text(10),
            subrole: text(1),
            title: text(2),
            description: text(3),
            value: entries[4].as_ref().and_then(value_text),
            frame: position.zip(size).map(|(position, size)| Frame {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            }),
            enabled: entries[7].as_ref().and_then(cf::boolean),
            focused: entries[8].as_ref().and_then(cf::boolean),
            children: Self::elements(entries[9].take()),
        })
    }

    #[allow(unsafe_code)]
    fn actions(&self, node: &CfObject) -> Result<Vec<String>, Error> {
        let mut names = std::ptr::null();
        // SAFETY: the element is live; `names` is writable and the array answered is owned
        // under the Copy rule.
        let status = unsafe { AXUIElementCopyActionNames(node.as_ptr().cast(), &raw mut names) };
        match status {
            kAXErrorNoValue | kAXErrorActionUnsupported | kAXErrorAttributeUnsupported => {
                Ok(Vec::new())
            }
            status => {
                check(status, "read an element's actions")?;
                // SAFETY: on success `names` is null or an array this call owns.
                let names = unsafe { CfObject::take(names.cast()) };
                Ok(names
                    .and_then(|array| cf::items(&array))
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|name| cf::text(name, MAX_ELEMENT_TEXT_CHARS))
                    .collect())
            }
        }
    }

    fn children(&self, node: &CfObject) -> Result<Vec<Option<CfObject>>, Error> {
        Ok(Self::elements(self.copy(node, &self.names.children)?))
    }

    fn role(&self, node: &CfObject) -> Result<Option<String>, Error> {
        Ok(self
            .copy(node, &self.names.role)?
            .and_then(|role| cf::text(&role, MAX_ELEMENT_TEXT_CHARS)))
    }

    fn parent(&self, node: &CfObject) -> Result<Option<CfObject>, Error> {
        Ok(self.copy(node, &self.names.parent)?.and_then(Self::element))
    }

    #[allow(unsafe_code)]
    fn pid(&self, node: &CfObject) -> Result<i32, Error> {
        let mut pid = 0;
        // SAFETY: the element is live and `pid` is writable.
        let status = unsafe { AXUIElementGetPid(node.as_ptr().cast(), &raw mut pid) };
        check(status, "read an element's process")?;
        Ok(pid)
    }

    fn same(&self, a: &CfObject, b: &CfObject) -> bool {
        a.equals(b)
    }

    #[allow(unsafe_code)]
    fn element_at(&self, x: f64, y: f64) -> Result<CfObject, Error> {
        let mut element = std::ptr::null();
        // SAFETY: the system-wide element is live; `element` is writable and the element
        // answered is owned under the Copy rule.
        let status = unsafe {
            AXUIElementCopyElementAtPosition(
                self.system_wide.as_ptr().cast(),
                x as f32,
                y as f32,
                &raw mut element,
            )
        };
        if status == kAXErrorNoValue {
            return ElementSnafu {
                reason: format!("no element is at ({x}, {y})"),
            }
            .fail();
        }
        check(status, "find the element at a point")?;
        // SAFETY: on success `element` is null or an element this call owns.
        unsafe { CfObject::take(element.cast()) }.ok_or_else(|| {
            ElementSnafu {
                reason: format!("no element is at ({x}, {y})"),
            }
            .build()
        })
    }

    #[allow(unsafe_code)]
    fn press(&self, node: &CfObject) -> Result<(), Error> {
        // SAFETY: the element and the action's name are live for the call.
        let status = unsafe {
            AXUIElementPerformAction(node.as_ptr().cast(), self.names.press.as_ptr().cast())
        };
        check(status, "press the element")
    }

    fn set_value(&self, node: &CfObject, value: &str) -> Result<(), Error> {
        let value = cf::string(value)?;
        self.set(node, &self.names.value, &value, "set the element's value")
    }

    fn set_frontmost(&self, application: &CfObject) -> Result<(), Error> {
        self.set(
            application,
            &self.names.frontmost,
            &self.yes,
            "make the application frontmost",
        )
    }

    fn set_focused(&self, node: &CfObject) -> Result<(), Error> {
        self.set(node, &self.names.focused, &self.yes, "focus the element")
    }
}

#[cfg(test)]
#[path = "ax.test.rs"]
mod tests;
