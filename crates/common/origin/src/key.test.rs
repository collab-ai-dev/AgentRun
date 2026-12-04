use agentrun_artifact_format::{CopyEntry, ObjectName};
use agentrun_identity::{AssignedName, CopyId, ObjectDigest, TenantId, Uuid};

use super::*;

fn copy_id(last: u8) -> CopyId {
    let mut bytes = [0u8; 16];
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes[15] = last;
    CopyId::from_uuid(Uuid::from_bytes(bytes))
}

fn content(byte: u8) -> ObjectName {
    ObjectName::Content(ObjectDigest::from_bytes([byte; 32]))
}

#[test]
fn an_object_copy_key_is_the_roots_spelling() {
    let copy = PhysicalCopy::new(content(0xab), copy_id(1));
    let entry = CopyEntry {
        name: copy.name,
        copy: copy.copy,
    };
    assert_eq!(copy.key(), entry.object_key());
    assert_eq!(
        copy.key(),
        format!(
            "objects/sha256:{}.00000000000070008000000000000001",
            "ab".repeat(32)
        )
    );
    assert_eq!(PhysicalCopy::from(entry), copy);
    assert_eq!(copy.to_string(), copy.key());
}

#[test]
fn keys_parse_back_to_their_copies() {
    let tenant = TenantId::parse("acme0001").unwrap();
    let assigned = AssignedName::new(tenant, Uuid::now_v7()).unwrap();
    let copies = [
        CopyKey::Object(PhysicalCopy::new(content(1), copy_id(2))),
        CopyKey::Object(PhysicalCopy::new(
            ObjectName::Assigned(assigned),
            copy_id(3),
        )),
        CopyKey::Root(RootCopy {
            root: ObjectDigest::from_bytes([7; 32]),
            copy: copy_id(4),
        }),
    ];
    for copy in copies {
        assert_eq!(CopyKey::parse(&copy.key()), Some(copy), "{copy}");
    }
}

#[test]
fn keys_no_upload_writes_parse_to_nothing() {
    let good = PhysicalCopy::new(content(1), copy_id(2)).key();
    for bad in [
        "".to_owned(),
        "objects/".to_owned(),
        good.replace("objects/", "object/"),
        good.replace(".0000", "-0000"),
        format!("{good}0"),
        good.replace("sha256:", "sha512:"),
        "roots/sha256:00.00000000000070008000000000000001".to_owned(),
        // A copy that is not a UUIDv7.
        good.replace("7000", "4000"),
    ] {
        assert_eq!(CopyKey::parse(&bad), None, "{bad}");
    }
}

#[test]
fn a_mint_makes_distinct_copies() {
    let a = PhysicalCopy::mint(content(9));
    let b = PhysicalCopy::mint(content(9));
    assert_ne!(a.key(), b.key());
    assert_eq!(a.copy.uuid().version(), 7);
}

#[test]
fn origin_ids_follow_the_wire_pattern() {
    for good in ["a", "z9", "cell-1", &"a".repeat(63)] {
        check_origin_id(good).unwrap();
    }
    for bad in ["", "-a", "a-", "A", "a_b", "a.b", &"a".repeat(64)] {
        assert!(check_origin_id(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_durable_location_round_trips() {
    let root = RootCopy {
        root: ObjectDigest::from_bytes([3; 32]),
        copy: copy_id(5),
    };
    let location = DurableLocation::new("cell-a", root).unwrap();
    let text = location.to_string();
    assert_eq!(text, format!("origin://cell-a/{}", root.key()));
    assert_eq!(DurableLocation::parse(&text).unwrap(), location);
    assert_eq!(location.origin(), "cell-a");
    assert_eq!(location.root(), root);
    for bad in [
        "s3://cell-a/x".to_owned(),
        "origin://cell-a".to_owned(),
        format!("origin://Cell/{}", root.key()),
        format!(
            "origin://cell-a/{}",
            PhysicalCopy::new(content(1), copy_id(1)).key()
        ),
    ] {
        assert!(DurableLocation::parse(&bad).is_err(), "{bad}");
    }
}
