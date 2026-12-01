use std::cell::RefCell;

use agentrun_domain::MountAccess;
use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode};
use agentrun_vmm_ir::IoEngine;

use super::*;
use crate::declaration::{CachePreset, Dax, Declaration, DeviceProfile, HostDirectory, Source};
use crate::test_support::{fields, guest, host, host_directory, scratch, socket};

#[derive(Default)]
struct World {
    log: RefCell<Vec<String>>,
    busy: Option<&'static str>,
    detach_fails: Option<&'static str>,
    absent_fails: Option<&'static str>,
    attach_fails: bool,
    mount_fails: bool,
}

impl FsDevices for World {
    fn detach(&self, tag: &str) -> std::result::Result<(), DriverError> {
        if self.detach_fails == Some(tag) {
            return Err(DriverError::failed(
                "detach_fs",
                Disposition::NotApplied,
                "refused",
            ));
        }
        self.log.borrow_mut().push(format!("detach {tag}"));
        Ok(())
    }

    fn attach(&self, device: &FsAttachment) -> std::result::Result<(), DriverError> {
        if self.attach_fails {
            return Err(DriverError::failed(
                "attach_fs",
                Disposition::Indeterminate,
                "lost",
            ));
        }
        self.log.borrow_mut().push(format!("attach {}", device.tag));
        Ok(())
    }
}

impl GuestFilesystems for World {
    fn unmount(&self, tag: &str, _: &GuestPath) -> std::result::Result<(), GuestUnmount> {
        if self.busy == Some(tag) {
            return Err(GuestUnmount::Busy(vec!["pid 12 (python)".to_string()]));
        }
        self.log.borrow_mut().push(format!("unmount {tag}"));
        Ok(())
    }

    fn wait_absent(&self, tag: &str) -> std::result::Result<(), BoxError> {
        if self.absent_fails == Some(tag) {
            return Err(BoxError::new(DriverError::failed(
                "wait",
                Disposition::Indeterminate,
                "still there",
            )));
        }
        self.log.borrow_mut().push(format!("absent {tag}"));
        Ok(())
    }

    fn mount(&self, tag: &str, _: &GuestPath, _: bool) -> std::result::Result<(), BoxError> {
        if self.mount_fails {
            return Err(BoxError::new(DriverError::failed(
                "mount",
                Disposition::NotApplied,
                "no",
            )));
        }
        self.log.borrow_mut().push(format!("mount {tag}"));
        Ok(())
    }
}

fn filesystem(tag: &str) -> LiveFilesystem {
    LiveFilesystem {
        device: FsAttachment {
            tag: tag.to_string(),
            socket: host(&format!("/run/{tag}.sock")),
            num_queues: 1,
            queue_size: 1024,
        },
        guest_path: guest(&format!("/{tag}")),
        read_only: false,
    }
}

fn log(world: &World) -> Vec<String> {
    world.log.borrow().clone()
}

#[test]
fn a_checkpoint_detaches_each_filesystem_and_attaches_it_again() {
    let world = World::default();
    let filesystems = [filesystem("a"), filesystem("b")];
    detach_live_filesystems(&world, &world, &filesystems).unwrap();
    assert_eq!(
        log(&world),
        [
            "unmount a",
            "unmount b",
            "detach a",
            "absent a",
            "detach b",
            "absent b"
        ]
    );
    world.log.borrow_mut().clear();
    reattach_live_filesystems(&world, &world, &filesystems).unwrap();
    assert_eq!(log(&world), ["attach a", "attach b", "mount a", "mount b"]);
}

#[test]
fn a_busy_filesystem_fails_the_checkpoint_with_the_guest_running_on() {
    let world = World {
        busy: Some("b"),
        ..World::default()
    };
    let error =
        detach_live_filesystems(&world, &world, &[filesystem("a"), filesystem("b")]).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
    assert!(error.to_string().contains("pid 12 (python)"), "{error}");
    assert_eq!(
        log(&world),
        ["unmount a", "mount a"],
        "what was unmounted is mounted again"
    );
}

#[test]
fn a_failed_detach_rolls_back_what_it_detached() {
    let world = World {
        detach_fails: Some("b"),
        ..World::default()
    };
    let error =
        detach_live_filesystems(&world, &world, &[filesystem("a"), filesystem("b")]).unwrap_err();
    assert!(matches!(error, MountError::Driver { .. }), "{error:?}");
    assert_eq!(
        log(&world),
        [
            "unmount a",
            "unmount b",
            "detach a",
            "absent a",
            "attach a",
            "mount a",
            "mount b"
        ]
    );
}

#[test]
fn a_device_that_does_not_leave_is_attached_again_with_the_others() {
    let world = World {
        absent_fails: Some("a"),
        ..World::default()
    };
    let error = detach_live_filesystems(&world, &world, &[filesystem("a")]).unwrap_err();
    assert!(matches!(error, MountError::Guest { .. }), "{error:?}");
    assert_eq!(
        log(&world),
        ["unmount a", "detach a", "attach a", "mount a"]
    );
}

#[test]
fn a_failed_rollback_is_indeterminate() {
    let world = World {
        detach_fails: Some("b"),
        attach_fails: true,
        ..World::default()
    };
    let error =
        detach_live_filesystems(&world, &world, &[filesystem("a"), filesystem("b")]).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Ambiguous)
    );
    let world = World {
        mount_fails: true,
        ..World::default()
    };
    let error = reattach_live_filesystems(&world, &world, &[filesystem("a")]).unwrap_err();
    assert!(matches!(error, MountError::Indeterminate { .. }));
}

#[test]
fn a_checkpoint_refuses_a_dax_window_and_a_backend_without_hotplug() {
    let linux = GuestOs::Linux;
    let ch = CapabilityMatrix::cloud_hypervisor();
    let plain = MountSet::new(vec![
        host_directory("data", "/data", "/srv", MountAccess::ReadOnly),
        socket("ext", "/ext", "/run/ext.sock", MountAccess::Exclusive),
    ])
    .unwrap();
    assert!(check_live_fs_checkpoint(&plain, &ch, linux).is_ok());
    assert!(
        check_live_fs_checkpoint(
            &plain,
            &CapabilityMatrix::firecracker(IoEngine::Sync),
            linux
        )
        .is_err()
    );
    assert!(check_live_fs_checkpoint(&plain, &CapabilityMatrix::simulated(), linux).is_err());
    let no_filesystem = MountSet::new(vec![scratch("tmp", "/scratch", 1)]).unwrap();
    assert!(
        check_live_fs_checkpoint(&no_filesystem, &CapabilityMatrix::simulated(), linux).is_ok()
    );

    let mut windowed = fields(
        "dax",
        "/dax",
        Source::HostDirectory(HostDirectory {
            path: host("/srv/dax"),
            access: MountAccess::ReadOnly,
        }),
    );
    windowed.device_profile = Some(
        DeviceProfile::new(
            Dax::window(2, true).unwrap(),
            CachePreset::ImmutableLongTtl,
            1,
            1024,
        )
        .unwrap(),
    );
    let set = MountSet::new(vec![Declaration::new(windowed).unwrap()]).unwrap();
    let error = check_live_fs_checkpoint(&set, &ch, linux).unwrap_err();
    assert!(error.to_string().contains("DAX"), "{error}");
}

#[test]
fn an_armed_row_gives_its_live_filesystem() {
    let declaration = socket("ext", "/ext", "/run/ext.sock", MountAccess::ReadOnly);
    let mut row = crate::attachment::AttachmentRecord::prepared(
        crate::test_support::sandbox(),
        crate::domain::MountDomain::of_sandbox(&crate::test_support::sandbox()),
        declaration,
        agentrun_identity::MountSessionId::parse(&format!("sock-{}", "b".repeat(64))).unwrap(),
    );
    assert!(LiveFilesystem::of(&row).is_none(), "not acquired");
    row.binding = Some(Binding::Filesystem {
        tag: "ext".to_string(),
        socket: host("/run/ext.sock"),
    });
    let fs = LiveFilesystem::of(&row).unwrap();
    assert_eq!(fs.device.tag, "ext");
    assert_eq!(fs.device.queue_size, 1024);
    assert!(fs.read_only);
    assert_eq!(fs.guest_path, guest("/ext"));
}
