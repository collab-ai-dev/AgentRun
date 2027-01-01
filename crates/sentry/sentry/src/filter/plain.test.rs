use super::*;
use crate::filter::bpf::{ALLOW, Data, jumps_land_inside, run};

fn verdict(p: &[Insn], nr: u32, args: [u64; 6]) -> u32 {
    run(p, &Data::call(nr, 0x1234, args)).unwrap().verdict
}

#[test]
fn the_waiter_makes_its_six_calls_from_any_address_and_a_seventh_kills_it() {
    let p = waiter().unwrap();
    assert!(jumps_land_inside(&p));
    for n in WAITER_TABLE {
        assert_eq!(verdict(&p, n, [0; 6]), ALLOW);
        assert_eq!(
            run(&p, &Data::call(n, 0xffff_ffff_ff60_0000, [0; 6]))
                .unwrap()
                .verdict,
            ALLOW
        );
    }
    for n in [0u32, 2, 62, 101, 41, 9, 59, 126, 257] {
        assert_eq!(verdict(&p, n, [0; 6]), KILL_PROCESS, "{n}");
    }
    let mut d = Data::call(61, 0, [0; 6]);
    d.arch = 3;
    assert_eq!(run(&p, &d).unwrap().verdict, KILL_PROCESS);
}

#[test]
fn the_broker_builds_under_255_and_is_longer_with_a_namespace() {
    let plain = broker(false, true).unwrap();
    let with = broker(true, true).unwrap();
    assert!(
        plain.len() < 255 && with.len() < 255,
        "{} {}",
        plain.len(),
        with.len()
    );
    assert!(with.len() > plain.len());
    assert!(jumps_land_inside(&plain) && jumps_land_inside(&with));
    assert!(helper().unwrap().len() < plain.len());
    assert_eq!(
        verdict(&plain, 308, [0, 0x1000_0000, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&with, 308, [0, 0x1000_0000, 0, 0, 0, 0]), ALLOW);
    assert_eq!(verdict(&plain, 308, [0, 0x2_0000, 0, 0, 0, 0]), ALLOW);
    assert_eq!(fsmount_values().len(), 24);
    for v in fsmount_values() {
        assert_eq!(verdict(&plain, 432, [0, 0, u64::from(v), 0, 0, 0]), ALLOW);
    }
    assert_eq!(
        verdict(&plain, 432, [0, 0, 0x6 | 0x40, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&plain, 432, [0, 0, 0x2, 0, 0, 0]), KILL_PROCESS);
    assert_eq!(verdict(&plain, 428, [0, 0, 0x8_1001, 0, 0, 0]), ALLOW);
    assert_eq!(
        verdict(&plain, 428, [0, 0, 0x8_9001, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&plain, 166, [0, 0xA, 0, 0, 0, 0]), ALLOW);
    assert_eq!(verdict(&plain, 166, [0, 0x2, 0, 0, 0, 0]), KILL_PROCESS);
    assert_eq!(
        verdict(&plain, 165, [0; 6]),
        KILL_PROCESS,
        "no mount by path"
    );
}

#[test]
fn a_broker_that_makes_no_network_namespace_may_unshare_none() {
    let unshare = [0x4000_0000u64, 0, 0, 0, 0, 0];
    assert_eq!(verdict(&broker(false, true).unwrap(), 272, unshare), ALLOW);
    let none = broker(true, false).unwrap();
    assert_eq!(verdict(&none, 272, unshare), KILL_PROCESS);
    assert!(jumps_land_inside(&none));
}

#[test]
fn a_helper_makes_internet_and_route_sockets_only() {
    let p = helper().unwrap();
    for (f, t, pr) in [
        (2u64, 1u64, 0u64),
        (2, 1, 6),
        (2, 2, 17),
        (10, 1, 0),
        (10, 2, 0),
        (16, 3, 0),
        (16, 2, 0),
    ] {
        assert_eq!(
            verdict(&p, 41, [f, t | 0x8_0800, pr, 0, 0, 0]),
            ALLOW,
            "{f} {t} {pr}"
        );
    }
    for (f, t, pr) in [
        (1u64, 1u64, 0u64),
        (2, 3, 1),
        (2, 1, 132),
        (16, 3, 4),
        (17, 3, 0),
        (10, 2, 58),
    ] {
        assert_eq!(
            verdict(&p, 41, [f, t, pr, 0, 0, 0]),
            KILL_PROCESS,
            "{f} {t} {pr}"
        );
    }
}
