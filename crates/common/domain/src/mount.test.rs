use super::*;
use crate::test_support::is_invalid;

fn path(text: &str) -> GuestPath {
    GuestPath::parse(text).unwrap()
}

fn slot(name: &str, guest_path: Option<&str>, volume: Option<&str>, required: bool) -> MountSlot {
    MountSlot::new(
        SlotName::parse(name).unwrap(),
        ProviderName::parse("s3-main").unwrap(),
        MountAccess::Exclusive,
        guest_path.map(path),
        volume.map(|v| Volume::parse(v).unwrap()),
        required,
    )
}

fn request(name: &str) -> SlotRequest {
    SlotRequest {
        name: SlotName::parse(name).unwrap(),
        provider: None,
        guest_path: None,
        volume: None,
        access: None,
    }
}

#[test]
fn a_guest_path_is_absolute_and_below_the_root() {
    assert!(GuestPath::parse("/a").is_ok());
    assert!(GuestPath::parse("/data/user-1/.cache").is_ok());
    assert!(is_invalid(GuestPath::parse("/")));
    assert!(is_invalid(GuestPath::parse("")));
    assert!(is_invalid(GuestPath::parse("data")));
    assert!(is_invalid(GuestPath::parse("/data/")));
    assert!(is_invalid(GuestPath::parse("//data")));
    assert!(is_invalid(GuestPath::parse("/data//x")));
    assert!(is_invalid(GuestPath::parse("/data/../etc")));
    assert!(is_invalid(GuestPath::parse("/./data")));
    assert!(is_invalid(GuestPath::parse("/da\0ta")));
    let longest = format!("/{}", "a".repeat(GUEST_PATH_MAX_BYTES - 1));
    assert!(GuestPath::parse(&longest).is_ok());
    assert!(is_invalid(GuestPath::parse(&format!("{longest}a"))));
}

#[test]
fn nesting_is_by_component() {
    assert!(path("/data/x").is_within("/data"));
    assert!(path("/data").is_within("/data"));
    assert!(!path("/database").is_within("/data"));
    assert!(path("/data").overlaps(&path("/data/x/y")));
    assert!(!path("/data").overlaps(&path("/database")));
}

#[test]
fn a_reserved_directory_is_refused_at_under_and_above() {
    for reserved in [
        "/proc",
        "/proc/1",
        "/dev/shm",
        "/sys",
        "/run/agentrun",
        "/run/agentrun-tools/bin",
        "/boot",
        "/boot/efi",
        "/run",
    ] {
        assert!(path(reserved).is_reserved(), "{reserved}");
    }
    for allowed in [
        "/run/user",
        "/runner",
        "/development",
        "/home/agentrun",
        "/run/agentrun2",
        "/bootstrap",
    ] {
        assert!(!path(allowed).is_reserved(), "{allowed}");
    }
}

#[test]
fn the_path_check_refuses_equal_nested_and_reserved_paths() {
    let a = path("/data");
    let b = path("/models");
    let nested = path("/data/cache");
    let reserved = path("/proc/x");
    assert!(check_guest_paths([&a, &b]).is_ok());
    assert!(check_guest_paths(std::iter::empty()).is_ok());
    assert!(is_invalid(check_guest_paths([&a, &a])));
    assert!(is_invalid(check_guest_paths([&a, &b, &nested])));
    assert!(is_invalid(check_guest_paths([&nested, &a])));
    assert!(is_invalid(check_guest_paths([&reserved])));
}

#[test]
fn names_follow_their_grammars() {
    assert!(SlotName::parse("a").is_ok());
    assert!(SlotName::parse("user.data_1-x").is_ok());
    assert!(SlotName::parse(&"a".repeat(32)).is_ok());
    assert!(is_invalid(SlotName::parse(&"a".repeat(33))));
    assert!(is_invalid(SlotName::parse("")));
    assert!(is_invalid(SlotName::parse("data-")));
    assert!(is_invalid(SlotName::parse("_data")));
    assert!(is_invalid(SlotName::parse("Data")));

    assert!(ProviderName::parse("s3.main-1").is_ok());
    assert!(ProviderName::parse("s3-").is_ok());
    assert!(ProviderName::parse(&"p".repeat(64)).is_ok());
    assert!(is_invalid(ProviderName::parse(&"p".repeat(65))));
    assert!(is_invalid(ProviderName::parse("-s3")));
    assert!(is_invalid(ProviderName::parse("s3_main")));
    assert!(is_invalid(ProviderName::parse("")));

    assert!(Volume::parse("v").is_ok());
    assert!(Volume::parse(&"v".repeat(256)).is_ok());
    assert!(is_invalid(Volume::parse(&"v".repeat(257))));
    assert!(is_invalid(Volume::parse("")));
}

#[test]
fn slots_are_unique_by_name_and_path_and_at_most_16() {
    assert!(MountSlots::new(vec![]).is_ok());
    assert!(
        MountSlots::new(vec![
            slot("a", Some("/a"), None, true),
            slot("b", Some("/b"), None, true)
        ])
        .is_ok()
    );
    assert!(is_invalid(MountSlots::new(vec![
        slot("a", Some("/a"), None, true),
        slot("a", Some("/b"), None, true)
    ])));
    assert!(is_invalid(MountSlots::new(vec![
        slot("a", Some("/a"), None, true),
        slot("b", Some("/a"), None, true)
    ])));
    assert!(is_invalid(MountSlots::new(vec![
        slot("a", Some("/a"), None, true),
        slot("b", Some("/a/b"), None, true)
    ])));
    assert!(is_invalid(MountSlots::new(vec![slot(
        "a",
        Some("/dev/a"),
        None,
        true
    )])));
    let sixteen: Vec<MountSlot> = (0..16)
        .map(|i| slot(&format!("s{i}"), Some(&format!("/s{i}")), None, false))
        .collect();
    assert!(MountSlots::new(sixteen.clone()).is_ok());
    let mut seventeen = sixteen;
    seventeen.push(slot("s16", None, None, false));
    assert!(is_invalid(MountSlots::new(seventeen)));
}

#[test]
fn a_bind_fills_what_the_slot_leaves_open() {
    let open = slot("data", None, None, true);
    let mut asked = request("data");
    asked.guest_path = Some(path("/data"));
    asked.volume = Some(Volume::parse("bucket").unwrap());
    let bound = open.bind(&asked).unwrap();
    assert_eq!(bound.guest_path().as_str(), "/data");
    assert_eq!(bound.volume().as_str(), "bucket");
    assert_eq!(bound.access(), MountAccess::Exclusive);
    assert_eq!(bound.provider().as_str(), "s3-main");

    let mut no_path = asked.clone();
    no_path.guest_path = None;
    assert!(is_invalid(open.bind(&no_path)));
    let mut no_volume = asked;
    no_volume.volume = None;
    assert!(is_invalid(open.bind(&no_volume)));
}

#[test]
fn a_bind_may_repeat_but_not_change_what_the_slot_fixes() {
    let fixed = slot("data", Some("/data"), Some("bucket"), true);
    assert!(fixed.bind(&request("data")).is_ok());
    let mut repeat = request("data");
    repeat.guest_path = Some(path("/data"));
    repeat.volume = Some(Volume::parse("bucket").unwrap());
    repeat.provider = Some(ProviderName::parse("s3-main").unwrap());
    assert!(fixed.bind(&repeat).is_ok());

    let mut other_path = request("data");
    other_path.guest_path = Some(path("/other"));
    assert!(is_invalid(fixed.bind(&other_path)));
    let mut other_volume = request("data");
    other_volume.volume = Some(Volume::parse("other").unwrap());
    assert!(is_invalid(fixed.bind(&other_volume)));
    let mut other_provider = request("data");
    other_provider.provider = Some(ProviderName::parse("nfs").unwrap());
    assert!(is_invalid(fixed.bind(&other_provider)));
    assert!(is_invalid(fixed.bind(&request("other"))));
}

#[test]
fn a_bind_asks_the_slots_access_or_reads_only() {
    let fixed = slot("data", Some("/data"), Some("bucket"), true);
    for (asked, ok) in [
        (MountAccess::Exclusive, true),
        (MountAccess::ReadOnly, true),
        (MountAccess::SharedWrite, false),
    ] {
        let mut r = request("data");
        r.access = Some(asked);
        assert_eq!(fixed.bind(&r).is_ok(), ok, "{asked}");
    }
    assert!(MountAccess::ReadOnly.admits(MountAccess::ReadOnly));
    assert!(!MountAccess::ReadOnly.admits(MountAccess::Exclusive));
    assert!(!MountAccess::SharedWrite.admits(MountAccess::Exclusive));
}

#[test]
fn a_create_binds_every_required_slot_once() {
    let slots = MountSlots::new(vec![
        slot("data", Some("/data"), Some("bucket"), true),
        slot("cache", Some("/cache"), Some("c"), false),
    ])
    .unwrap();
    assert_eq!(slots.placeholders().count(), 2);
    assert_eq!(slots.bind(&[request("data")]).unwrap().len(), 1);
    assert_eq!(
        slots
            .bind(&[request("data"), request("cache")])
            .unwrap()
            .len(),
        2
    );
    assert!(is_invalid(slots.bind(&[])));
    assert!(is_invalid(slots.bind(&[request("cache")])));
    assert!(is_invalid(slots.bind(&[request("data"), request("data")])));
    assert!(is_invalid(slots.bind(&[request("data"), request("other")])));
}

#[test]
fn serde_goes_through_the_checks() {
    let one: MountSlot = serde_json::from_str(
        r#"{"name":"data","provider":"s3-main","access":"read_only","guest_path":"/data"}"#,
    )
    .unwrap();
    assert!(one.required());
    assert_eq!(one.access(), MountAccess::ReadOnly);
    assert_eq!(
        serde_json::to_string(&one).unwrap(),
        r#"{"name":"data","provider":"s3-main","access":"read_only","guest_path":"/data","required":true}"#
    );
    assert!(
        serde_json::from_str::<MountSlot>(
            r#"{"name":"data","provider":"s3-main","access":"read_only","guest_path":"data"}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<MountSlot>(
            r#"{"name":"data","provider":"s3-main","access":"read_only","cache":true}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<MountSlots>(
            r#"[{"name":"a","provider":"p","access":"exclusive"},{"name":"a","provider":"p","access":"exclusive"}]"#
        )
        .is_err()
    );
}

#[test]
fn a_subpath_is_relative_and_of_one_line() {
    for subpath in ["a", "a/b", "a b", "a/\u{fc}", ".a/b..", &"x".repeat(512)] {
        assert!(check_subpath(subpath).is_ok(), "{subpath:?}");
    }
    for subpath in [
        "",
        "/a",
        "a/",
        "a//b",
        ".",
        "a/../b",
        "a\\b",
        "a\nb",
        "a\0b",
        "a\u{7f}",
        &"x".repeat(513),
    ] {
        assert!(check_subpath(subpath).is_err(), "{subpath:?}");
    }
}

#[test]
fn a_scratch_disk_charges_whole_gib() {
    assert_eq!(scratch_charge_mib([]), Some(0));
    assert_eq!(scratch_charge_mib([1]), Some(1_024));
    assert_eq!(
        scratch_charge_mib([1 << 30, (1 << 30) + 1]),
        Some(3 * 1_024)
    );
    // The largest disk a request can name still has a charge.
    assert_eq!(scratch_charge_mib([u64::MAX]), Some(1 << 44));
}

#[test]
fn the_space_of_versions_is_charged_beside_the_disks() {
    assert_eq!(beside_root_mib([], None), Some(0));
    assert_eq!(beside_root_mib([1], None), Some(1 << 10));
    // A byte of space is a MiB, and the disk is a whole GiB.
    assert_eq!(beside_root_mib([2 << 30], Some(1)), Some((2 << 10) + 1));
    assert_eq!(beside_root_mib([2 << 30], Some(2 << 30)), Some(4 << 10));
    // The largest of each still fits: a sum that does not is none, as for the disks alone.
    assert_eq!(
        beside_root_mib([u64::MAX], Some(u64::MAX)),
        Some((1 << 44) + (1 << 44))
    );
}
