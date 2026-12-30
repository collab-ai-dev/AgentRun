use agentrun_domain::MountAccess;
use agentrun_error::{ErrorExt, HttpStatus};
use agentrun_vmm_ir::IoEngine;

use super::*;
use crate::declaration::{CachePreset, DeclarationFields, DeviceProfile};
use crate::test_support::{fields, host, host_directory, in_band, live, scratch, socket};

fn firecracker() -> CapabilityMatrix {
    CapabilityMatrix::firecracker(IoEngine::Async)
}

#[test]
fn each_backend_serves_what_its_table_says() {
    let fc = firecracker();
    let ch = CapabilityMatrix::cloud_hypervisor();
    let sim = CapabilityMatrix::simulated();
    let linux = GuestOs::Linux;
    use SourceKind as K;
    assert_eq!(backend_support(&fc, linux, K::Ephemeral), Support::Served);
    assert_eq!(backend_support(&ch, linux, K::Ephemeral), Support::Served);
    assert!(matches!(
        backend_support(&ch, GuestOs::Windows, K::Ephemeral),
        Support::Refused(_)
    ));
    assert_eq!(
        backend_support(&sim, linux, K::Ephemeral),
        Support::AcceptedUnmounted
    );

    assert!(matches!(
        backend_support(&fc, linux, K::HostDirectory),
        Support::Refused(_)
    ));
    assert_eq!(
        backend_support(&ch, linux, K::HostDirectory),
        Support::Served
    );
    assert!(matches!(
        backend_support(&sim, linux, K::HostDirectory),
        Support::Refused(_)
    ));
    assert_eq!(
        backend_support(&ch, linux, K::ExternalSocket),
        Support::Served
    );
    assert!(matches!(
        backend_support(&ch, GuestOs::Windows, K::ExternalSocket),
        Support::Refused(_)
    ));

    assert_eq!(backend_support(&fc, linux, K::Provider), Support::Served);
    assert!(matches!(
        backend_support(&ch, linux, K::Provider),
        Support::Refused(_)
    ));
    assert!(matches!(
        backend_support(&sim, linux, K::Provider),
        Support::Refused(_)
    ));

    for matrix in [&fc, &ch, &sim] {
        assert_eq!(
            backend_support(matrix, linux, K::InBand),
            Support::AcceptedWarned
        );
    }
}

#[test]
fn a_refused_mount_is_an_unsupported_combination() {
    let set = MountSet::new(vec![host_directory(
        "data",
        "/data",
        "/srv",
        MountAccess::ReadOnly,
    )])
    .unwrap();
    let error = check_backend(&set, &firecracker(), GuestOs::Linux, true).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST);
    assert!(error.to_string().contains("firecracker"), "{error}");
}

#[test]
fn a_live_mount_needs_the_network_and_in_band_is_warned() {
    let set = MountSet::new(vec![
        live("data", "/data", "v", MountAccess::ReadOnly),
        in_band("gcs", "/gcs"),
        scratch("tmp", "/scratch", 1),
    ])
    .unwrap();
    let warned = check_backend(&set, &firecracker(), GuestOs::Linux, true).unwrap();
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].name().as_str(), "gcs");
    assert!(check_backend(&set, &firecracker(), GuestOs::Linux, false).is_err());
}

#[test]
fn which_start_carries_which_request_mounts() {
    let live_only = [live("data", "/data", "v", MountAccess::ReadOnly)];
    let device = [scratch("tmp", "/scratch", 1)];
    let band = [in_band("gcs", "/gcs")];
    assert!(check_start(StartKind::Boot, &device).is_ok());
    for kind in [StartKind::Restore, StartKind::Take, StartKind::MovedRestore] {
        assert!(check_start(kind, &live_only).is_ok(), "{kind:?}");
        let error = check_start(kind, &device).unwrap_err();
        assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST);
        assert!(check_start(kind, &band).is_err());
        assert!(check_start(kind, &[]).is_ok());
    }
    assert!(check_start(StartKind::WarmStockBuild, &live_only).is_err());
    assert!(check_start(StartKind::WarmStockBuild, &[]).is_ok());
}

#[test]
fn the_fingerprint_pins_each_filesystem_device() {
    let profile = DeviceProfile::new(
        Dax::window(8, true).unwrap(),
        CachePreset::ImmutableLongTtl,
        2,
        512,
    )
    .unwrap();
    let mut with_profile: DeclarationFields = fields(
        "data",
        "/data",
        Source::HostDirectory(crate::declaration::HostDirectory {
            path: host("/srv/data"),
            access: MountAccess::ReadOnly,
        }),
    );
    with_profile.device_profile = Some(profile);
    let set = MountSet::new(vec![
        Declaration::new(with_profile).unwrap(),
        socket("ext", "/ext", "/run/ext.sock", MountAccess::Exclusive),
        scratch("tmp", "/scratch", 1),
    ])
    .unwrap();
    let prints = device_fingerprints(&set);
    assert_eq!(prints.len(), 2, "scratch disks are not filesystem devices");
    assert_eq!(prints[0].tag, "data");
    assert_eq!(prints[0].dax, Dax::Window { size_mib: 8 });
    assert_eq!(prints[0].request_queues, 2);
    assert!(prints[0].read_only);
    assert_eq!(prints[1].tag, "ext");
    assert!(!prints[1].read_only);
    assert!(check_device_compatibility(&prints, &prints).is_ok());
    assert!(check_device_compatibility(&prints, &prints[..1]).is_err());
    let mut changed = prints.clone();
    changed[1].queue_size = 64;
    assert!(check_device_compatibility(&prints, &changed).is_err());
}
