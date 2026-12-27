use super::*;

#[test]
fn an_advertisement_names_the_resolver_and_nothing_else() {
    let resolver = "2606:2800::53".parse::<Ipv6Addr>().unwrap();
    let message = advertisement(resolver);
    // Type, code, sum; hop limit, flags, router lifetime; reachable and retransmission times.
    let header = [134, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(message[..16], header);
    assert_eq!(message[16..24], [25, 3, 0, 0, 255, 255, 255, 255]);
    assert_eq!(message[24..], resolver.octets());
}

#[test]
fn only_a_solicitation_from_the_link_to_every_router_is_one() {
    let solicitation = [133, 0, 1, 2, 0, 0, 0, 0];
    let to = |to: Ipv6Addr, hops, message: &[u8]| is_solicitation(to.into(), hops, message);
    assert!(to(ALL_ROUTERS, 255, &solicitation));
    assert!(!to(ALL_NODES, 255, &solicitation));
    assert!(!to(ALL_ROUTERS, 254, &solicitation));
    assert!(!to(ALL_ROUTERS, 255, &solicitation[..7]));
    assert!(!to(ALL_ROUTERS, 255, &[128, 0, 1, 2, 0, 0, 0, 0]));
}

#[test]
fn a_guest_is_answered_once_a_second() {
    let mut answers = Answers::default();
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let taken = [0, 1, 999, 1_000, 1_500, 2_000].map(|millis| answers.take(at(millis)));
    assert_eq!(taken, [true, false, false, true, false, true]);
}
