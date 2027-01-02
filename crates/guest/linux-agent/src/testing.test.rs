//! What the tests of several modules share.

/// Runs `test` on a thread in a mount namespace of its own, every mount private, so nothing it
/// mounts reaches the host's namespace; with no root it is skipped.
#[cfg(target_os = "linux")]
pub(crate) fn in_a_mount_namespace(test: impl FnOnce() + Send + 'static) {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: a mount namespace of its own needs root");
        return;
    }
    let joined = std::thread::spawn(move || {
        #[allow(unsafe_code)]
        // SAFETY: only the mount namespace is unshared, never the descriptor table, so no thread
        // observes descriptors of another table.
        unsafe { rustix::thread::unshare_unsafe(rustix::thread::UnshareFlags::NEWNS) }.unwrap();
        rustix::mount::mount_change(
            "/",
            rustix::mount::MountPropagationFlags::PRIVATE
                | rustix::mount::MountPropagationFlags::REC,
        )
        .unwrap();
        test();
    })
    .join();
    if let Err(panic) = joined {
        std::panic::resume_unwind(panic);
    }
}
