use super::*;
use crate::testhost::World;

#[test]
fn each_kind_keeps_its_index_and_name() {
    let names: Vec<(usize, &str)> = RefusalKind::ALL
        .iter()
        .map(|k| (k.index(), k.name()))
        .collect();
    assert_eq!(
        names,
        [
            (0, "socket-filter"),
            (1, "reuseport-filter"),
            (2, "huge-shm"),
            (3, "huge-map"),
            (4, "memfd-flag"),
            (5, "received-socket"),
            (6, "route-read"),
            (7, "route-change"),
            (8, "route-group"),
            (9, "fast-open"),
            (10, "closed-feature"),
        ]
    );
}

#[test]
fn a_refusal_is_logged_first_once_and_counted_each_time() {
    let world = World::new();
    let mut ctx = world.context();
    ctx.call.nr = 9;
    assert_eq!(
        ctx.refuse(RefusalKind::HugeMap, Errno::ENOMEM),
        Errno::ENOMEM
    );
    assert_eq!(
        ctx.refuse(RefusalKind::HugeMap, Errno::EINVAL),
        Errno::EINVAL
    );
    assert_eq!(world.kernel.stats.refusals.kind(RefusalKind::HugeMap), 2);
    let logged = world.log.of("refused request");
    assert_eq!(logged.len(), 1);
    let fields: Vec<(&str, &str)> = logged[0]
        .fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let pid = ctx.process.id().to_string();
    assert_eq!(
        fields,
        [
            ("what", "huge-map"),
            ("nr", "9"),
            ("pid", pid.as_str()),
            ("errno", "12")
        ]
    );
}

#[test]
fn a_request_with_no_effect_counts_in_its_kind() {
    let world = World::new();
    let mut ctx = world.context();
    ctx.no_effect(RefusalKind::ReuseportFilter);
    ctx.no_effect(RefusalKind::ReuseportFilter);
    assert_eq!(
        world
            .kernel
            .stats
            .refusals
            .kind(RefusalKind::ReuseportFilter),
        2
    );
    assert_eq!(world.log.of("request with no effect").len(), 1);
    assert!(world.log.of("refused request").is_empty());
}

#[test]
fn refused_call_keys() {
    assert_eq!(refused_call_key(0), 0);
    assert_eq!(refused_call_key(1023), 1023);
    assert_eq!(refused_call_key(1024), 1024);
    assert_eq!(refused_call_key(u64::MAX), 1024);
    assert_eq!(Refusals::default().calls.len(), REFUSED_CALL_KEYS);
}
