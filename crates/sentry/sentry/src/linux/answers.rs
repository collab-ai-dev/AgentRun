//! Published answers: the high byte of a call's copy descriptor in page 0 marks how the switcher
//! answers the call with no exit while the thread's answers are on: a fixed value from an answer
//! slot (`getpid` slot 0, `gettid` slot 1), the guest's own `sched_yield`, an uncontended
//! private futex wake once the space has its waiter table, and the file answers: `read`,
//! `pread64`, `lseek` and `fstat` of a number whose slot in the space's pages of numbers names a
//! regular file, and `write` of a number whose slot names a sink (one kind, 10, for all five).

use std::sync::atomic::Ordering;

use agentrun_aspace_sys::copies::AnswerKind;
use agentrun_aspace_sys::device::PageMapping;
use agentrun_aspace_sys::page::{ANSWER_SLOTS, COPY_DESCRIPTORS, offsets};
use agentrun_sentry_kernel::platform::Answer;

const GETPID: u64 = 39;
const GETTID: u64 = 186;
const SCHED_YIELD: u64 = 24;
const FUTEX: u64 = 202;
const READ: u64 = 0;
const WRITE: u64 = 1;
const FSTAT: u64 = 5;
const LSEEK: u64 = 8;
const PREAD64: u64 = 17;

/// Every call this platform publishes an answer for, for a reuse's take-back.
const MARKED: [u64; 9] = [
    GETPID,
    GETTID,
    SCHED_YIELD,
    FUTEX,
    READ,
    WRITE,
    FSTAT,
    LSEEK,
    PREAD64,
];

/// The high byte `answer` marks call `nr` with, and the answer slot and value it needs; none for
/// an answer this platform does not give.
pub fn mark_of(nr: u64, answer: Answer) -> Option<(u8, Option<(usize, i64)>)> {
    match (nr, answer) {
        (GETPID, Answer::Value(v)) => Some((AnswerKind::Slot(0).mark(), Some((0, v)))),
        (GETTID, Answer::Value(v)) => Some((AnswerKind::Slot(1).mark(), Some((1, v)))),
        (SCHED_YIELD, Answer::Yield) => Some((AnswerKind::Yield.mark(), None)),
        (FUTEX, Answer::Futex) => Some((AnswerKind::Futex.mark(), None)),
        (READ | PREAD64 | LSEEK | FSTAT | WRITE, Answer::File) => {
            Some((AnswerKind::File.mark(), None))
        }
        _ => None,
    }
}

/// Sets the high byte of call `nr`'s descriptor, keeping its low byte.
fn set_high(m: &PageMapping, nr: u64, high: u8) -> bool {
    let Ok(nr) = usize::try_from(nr) else {
        return false;
    };
    if nr >= COPY_DESCRIPTORS {
        return false;
    }
    let at = offsets::COPY_DESCRIPTORS + 2 * nr;
    let Some(word) = m.word32(at & !3) else {
        return false;
    };
    let shift = if at & 3 == 0 { 8 } else { 24 };
    let old = word.load(Ordering::Relaxed);
    word.store(
        (old & !(0xFF << shift)) | (u32::from(high) << shift),
        Ordering::Release,
    );
    true
}

/// Publishes (or with `None` takes back) how the switcher answers call `nr`.
pub fn publish(m: &PageMapping, nr: u64, answer: Option<Answer>) -> bool {
    let Some(answer) = answer else {
        return set_high(m, nr, 0);
    };
    let Some((mark, slot)) = mark_of(nr, answer) else {
        return false;
    };
    if let Some((k, v)) = slot {
        let Some(word) = m.word64(offsets::ANSWER_SLOTS + 8 * k.min(ANSWER_SLOTS - 1)) else {
            return false;
        };
        word.store(v as u64, Ordering::Relaxed);
    }
    set_high(m, nr, mark)
}

/// Turns the thread's answers on or off.
pub fn enable(m: &PageMapping, on: bool) -> bool {
    match m.word32(offsets::ANSWERS_ENABLED) {
        Some(w) => {
            w.store(u32::from(on), Ordering::Release);
            true
        }
        None => false,
    }
}

/// A reuse of the thread: answers off, every mark taken back, the answer counts 0, and no call
/// armed or done.
pub fn reset(m: &PageMapping) {
    enable(m, false);
    for at in [
        offsets::CALL_STATE,
        offsets::ARG_COPY_COUNT,
        offsets::FPU_OP,
    ] {
        if let Some(w) = m.word32(at) {
            w.store(0, Ordering::Relaxed);
        }
    }
    for nr in MARKED {
        set_high(m, nr, 0);
    }
    for at in [
        offsets::ANSWERED,
        offsets::ANSWERED_READS,
        offsets::ANSWERED_READ_BYTES,
        offsets::ANSWERED_WRITES,
        offsets::ANSWERED_WRITE_BYTES,
    ] {
        if let Some(w) = m.word64(at) {
            w.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
#[path = "answers.test.rs"]
mod tests;
