#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;

use super::{bind_slots, check_slots};
use crate::testing::live_mount;

fn slots() -> agentrun_domain::MountSlots {
    check_slots(&[
        json!({"name": "home", "provider": "s3", "access": "shared_write", "guest_path": "/home/user/data"}),
        json!({"name": "cache", "provider": "s3", "access": "read_only", "volume": "shared", "required": false}),
    ])
    .unwrap()
}

#[test]
fn slots_are_checked_together() {
    assert_eq!(slots().as_slice().len(), 2);
    assert_eq!(slots().placeholders().count(), 1);
    for bad in [
        // Two slots of one name; nested fixed paths; a reserved path; an unknown field.
        vec![
            json!({"name": "a", "provider": "s3", "access": "read_only"}),
            json!({"name": "a", "provider": "s3", "access": "read_only"}),
        ],
        vec![
            json!({"name": "a", "provider": "s3", "access": "read_only", "guest_path": "/data"}),
            json!({"name": "b", "provider": "s3", "access": "read_only", "guest_path": "/data/x"}),
        ],
        vec![
            json!({"name": "a", "provider": "s3", "access": "read_only", "guest_path": "/proc/x"}),
        ],
        vec![json!({"name": "a", "provider": "s3", "access": "read_only", "size": 1})],
    ] {
        assert!(check_slots(&bad).is_err(), "{bad:?}");
    }
    assert!(check_slots(&[]).unwrap().as_slice().is_empty());
}

#[test]
fn a_create_binds_each_provider_mount_to_its_slot() {
    let slots = slots();
    // The required slot bound at its fixed path; the optional one left to its placeholder.
    bind_slots(&slots, &[live_mount("home", "/home/user/data", "alice")]).unwrap();
    // A required slot left unbound, another path than the slot fixes, a mount of no slot.
    for mounts in [
        vec![],
        vec![live_mount("home", "/elsewhere", "alice")],
        vec![
            live_mount("home", "/home/user/data", "alice"),
            live_mount("other", "/other", "v"),
        ],
        // More access than a read-only slot gives, and another volume than it fixes.
        vec![
            live_mount("home", "/home/user/data", "alice"),
            live_mount("cache", "/cache", "shared"),
        ],
    ] {
        assert!(bind_slots(&slots, &mounts).is_err(), "{mounts:?}");
    }
    // A template with no slot binds nothing.
    bind_slots(&check_slots(&[]).unwrap(), &[live_mount("x", "/x", "v")]).unwrap();
}
