use crate::control::{decode_control_json, encode_control};
use crate::operations::{BootMarks, HostFrame, RootfsLowerState, RootfsState, RootfsTransport};

use super::*;

fn ready(restored: Option<&str>) -> Ready {
    Ready {
        boot: BootMarks {
            agent_start_uptime_us: 1,
            ready_uptime_us: 2,
        },
        rootfs: RootfsState {
            transport: RootfsTransport::Block,
            device: "vda".into(),
            source: "/dev/vda".into(),
            filesystem: "ext4".into(),
            read_only: false,
            dax: false,
            lower: None,
        },
        exchange: None,
        restored: restored.map(String::from),
        vm_generation_device: Some(true),
        hooks: None,
    }
}

#[test]
fn a_probe_of_five_seconds_makes_few_attempts() {
    let mut waited = Duration::ZERO;
    let mut attempts = 0;
    while waited < Duration::from_secs(5) {
        attempts += 1;
        waited += probe_retry_gap(waited);
    }
    assert!((10..=20).contains(&attempts), "{attempts}");
}

#[test]
fn the_retry_gap_is_an_eighth_of_the_wait_within_bounds() {
    let gap = |waited| retry_gap(waited, MAX_RETRY_GAP);
    assert_eq!(gap(Duration::ZERO), MIN_RETRY_GAP);
    assert_eq!(
        gap(Duration::from_micros(12_000)),
        Duration::from_micros(1500)
    );
    assert_eq!(gap(Duration::from_secs(10)), MAX_RETRY_GAP);
}

/// A system that boots itself answers after tens of seconds, and each attempt wakes its VMM; a
/// restored one answers within milliseconds, and is seen as soon.
#[test]
fn a_slow_boot_is_asked_seldom_and_a_quick_answer_is_seen_soon() {
    let attempts = |until: Duration| {
        let (mut waited, mut attempts) = (Duration::ZERO, 0);
        while waited < until {
            attempts += 1;
            waited += retry_gap(waited, SERVICE_RETRY_GAP);
        }
        (attempts, waited - until)
    };
    let (asked, _) = attempts(Duration::from_secs(30));
    assert!((300..=350).contains(&asked), "{asked}");
    let (_, late) = attempts(Duration::from_millis(20));
    assert!(late < Duration::from_millis(5), "{late:?}");
}

#[test]
fn ready_must_name_the_seed_it_took() {
    let seed = RestoreSeed {
        machine_id: "m-1".into(),
        wall_clock_unix_nanos: 7,
    };
    let hello = Hello::restore(seed, Some(30_000));
    assert_eq!(hello.wire, GuestWireVersion::CURRENT);
    assert!(ready(Some("m-1")).took_seed_of(&hello));
    assert!(!ready(Some("m-0")).took_seed_of(&hello));
    assert!(!ready(None).took_seed_of(&hello));
    assert!(ready(None).took_seed_of(&Hello::fresh()));
    assert_eq!(KEEPALIVE_AFTER, Duration::from_secs(15));
}

/// A guest on an overlay root over block device `vdb`, its lower `vdc` reading one layer `vdd`.
fn overlay_ready() -> Ready {
    let mut ready = ready(None);
    ready.rootfs = RootfsState {
        transport: RootfsTransport::Block,
        device: "vdb".into(),
        source: "/dev/vdb".into(),
        filesystem: "ext4".into(),
        read_only: false,
        dax: false,
        lower: Some(RootfsLowerState {
            device: "vdc".into(),
            devices: vec!["vdd".into()],
            filesystem: "erofs".into(),
            read_only: true,
            dax: false,
        }),
    };
    ready
}

fn overlay_expected() -> ReadyExpectation {
    ReadyExpectation {
        root: Some(RootExpectation {
            transport: RootfsTransport::Block,
            device: Some("vdb".into()),
            volume: None,
            writable: Some(true),
            dax: false,
            lower: LowerExpectation::Present {
                device: "vdc".into(),
                devices: vec!["vdd".into()],
                dax: false,
            },
        }),
        generation_device: true,
        restored: None,
    }
}

/// A guest whose service was bound at its capture says that run until it is bound to this one.
#[test]
fn a_service_is_ready_only_for_the_restore_it_is_bound_to() {
    let expected = ReadyExpectation {
        restored: Some("this".into()),
        ..ReadyExpectation::default()
    };
    let mut ready = overlay_ready();
    for held in [None, Some("the capture's")] {
        ready.restored = held.map(String::from);
        let refusal = ready.refusal(&expected).unwrap();
        assert!(refusal.contains("not to `this`"), "{refusal}");
    }
    ready.restored = Some("this".into());
    assert_eq!(ready.refusal(&expected), None);
}

#[test]
fn ready_that_shows_its_specification_passes_and_nothing_expected_passes_anything() {
    assert_eq!(overlay_ready().refusal(&overlay_expected()), None);
    let mut anything = overlay_ready();
    anything.rootfs.transport = RootfsTransport::Unknown;
    anything.rootfs.lower = None;
    anything.vm_generation_device = None;
    assert_eq!(anything.refusal(&ReadyExpectation::default()), None);
}

/// A change of one field of a ready message.
type Change = fn(&mut Ready);

#[test]
fn each_field_of_the_root_that_differs_is_refused_by_name() {
    let expected = overlay_expected();
    let cases: [(&str, Change); 9] = [
        ("transport", |r| {
            r.rootfs.transport = RootfsTransport::WholeDisk
        }),
        ("device", |r| r.rootfs.device = "vda".into()),
        ("read_only", |r| r.rootfs.read_only = true),
        ("dax", |r| r.rootfs.dax = true),
        ("filesystem", |r| {
            r.rootfs.lower.as_mut().unwrap().filesystem = "ext4".into()
        }),
        ("writable", |r| {
            r.rootfs.lower.as_mut().unwrap().read_only = false
        }),
        ("lower's device", |r| {
            r.rootfs.lower.as_mut().unwrap().device = "vde".into()
        }),
        ("layer devices", |r| {
            r.rootfs.lower.as_mut().unwrap().devices = vec![]
        }),
        ("lower's dax", |r| {
            r.rootfs.lower.as_mut().unwrap().dax = true
        }),
    ];
    for (field, change) in cases {
        let mut ready = overlay_ready();
        change(&mut ready);
        let reason = ready.refusal(&expected).expect(field);
        assert!(
            reason.starts_with("the root evidence differs from the specification: "),
            "{reason}"
        );
        assert!(reason.contains(field), "{field}: {reason}");
    }
    // The device and the writability are compared only where expected.
    let mut loose = overlay_expected();
    let root = loose.root.as_mut().unwrap();
    root.device = None;
    root.writable = None;
    let mut ready = overlay_ready();
    ready.rootfs.device = "vda".into();
    ready.rootfs.read_only = true;
    assert_eq!(ready.refusal(&loose), None);
}

#[test]
fn a_lower_the_specification_does_not_attach_is_refused_and_an_unreported_one_is_not_read() {
    let mut expected = overlay_expected();
    expected.root.as_mut().unwrap().lower = LowerExpectation::Absent;
    let reason = overlay_ready().refusal(&expected).unwrap();
    assert!(reason.contains("lower is vdc"), "{reason}");
    let mut bare = overlay_ready();
    bare.rootfs.lower = None;
    assert_eq!(bare.refusal(&expected), None);
    // One the specification attaches and the guest does not show.
    let reason = bare.refusal(&overlay_expected()).unwrap();
    assert!(reason.contains("no lower under a ext4 root"), "{reason}");
    // A guest that runs its own root above the overlay: its lower is not read.
    expected.root.as_mut().unwrap().lower = LowerExpectation::Unreported;
    assert_eq!(overlay_ready().refusal(&expected), None);
    assert_eq!(bare.refusal(&expected), None);
}

#[test]
fn a_guest_without_a_generation_device_is_refused_where_one_is_required() {
    for bound in [None, Some(false)] {
        let mut ready = overlay_ready();
        ready.vm_generation_device = bound;
        let reason = ready.refusal(&overlay_expected()).unwrap();
        assert!(reason.contains("VM generation device"), "{reason}");
        let mut not_required = overlay_expected();
        not_required.generation_device = false;
        assert_eq!(ready.refusal(&not_required), None);
    }
}

/// The hello is closed: an agent below the wire that knows the settings refuses one that names
/// them, so only such a hello needs that wire.
#[test]
fn a_hello_needs_the_wire_of_what_it_says() {
    let old = GuestWireVersion { major: 1, minor: 0 };
    let seed = RestoreSeed {
        machine_id: "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".to_owned(),
        wall_clock_unix_nanos: 1,
    };
    assert_eq!(Hello::fresh().required_wire(), old);
    assert_eq!(Hello::restore(seed, Some(5_000)).required_wire(), old);
    assert_eq!(Hello::fresh().resting(None, None).required_wire(), old);
    // Never is said, not left out: absent leaves the guest as it is.
    for hello in [
        Hello::fresh().resting(Some(0), None),
        Hello::fresh().resting(None, Some(IdleReclaim::OFF)),
    ] {
        assert_eq!(hello.required_wire(), GuestWireVersion::RESTING_SETTINGS);
        let frame = HostFrame::Hello(hello);
        encode_control(&frame).unwrap();
        let json = serde_json::to_vec(&frame).unwrap();
        assert_eq!(decode_control_json::<HostFrame>(&json).unwrap(), frame);
    }
}

/// The disk is the guest system's own: which of its volumes it runs on, only the evidence says.
#[test]
fn a_guest_that_runs_from_another_volume_of_its_disk_is_not_ready() {
    let expected = ReadyExpectation {
        root: Some(RootExpectation {
            transport: RootfsTransport::WholeDisk,
            device: Some("/System/Volumes/Data".into()),
            volume: Some(VolumeExpectation {
                filesystem: "apfs",
                source_prefix: "/dev/disk",
            }),
            writable: Some(true),
            dax: false,
            lower: LowerExpectation::Absent,
        }),
        ..ReadyExpectation::default()
    };
    let mut good = overlay_ready();
    good.rootfs = RootfsState {
        transport: RootfsTransport::WholeDisk,
        device: "/System/Volumes/Data".into(),
        source: "/dev/disk3s5".into(),
        filesystem: "apfs".into(),
        read_only: false,
        dax: false,
        lower: None,
    };
    assert_eq!(good.refusal(&expected), None);
    let cases: [(&str, Change); 4] = [
        ("filesystem is `hfs`", |r| {
            r.rootfs.filesystem = "hfs".into()
        }),
        ("device is /", |r| r.rootfs.device = "/".into()),
        ("source is ``", |r| r.rootfs.source = String::new()),
        ("read_only is true", |r| r.rootfs.read_only = true),
    ];
    for (reason, change) in cases {
        let mut ready = good.clone();
        change(&mut ready);
        let refusal = ready.refusal(&expected).expect(reason);
        assert!(refusal.contains(reason), "{refusal}");
    }
}
