//! The call slot of page 0: the one call the sentry arms for the thread's next enter, written
//! field by field with the armed state last, so the switcher never reads a half-armed call.

use std::sync::atomic::Ordering;

use agentrun_aspace_sys::device::PageMapping;
use agentrun_aspace_sys::page::{CALL_ARMED, CARRIED_CALLS, offsets};

/// Arms call `nr` with `args`, `pass` and `least`; false for a number the switcher does not
/// carry, or a page that will not take the words.
pub fn arm(m: &PageMapping, nr: u32, args: [u64; 6], pass: u32, least: u64) -> bool {
    if !CARRIED_CALLS.contains(&nr) {
        return false;
    }
    let (Some(state), Some(number), Some(p), Some(l)) = (
        m.word32(offsets::CALL_STATE),
        m.word32(offsets::CALL_NR),
        m.word32(offsets::CALL_PASS),
        m.word64(offsets::CALL_LEAST),
    ) else {
        return false;
    };
    // An armed call is never armed twice.
    if state.load(Ordering::Relaxed) != 0 {
        return false;
    }
    for (i, a) in args.iter().enumerate() {
        let Some(w) = m.word64(offsets::CALL_ARGS + 8 * i) else {
            return false;
        };
        w.store(*a, Ordering::Relaxed);
    }
    number.store(nr, Ordering::Relaxed);
    p.store(pass, Ordering::Relaxed);
    l.store(least, Ordering::Relaxed);
    state.store(CALL_ARMED, Ordering::Release);
    true
}
