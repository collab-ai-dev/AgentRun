use super::*;

#[test]
fn the_reserve_is_an_eighth_at_least_256() {
    assert_eq!(
        HostRoom {
            limit: 8192,
            count: 0
        }
        .reserve(),
        1024
    );
    assert_eq!(
        HostRoom {
            limit: 1024,
            count: 0
        }
        .reserve(),
        256
    );
}

#[test]
fn the_room_is_low_within_64_of_the_limit() {
    assert!(
        !HostRoom {
            limit: 8192,
            count: 8127
        }
        .is_low()
    );
    assert!(
        HostRoom {
            limit: 8192,
            count: 8128
        }
        .is_low()
    );
    assert!(
        HostRoom {
            limit: 10,
            count: 0
        }
        .is_low()
    );
}

#[test]
fn a_refill_leaves_the_reserve() {
    let room = |count| HostRoom { limit: 8192, count };
    assert!(room(7167).refill_allowed());
    assert!(!room(7168).refill_allowed());
    assert!(!room(6143).near_limit());
    assert!(room(6144).near_limit());
}

#[test]
fn warnings_name_a_small_limit_and_a_large_stock() {
    assert!(
        HostRoom {
            limit: 8192,
            count: 0
        }
        .warnings(4096)
        .is_empty()
    );
    assert_eq!(
        HostRoom {
            limit: 4096,
            count: 0
        }
        .warnings(4096)
        .len(),
        2
    );
}

#[test]
fn the_limit_and_count_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let limit = dir.path().join("ublks_max");
    std::fs::write(&limit, "8192\n").unwrap();
    assert_eq!(read_limit(&limit).unwrap(), 8192);
    std::fs::write(&limit, "many\n").unwrap();
    assert!(read_limit(&limit).is_err());
    std::fs::create_dir(dir.path().join("ublkc0")).unwrap();
    std::fs::create_dir(dir.path().join("ublkc7")).unwrap();
    assert_eq!(count_devices(dir.path()).unwrap(), 2);
}
