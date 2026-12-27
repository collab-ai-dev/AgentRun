#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::{Ended, Turn, is_flying, join};

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(20)
}

fn works(path: &std::path::Path) -> super::Work {
    match join(path, soon()) {
        Turn::Works(work) => work,
        Turn::Ended(_) | Turn::TooLate => panic!("nobody else works on it"),
    }
}

#[test]
fn who_waits_takes_the_outcome_of_the_one_who_works() {
    let failed = Ended::Failed {
        reason: "the origin is away".to_owned(),
        retryable: true,
    };
    for (n, ended) in [Ended::Held, failed].into_iter().enumerate() {
        let path = PathBuf::from(format!("/flights/outcome-{n}"));
        let work = works(&path);
        std::thread::scope(|scope| {
            let waiters: Vec<_> = (0..3)
                .map(|_| scope.spawn(|| join(&path, soon())))
                .collect();
            std::thread::sleep(Duration::from_millis(20));
            work.end(ended.clone());
            for waiter in waiters {
                // One that came after the end finds nothing that runs, and works itself.
                match waiter.join().unwrap() {
                    Turn::Ended(told) => assert_eq!(told, ended),
                    Turn::Works(_) => {}
                    Turn::TooLate => panic!("the work ended in time"),
                }
            }
        });
        assert!(!is_flying(&path), "nothing is kept of it");
    }
}

#[test]
fn a_wait_ends_at_its_own_deadline_and_the_work_goes_on() {
    let path = PathBuf::from("/flights/late");
    let work = works(&path);
    let until = Instant::now() + Duration::from_millis(30);
    assert!(matches!(join(&path, until), Turn::TooLate));
    assert!(is_flying(&path));
    // Work that is dropped with no end, as one that panicked is, says nothing of the image.
    let told = std::thread::scope(|scope| {
        let waiter = scope.spawn(|| join(&path, soon()));
        std::thread::sleep(Duration::from_millis(20));
        drop(work);
        waiter.join().unwrap()
    });
    assert!(!matches!(
        told,
        Turn::TooLate | Turn::Ended(Ended::Held | Ended::Failed { .. })
    ));
}
