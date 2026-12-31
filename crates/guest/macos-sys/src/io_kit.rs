//! The I/O registry, which any process reads: also one outside a user's session.

use crate::core_foundation::{CFAllocatorRef, CFStringRef, CFTypeRef};

/// A Mach port name.
pub type mach_port_t = u32;
/// An entry of the registry.
pub type io_registry_entry_t = mach_port_t;
pub type IOOptionBits = u32;
pub type kern_return_t = i32;

/// The port of the kernel's own registry.
pub const kIOMainPortDefault: mach_port_t = 0;
/// No entry.
pub const IO_OBJECT_NULL: io_registry_entry_t = 0;

#[allow(unsafe_code)]
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    /// The registry's root, which the caller releases; [`IO_OBJECT_NULL`] where there is none.
    pub safe fn IORegistryGetRootEntry(mainPort: mach_port_t) -> io_registry_entry_t;
    /// A property of an entry (Create rule); null where the entry has none of the name.
    pub fn IORegistryEntryCreateCFProperty(
        entry: io_registry_entry_t,
        key: CFStringRef,
        allocator: CFAllocatorRef,
        options: IOOptionBits,
    ) -> CFTypeRef;
    pub safe fn IOObjectRelease(object: io_registry_entry_t) -> kern_return_t;
}
