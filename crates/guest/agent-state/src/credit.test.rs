use super::*;

#[test]
fn an_upload_is_credited_its_window_ahead_of_what_is_written() {
    let mut credit = UploadCredit::new(100);
    assert_eq!((credit.received(), credit.granted()), (0, 100));
    assert_eq!(credit.receive(0, 60), Ok(0));
    assert_eq!((credit.received(), credit.granted()), (60, 100));
    credit.wrote(40);
    assert_eq!(credit.granted(), 140);
    // No more than what was received can be written.
    credit.wrote(1000);
    assert_eq!(credit.granted(), 160);
}

#[test]
fn a_frame_past_the_credit_or_after_a_gap_breaks_the_upload() {
    let mut credit = UploadCredit::new(10);
    assert_eq!(
        credit.receive(0, 11),
        Err(CreditError::PastCredit { credit: 10 })
    );
    assert_eq!(credit.receive(1, 2), Err(CreditError::Gap { received: 0 }));
    assert_eq!(credit.receive(0, 4), Ok(0));
    // A resend of bytes already received is skipped.
    assert_eq!(credit.receive(2, 4), Ok(2));
    assert_eq!(credit.received(), 6);
    assert_eq!(credit.receive(0, 2), Ok(2));
}

#[test]
fn a_download_sends_only_within_the_hosts_credit() {
    let mut credit = DownloadCredit::new(10, 1000, 100);
    assert_eq!(credit.granted(), 110);
    assert_eq!(credit.sendable(64), 64);
    credit.sent_bytes(64);
    assert_eq!(credit.sendable(64), 36);
    credit.sent_bytes(36);
    assert_eq!(credit.sendable(64), 0);
    credit.grant(50);
    assert_eq!(credit.granted(), 110);
    credit.grant(2000);
    assert_eq!(credit.sendable(10_000), 890);
    credit.truncate(500);
    assert_eq!(credit.sendable(10_000), 390);
    credit.sent_bytes(10_000);
    assert!(credit.done());
    assert_eq!(credit.sent(), 500);
}

const INPUT: InputLimits = InputLimits {
    floor: 16,
    max: 128,
};

#[test]
fn a_process_that_does_not_read_holds_its_floor_alone() {
    let pool = ByteBudget::new(1000);
    let credit = InputCredit::new(INPUT);
    assert_eq!((credit.granted(), pool.used()), (16, 0));
}

#[test]
fn a_client_that_uses_all_its_credit_is_given_twice_the_window() {
    let pool = ByteBudget::new(1000);
    let mut credit = InputCredit::new(INPUT);
    let mut seen = Vec::new();
    for _ in 0..5 {
        let at = credit.granted();
        let read = at - credit.written;
        assert!(credit.wrote(read, at, &pool));
        seen.push(credit.granted() - at);
    }
    assert_eq!(seen, [32, 64, 128, 128, 128]);
    assert_eq!(pool.used(), 112);
    // One that sends little keeps its credit, and the pool gets back what the window leaves.
    let at = credit.granted() - 128;
    assert!(!credit.wrote(10, at + 10, &pool));
    assert_eq!(pool.used(), 102);
    credit.release(&pool);
    assert_eq!(pool.used(), 0);
    assert!(!credit.wrote(1, 1000, &pool));
}

#[test]
fn an_empty_pool_slows_an_input_and_never_stops_it() {
    let pool = ByteBudget::new(0);
    let mut credit = InputCredit::new(INPUT);
    for turn in 1..20 {
        assert!(credit.wrote(16, credit.granted(), &pool));
        assert_eq!(credit.granted(), 16 * (turn + 1));
    }
}

#[test]
fn a_client_of_no_credit_is_granted_what_it_sent_as_far_as_the_process_may_hold() {
    let pool = ByteBudget::new(1000);
    let mut credit = InputCredit::new(INPUT);
    credit.sent_past(100, &pool);
    assert_eq!((credit.granted(), pool.used()), (100, 84));
    credit.sent_past(4000, &pool);
    assert_eq!((credit.granted(), pool.used()), (128, 112));
    let short = ByteBudget::new(4);
    let mut credit = InputCredit::new(INPUT);
    credit.sent_past(100, &short);
    assert_eq!((credit.granted(), short.used()), (20, 4));
}

#[test]
fn the_end_of_the_input_gives_back_what_no_queued_byte_uses() {
    let pool = ByteBudget::new(1000);
    let mut credit = InputCredit::new(INPUT);
    credit.wrote(16, 16, &pool);
    credit.wrote(32, 48, &pool);
    let sent = credit.granted() - 24;
    assert_eq!(pool.used(), 48);
    credit.ended(sent, &pool);
    assert_eq!(pool.used(), 24);
    assert!(!credit.wrote(40, sent, &pool));
    assert_eq!(pool.used(), 0);
}
