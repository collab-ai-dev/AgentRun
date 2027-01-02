//! Kill points: the boundaries of the remote process's work where a test stops the process.
//!
//! Each is one function of its own, marked `#[inline(never)]`, whose body keeps its argument
//! observable and does nothing else. A debugger stops a thread there by the function's symbol;
//! nothing is compiled into a release for it but the call.

/// Restore of remote memory or of a served disk: the device was started, and the record by which a
/// new process takes it back is not written.
#[inline(never)]
pub(crate) fn kp_rs3(device_id: u32) {
    std::hint::black_box(("RS3", device_id));
}
