#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The descriptors of guests that an earlier process paged, taken from a child that holds one: the
//! child stands for the VMM.
//!
//! Needs Linux (`userfaultfd`); it runs unprivileged and is skipped, saying why, where the kernel
//! refuses a descriptor.

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::AsFd as _;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    use agentrun_pager::{LeftGuests, PeerIdentity, Records, Regions, VmRecord, read_start_time};
    use agentrun_uffd_sys::{UFFD_USER_MODE_ONLY, Userfaultfd};

    struct Vmm(Child);

    impl Vmm {
        fn start() -> Option<Vmm> {
            let uffd = match Userfaultfd::open(UFFD_USER_MODE_ONLY) {
                Ok(uffd) => uffd,
                Err(error) => {
                    eprintln!("skipped: the kernel gives this process no userfaultfd: {error}");
                    return None;
                }
            };
            let held = uffd.as_fd().try_clone_to_owned().unwrap();
            let mut command = Command::new("sleep");
            let child = command.arg("60").stdin(Stdio::from(held)).spawn();
            Some(Vmm(child.unwrap()))
        }

        fn identity(&self) -> PeerIdentity {
            let pid = self.0.id() as i32;
            PeerIdentity {
                pid,
                start_time: read_start_time(pid).unwrap(),
                uid: rustix::process::getuid().as_raw(),
            }
        }

        /// Its pager's records in `dir`.
        fn paged_in(&self, dir: &Path) {
            std::fs::create_dir_all(dir).unwrap();
            let body = br#"[{"base_host_virt_addr":4096,"size":4096,"offset":0}]"#;
            let regions = Regions::parse(body, 4096).unwrap();
            let record = VmRecord::new(self.identity(), &regions);
            Records::in_dir(dir).begin(&record).unwrap();
        }

        fn end(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl Drop for Vmm {
        fn drop(&mut self) {
            self.end();
        }
    }

    #[test]
    fn a_guest_goes_on_by_the_descriptor_that_was_taken_at_the_start() {
        let Some(mut vmm) = Vmm::start() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let (paged, other) = (dir.path().join("paged"), dir.path().join("other"));
        vmm.paged_in(&paged);
        std::fs::create_dir(&other).unwrap();
        let identity = vmm.identity();
        let left = LeftGuests::of([other, paged]);
        // The VMM is not looked at again: a process held to a ruleset may not.
        vmm.end();
        left.take(&identity).unwrap();
        // Each goes to one pager.
        left.take(&identity).unwrap_err();
    }

    #[test]
    fn what_no_pager_asks_for_is_let_go() {
        let Some(mut vmm) = Vmm::start() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        vmm.paged_in(dir.path());
        let identity = vmm.identity();
        let left = LeftGuests::of([dir.path().to_path_buf()]);
        left.clear();
        // A process that may still reach into the VMM takes it then.
        left.take(&identity).unwrap();
        vmm.end();
        left.take(&identity).unwrap_err();
    }
}
