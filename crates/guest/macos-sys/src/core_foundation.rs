//! Core Foundation: the reference-counted types the Accessibility API and Core Graphics pass.

use core::ffi::c_void;

/// A Core Foundation boolean: 0 or 1.
pub type Boolean = u8;
/// A signed index or count.
pub type CFIndex = isize;
/// The type of an object, compared with a type's `…GetTypeID`.
pub type CFTypeID = usize;
/// A string's encoding.
pub type CFStringEncoding = u32;
/// The C type a number is read as.
pub type CFNumberType = CFIndex;

/// An opaque Core Foundation object.
#[repr(C)]
#[derive(Debug)]
pub struct __CFType {
    _private: [u8; 0],
}

/// Any Core Foundation object.
pub type CFTypeRef = *const c_void;
/// An allocator; null is the default allocator.
pub type CFAllocatorRef = *const __CFType;
/// An immutable string.
pub type CFStringRef = *const __CFType;
/// An immutable array.
pub type CFArrayRef = *const __CFType;
/// An immutable dictionary.
pub type CFDictionaryRef = *const __CFType;
/// `kCFBooleanTrue` or `kCFBooleanFalse`.
pub type CFBooleanRef = *const __CFType;
/// A number.
pub type CFNumberRef = *const __CFType;

/// A range of a string's UTF-16 units or an array's values.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CFRange {
    pub location: CFIndex,
    pub length: CFIndex,
}

/// Retains a value an array holds.
pub type CFArrayRetainCallBack =
    Option<unsafe extern "C" fn(allocator: CFAllocatorRef, value: *const c_void) -> *const c_void>;
/// Releases a value an array holds.
pub type CFArrayReleaseCallBack =
    Option<unsafe extern "C" fn(allocator: CFAllocatorRef, value: *const c_void)>;
/// Describes a value an array holds.
pub type CFArrayCopyDescriptionCallBack =
    Option<unsafe extern "C" fn(value: *const c_void) -> CFStringRef>;
/// Compares two values an array holds.
pub type CFArrayEqualCallBack =
    Option<unsafe extern "C" fn(value1: *const c_void, value2: *const c_void) -> Boolean>;

/// How an array holds its values; `kCFTypeArrayCallBacks` holds Core Foundation objects.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CFArrayCallBacks {
    pub version: CFIndex,
    pub retain: CFArrayRetainCallBack,
    pub release: CFArrayReleaseCallBack,
    pub copyDescription: CFArrayCopyDescriptionCallBack,
    pub equal: CFArrayEqualCallBack,
}

/// UTF-8.
pub const kCFStringEncodingUTF8: CFStringEncoding = 0x0800_0100;
/// A 64-bit signed integer.
pub const kCFNumberSInt64Type: CFNumberType = 4;
/// A 64-bit float.
pub const kCFNumberFloat64Type: CFNumberType = 6;

#[allow(unsafe_code)]
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    /// The array callbacks that retain and release Core Foundation objects.
    pub static kCFTypeArrayCallBacks: CFArrayCallBacks;
    /// The true boolean.
    pub static kCFBooleanTrue: CFBooleanRef;
    /// The false boolean.
    pub static kCFBooleanFalse: CFBooleanRef;

    pub fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    pub fn CFRelease(cf: CFTypeRef);
    pub fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    pub fn CFEqual(cf1: CFTypeRef, cf2: CFTypeRef) -> Boolean;

    pub safe fn CFStringGetTypeID() -> CFTypeID;
    pub fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        numBytes: CFIndex,
        encoding: CFStringEncoding,
        isExternalRepresentation: Boolean,
    ) -> CFStringRef;
    pub fn CFStringGetLength(theString: CFStringRef) -> CFIndex;
    pub fn CFStringGetBytes(
        theString: CFStringRef,
        range: CFRange,
        encoding: CFStringEncoding,
        lossByte: u8,
        isExternalRepresentation: Boolean,
        buffer: *mut u8,
        maxBufLen: CFIndex,
        usedBufLen: *mut CFIndex,
    ) -> CFIndex;

    pub safe fn CFArrayGetTypeID() -> CFTypeID;
    pub fn CFArrayCreate(
        allocator: CFAllocatorRef,
        values: *const *const c_void,
        numValues: CFIndex,
        callBacks: *const CFArrayCallBacks,
    ) -> CFArrayRef;
    pub fn CFArrayGetCount(theArray: CFArrayRef) -> CFIndex;
    pub fn CFArrayGetValueAtIndex(theArray: CFArrayRef, idx: CFIndex) -> *const c_void;

    pub safe fn CFDictionaryGetTypeID() -> CFTypeID;
    /// The value under `key` (Get rule); null where there is none.
    pub fn CFDictionaryGetValue(theDict: CFDictionaryRef, key: *const c_void) -> *const c_void;

    pub safe fn CFBooleanGetTypeID() -> CFTypeID;
    pub fn CFBooleanGetValue(boolean: CFBooleanRef) -> Boolean;

    pub safe fn CFNumberGetTypeID() -> CFTypeID;
    pub fn CFNumberIsFloatType(number: CFNumberRef) -> Boolean;
    pub fn CFNumberGetValue(
        number: CFNumberRef,
        theType: CFNumberType,
        valuePtr: *mut c_void,
    ) -> Boolean;
}
