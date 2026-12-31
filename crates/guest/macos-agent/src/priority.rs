//! The scheduling class of the agent's threads.
//!
//! - The agent answers while the guest's programs hold every processor: a startup checkpoint is
//!   taken while macOS logs its user in, so each sandbox from it starts in that crowd, and a
//!   build may hold the processors later. The agent's threads ask for the class of what a person
//!   waits for.
//! - The class is the thread's alone. A thread that it creates and a program that it starts have
//!   one of their own, so no program of the guest gains by it. A nice value would be the whole
//!   process's, and each program would begin with it.

/// `QOS_CLASS_USER_INTERACTIVE`.
#[cfg(target_os = "macos")]
const USER_INTERACTIVE: libc::c_uint = 0x21;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod system {
    // SAFETY: libSystem declares both so in `pthread/qos.h` and `sys/qos.h`. Each takes and
    // answers numbers alone and acts on the calling thread; a class that does not exist is an
    // error.
    unsafe extern "C" {
        pub(super) safe fn pthread_set_qos_class_self_np(
            class: libc::c_uint,
            relative: libc::c_int,
        ) -> libc::c_int;
        #[cfg(test)]
        pub(super) safe fn qos_class_self() -> libc::c_uint;
    }
}

/// Raises the calling thread. One that the system does not raise serves as it is.
#[cfg(target_os = "macos")]
pub fn raise() {
    let _ = system::pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
}

#[cfg(all(test, target_os = "macos"))]
#[path = "priority.test.rs"]
mod tests;
