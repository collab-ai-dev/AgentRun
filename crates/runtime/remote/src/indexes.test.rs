use super::*;
use crate::testkit::disk_chain;

/// A chain's canonical document, and its own.
fn chain() -> (String, DiskChainDocument) {
    let (text, _) = disk_chain(4 << 20, &[]);
    let document = DiskChainDocument::decode(text.as_bytes()).unwrap();
    let document = document.document().clone();
    (text, document)
}

#[test]
fn a_chain_above_the_whole_room_is_refused_for_good_before_anything_is_asked() {
    let (text, document) = chain();
    let wanted = open_bytes(&document);
    let indexes = ChainIndexes::of(wanted - 1);
    let refused = crate::chains::open_disk_kept_with(
        &text,
        None,
        None,
        &indexes,
        |_| panic!("the bootstrap was asked for"),
        |_| -> Vec<u8> { panic!("a layer was asked for") },
    );
    let (reason, retryable) = refused.unwrap_err().refusal();
    assert!(!retryable);
    assert!(reason.contains(&wanted.to_string()), "{reason}");
    assert!(reason.contains(&(wanted - 1).to_string()), "{reason}");
    assert!(reason.contains("remote.chain_index_mib"), "{reason}");
    assert_eq!(indexes.0.taken.lock().opening, 0);
}

#[test]
fn an_open_chain_keeps_its_index_and_gives_it_back_with_its_backing() {
    let (_, document) = chain();
    let wanted = open_bytes(&document);
    let indexes = ChainIndexes::waiting(wanted + 10, Duration::from_secs(60));
    let small = indexes.to_open(&document).unwrap().opened(10);
    let large = indexes.to_open(&document).unwrap().opened(20);
    // No open runs that could give anything back: it is told at once.
    let began = Instant::now();
    let (reason, retryable) = indexes.to_open(&document).unwrap_err().refusal();
    assert!(retryable, "{reason}");
    assert!(reason.contains("open chains hold 30"), "{reason}");
    assert!(began.elapsed() < Duration::from_secs(30));
    drop(large);
    let opening = indexes.to_open(&document).unwrap();
    assert_eq!(indexes.0.taken.lock().opening, wanted);
    // An open that failed keeps nothing.
    drop(opening);
    drop(small);
    let taken = indexes.0.taken.lock();
    assert_eq!((taken.open, taken.opening), (0, 0));
}

#[test]
fn an_open_waits_for_the_one_before_it_and_no_longer_than_its_time() {
    let (_, document) = chain();
    let wanted = open_bytes(&document);
    let indexes = ChainIndexes::waiting(wanted + 10, Duration::from_secs(60));
    let first = indexes.to_open(&document).unwrap();
    std::thread::scope(|scope| {
        let second = scope.spawn(|| indexes.to_open(&document).unwrap().opened(3));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!second.is_finished(), "the first may still hold it all");
        let first = first.opened(10);
        let second = second.join().unwrap();
        assert_eq!(indexes.0.taken.lock().open, 13);
        drop((first, second));
    });

    let indexes = ChainIndexes::waiting(wanted, Duration::from_millis(20));
    let _first = indexes.to_open(&document).unwrap();
    let (reason, retryable) = indexes.to_open(&document).unwrap_err().refusal();
    assert!(retryable, "{reason}");
}
