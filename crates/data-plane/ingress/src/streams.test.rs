use super::*;

#[test]
fn only_the_tunnels_of_the_named_owner_end() {
    let streams = Arc::new(OwnerStreams::default());
    let (a, b) = (Arc::from("http://a"), Arc::from("http://b"));
    let stops: Vec<_> = (0..3).map(|_| CancellationToken::new()).collect();
    let first = streams.open(&a, stops[0].clone());
    let second = streams.open(&a, stops[1].clone());
    let other = streams.open(&b, stops[2].clone());
    drop(first);
    assert_eq!(streams.end("http://a"), 1);
    let ended: Vec<_> = stops.iter().map(CancellationToken::is_cancelled).collect();
    assert_eq!(ended, [false, true, false]);
    // The owner came back with a tunnel of its own; one that ended before does not touch it.
    let third = streams.open(&a, CancellationToken::new());
    let _fourth = streams.open(&a, CancellationToken::new());
    drop(second);
    drop(other);
    assert_eq!(streams.origins(), [Arc::clone(&a)]);
    drop(third);
    assert_eq!(streams.end("http://a"), 1);
    assert!(streams.origins().is_empty());
}
