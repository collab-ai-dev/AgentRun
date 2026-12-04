use super::*;

#[test]
fn an_upload_is_credited_its_window_ahead_of_what_is_written() {
    let budget = ByteBudget::new(1000);
    let mut credit = UploadCredit::new(0, 100);
    assert_eq!(credit.granted(), 0);
    assert!(credit.grant(&budget));
    assert_eq!(credit.granted(), 100);
    assert!(!credit.grant(&budget));
    assert_eq!(credit.receive(0, 60), Ok(0));
    assert_eq!(credit.queued(), 60);
    credit.wrote(60, &budget);
    assert_eq!(budget.used(), 40);
    assert!(credit.grant(&budget));
    assert_eq!(credit.granted(), 160);
    assert_eq!(budget.used(), 100);
}

#[test]
fn a_frame_past_the_credit_or_after_a_gap_breaks_the_upload() {
    let budget = ByteBudget::new(1000);
    let mut credit = UploadCredit::new(0, 10);
    credit.grant(&budget);
    assert_eq!(
        credit.receive(0, 11),
        Err(CreditError::PastCredit { credit: 10 })
    );
    assert_eq!(credit.receive(1, 2), Err(CreditError::Gap { received: 0 }));
    assert_eq!(credit.receive(0, 4), Ok(0));
    // A resend of bytes already received is skipped.
    assert_eq!(credit.receive(2, 4), Ok(2));
    assert_eq!(credit.received(), 6);
}

#[test]
fn the_budget_of_unwritten_credit_bounds_every_upload() {
    let budget = ByteBudget::new(150);
    let mut a = UploadCredit::new(0, 100);
    let mut b = UploadCredit::new(0, 100);
    a.grant(&budget);
    b.grant(&budget);
    assert_eq!((a.granted(), b.granted()), (100, 50));
    assert!(!b.grant(&budget));
    a.receive(0, 100).unwrap();
    a.wrote(100, &budget);
    assert!(b.grant(&budget));
    assert_eq!(b.granted(), 100);
    a.release(&budget);
    b.release(&budget);
    assert_eq!(budget.used(), 0);
}

#[test]
fn a_taken_over_upload_starts_from_the_bytes_held() {
    let budget = ByteBudget::new(1000);
    let mut credit = UploadCredit::new(500, 100);
    credit.grant(&budget);
    assert_eq!(credit.granted(), 600);
    assert_eq!(credit.written(), 500);
    assert_eq!(credit.receive(500, 10), Ok(0));
    credit.wrote(1000, &budget);
    assert_eq!(credit.written(), 510);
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
