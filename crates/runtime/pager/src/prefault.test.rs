use std::io::Write;
use std::thread;
use std::time::Duration;

use super::*;
use crate::chain::tests::layered;

#[test]
fn the_limit_leaves_half_the_tags() {
    let defaults = PrefaultLimit::new(32, 4, 64, 256 << 10, 32);
    assert_eq!(defaults.per_device, 32);
    assert_eq!(PrefaultLimit::new(8, 4, 64, 256 << 10, 32).per_device, 8);
    // 4 queues of 64 tags, 256 KiB: 128 tags over 4 transfers a read.
    assert_eq!(PrefaultLimit::new(64, 4, 64, 256 << 10, 32).per_device, 32);
    assert_eq!(PrefaultLimit::new(64, 1, 2, 4096, 0).per_device, 1);
    assert_eq!(PrefaultLimit::new(64, 1, 2, 4096, 0).per_node, 1);
}

#[test]
fn reads_follow_the_plan_through_the_packing() {
    let part = layered().window(1, 1).unwrap();
    let packed = crate::source::PackedRanges::of(&part);
    // Pages 2..4 and 5 of the image are device pages 0..2 and 2.
    let reads = prefault_reads(&[5..6, 0..4], Some(&packed));
    assert_eq!(reads, vec![2 * 4096..3 * 4096, 0..2 * 4096]);
    let whole = prefault_reads(std::slice::from_ref(&(0..600)), None);
    assert_eq!(whole.len(), 3);
    assert_eq!(whole[0], 0..1 << 20);
    assert_eq!(whole[2], 2 << 20..600 * 4096);
}

#[test]
fn permits_bound_and_queue_in_order() {
    let permits = FairPermits::new(2);
    let a = permits.acquire();
    let _b = permits.acquire();
    assert_eq!(permits.in_use(), 2);
    let waiter = {
        let permits = Arc::clone(&permits);
        thread::spawn(move || {
            let _c = permits.acquire();
        })
    };
    thread::sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished());
    drop(a);
    waiter.join().unwrap();
}

#[test]
fn a_read_fills_from_the_device() {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&vec![7u8; 3 << 20]).unwrap();
    let (node, device) = (FairPermits::new(32), FairPermits::new(8));
    prefault_read(&file, 0..1 << 20, &node, &device).unwrap();
    prefault_read(&file, 2 << 20..3 << 20, &node, &device).unwrap();
    assert!(prefault_read(&file, 3 << 20..4 << 20, &node, &device).is_err());
    assert_eq!(node.in_use(), 0);
}
