use super::*;

const PEER: Option<IpAddr> = Some(IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 7)));

#[test]
fn an_object_is_what_stands_for_the_parameters() {
    let of = |matched, path| {
        Object::of(matched, path).map(|object| format!("{} {}", object.kind, object.id))
    };
    let cases = [
        (
            "/v1/sandboxes/{id}",
            "/v1/sandboxes/ar1-a",
            "sandboxes ar1-a",
        ),
        (
            "/v1/sandboxes/{id}/network-policy",
            "/v1/sandboxes/ar1-a/network-policy",
            "sandboxes ar1-a",
        ),
        (
            "/v1/templates/{owner}/{name}/startup",
            "/v1/templates/acme/py%203/startup",
            "templates acme/py%203",
        ),
        (
            "/v1/network-policies/{policy_id}/versions/{version}/revoke",
            "/v1/network-policies/p/versions/2/revoke",
            "network-policies p/2",
        ),
    ];
    for (matched, path, object) in cases {
        assert_eq!(of(matched, path).as_deref(), Some(object));
    }
    assert_eq!(of("/v1/sandboxes", "/v1/sandboxes"), None);
    let mut verb = Object::of("/v1/sandboxes/{id}", "/v1/sandboxes/ar1-a:pause").unwrap();
    assert_eq!(verb.take_verb().as_deref(), Some(":pause"));
    assert_eq!(verb.id, "ar1-a");
    assert_eq!(verb.take_verb(), None);
    // What a client writes into a path does not make a line longer than a line is.
    let long = format!("/v1/sandboxes/{}é", "a".repeat(OBJECT_MAX - 1));
    let long = Object::of("/v1/sandboxes/{id}", &long).unwrap();
    assert_eq!(long.id.len(), OBJECT_MAX - 1);
}

#[test]
fn ten_refusals_of_one_client_and_code_are_written_in_a_minute() {
    let mut refusals = Refusals::default();
    let minute = 60_000;
    let code = PublicCode::Unauthenticated;
    for _ in 0..REFUSALS {
        assert_eq!(refusals.take(minute, PEER, code), Some(0));
    }
    for _ in 0..90 {
        assert_eq!(refusals.take(minute + 59_999, PEER, code), None);
    }
    // Another code, and another client, are refusals of their own.
    assert_eq!(refusals.take(minute, PEER, PublicCode::Forbidden), Some(90));
    assert_eq!(refusals.take(minute, None, code), Some(0));
    assert_eq!(refusals.take(2 * minute, PEER, code), Some(0));
}

#[test]
fn a_scan_from_many_addresses_takes_a_bounded_memory() {
    let mut refusals = Refusals::default();
    for n in 0..20_000_u32 {
        let peer = Some(IpAddr::V4(n.into()));
        refusals.take(60_000, peer, PublicCode::Unauthenticated);
    }
    assert_eq!(refusals.seen.len(), CLIENTS_MAX);
    assert_eq!(refusals.held_back, 20_000 - CLIENTS_MAX as u64);
}
