use std::fs::File;

use agentrun_vmm_ir::VmDescription;
use agentrun_vmm_ir::test_support::{linux_spec, networked_spec};

use super::*;

fn epoch() -> ProcessEpoch {
    ProcessEpoch::new_v7()
}

#[test]
fn an_unchanged_endpoint_lends_with_its_identity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image");
    std::fs::write(&path, b"x").unwrap();
    let owner = EndpointOwner::from_path("root base", EndpointKind::File, &path).unwrap();
    let lent = owner.lend(epoch()).unwrap();
    assert_eq!(lent.label(), "root base");
    assert_eq!(lent.path(), Some(path.as_path()));
    assert_eq!(Some(lent.identity()), owner.observed());
    assert!(lent.fd().is_none());

    let fd_owner = EndpointOwner::from_fd(
        "memory",
        EndpointKind::File,
        OwnedFd::from(File::open(&path).unwrap()),
    )
    .unwrap()
    .at_path(&path);
    let lent = fd_owner.lend(epoch()).unwrap();
    assert!(lent.fd().is_some());
    assert_eq!(lent.identity(), FileIdentity::of_path(&path).unwrap());
}

#[test]
fn a_replaced_file_is_stale() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image");
    std::fs::write(&path, b"x").unwrap();
    let owner = EndpointOwner::from_path("root base", EndpointKind::File, &path).unwrap();
    let fd_owner = EndpointOwner::from_fd(
        "held",
        EndpointKind::File,
        OwnedFd::from(File::open(&path).unwrap()),
    )
    .unwrap()
    .at_path(&path);
    // A new file at the same path: another inode.
    std::fs::write(dir.path().join("other"), b"y").unwrap();
    std::fs::rename(dir.path().join("other"), &path).unwrap();
    let error = owner.lend(epoch()).unwrap_err();
    assert!(
        matches!(error, DriverError::StaleEndpoint { .. }),
        "{error:?}"
    );
    assert_eq!(error.disposition(), agentrun_error::Disposition::NotApplied);
    let error = fd_owner.lend(epoch()).unwrap_err();
    assert!(
        error.to_string().contains("path now names another file"),
        "{error}"
    );
    std::fs::remove_file(&path).unwrap();
    assert!(owner.lend(epoch()).is_err());
}

#[test]
fn an_endpoint_with_no_observation_or_of_another_epoch_is_stale() {
    let owner = EndpointOwner::unobserved("tap", EndpointKind::TapQueue, "/dev/net/tun");
    let error = owner.lend(epoch()).unwrap_err();
    assert!(error.to_string().contains("never observed"), "{error}");
    assert_eq!(
        agentrun_error::ErrorExt::status_code(&error),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::Conflict)
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ublk");
    std::fs::write(&path, b"").unwrap();
    let allocated = epoch();
    let device = EndpointOwner::from_path("memory device", EndpointKind::Device, &path)
        .unwrap()
        .allocated_by(allocated);
    device.lend(allocated).unwrap();
    let error = device.lend(epoch()).unwrap_err();
    assert!(
        error.to_string().contains("another process epoch"),
        "{error}"
    );
}

#[test]
fn a_network_attachment_matches_the_nics() {
    let dir = tempfile::tempdir().unwrap();
    let tap_path = dir.path().join("tap");
    std::fs::write(&tap_path, b"").unwrap();
    let ns_path = dir.path().join("ns");
    std::fs::write(&ns_path, b"").unwrap();
    let tap = EndpointOwner::from_fd(
        "tap queue 0",
        EndpointKind::TapQueue,
        OwnedFd::from(File::open(&tap_path).unwrap()),
    )
    .unwrap();
    let ns = EndpointOwner::from_path("hub", EndpointKind::Namespace, &ns_path).unwrap();
    let e = epoch();
    let networked = VmDescription::new(networked_spec("/srv/x").unwrap()).unwrap();
    let plain = VmDescription::new(linux_spec("/srv/x").unwrap()).unwrap();

    let jail = NetworkAttachment::JailTaps {
        queues: vec![tap.lend(e).unwrap()],
        namespace: ns.lend(e).unwrap(),
    };
    jail.check(&networked).unwrap();
    assert_eq!(jail.queue_count(), 1);
    assert!(jail.check(&plain).is_err());
    NetworkAttachment::None.check(&plain).unwrap();
    assert!(NetworkAttachment::None.check(&networked).is_err());

    let two = NetworkAttachment::JailTaps {
        queues: vec![tap.lend(e).unwrap(), tap.lend(e).unwrap()],
        namespace: ns.lend(e).unwrap(),
    };
    assert!(
        two.check(&networked)
            .unwrap_err()
            .to_string()
            .contains("2 TAP queues")
    );
    let swapped = NetworkAttachment::JailTaps {
        queues: vec![ns.lend(e).unwrap()],
        namespace: tap.lend(e).unwrap(),
    };
    assert!(swapped.check(&networked).is_err());
}
