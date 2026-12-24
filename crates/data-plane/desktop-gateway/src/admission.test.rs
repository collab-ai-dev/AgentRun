use super::*;

fn pin(certificate: &[u8]) -> CertificatePin {
    CertificatePin::of_certificate(certificate)
}

fn sandbox(n: u8) -> SandboxId {
    SandboxId::parse(&format!(
        "ar1-t0a1b2c3-000000000000000000000000{n}-n0000001"
    ))
    .unwrap()
}

#[test]
fn one_client_has_a_share_of_the_places() {
    let of = Negotiators::new(5, 2);
    let one: IpAddr = "192.0.2.1".parse().unwrap();
    let held = [of.enter(Some(one)).unwrap(), of.enter(Some(one)).unwrap()];
    assert!(of.enter(Some(one)).is_none());
    // The same address, as a listener for both families writes it.
    assert!(
        of.enter(Some("::ffff:192.0.2.1".parse().unwrap()))
            .is_none()
    );
    let other = of.enter(Some("192.0.2.2".parse().unwrap())).unwrap();
    // Nobody named the clients of these: the places are their only bound.
    let unnamed = [of.enter(None).unwrap(), of.enter(None).unwrap()];
    assert_eq!(of.len(), 5);
    assert!(of.enter(Some("192.0.2.3".parse().unwrap())).is_none());
    drop((held, other, unnamed));
    assert_eq!(of.len(), 0);
    assert!(of.clients.lock().is_empty());
}

#[test]
fn a_host_has_one_share_over_all_its_addresses() {
    let of = Negotiators::new(8, 1);
    let _held = of.enter(Some("2001:db8::1".parse().unwrap())).unwrap();
    assert!(
        of.enter(Some("2001:db8::ffff:2".parse().unwrap()))
            .is_none()
    );
    assert!(of.enter(Some("2001:db8:0:1::1".parse().unwrap())).is_some());
}

#[test]
fn one_sandbox_has_a_share_of_the_sessions() {
    let of = Sessions::new(3, 2);
    let held = [
        of.admit(sandbox(1), pin(b"one")),
        of.admit(sandbox(1), pin(b"one")),
    ];
    assert!(held.iter().all(Result::is_ok));
    assert_eq!(
        of.admit(sandbox(1), pin(b"one")).unwrap_err(),
        Refusal::SandboxSessions
    );
    let _other = of.admit(sandbox(2), pin(b"one")).unwrap();
    assert_eq!(
        of.admit(sandbox(3), pin(b"one")).unwrap_err(),
        Refusal::Admission
    );
    drop(held);
    assert_eq!(of.len(), 1);
    assert_eq!(of.open.lock().by_sandbox.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn only_a_newer_session_of_the_same_desktop_replaces_one() {
    let of = Sessions::new(8, 8);
    let old = of.admit(sandbox(1), pin(b"one")).unwrap();
    old.relays();
    let _other_desktop = {
        let other = pin(b"another");
        let session = of.admit(sandbox(1), other).unwrap();
        session.relays();
        session
    };
    let new = of.admit(sandbox(1), pin(b"one")).unwrap();
    assert!(!old.is_replaced(), "the newer one has not got through");
    new.relays();
    assert!(old.is_replaced());
    assert!(!new.is_replaced());
    // An end long after has another reason.
    tokio::time::sleep(REPLACES).await;
    assert!(!old.is_replaced());
}
