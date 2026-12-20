use std::sync::Arc;

use super::*;
use crate::testhost::TestHost;

fn host() -> Arc<dyn Host> {
    Arc::new(TestHost::new())
}

#[test]
fn a_watch_sees_each_change_once() {
    let host = host();
    let source = Arc::new(ChangeSource::default());
    source.changed();
    let w = source.watch(&host);
    assert!(!w.pending());
    assert!(!w.take());
    source.changed();
    assert!(w.pending());
    assert!(w.take());
    assert!(!w.take());
}

#[test]
fn every_watch_hears_a_change_and_its_eventfd_reads_until_taken() {
    let host = host();
    let source = Arc::new(ChangeSource::default());
    let a = source.watch(&host);
    let b = source.watch(&host);
    let fd = a.eventfd().unwrap_or(-1);
    let mut buf = [0u8; 8];
    assert_eq!(host.read(fd, &mut buf), Err(crate::platform::Errno::EAGAIN));
    source.changed();
    assert!(a.pending() && b.pending());
    assert!(a.take());
    assert_eq!(host.read(fd, &mut buf), Err(crate::platform::Errno::EAGAIN));
    // An eventfd made after a change it has not taken is ready at once.
    let late = b.eventfd().unwrap_or(-1);
    assert_eq!(host.read(late, &mut buf), Ok(8));
}

#[test]
fn a_dropped_watch_leaves_the_list() {
    let host = host();
    let source = Arc::new(ChangeSource::default());
    drop(source.watch(&host));
    source.changed();
    assert!(source.watches.lock().is_empty());
}

#[test]
fn watches_that_went_leave_a_source_that_never_changes() {
    let host = host();
    let source = Arc::new(ChangeSource::default());
    let kept: Vec<Arc<ChangeWatch>> = (0..5).map(|_| source.watch(&host)).collect();
    for _ in 0..100_000 {
        drop(source.watch(&host));
    }
    assert!(source.watches.lock().len() <= 64);
    source.changed();
    assert!(kept.iter().all(|w| w.take()));
    assert_eq!(source.watches.lock().len(), 5);
    let more: Vec<Arc<ChangeWatch>> = (0..1000).map(|_| source.watch(&host)).collect();
    assert_eq!(source.watches.lock().len(), 1005);
    source.changed();
    assert!(more.iter().all(|w| w.take()));
    assert_eq!(source.watches.lock().len(), 1005);
    drop(more);
}
