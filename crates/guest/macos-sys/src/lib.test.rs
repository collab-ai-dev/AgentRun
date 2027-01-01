use std::mem::{align_of, offset_of, size_of};

use super::accessibility::*;
use super::core_foundation::*;
use super::core_graphics::*;

#[test]
fn the_structures_have_the_layout_of_their_c_declarations() {
    assert_eq!((size_of::<CFRange>(), align_of::<CFRange>()), (16, 8));
    assert_eq!(offset_of!(CFRange, length), 8);
    assert_eq!((size_of::<CGPoint>(), align_of::<CGPoint>()), (16, 8));
    assert_eq!(offset_of!(CGPoint, y), 8);
    assert_eq!((size_of::<CGSize>(), align_of::<CGSize>()), (16, 8));
    assert_eq!(offset_of!(CGSize, height), 8);
    assert_eq!(
        (
            size_of::<CFArrayCallBacks>(),
            align_of::<CFArrayCallBacks>()
        ),
        (40, 8)
    );
    assert_eq!(offset_of!(CFArrayCallBacks, retain), 8);
    assert_eq!(offset_of!(CFArrayCallBacks, release), 16);
    assert_eq!(offset_of!(CFArrayCallBacks, copyDescription), 24);
    assert_eq!(offset_of!(CFArrayCallBacks, equal), 32);
}

#[test]
fn the_frameworks_link_and_name_distinct_types() {
    let ids = [
        CFStringGetTypeID(),
        CFArrayGetTypeID(),
        CFDictionaryGetTypeID(),
        CFBooleanGetTypeID(),
        CFNumberGetTypeID(),
        AXUIElementGetTypeID(),
        AXValueGetTypeID(),
    ];
    for (index, id) in ids.iter().enumerate() {
        assert_ne!(*id, 0);
        assert!(!ids[index + 1..].contains(id), "a type ID repeats");
    }
}

#[test]
fn the_grant_checks_answer_without_asking() {
    // Neither call prompts; the answer depends on this machine's privacy settings.
    let _ = AXIsProcessTrusted();
    let _ = CGPreflightPostEventAccess();
}

#[test]
#[allow(unsafe_code)]
fn a_string_round_trips_through_core_foundation() {
    let text = "héllo";
    // SAFETY: the bytes are valid UTF-8 of the stated length and outlive the call.
    let string = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len() as CFIndex,
            kCFStringEncodingUTF8,
            0,
        )
    };
    assert!(!string.is_null());
    // SAFETY: `string` is a live string this test owns.
    let length = unsafe { CFStringGetLength(string) };
    assert_eq!(length, 5);
    let mut buffer = [0u8; 16];
    let mut used: CFIndex = 0;
    // SAFETY: the buffer is writable for its stated length; `used` is writable.
    let converted = unsafe {
        CFStringGetBytes(
            string,
            CFRange {
                location: 0,
                length,
            },
            kCFStringEncodingUTF8,
            0,
            0,
            buffer.as_mut_ptr(),
            buffer.len() as CFIndex,
            &raw mut used,
        )
    };
    assert_eq!(converted, 5);
    assert_eq!(&buffer[..used as usize], text.as_bytes());
    // SAFETY: `string` is a live object of string type.
    let id = unsafe { CFGetTypeID(string.cast()) };
    assert_eq!(id, CFStringGetTypeID());
    // SAFETY: the test owns `string` under the Create rule and releases it once.
    unsafe { CFRelease(string.cast()) };
}

#[test]
#[allow(unsafe_code)]
fn the_system_wide_element_is_an_element() {
    // Making the element needs no grant; reading it would.
    let element = AXUIElementCreateSystemWide();
    assert!(!element.is_null());
    // SAFETY: `element` is a live object.
    let id = unsafe { CFGetTypeID(element.cast()) };
    assert_eq!(id, AXUIElementGetTypeID());
    // SAFETY: the test owns `element` under the Create rule and releases it once.
    unsafe { CFRelease(element.cast()) };
}
