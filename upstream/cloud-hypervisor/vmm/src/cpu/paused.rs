// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The wait of a pause or a resume for each vCPU's paused word.
//!
//! A vCPU thread signals one condition after each write of its paused word,
//! and a pause or a resume waits on it for the word it expects instead of
//! sleeping a millisecond between reads. The waiter reads the word holding
//! the condition's mutex and the writer passes through that mutex before it
//! signals, so a signal always follows a waiter that read the old value and
//! no wake is lost; each wait is still bounded by a millisecond, after which
//! the waiter reads the word again. A VMM serves one VM, so one condition
//! serves every vCPU of the process.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

static LOCK: Mutex<()> = Mutex::new(());
static WRITTEN: Condvar = Condvar::new();

/// The longest a waiter sleeps before it reads the word again.
const BOUND: Duration = Duration::from_millis(1);

/// Called by a vCPU thread after it wrote its paused word.
pub(super) fn written() {
    drop(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    WRITTEN.notify_all();
}

/// Waits until `word` reads `value`.
pub(super) fn wait_for(word: &AtomicBool, value: bool) {
    let mut guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    while word.load(Ordering::SeqCst) != value {
        guard = WRITTEN
            .wait_timeout(guard, BOUND)
            .unwrap_or_else(|p| p.into_inner())
            .0;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_waiter_wakes_when_the_word_is_written() {
        let word = Arc::new(AtomicBool::new(false));
        let writer = {
            let word = Arc::clone(&word);
            thread::spawn(move || {
                for _ in 0..1000 {
                    word.store(true, Ordering::SeqCst);
                    written();
                    while word.load(Ordering::SeqCst) {
                        thread::yield_now();
                    }
                }
            })
        };
        let start = Instant::now();
        for _ in 0..1000 {
            wait_for(&word, true);
            word.store(false, Ordering::SeqCst);
        }
        writer.join().unwrap();
        // A thousand rounds of the old millisecond poll would take a second.
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn a_wait_ends_without_a_signal() {
        // The bound rereads the word, so a write nobody signals is still seen.
        let word = Arc::new(AtomicBool::new(false));
        let writer = {
            let word = Arc::clone(&word);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(5));
                word.store(true, Ordering::SeqCst);
            })
        };
        wait_for(&word, true);
        writer.join().unwrap();
    }
}
