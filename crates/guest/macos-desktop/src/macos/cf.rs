//! Core Foundation objects the helper owns, and the values it reads out of them. An object is
//! held with one reference of its own: taken from a Create or Copy call, or retained from a Get
//! call; a clone retains, a drop releases.

use std::ffi::c_void;
use std::ptr::NonNull;

use agentrun_macos_sys::core_foundation::{
    CFArrayCreate, CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFBooleanGetTypeID,
    CFBooleanGetValue, CFDictionaryGetTypeID, CFDictionaryGetValue, CFEqual, CFGetTypeID, CFIndex,
    CFNumberGetTypeID, CFNumberGetValue, CFNumberIsFloatType, CFRange, CFRelease, CFRetain,
    CFStringCreateWithBytes, CFStringGetBytes, CFStringGetLength, CFStringGetTypeID, CFTypeID,
    CFTypeRef, kCFBooleanTrue, kCFNumberFloat64Type, kCFNumberSInt64Type, kCFStringEncodingUTF8,
    kCFTypeArrayCallBacks,
};

use crate::error::{ElementSnafu, Error};

/// A Core Foundation object holding one reference of its own.
#[derive(Debug)]
pub(crate) struct CfObject(NonNull<c_void>);

impl CfObject {
    /// Takes the reference a Create or Copy call answered; `None` for null.
    ///
    /// # Safety
    ///
    /// `object` is null or a live Core Foundation object whose reference the caller owns and
    /// gives up.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn take(object: CFTypeRef) -> Option<CfObject> {
        NonNull::new(object.cast_mut()).map(CfObject)
    }

    /// Retains an object a Get call answered; `None` for null.
    ///
    /// # Safety
    ///
    /// `object` is null or a live Core Foundation object.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn retain(object: CFTypeRef) -> Option<CfObject> {
        let object = NonNull::new(object.cast_mut())?;
        // SAFETY: the caller promises a live object; the reference taken here is this value's.
        unsafe { CFRetain(object.as_ptr()) };
        Some(CfObject(object))
    }

    /// The object, borrowed for a call.
    pub(crate) fn as_ptr(&self) -> CFTypeRef {
        self.0.as_ptr()
    }

    /// The object's type.
    #[allow(unsafe_code)]
    pub(crate) fn type_id(&self) -> CFTypeID {
        // SAFETY: the object is live while this value holds its reference.
        unsafe { CFGetTypeID(self.as_ptr()) }
    }

    /// Whether two objects are equal by Core Foundation's rule (two handles of one element).
    #[allow(unsafe_code)]
    pub(crate) fn equals(&self, other: &CfObject) -> bool {
        // SAFETY: both objects are live while their values hold their references.
        unsafe { CFEqual(self.as_ptr(), other.as_ptr()) != 0 }
    }
}

impl Clone for CfObject {
    #[allow(unsafe_code)]
    fn clone(&self) -> CfObject {
        // SAFETY: the object is live; the reference taken here is the clone's.
        unsafe { CFRetain(self.as_ptr()) };
        CfObject(self.0)
    }
}

impl Drop for CfObject {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: this value holds one reference of the live object and gives it up once.
        unsafe { CFRelease(self.as_ptr()) };
    }
}

/// A string of `text`.
#[allow(unsafe_code)]
pub(crate) fn string(text: &str) -> Result<CfObject, Error> {
    let length = CFIndex::try_from(text.len()).map_err(|_| too_long())?;
    // SAFETY: the bytes are valid UTF-8 of the stated length and outlive the call; the string
    // answered is owned under the Create rule.
    unsafe {
        let string = CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            length,
            kCFStringEncodingUTF8,
            0,
        );
        CfObject::take(string.cast()).ok_or_else(too_long)
    }
}

fn too_long() -> Error {
    ElementSnafu {
        reason: "a text cannot be made a string",
    }
    .build()
}

/// The text of a string, read no further than `max_chars` characters (twice as many UTF-16
/// units, so a long value is never copied whole); `None` for any other object.
#[allow(unsafe_code)]
pub(crate) fn text(object: &CfObject, max_chars: usize) -> Option<String> {
    if object.type_id() != CFStringGetTypeID() {
        return None;
    }
    let string = object.as_ptr().cast();
    // SAFETY: the object is a live string.
    let length = unsafe { CFStringGetLength(string) };
    let units = length.min(CFIndex::try_from(max_chars.saturating_mul(2)).unwrap_or(CFIndex::MAX));
    let capacity = usize::try_from(units).ok()?.saturating_mul(3);
    let mut buffer = vec![0u8; capacity];
    let mut used: CFIndex = 0;
    // SAFETY: the range lies within the string, the buffer is writable for its stated length,
    // and `used` is writable. A unit that cannot convert (half of a pair at the range's end)
    // ends the conversion before it.
    unsafe {
        CFStringGetBytes(
            string,
            CFRange {
                location: 0,
                length: units,
            },
            kCFStringEncodingUTF8,
            0,
            0,
            buffer.as_mut_ptr(),
            CFIndex::try_from(capacity).ok()?,
            &raw mut used,
        )
    };
    buffer.truncate(usize::try_from(used).ok()?);
    let text = String::from_utf8(buffer).ok()?;
    Some(match text.char_indices().nth(max_chars) {
        Some((end, _)) => text[..end].to_string(),
        None => text,
    })
}

/// The value of a boolean; `None` for any other object.
#[allow(unsafe_code)]
pub(crate) fn boolean(object: &CfObject) -> Option<bool> {
    if object.type_id() != CFBooleanGetTypeID() {
        return None;
    }
    // SAFETY: the object is a live boolean.
    Some(unsafe { CFBooleanGetValue(object.as_ptr().cast()) } != 0)
}

/// The text of a number: an integer, or a float as Rust writes it; `None` for any other object.
#[allow(unsafe_code)]
pub(crate) fn number_text(object: &CfObject) -> Option<String> {
    if object.type_id() != CFNumberGetTypeID() {
        return None;
    }
    let number = object.as_ptr().cast();
    // SAFETY: the object is a live number, and each value pointer is writable for its type.
    unsafe {
        if CFNumberIsFloatType(number) != 0 {
            let mut value = 0f64;
            (CFNumberGetValue(number, kCFNumberFloat64Type, (&raw mut value).cast()) != 0)
                .then(|| value.to_string())
        } else {
            let mut value = 0i64;
            CFNumberGetValue(number, kCFNumberSInt64Type, (&raw mut value).cast());
            Some(value.to_string())
        }
    }
}

/// The value of an integer number; `None` for any other object.
#[allow(unsafe_code)]
pub(crate) fn integer(object: &CfObject) -> Option<i64> {
    if object.type_id() != CFNumberGetTypeID() {
        return None;
    }
    let mut value = 0i64;
    // SAFETY: the object is a live number and `value` is writable for the type asked for.
    let is_exact = unsafe {
        CFNumberGetValue(
            object.as_ptr().cast(),
            kCFNumberSInt64Type,
            (&raw mut value).cast(),
        )
    };
    (is_exact != 0).then_some(value)
}

/// What a dictionary holds under `key`, retained; `None` where it holds nothing, and for any
/// other object. The dictionary's keys are Core Foundation objects.
#[allow(unsafe_code)]
pub(crate) fn entry(object: &CfObject, key: &CfObject) -> Option<CfObject> {
    if object.type_id() != CFDictionaryGetTypeID() {
        return None;
    }
    // SAFETY: the dictionary and the key are live, and the value, a Core Foundation object under
    // the Get rule, lives as long as the dictionary.
    unsafe { CfObject::retain(CFDictionaryGetValue(object.as_ptr().cast(), key.as_ptr())) }
}

/// The values of an array, each retained; `None` for any other object.
#[allow(unsafe_code)]
pub(crate) fn items(object: &CfObject) -> Option<Vec<CfObject>> {
    if object.type_id() != CFArrayGetTypeID() {
        return None;
    }
    let array = object.as_ptr().cast();
    // SAFETY: the object is a live array.
    let count = unsafe { CFArrayGetCount(array) };
    let mut values = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for index in 0..count {
        // SAFETY: the index lies within the array, whose values are Core Foundation objects
        // under the Get rule.
        if let Some(value) = unsafe { CfObject::retain(CFArrayGetValueAtIndex(array, index)) } {
            values.push(value);
        }
    }
    Some(values)
}

/// An array of `values`, which it retains.
#[allow(unsafe_code)]
pub(crate) fn array(values: &[CfObject]) -> Option<CfObject> {
    let pointers: Vec<*const c_void> = values.iter().map(CfObject::as_ptr).collect();
    let count = CFIndex::try_from(pointers.len()).ok()?;
    // SAFETY: the pointers are live objects for the call, the callbacks are the framework's
    // own for Core Foundation objects, and the array answered is owned under the Create rule.
    unsafe {
        let array = CFArrayCreate(
            std::ptr::null(),
            pointers.as_ptr(),
            count,
            &raw const kCFTypeArrayCallBacks,
        );
        CfObject::take(array.cast())
    }
}

/// The true boolean.
#[allow(unsafe_code)]
pub(crate) fn true_value() -> Option<CfObject> {
    // SAFETY: the framework's true boolean is a live object for the process's life.
    unsafe { CfObject::retain(kCFBooleanTrue.cast()) }
}

#[cfg(test)]
#[path = "cf.test.rs"]
mod tests;
