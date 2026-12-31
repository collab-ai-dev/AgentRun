#![allow(clippy::unwrap_used, clippy::expect_used)]

use tokio::io::duplex;

use super::*;
use crate::support::{Play, Programs};

fn program(is_told_by_arguments: bool) -> Program {
    Program {
        argv: vec!["/bin/one".to_owned(), "two".to_owned()],
        input: Bytes::from_static(b"its orders"),
        most: 100_000,
        is_told_by_arguments,
    }
}

/// Runs `program` in a guest where it goes as `play` says.
async fn played(program: Program, play: Play) -> (Result<Ended, Failed>, std::sync::Arc<Programs>) {
    let guest = Programs::playing([play]);
    let (host, side) = duplex(64 << 10);
    tokio::spawn(std::sync::Arc::clone(&guest).serve(side));
    let deadline = Instant::now() + Duration::from_secs(20);
    (run(host, program, deadline).await, guest)
}

#[tokio::test(start_paused = true)]
async fn a_program_gets_its_words_and_its_input_and_its_end_is_told() {
    let output = vec![7; 90_000];
    let play = Play::Ends {
        status: 3,
        output: output.clone(),
        reason: "it is\n  \u{1b}[31mbroken\n".to_owned(),
    };
    let (ended, guest) = played(program(false), play).await;
    let reason = "it is [31mbroken".to_owned();
    assert_eq!(
        ended,
        Ok(Ended {
            status: 3,
            output,
            reason
        })
    );
    let words = vec!["/bin/one".to_owned(), "two".to_owned()];
    assert_eq!(*guest.asked.lock(), [(words, b"its orders".to_vec())]);
    assert_eq!(guest.killed(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_start_that_failed_says_whether_it_did_anything() {
    use AgentErrorCode::{Indeterminate, NotFound, ResourceExhausted};
    let kind = |ended| match ended {
        Err(Failed::NotNow(_)) => "not now",
        Err(Failed::Missing(_)) => "missing",
        Err(Failed::Unknown(_)) => "unknown",
        Ok(_) => "ended",
    };
    // By its words alone, and by the orders that it reads.
    for (play, by_words, by_input) in [
        (Play::Refused(ResourceExhausted, true), "not now", "not now"),
        (Play::Refused(NotFound, false), "missing", "missing"),
        (Play::Refused(Indeterminate, true), "unknown", "unknown"),
        (Play::NotThere, "missing", "missing"),
        // The connection broke before the start was answered: it may run all the same.
        (Play::NoAnswer, "unknown", "not now"),
        // And after it: its orders may have reached it.
        (Play::Breaks, "unknown", "unknown"),
    ] {
        let (ended, _) = played(program(true), play.clone()).await;
        assert_eq!(kind(ended), by_words, "{play:?}");
        let (ended, _) = played(program(false), play.clone()).await;
        assert_eq!(kind(ended), by_input, "{play:?}");
    }
    // A guest that greets nobody started nothing.
    let (host, silent) = duplex(64);
    let deadline = Instant::now() + Duration::from_secs(1);
    let ended = run(host, program(true), deadline).await;
    assert_eq!(kind(ended), "not now");
    drop(silent);
}

#[tokio::test(start_paused = true)]
async fn a_program_past_its_time_or_its_room_is_ended() {
    let (ended, guest) = played(program(false), Play::Stays).await;
    let Err(Failed::Unknown(why)) = ended else {
        panic!("{ended:?}");
    };
    assert_eq!(why, "it did not end in time");
    assert_eq!(guest.killed(), 1);

    let (ended, guest) = played(program(false), Play::Writes(100_001)).await;
    let Err(Failed::Unknown(why)) = ended else {
        panic!("{ended:?}");
    };
    assert_eq!(why, "it wrote more than 100000 bytes");
    assert_eq!(guest.killed(), 1);
}
