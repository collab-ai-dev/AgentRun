use super::*;

fn thread(tid: i32, progress: u64, in_app: bool, waiting: bool) -> ThreadLook {
    ThreadLook {
        info: ThreadInfo {
            pid: 2,
            tid,
            host_tid: 100 + tid,
            comm: "sh".into(),
            in_application: in_app,
            waiting,
            call: Some(0),
            enters: 1,
        },
        progress,
        args: Some([9, 0, 0x7f12_a000]),
    }
}

#[test]
fn a_thread_whose_word_stays_is_stuck_once_and_listed_at_every_check() {
    let w = Watchdog::new(Duration::from_secs(10));
    let t0 = Instant::now();
    let list = [
        thread(2, 5 << 32, false, false),
        thread(3, 1, true, false),
        thread(4, 1, false, true),
    ];
    assert!(!w.check(Some(&list), &[], 0, t0).any());
    let f = w.check(Some(&list), &[], 0, t0 + Duration::from_secs(10));
    assert_eq!(f.threads.len(), 1);
    assert_eq!(f.threads[0].0.info.tid, 2);
    assert_eq!(f.new_count(), 1);
    let again = w.check(Some(&list), &[], 0, t0 + Duration::from_secs(20));
    assert_eq!(again.threads.len(), 1, "every check lists every stuck item");
    assert_eq!(again.new_count(), 0, "a stop is logged once");
    let moved = [thread(2, 6 << 32, false, false)];
    assert!(
        !w.check(Some(&moved), &[], 0, t0 + Duration::from_secs(21))
            .any()
    );
    let f = w.check(Some(&moved), &[], 0, t0 + Duration::from_secs(31));
    assert_eq!(
        f.new_count(),
        1,
        "a thread that moved and stopped again is logged again"
    );
}

#[test]
fn a_held_table_is_a_finding_that_counts_nothing() {
    let w = Watchdog::new(Duration::from_secs(1));
    let f = w.check(None, &[], 0, Instant::now());
    assert!(f.table_busy && f.any());
    assert_eq!(f.new_count(), 0);
    assert!(f.report(Duration::from_secs(1)).table_busy);
}

#[test]
fn an_old_request_and_an_open_round_are_stuck() {
    let w = Watchdog::new(Duration::from_secs(5));
    let t0 = Instant::now();
    let old = Serving {
        kind: "spawn",
        id: 7,
        age: Duration::from_secs(6),
    };
    let f = w.check(Some(&[]), std::slice::from_ref(&old), 3, t0);
    assert_eq!(f.requests.len(), 1);
    assert_eq!(f.new_requests.len(), 1);
    assert!(f.async_stuck.is_none());
    let f = w.check(Some(&[]), &[old], 3, t0 + Duration::from_secs(5));
    assert!(f.new_requests.is_empty());
    assert_eq!(f.async_stuck, Some(Duration::from_secs(5)));
    assert!(f.new_async);
    let r = f.report(Duration::from_secs(5));
    assert_eq!(r.items[0].request, "spawn");
    assert_eq!(r.async_stuck_ms, 5000);
    assert!(
        !w.check(Some(&[]), &[], 4, t0 + Duration::from_secs(9))
            .any(),
        "an even round"
    );
}

#[test]
fn args_are_hexadecimal_joined_by_commas() {
    assert_eq!(args_text(Some([9, 0, 0x7f12_a000])), "0x9,0x0,0x7f12a000");
    assert_eq!(args_text(None), "");
}
