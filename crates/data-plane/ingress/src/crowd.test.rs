use tokio_util::sync::CancellationToken;

use super::*;

fn connection(crowd: &Crowd, address: &str) -> (Arc<Presence>, Place) {
    let presence = Arc::new(Presence::new(CancellationToken::new()));
    let place = crowd.enter(address.parse().unwrap(), &presence).unwrap();
    (presence, place)
}

fn ended(connections: &[(Arc<Presence>, Place)]) -> Vec<usize> {
    let ended =
        |(_, (presence, _)): &(usize, &(Arc<Presence>, Place))| presence.stop().is_cancelled();
    let numbered = connections.iter().enumerate();
    numbered.filter(ended).map(|(n, _)| n).collect()
}

#[tokio::test(start_paused = true)]
async fn one_more_ends_the_oldest_that_asks_for_nothing() {
    let crowd = Crowd::new(3);
    let mut held: Vec<_> = (0..2).map(|_| connection(&crowd, "192.0.2.1")).collect();
    let other = connection(&crowd, "192.0.2.2");
    held.push(connection(&crowd, "192.0.2.1"));
    assert_eq!(ended(&held), [0; 0]);
    // The oldest one has a request in hand, so the next one goes.
    held[0].0.opened();
    held.push(connection(&crowd, "192.0.2.1"));
    assert_eq!(ended(&held), [1]);
    assert_eq!(crowd.connections(), 4);
    assert!(!other.0.stop().is_cancelled());
    // Every one of them has: the new one goes itself.
    held[2].0.opened();
    held[3].0.opened();
    held.push(connection(&crowd, "192.0.2.1"));
    assert_eq!(ended(&held), [1, 4]);
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_showed_a_ticket_counts_no_more() {
    let crowd = Crowd::new(1);
    let held: Vec<_> = (0..20)
        .map(|_| {
            let held = connection(&crowd, "2001:db8::1");
            crowd.leave(held.1);
            held
        })
        .collect();
    assert_eq!(ended(&held), [0; 0]);
    assert_eq!(crowd.connections(), 0);
}

#[test]
fn a_client_is_an_address_or_a_network_of_64_bits() {
    let same = |a: &str, b: &str| client_of(a.parse().unwrap()) == client_of(b.parse().unwrap());
    assert!(same("192.0.2.1", "::ffff:192.0.2.1"));
    assert!(!same("192.0.2.1", "192.0.2.2"));
    assert!(same("2001:db8::1", "2001:db8::ffff:0:0:1"));
    assert!(!same("2001:db8::1", "2001:db8:0:1::1"));
}

#[tokio::test(start_paused = true)]
async fn without_a_bound_nothing_is_kept() {
    let crowd = Crowd::new(0);
    let presence = Arc::new(Presence::new(CancellationToken::new()));
    assert!(
        crowd
            .enter("192.0.2.1".parse().unwrap(), &presence)
            .is_none()
    );
    assert_eq!(crowd.connections(), 0);
}
