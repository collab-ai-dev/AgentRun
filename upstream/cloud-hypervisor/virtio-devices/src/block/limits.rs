// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A disk's limit changed while it runs.
//!
//! A disk with a limiter group has its group's buckets replaced: every queue
//! holds a handle of that one group, whose limiter is shared under its lock,
//! so the change is safe while the queues run on their threads and applies
//! to all of them at once.
//!
//! A disk built with no limiter costs nothing on its queues' path until a
//! limit first names one. Then the VMM thread makes the group and a handle
//! for each running queue, since a queue's thread may not make descriptors,
//! and each queue takes its handle and watches it at its next event. A limit
//! that limits nothing, on a disk with no group, changes nothing.

use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context;
use log::error;
use rate_limiter::TokenBucket;
use rate_limiter::group::{RateLimiterGroup, RateLimiterGroupHandle};

use super::{Block, BlockEpollHandler, RATE_LIMITER_EVENT};
use crate::{EpollHelper, RateLimiterConfig};

/// The running queues of a disk, as its limit reaches them.
#[derive(Default)]
pub(super) struct Limits {
    /// Each running queue's slot, and whether that queue holds a handle of
    /// the disk's group.
    queues: Vec<(Arc<HandleSlot>, bool)>,
}

impl Limits {
    /// Forgets the slots of queues whose threads have ended.
    fn prune(&mut self) {
        self.queues.retain(|(slot, _)| Arc::strong_count(slot) > 1);
    }
}

/// Where a queue built with no handle finds the one made for it.
#[derive(Default)]
pub(super) struct HandleSlot {
    pending: AtomicBool,
    handle: Mutex<Option<RateLimiterGroupHandle>>,
}

impl HandleSlot {
    fn post(&self, handle: RateLimiterGroupHandle) {
        let mut slot = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
        *slot = Some(handle);
        self.pending.store(true, Ordering::Release);
    }

    /// The handle made for this queue, once. A single load while there is
    /// none.
    fn take(&self) -> Option<RateLimiterGroupHandle> {
        if !self.pending.load(Ordering::Acquire) {
            return None;
        }
        let mut slot = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
        self.pending.store(false, Ordering::Relaxed);
        slot.take()
    }
}

/// The buckets of a limit; a bucket of size or refill time 0 is none.
fn buckets(config: &RateLimiterConfig) -> (Option<TokenBucket>, Option<TokenBucket>) {
    (
        config.bandwidth.and_then(|b| b.token_bucket()),
        config.ops.and_then(|o| o.token_bucket()),
    )
}

impl Block {
    /// The slot of a queue being activated; the queue holds a handle when the
    /// disk has a group.
    pub(super) fn limit_slot(&mut self) -> Arc<HandleSlot> {
        self.limits.prune();
        let slot = Arc::new(HandleSlot::default());
        self.limits
            .queues
            .push((Arc::clone(&slot), self.rate_limiter.is_some()));
        slot
    }

    /// Replaces the disk's limit: its group's buckets, each starting full,
    /// or a new group where it has none.
    pub(super) fn retune(&mut self, config: RateLimiterConfig) -> anyhow::Result<()> {
        let (bandwidth, ops) = buckets(&config);
        self.limits.prune();
        if let Some(group) = &self.rate_limiter {
            group.retune(bandwidth, ops);
            return Ok(());
        }
        if bandwidth.is_none() && ops.is_none() {
            return Ok(());
        }
        let mut group = RateLimiterGroup::new(&self.id, bandwidth, ops)
            .with_context(|| format!("cannot make a limiter for {}", self.id))?;
        let handles = self
            .limits
            .queues
            .iter()
            .map(|_| group.new_handle())
            .collect::<Result<Vec<_>, _>>()
            .with_context(|| format!("cannot make the queue handles of {}", self.id))?;
        let exit_evt = self
            .exit_evt
            .try_clone()
            .context("cannot keep the exit event")?;
        group
            .start_thread(exit_evt)
            .with_context(|| format!("cannot start the limiter of {}", self.id))?;
        for ((slot, held), handle) in self.limits.queues.iter_mut().zip(handles) {
            slot.post(handle);
            *held = true;
        }
        self.rate_limiter = Some(Arc::new(group));
        Ok(())
    }
}

impl BlockEpollHandler {
    /// Takes and watches the handle made for this queue when its disk was
    /// given a limit after the queue started with none.
    pub(super) fn take_limit_handle(&mut self, helper: &mut EpollHelper) {
        if self.rate_limiter.is_some() {
            return;
        }
        let Some(handle) = self.limit_slot.take() else {
            return;
        };
        match helper.add_event(handle.as_raw_fd(), RATE_LIMITER_EVENT) {
            Ok(()) => self.rate_limiter = Some(handle),
            Err(e) => error!(
                "Queue {} cannot watch its new limiter and stays unlimited: {e:?}",
                self.queue_index
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use rate_limiter::TokenType;

    use super::*;
    use crate::TokenBucketConfig;

    fn bucket(size: u64, refill_time: u64) -> Option<TokenBucketConfig> {
        Some(TokenBucketConfig {
            size,
            refill_time,
            ..Default::default()
        })
    }

    #[test]
    fn a_bucket_of_size_or_refill_time_zero_is_none() {
        let (bandwidth, ops) = buckets(&RateLimiterConfig {
            bandwidth: bucket(0, 100),
            ops: bucket(10, 0),
        });
        assert!(bandwidth.is_none());
        assert!(ops.is_none());
        let (bandwidth, ops) = buckets(&RateLimiterConfig {
            bandwidth: bucket(1000, 100),
            ops: None,
        });
        assert_eq!(bandwidth.unwrap().capacity(), 1000);
        assert!(ops.is_none());
    }

    #[test]
    fn a_slot_gives_its_handle_once() {
        let group = RateLimiterGroup::new("test", TokenBucket::new(10, 0, 1000), None).unwrap();
        let slot = HandleSlot::default();
        assert!(slot.take().is_none());
        slot.post(group.new_handle().unwrap());
        let handle = slot.take().unwrap();
        assert!(slot.take().is_none());
        assert!(handle.consume(10, TokenType::Bytes));
    }

    #[test]
    fn ended_queues_are_forgotten() {
        let mut limits = Limits::default();
        let kept = Arc::new(HandleSlot::default());
        limits.queues.push((Arc::clone(&kept), false));
        limits.queues.push((Arc::new(HandleSlot::default()), false));
        limits.prune();
        assert_eq!(limits.queues.len(), 1);
        assert!(Arc::ptr_eq(&limits.queues[0].0, &kept));
    }
}
