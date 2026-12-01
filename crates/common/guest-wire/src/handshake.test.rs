use crate::operations::{BootMarks, RootfsState, RootfsTransport};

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
fn the_retry_gap_is_an_eighth_of_the_wait_within_bounds() {
    assert_eq!(retry_gap(Duration::ZERO), MIN_RETRY_GAP);
    assert_eq!(
        retry_gap(Duration::from_micros(12_000)),
        Duration::from_micros(1500)
    );
    assert_eq!(retry_gap(Duration::from_secs(10)), MAX_RETRY_GAP);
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
