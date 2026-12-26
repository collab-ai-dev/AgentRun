use super::*;

const HOUR: Duration = Duration::from_secs(3_600);

fn peer(name: &str) -> Authority {
    name.parse().unwrap()
}

#[test]
fn ages_spread_a_tenth_either_way() {
    let ages = Ages::new(HOUR);
    let drawn: Vec<Duration> = (0..1_000).map(|_| ages.draw()).collect();
    let (least, most) = (drawn.iter().min().unwrap(), drawn.iter().max().unwrap());
    assert!(
        *least >= HOUR * 9 / 10 && *least < HOUR * 92 / 100,
        "{least:?}"
    );
    assert!(
        *most <= HOUR * 11 / 10 && *most > HOUR * 108 / 100,
        "{most:?}"
    );
    // No age is without an end, however long.
    assert!(Ages::new(Duration::MAX).draw() > HOUR);
}

#[tokio::test(start_paused = true)]
async fn a_connection_marks_its_peer_once_at_its_age_and_never_after_its_end() {
    let ages = Ages::new(HOUR);
    let kept = ages.time(peer("node-a:2672"));
    let ended = ages.time(peer("node-b:2672"));
    tokio::time::sleep(HOUR * 8 / 10).await;
    assert_eq!(ages.old.load(Ordering::Relaxed), 0);
    drop(ended);
    tokio::time::sleep(HOUR).await;
    assert!(!ages.take(&peer("node-b:2672")));
    assert!(ages.take(&peer("node-a:2672")));
    assert!(!ages.take(&peer("node-a:2672")));
    assert_eq!(ages.old.load(Ordering::Relaxed), 0);
    drop(kept);
}

#[tokio::test(start_paused = true)]
async fn a_request_that_ends_without_a_connection_leaves_the_mark() {
    let ages = Ages::new(HOUR);
    ages.mark(peer("node-a:2672"));
    let mut other = Request::get("https://node-b:2672/livez").body(()).unwrap();
    ages.watch(&mut other);
    assert_eq!(ages.old.load(Ordering::Relaxed), 1);

    let mut request = Request::get("https://node-a:2672/livez").body(()).unwrap();
    ages.watch(&mut request);
    assert_eq!(ages.old.load(Ordering::Relaxed), 0);
    drop(request);
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert!(ages.take(&peer("node-a:2672")));
}
