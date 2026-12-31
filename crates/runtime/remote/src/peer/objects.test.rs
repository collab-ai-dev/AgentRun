use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::time::Instant;

use super::{PAUSE_MOST, Patience, asked};
use crate::peer::client::PeerFailure;

#[tokio::test(start_paused = true)]
async fn a_busy_source_is_waited_out_until_the_deadline_and_a_refusal_is_not() {
    let count = AtomicU32::new(0);
    // Busy `times` times, then `last`.
    let ask = |times: u32, last: fn() -> std::result::Result<u32, PeerFailure>| {
        let count = &count;
        count.store(0, Ordering::SeqCst);
        move || async move {
            if count.fetch_add(1, Ordering::SeqCst) < times {
                Err(PeerFailure::Busy { granted: None })
            } else {
                last()
            }
        }
    };
    let served = || Ok(7);
    let waits = |busy_until| Patience {
        busy_until,
        again: 0,
        until: Instant::now() + Duration::from_secs(60),
    };

    // The provider's view of the members trails the cell: 50, 100, 200 and 400 ms of pauses.
    let started = Instant::now();
    let until = started + Duration::from_secs(20);
    let answer = asked(waits(until), "a document", ask(4, served)).await;
    assert!(matches!(answer, Ok(7)));
    assert_eq!(count.load(Ordering::SeqCst), 5);
    assert_eq!(started.elapsed(), Duration::from_millis(750));

    // Busy past the deadline: the pauses go no higher than 500 ms, and no ask starts after it.
    let started = Instant::now();
    let until = started + Duration::from_secs(2);
    let answer = asked(waits(until), "a document", ask(u32::MAX, served)).await;
    assert!(matches!(answer, Err(PeerFailure::Busy { .. })));
    assert_eq!(count.load(Ordering::SeqCst), 7);
    assert_eq!(started.elapsed(), Duration::from_millis(1_750));

    // An instant already past asks once.
    let answer = asked(waits(Instant::now()), "a document", ask(u32::MAX, served)).await;
    assert!(matches!(answer, Err(PeerFailure::Busy { .. })));
    assert_eq!(count.load(Ordering::SeqCst), 1);

    // Any other answer is the read's.
    let refused = || {
        Err(PeerFailure::Refused {
            reason: "no".into(),
            retryable: false,
        })
    };
    let until = Instant::now() + Duration::from_secs(20);
    let answer = asked(waits(until), "a document", ask(1, refused)).await;
    assert!(matches!(answer, Err(PeerFailure::Refused { .. })));
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn a_failed_exchange_is_made_again_so_many_times_and_not_past_the_deadline() {
    let count = AtomicU32::new(0);
    // Fails `times` times, then is served.
    let ask = |times: u32, failure: fn() -> PeerFailure| {
        let count = &count;
        count.store(0, Ordering::SeqCst);
        move || async move {
            if count.fetch_add(1, Ordering::SeqCst) < times {
                Err(failure())
            } else {
                Ok(7)
            }
        }
    };
    let reset = || PeerFailure::Transport("a reset".into());
    let cannot_read = || PeerFailure::Refused {
        reason: "the disk failed".into(),
        retryable: true,
    };
    let patience = |again, within| Patience {
        busy_until: Instant::now(),
        again,
        until: Instant::now() + within,
    };
    let minute = Duration::from_secs(60);
    for failure in [reset as fn() -> PeerFailure, cannot_read] {
        let answer = asked(patience(2, minute), "an object", ask(2, failure)).await;
        assert!(matches!(answer, Ok(7)));
        assert_eq!(count.load(Ordering::SeqCst), 3);
        let answer = asked(patience(2, minute), "an object", ask(3, failure)).await;
        assert!(answer.is_err());
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }

    // Pauses of 50, 100, 200 and 400 ms, then 500 ms each: the seventh ask would come at 1,750 ms.
    let started = Instant::now();
    let within = Duration::from_millis(1_700);
    let answer = asked(
        patience(u32::MAX, within),
        "an object",
        ask(u32::MAX, reset),
    )
    .await;
    assert!(answer.is_err());
    assert_eq!(count.load(Ordering::SeqCst), 6);
    assert_eq!(started.elapsed(), Duration::from_millis(1_250));
    assert!(started.elapsed() + PAUSE_MOST > within);

    // Busy asks are not counted as tries.
    let busy_then_reset = || async {
        match count.fetch_add(1, Ordering::SeqCst) {
            0..3 => Err(PeerFailure::Busy { granted: None }),
            3 => Err(reset()),
            _ => Ok(7),
        }
    };
    count.store(0, Ordering::SeqCst);
    let patience = Patience {
        busy_until: Instant::now() + minute,
        again: 1,
        until: Instant::now() + minute,
    };
    let answer = asked(patience, "an object", busy_then_reset).await;
    assert!(matches!(answer, Ok(7)));
}
