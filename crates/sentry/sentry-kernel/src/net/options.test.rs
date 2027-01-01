use std::collections::HashSet;

use super::*;

#[test]
fn the_table_has_115_rows_each_pair_once() {
    let pairs: HashSet<(i32, i32)> = TABLE.iter().map(|&(l, n, _)| (l, n)).collect();
    assert_eq!(pairs.len(), 115);
    let by = |level| TABLE.iter().filter(|r| r.0 == level).count();
    assert_eq!(by(SOL_SOCKET), 35);
    assert_eq!(by(IPPROTO_TCP), 16);
    assert_eq!(by(IPPROTO_IP), 28);
    assert_eq!(by(IPPROTO_IPV6), 25);
    assert_eq!(by(SOL_NETLINK), 9);
    assert_eq!(by(IPPROTO_UDP), 2);
    assert_eq!(size_of(SOL_SOCKET, 20), Some(16));
    assert_eq!(size_of(IPPROTO_TCP, 11), Some(512));
    assert_eq!(size_of(SOL_NETLINK, 9), Some(1024));
    assert_eq!(size_of(IPPROTO_IP, 46), Some(264));
    // Off the table: SO_PEERCRED, SO_ATTACH_FILTER, UDP_CORK, IPV6_MTU, TCP_MD5SIG, and the two
    // of Fast Open.
    let off = [
        (1, 17),
        (1, 26),
        (17, 1),
        (41, 24),
        (6, 14),
        (6, 23),
        (6, 30),
    ];
    for (l, n) in off {
        assert_eq!(size_of(l, n), None);
    }
    // No option that needs CAP_NET_ADMIN is in the table.
    assert!(NEEDS_ADMIN.iter().all(|&(l, n)| size_of(l, n).is_none()));
}

#[test]
fn the_filter_lists_are_ascending_and_hold_the_sentrys_own() {
    for call in [Call::Get, Call::Set] {
        let lists = filter_pairs(call, &Features::default());
        let levels: Vec<i32> = lists.iter().map(|(l, _)| *l).collect();
        assert_eq!(levels, vec![0, 1, 6, 17, 41, 270]);
        for (_, names) in &lists {
            assert!(names.windows(2).all(|w| w[0] < w[1]));
        }
        let count: usize = lists.iter().map(|(_, n)| n.len()).sum();
        let sol: &Vec<i32> = &lists[1].1;
        match call {
            Call::Get => {
                assert_eq!(count, 116);
                assert!(sol.contains(&17));
            }
            Call::Set => {
                assert_eq!(count, 115);
                assert!(!sol.contains(&17));
            }
        }
    }
}
