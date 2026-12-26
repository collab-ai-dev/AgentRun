#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::{Value, json};

use super::*;

/// The answer's code and its text.
fn refused(error: &ApiError) -> (PublicCode, String) {
    let ApiError::Refused {
        answer, message, ..
    } = error
    else {
        panic!("not a refusal: {error}");
    };
    (answer.code, message.clone())
}

fn slots(declared: Value) -> Vec<internal::TemplateMountSlot> {
    serde_json::from_value(declared).unwrap()
}

/// `data` fixes everything, `home` its path alone, `cache` nothing and need not be bound.
fn version() -> MountSlots {
    let declared = slots(json!([
        {"name": "data", "provider": "nas", "access": "read_only", "guest_path": "/data",
            "volume": "shared"},
        {"name": "home", "provider": "s3", "access": "shared_write", "guest_path": "/home/user/w"},
        {"name": "cache", "provider": "s3", "access": "exclusive", "required": false},
    ]));
    checked(Some(&declared)).unwrap()
}

fn mount(name: &str, source: Value) -> Value {
    let mut full = json!({"kind": "provider"});
    full.as_object_mut()
        .unwrap()
        .extend(source.as_object().unwrap().clone());
    json!({"name": name, "source": full, "snapshot_policy": "excluded"})
}

fn mounts(of: &[Value]) -> Vec<public::MountDeclaration> {
    serde_json::from_value(json!(of)).unwrap()
}

#[test]
fn slots_that_do_not_hold_together_are_refused_before_they_are_stored() {
    let slot = |name: &str, path: &str| json!({"name": name, "provider": "nas", "access": "read_only", "guest_path": path});
    let many: Vec<Value> = (0..17)
        .map(|n| slot(&format!("s{n}"), &format!("/m{n}")))
        .collect();
    for declared in [
        json!([slot("a", "/a"), slot("a", "/b")]),
        json!([slot("a", "/a"), slot("b", "/a")]),
        json!([slot("a", "/a"), slot("b", "/a/b")]),
        json!([slot("a", "/a/../b")]),
        json!([slot("a", "/proc")]),
        json!(many),
    ] {
        let error = checked(Some(&slots(declared.clone()))).unwrap_err();
        let (code, text) = refused(&error);
        assert_eq!(code, PublicCode::InvalidRequest);
        assert!(text.starts_with("mount_slots: "), "{declared}: {text}");
    }
    assert_eq!(version().as_slice().len(), 3);
    let none: Option<&[internal::TemplateMountSlot]> = None;
    assert_eq!(checked(none).unwrap(), MountSlots::default());
}

#[test]
fn a_mount_takes_from_its_slot_what_it_leaves_out() {
    let mut asked = mounts(&[
        mount("data", json!({})),
        mount(
            "home",
            json!({"volume": "alice", "access": "read_only", "subpath": "a"}),
        ),
        json!({"name": "disk", "guest_path": "/disk",
            "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
            "snapshot_policy": "excluded"}),
    ]);
    let disk = asked[2].clone();
    bind(&version(), Some(&mut asked)).unwrap();
    assert_eq!(asked[0].guest_path.as_deref(), Some("/data"));
    assert_eq!(asked[0].source.provider.as_deref(), Some("nas"));
    assert_eq!(asked[0].source.volume.as_deref(), Some("shared"));
    assert_eq!(asked[0].source.access, Some(public::MountAccess::ReadOnly));
    assert_eq!(asked[1].guest_path.as_deref(), Some("/home/user/w"));
    assert_eq!(asked[1].source.provider.as_deref(), Some("s3"));
    assert_eq!(asked[1].source.volume.as_deref(), Some("alice"));
    // What it asks for itself stands.
    assert_eq!(asked[1].source.access, Some(public::MountAccess::ReadOnly));
    assert_eq!(asked[1].source.subpath.as_deref(), Some("a"));
    assert_eq!(asked[2], disk, "a scratch disk binds no slot");
    // Bound again, nothing moves: each mount repeats its slot.
    let once = asked.clone();
    bind(&version(), Some(&mut asked)).unwrap();
    assert_eq!(asked, once);
}

#[test]
fn a_mount_that_is_not_what_its_slot_fixes_is_refused_with_the_slot_named() {
    let home = || mount("home", json!({"volume": "alice"}));
    let data = |source: Value| mount("data", source);
    let elsewhere = {
        let mut moved = data(json!({}));
        moved["guest_path"] = json!("/other");
        moved
    };
    for (asked, slot, why) in [
        (vec![home()], "data", "a required slot is left unbound"),
        (
            vec![home(), data(json!({"volume": "mine"}))],
            "data",
            "another volume",
        ),
        (
            vec![home(), data(json!({"provider": "s3"}))],
            "data",
            "another provider",
        ),
        (
            vec![home(), data(json!({"access": "shared_write"}))],
            "data",
            "more access",
        ),
        (vec![home(), elsewhere], "data", "another guest path"),
        (
            vec![mount("home", json!({})), data(json!({}))],
            "home",
            "leaves the volume open",
        ),
        (
            vec![
                home(),
                data(json!({})),
                mount("extra", json!({"volume": "v"})),
            ],
            "extra",
            "no slot of this name",
        ),
        (
            vec![home(), home(), data(json!({}))],
            "home",
            "one slot twice",
        ),
    ] {
        let error = bind(&version(), Some(&mut mounts(&asked))).unwrap_err();
        let (code, text) = refused(&error);
        assert_eq!(code, PublicCode::InvalidRequest);
        assert!(text.contains(why) && text.contains(slot), "{text}");
    }
    let (code, text) = refused(&bind(&version(), None).unwrap_err());
    assert_eq!(code, PublicCode::InvalidRequest);
    assert!(text.contains("data"), "{text}");
    // A version with no slot binds none: the mounts are the create's own.
    bind(&MountSlots::default(), Some(&mut mounts(&[home()]))).unwrap();
}

#[test]
fn stock_asks_for_the_providers_of_the_slots_its_takes_must_bind() {
    let demand: Vec<(String, u32)> = stock_demand(&version())
        .into_iter()
        .map(|asked| (asked.provider, asked.count))
        .collect();
    assert_eq!(demand, [("nas".to_owned(), 1), ("s3".to_owned(), 1)]);
    assert!(stock_demand(&MountSlots::default()).is_empty());
}

#[test]
fn a_snapshot_keeps_its_mounts_and_a_boot_of_the_version_binds_its_slots() {
    let declared = slots(json!([
        {"name": "data", "provider": "nas", "access": "read_only", "guest_path": "/data"},
    ]));
    let mut record = internal::StoreTemplateRecord {
        mount_slots: Some(declared),
        ..internal::StoreTemplateRecord::default()
    };
    let boot = internal::NodeStart::NodeBootRegistered(internal::NodeBootRegistered::default());
    let startup = internal::NodeStart::NodeRestoreStartupRegistered(
        internal::NodeRestoreStartupRegistered::default(),
    );
    let snapshot = internal::NodeStart::NodeRestoreSnapshotRegistered(
        internal::NodeRestoreSnapshotRegistered::default(),
    );
    let of = |start, record: &internal::StoreTemplateRecord| {
        of_version(start, Some(record)).map(|slots| slots.as_slice().len())
    };
    assert_eq!(of(&boot, &record).unwrap(), 1);
    assert_eq!(of(&startup, &record).unwrap(), 1);
    assert_eq!(of(&snapshot, &record).unwrap(), 0);
    // A version stored with slots that do not hold together starts nothing.
    let twice = record.mount_slots.as_ref().unwrap()[0].clone();
    record.mount_slots.as_mut().unwrap().push(twice);
    let (code, text) = refused(&of(&boot, &record).unwrap_err());
    assert_eq!(code, PublicCode::InvalidRequest);
    assert!(text.contains("the template's version"), "{text}");
}
