use super::{AdmissionLimits, Admitted, Busy, ProviderAdmission};

fn limits() -> AdmissionLimits {
    AdmissionLimits {
        max_requests: 32,
        concurrency_limit: 8,
        background_percent: 50,
        max_buffered_bytes: 1 << 20,
        max_consumers: 3,
    }
}

fn place(admitted: Admitted) -> super::ServePlace {
    match admitted {
        Admitted::Place(place) => place,
        Admitted::Busy { reason, .. } => panic!("busy: {reason:?}"),
    }
}

fn busy(admitted: Admitted) -> (Busy, u32) {
    match admitted {
        Admitted::Busy { reason, granted } => (reason, granted),
        Admitted::Place(_) => panic!("admitted"),
    }
}

#[test]
fn a_lone_consumer_is_granted_every_serve() {
    let admission = ProviderAdmission::new(limits());
    assert_eq!(admission.granted("a"), 32);
    let first = place(admission.admit("a", false, 10));
    assert_eq!(first.granted(), 32);
    assert_eq!(admission.in_flight(), 1);
    drop(first);
    assert_eq!(admission.in_flight(), 0);
}

#[test]
fn the_share_divides_among_consumers_in_flight_but_never_below_the_floor() {
    let admission = ProviderAdmission::new(limits());
    let _a = place(admission.admit("a", false, 1));
    assert_eq!(
        admission.granted("b"),
        16,
        "two consumers with the asking one"
    );
    let _b = place(admission.admit("b", false, 1));
    assert_eq!(admission.granted("c"), 10);
    let mut held = Vec::new();
    for _ in 0..15 {
        held.push(place(admission.admit("b", false, 1)));
    }
    assert_eq!(held.len(), 15, "b holds its share of 16");
    let (reason, granted) = busy(admission.admit("b", false, 1));
    assert_eq!(reason, Busy::Share);
    assert_eq!(granted, 16);
}

#[test]
fn serves_buffers_and_background_are_bounded() {
    let admission = ProviderAdmission::new(limits());
    let big = place(admission.admit("a", false, 1 << 20));
    assert_eq!(busy(admission.admit("a", false, 1)).0, Busy::Buffer);
    drop(big);
    let mut background = Vec::new();
    for _ in 0..16 {
        background.push(place(admission.admit("a", true, 1)));
    }
    assert_eq!(busy(admission.admit("a", true, 1)).0, Busy::Background);
    let mut foreground = Vec::new();
    for _ in 0..16 {
        foreground.push(place(admission.admit("a", false, 1)));
    }
    assert_eq!(busy(admission.admit("a", false, 1)).0, Busy::Share);
    assert_eq!(admission.in_flight(), 32);
}

#[test]
fn a_leaving_provider_serves_and_asks_for_no_reader() {
    let admission = ProviderAdmission::new(limits());
    assert!(!admission.room().2);
    admission.set_leaving(true);
    assert!(admission.room().2, "no hint is to name it");
    drop(place(admission.admit("a", false, 1)));
    admission.set_leaving(false);
    assert!(!admission.room().2);
}

#[test]
fn a_draining_provider_grants_nothing() {
    let admission = ProviderAdmission::new(limits());
    admission.set_draining(true);
    let (reason, granted) = busy(admission.admit("a", false, 1));
    assert_eq!(reason, Busy::Draining);
    assert_eq!(granted, 0);
    admission.set_draining(false);
    drop(place(admission.admit("a", false, 1)));
}

#[test]
fn tracked_consumers_are_bounded() {
    let admission = ProviderAdmission::new(limits());
    let _held: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .map(|c| place(admission.admit(c, false, 1)))
        .collect();
    assert_eq!(busy(admission.admit("d", false, 1)).0, Busy::Consumers);
}
