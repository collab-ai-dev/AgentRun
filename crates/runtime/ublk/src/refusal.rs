//! What a ring thread still does for its queues once its ring broke: it answers each request of
//! theirs with an error, over its spare ring, until their devices were stopped.
//!
//! A device stops only once each request that the driver handed out has its answer. Up to Linux
//! 6.14 the driver takes the requests of a ring back as that ring closes. From 6.15 on it does so
//! as the last descriptor of the device's character device closes, and a process that stops the
//! device holds one until the stop is done: without an answer neither would ever end.
//!
//! The broken ring stays open meanwhile. As it closes, an older driver takes its requests back on
//! a thread of the kernel, which must not meet an answer to the same request.
//!
//! Which tags have a request is not known: the last answers may not have left the broken ring,
//! and a completion may be lost. So an error is committed to every tag. The driver refuses it for
//! one that has no request, and that tag has its turn again in the next round.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{UBLK_IO_RES_OK, UBLK_U_IO_COMMIT_AND_FETCH_REQ};
use agentrun_ublk_sys::{IoCompletion, UblkIoCommand};

use crate::queue::{command_token, split_token};
use crate::request::errno;
use crate::rings::{Patience, goes_away};
use crate::worker::{QueueEnd, QueueRing, Slot, end};

/// The wait between two rounds after one that met a request, and the longest one.
const FIRST_STEP: Duration = Duration::from_millis(1);
const LONGEST_STEP: Duration = Duration::from_millis(16);

/// A queue whose ring broke.
pub(crate) struct Left {
    slot: Slot,
    /// The tags whose answer the spare ring holds, as their next fetch.
    answered: Vec<bool>,
}

impl Left {
    pub(crate) fn new(slot: Slot) -> Self {
        let depth = usize::from(slot.spec.shape.queue_depth);
        Left {
            slot,
            answered: vec![false; depth],
        }
    }

    /// Ends the queue: its device was stopped, or no ring carries an answer.
    pub(crate) fn end(self) {
        end(self.slot, QueueEnd::Failed { errno: errno::EIO });
    }
}

/// Answers the requests of `queues` over `ring`, and ends each queue as somebody waits for its
/// end, which whoever stops a device does after the stop. Returns with the queues that are left
/// where `ring` breaks too.
pub(crate) fn refuse_until_stopped<R: QueueRing>(mut ring: R, queues: &mut [Option<Left>]) {
    let mut step = FIRST_STEP;
    loop {
        for place in queues.iter_mut() {
            if let Some(stopped) = place.take_if(|left| left.slot.is_awaited()) {
                stopped.end();
            }
        }
        if queues.iter().all(Option::is_none) {
            return;
        }
        step = match round(&mut ring, queues) {
            Ok(true) => FIRST_STEP,
            Ok(false) => (step * 2).min(LONGEST_STEP),
            Err(error) => {
                tracing::warn!(%error, "the spare ring of a ring thread broke too");
                return;
            }
        };
        std::thread::sleep(step);
    }
}

/// Commits an error to each tag that has no answer in `ring`; answers whether a request came for
/// one that had.
fn round<R: QueueRing>(ring: &mut R, queues: &mut [Option<Left>]) -> io::Result<bool> {
    let mut done = Vec::new();
    for (index, place) in queues.iter_mut().enumerate() {
        let Some(Left { slot, answered }) = place else {
            continue;
        };
        for (tag, answered) in answered.iter_mut().enumerate() {
            if *answered {
                continue;
            }
            if ring.room() == 0 {
                submit(ring, &mut done)?;
            }
            let tag = tag as u16;
            let cmd = UblkIoCommand {
                q_id: slot.spec.q_id,
                tag,
                result: -errno::EIO,
                addr: 0,
            };
            let token = command_token(index as u32, tag);
            let device = Arc::clone(&slot.spec.device);
            ring.push_command(&device, UBLK_U_IO_COMMIT_AND_FETCH_REQ, &cmd, token)?;
            *answered = true;
        }
    }
    submit(ring, &mut done)?;
    let mut came = false;
    for completion in done {
        let (index, tag) = split_token(completion.user_data);
        let answered = (queues.get_mut(index as usize))
            .and_then(Option::as_mut)
            .and_then(|left| left.answered.get_mut(usize::from(tag)));
        if let Some(answered) = answered {
            *answered = false;
            came |= completion.result == UBLK_IO_RES_OK;
        }
    }
    Ok(came)
}

/// Hands `ring`'s submissions to the driver, and takes what completed into `done`.
fn submit<R: QueueRing>(ring: &mut R, done: &mut Vec<IoCompletion>) -> io::Result<()> {
    let mut patience = Patience::new();
    loop {
        let entered = ring.submit_and_wait(0);
        ring.reap(done);
        match entered {
            Ok(_) if ring.queued() == 0 => return Ok(()),
            Ok(_) => {}
            Err(error) => match patience.next(Instant::now()) {
                Some(pause) if goes_away(&error).is_some() => std::thread::sleep(pause),
                _ => return Err(error),
            },
        }
    }
}
