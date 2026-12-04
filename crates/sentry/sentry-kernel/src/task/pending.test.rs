use super::*;

fn sig(signo: u32, value: u64) -> SigInfo {
    SigInfo {
        signo,
        value,
        ..SigInfo::default()
    }
}

#[test]
fn a_standard_signal_coalesces() {
    let p = Pending::new();
    assert_eq!(p.push(sig(10, 1), 0, false), Ok(true));
    assert_eq!(p.push(sig(10, 2), 0, false), Ok(false));
    assert_eq!(p.len(), 1);
    assert_eq!(p.set(), bit(10));
    assert_eq!(p.take(0).map(|i| i.value), Some(1));
    assert!(p.is_empty());
    assert_eq!(p.take(0), None);
}

#[test]
fn a_standard_signal_is_pending_whatever_the_queue_holds() {
    let p = Pending::new();
    for v in 0..4 {
        assert_eq!(p.push(sig(40, v), 4, false), Ok(true));
    }
    assert_eq!(p.push(sig(40, 9), 4, false), Err(Errno::EAGAIN));
    assert_eq!(p.push(sig(2, 0), 4, false), Ok(true));
    // A timer's signal always queues.
    assert_eq!(p.push(sig(41, 0), 4, true), Ok(true));
    assert_eq!(p.len(), 6);
}

#[test]
fn the_real_time_bound_is_at_most_16384() {
    let p = Pending::new();
    for v in 0..RT_QUEUE_MAX {
        assert_eq!(p.push(sig(33, v), u64::MAX, false), Ok(true));
    }
    assert_eq!(p.push(sig(33, 0), u64::MAX, false), Err(Errno::EAGAIN));
}

#[test]
fn a_take_answers_the_lowest_ready_and_clears_only_the_last_entry() {
    let p = Pending::new();
    for (s, v) in [(40, 1), (12, 2), (40, 3), (5, 4)] {
        let _ = p.push(sig(s, v), 100, false);
    }
    // Signal 5 is blocked: 12 is the lowest ready.
    assert_eq!(p.take(bit(5)).map(|i| (i.signo, i.value)), Some((12, 2)));
    assert_eq!(p.take(bit(5)).map(|i| (i.signo, i.value)), Some((40, 1)));
    assert!(p.has(40), "an entry of 40 is left");
    assert_eq!(p.take(bit(5)).map(|i| (i.signo, i.value)), Some((40, 3)));
    assert!(!p.has(40));
    assert_eq!(p.take(bit(5)), None);
    assert_eq!(p.set(), bit(5));
    assert_eq!(p.take_signal(5).map(|i| i.value), Some(4));
}

#[test]
fn discard_and_bounds() {
    let p = Pending::new();
    let _ = p.push(sig(33, 0), 1, false);
    let _ = p.push(sig(9, 0), 1, false);
    p.discard(bit(33));
    assert_eq!(p.set(), bit(9));
    // The real-time room is free again.
    assert_eq!(p.push(sig(34, 0), 1, false), Ok(true));
    assert_eq!(p.push(sig(0, 0), 1, false), Err(Errno::EINVAL));
    assert_eq!(p.push(sig(65, 0), 1, false), Err(Errno::EINVAL));
    assert_eq!(bit(64), 1 << 63);
}
