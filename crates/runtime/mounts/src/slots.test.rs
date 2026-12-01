use agentrun_domain::MountSlot;
use agentrun_error::{ErrorExt, HttpStatus};

use super::*;
use crate::test_support::{guest, name, provider, volume};

fn slot(
    slot_name: &str,
    path: Option<&str>,
    vol: Option<&str>,
    access: MountAccess,
    required: bool,
) -> MountSlot {
    MountSlot::new(
        name(slot_name),
        provider("s3"),
        access,
        path.map(guest),
        vol.map(volume),
        required,
    )
}

fn request(mount: &str) -> LiveMountRequest {
    LiveMountRequest {
        name: name(mount),
        provider: None,
        guest_path: None,
        volume: None,
        access: None,
        subpath: None,
        secret_ref: None,
        cache: None,
    }
}

#[test]
fn a_create_binds_what_a_slot_leaves_open() {
    let slots = MountSlots::new(vec![
        slot(
            "home",
            Some("/home/user"),
            Some("users"),
            MountAccess::Exclusive,
            true,
        ),
        slot("data", None, None, MountAccess::SharedWrite, false),
    ])
    .unwrap();
    let home = LiveMountRequest {
        subpath: Some(Subpath::parse("u/42").unwrap()),
        secret_ref: Some(SecretRef::parse("key").unwrap()),
        cache: Some(true),
        ..request("home")
    };
    let declarations = bind_live_mounts(&slots, &[home]).unwrap();
    assert_eq!(declarations.len(), 1);
    let d = &declarations[0];
    assert_eq!(d.guest_path().as_str(), "/home/user");
    let live = d.live().unwrap();
    assert_eq!(live.volume.as_str(), "users");
    assert_eq!(live.access, MountAccess::Exclusive);
    assert_eq!(live.subpath.as_ref().unwrap().as_str(), "u/42");
    assert!(
        d.live_cached(),
        "an exclusive mount is cached where it asks"
    );
    assert_eq!(d.snapshot_policy(), SnapshotPolicy::Excluded);
}

#[test]
fn a_fixed_field_may_be_repeated_but_not_changed() {
    let slots = MountSlots::new(vec![slot(
        "home",
        Some("/home/user"),
        Some("users"),
        MountAccess::Exclusive,
        true,
    )])
    .unwrap();
    let repeated = LiveMountRequest {
        guest_path: Some(guest("/home/user")),
        volume: Some(volume("users")),
        provider: Some(provider("s3")),
        ..request("home")
    };
    assert!(bind_live_mounts(&slots, &[repeated]).is_ok());
    let moved = LiveMountRequest {
        guest_path: Some(guest("/elsewhere")),
        ..request("home")
    };
    let error = bind_live_mounts(&slots, &[moved]).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST);
    let other_provider = LiveMountRequest {
        provider: Some(provider("gcs")),
        ..request("home")
    };
    assert!(bind_live_mounts(&slots, &[other_provider]).is_err());
}

#[test]
fn the_access_is_the_slots_or_read_only() {
    let slots = MountSlots::new(vec![slot(
        "data",
        Some("/data"),
        Some("v"),
        MountAccess::ReadOnly,
        true,
    )])
    .unwrap();
    let more = LiveMountRequest {
        access: Some(MountAccess::SharedWrite),
        ..request("data")
    };
    assert!(bind_live_mounts(&slots, &[more]).is_err());
    let exclusive = MountSlots::new(vec![slot(
        "data",
        Some("/data"),
        Some("v"),
        MountAccess::Exclusive,
        true,
    )])
    .unwrap();
    let read = LiveMountRequest {
        access: Some(MountAccess::ReadOnly),
        ..request("data")
    };
    let bound = bind_live_mounts(&exclusive, &[read]).unwrap();
    assert!(bound[0].read_only());
}

#[test]
fn a_required_slot_left_unbound_refuses_the_create() {
    let slots = MountSlots::new(vec![
        slot(
            "home",
            Some("/home/user"),
            Some("users"),
            MountAccess::Exclusive,
            true,
        ),
        slot(
            "data",
            Some("/data"),
            Some("d"),
            MountAccess::ReadOnly,
            false,
        ),
    ])
    .unwrap();
    assert!(bind_live_mounts(&slots, &[request("data")]).is_err());
    assert_eq!(
        bind_live_mounts(&slots, &[request("home")]).unwrap().len(),
        1
    );
    assert!(bind_live_mounts(&slots, &[request("home"), request("home")]).is_err());
    assert!(bind_live_mounts(&slots, &[request("home"), request("other")]).is_err());
    assert_eq!(
        placeholders(&slots),
        vec![guest("/home/user"), guest("/data")],
        "every fixed slot path keeps its placeholder, bound or not"
    );
}

#[test]
fn a_shared_write_slot_refuses_a_cache() {
    let slots = MountSlots::new(vec![slot(
        "data",
        Some("/data"),
        Some("v"),
        MountAccess::SharedWrite,
        true,
    )])
    .unwrap();
    let cached = LiveMountRequest {
        cache: Some(true),
        ..request("data")
    };
    assert!(bind_live_mounts(&slots, &[cached]).is_err());
}

#[test]
fn without_slots_a_mount_names_its_own_provider_volume_and_path() {
    let slots = MountSlots::default();
    let full = LiveMountRequest {
        provider: Some(provider("s3")),
        volume: Some(volume("v")),
        guest_path: Some(guest("/data")),
        ..request("vol0")
    };
    let bound = bind_live_mounts(&slots, std::slice::from_ref(&full)).unwrap();
    assert!(bound[0].read_only(), "absent access is read_only");
    let partial = LiveMountRequest {
        volume: None,
        ..full
    };
    assert!(bind_live_mounts(&slots, &[partial]).is_err());
    assert!(placeholders(&slots).is_empty());
}
