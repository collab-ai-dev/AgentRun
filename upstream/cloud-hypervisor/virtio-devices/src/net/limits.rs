// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The limits of a NIC's queue pairs.
//!
//! A NIC built with `tx_rate_limit_only` holds only what its guest sends to
//! its `rate_limiter_config` and makes no limiter for what the guest
//! receives: what arrives is not the guest's choice, and a receive limit
//! would only hold frames in the host's queue.
//!
//! What a guest sends can be limited anew while the NIC runs. Each queue
//! pair's thread owns its transmit limiter, so the VMM thread posts the new
//! buckets to a slot the pair reads as it next transmits. A pair built with
//! no limiter costs nothing on its path until a limit first names one: the
//! VMM thread then makes the limiter, since a queue pair's thread may not
//! make descriptors, and the pair takes it and watches its timer. A NIC
//! that also limits what its guest receives keeps its limits: only a
//! transmit-only NIC, or one built with no limiter, takes a new one.

use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, bail};
use log::error;
use rate_limiter::{RateLimiter, TokenBucket};

use super::{Net, NetEpollHandler, RateLimiterConfig, TX_RATE_LIMITER_EVENT};

/// How the limits reach a NIC's queue pairs.
#[derive(Default)]
pub(super) struct Limits {
    /// Whether the configured limiter holds only what the guest sends.
    tx_only: bool,
    /// The transmit limit last set while the NIC ran; `None` until then.
    tx_live: Option<RateLimiterConfig>,
    /// Each running queue pair's slot, and whether that pair holds a
    /// transmit limiter.
    pairs: Vec<(Arc<TxSlot>, bool)>,
}

impl Limits {
    /// The limiter a queue pair builds for what its guest receives, from the
    /// NIC's configured one.
    fn rx(&self, configured: Option<RateLimiterConfig>) -> Option<RateLimiterConfig> {
        if self.tx_only { None } else { configured }
    }

    /// The limiter a queue pair builds for what its guest sends: the one last
    /// set while the NIC ran, else the configured one.
    fn tx(&self, configured: Option<RateLimiterConfig>) -> Option<RateLimiterConfig> {
        match self.tx_live {
            Some(live) => {
                let (bandwidth, ops) = buckets(&live);
                (bandwidth.is_some() || ops.is_some()).then_some(live)
            }
            None => configured,
        }
    }

    /// Forgets the slots of queue pairs whose threads have ended.
    fn prune(&mut self) {
        self.pairs.retain(|(slot, _)| Arc::strong_count(slot) > 1);
    }

    /// Sets the transmit limit of every running pair. Pairs built with no
    /// limiter get one only when the limit names a bucket; all limiters are
    /// made before any pair is told, so a failure changes nothing.
    fn retune_tx(&mut self, config: RateLimiterConfig) -> anyhow::Result<()> {
        let (bandwidth, ops) = buckets(&config);
        let limits = bandwidth.is_some() || ops.is_some();
        self.prune();
        let mut made = Vec::new();
        if limits {
            for _ in self.pairs.iter().filter(|(_, held)| !held) {
                made.push(
                    RateLimiter::from_buckets(bandwidth.clone(), ops.clone())
                        .context("cannot make a transmit limiter")?,
                );
            }
        }
        let mut made = made.into_iter();
        for (slot, held) in &mut self.pairs {
            if *held {
                slot.post(Posted::Retune(bandwidth.clone(), ops.clone()));
            } else if let Some(limiter) = made.next() {
                slot.post(Posted::Install(limiter));
                *held = true;
            }
        }
        self.tx_live = Some(config);
        Ok(())
    }
}

/// The buckets of a limit; a bucket of size or refill time 0 is none.
fn buckets(config: &RateLimiterConfig) -> (Option<TokenBucket>, Option<TokenBucket>) {
    (
        config.bandwidth.and_then(|b| b.token_bucket()),
        config.ops.and_then(|o| o.token_bucket()),
    )
}

/// What the VMM thread hands a queue pair's thread.
enum Posted {
    /// New buckets for the pair's limiter.
    Retune(Option<TokenBucket>, Option<TokenBucket>),
    /// A limiter for a pair built with none.
    Install(RateLimiter),
}

/// Where a queue pair finds its new transmit limit.
#[derive(Default)]
pub(super) struct TxSlot {
    pending: AtomicBool,
    posted: Mutex<Option<Posted>>,
}

impl TxSlot {
    /// Posts a change; a limiter not yet taken takes the new buckets itself.
    fn post(&self, change: Posted) {
        let mut posted = self.posted.lock().unwrap_or_else(PoisonError::into_inner);
        let change = match (posted.take(), change) {
            (Some(Posted::Install(limiter)), Posted::Retune(bandwidth, ops)) => {
                limiter.retune(bandwidth, ops);
                Posted::Install(limiter)
            }
            (_, change) => change,
        };
        *posted = Some(change);
        self.pending.store(true, Ordering::Release);
    }

    /// The change posted since the last take. A single load while there is
    /// none.
    fn take(&self) -> Option<Posted> {
        if !self.pending.load(Ordering::Acquire) {
            return None;
        }
        let mut posted = self.posted.lock().unwrap_or_else(PoisonError::into_inner);
        self.pending.store(false, Ordering::Relaxed);
        posted.take()
    }
}

impl Net {
    /// Has the configured limiter hold only what the guest sends; the queue
    /// pairs build no limiter for what it receives.
    pub fn set_tx_rate_limit_only(&mut self, tx_only: bool) {
        self.limits.tx_only = tx_only;
    }

    /// The limiter each queue pair builds for what its guest receives.
    pub(super) fn rx_rate_limiter_config(&self) -> Option<RateLimiterConfig> {
        self.limits.rx(self.rate_limiter_config)
    }

    /// The limiter each queue pair builds for what its guest sends.
    pub(super) fn tx_rate_limiter_config(&self) -> Option<RateLimiterConfig> {
        self.limits.tx(self.rate_limiter_config)
    }

    /// The slot of a queue pair being activated, which holds a transmit
    /// limiter when the NIC has a transmit limit.
    pub(super) fn tx_slot(&mut self) -> Arc<TxSlot> {
        self.limits.prune();
        let held = self.tx_rate_limiter_config().is_some();
        let slot = Arc::new(TxSlot::default());
        self.limits.pairs.push((Arc::clone(&slot), held));
        slot
    }

    /// Replaces the limit of what the guest sends, each bucket starting full.
    /// The VM's configuration keeps the limit the NIC was built with.
    pub(super) fn retune_tx(&mut self, config: RateLimiterConfig) -> anyhow::Result<()> {
        if self.rate_limiter_config.is_some() && !self.limits.tx_only {
            bail!(
                "{} also limits what its guest receives; only a transmit-only NIC's limit changes while it runs",
                self.id
            );
        }
        self.limits
            .retune_tx(config)
            .with_context(|| format!("cannot limit what {} sends", self.id))
    }
}

impl NetEpollHandler {
    /// Takes the transmit limit posted since the pair last transmitted.
    pub(super) fn take_tx_limit(&mut self) {
        let Some(posted) = self.tx_slot.take() else {
            return;
        };
        match posted {
            Posted::Retune(bandwidth, ops) => {
                if let Some(limiter) = &self.net.tx_rate_limiter {
                    limiter.retune(bandwidth, ops);
                }
            }
            Posted::Install(limiter) => {
                let Some(epoll_fd) = self.net.epoll_fd else {
                    return;
                };
                match net_util::register_listener(
                    epoll_fd,
                    limiter.as_raw_fd(),
                    epoll::Events::EPOLLIN,
                    u64::from(TX_RATE_LIMITER_EVENT),
                ) {
                    Ok(()) => self.net.tx_rate_limiter = Some(limiter),
                    Err(e) => error!(
                        "Queue pair {} cannot watch its transmit limiter and stays unlimited: {e}",
                        self.queue_index_base / 2
                    ),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rate_limiter::TokenType;

    use super::*;
    use crate::TokenBucketConfig;

    fn limit(size: u64) -> RateLimiterConfig {
        RateLimiterConfig {
            bandwidth: Some(TokenBucketConfig {
                size,
                refill_time: 1000,
                ..Default::default()
            }),
            ops: None,
        }
    }

    #[test]
    fn a_transmit_only_nic_builds_no_receive_limiter() {
        let limits = Limits {
            tx_only: true,
            ..Default::default()
        };
        assert_eq!(limits.rx(Some(limit(1000))), None);
        assert_eq!(limits.tx(Some(limit(1000))), Some(limit(1000)));
    }

    #[test]
    fn a_nic_limits_both_ways_by_default() {
        let limits = Limits::default();
        assert_eq!(limits.rx(Some(limit(1000))), Some(limit(1000)));
        assert_eq!(limits.tx(Some(limit(1000))), Some(limit(1000)));
        assert_eq!(limits.rx(None), None);
    }

    #[test]
    fn a_pair_activated_later_builds_the_last_limit_set() {
        let mut limits = Limits {
            tx_only: true,
            ..Default::default()
        };
        limits.retune_tx(limit(5000)).unwrap();
        assert_eq!(limits.tx(Some(limit(1000))), Some(limit(5000)));
        // A limit of nothing builds no limiter at all.
        limits.retune_tx(RateLimiterConfig::default()).unwrap();
        assert_eq!(limits.tx(Some(limit(1000))), None);
        limits.retune_tx(limit(0)).unwrap();
        assert_eq!(limits.tx(Some(limit(1000))), None);
    }

    #[test]
    fn a_pair_with_a_limiter_takes_new_buckets() {
        let mut limits = Limits::default();
        let slot = Arc::new(TxSlot::default());
        limits.pairs.push((Arc::clone(&slot), true));

        limits.retune_tx(limit(7000)).unwrap();
        let Some(Posted::Retune(bandwidth, ops)) = slot.take() else {
            panic!("no retune posted");
        };
        assert_eq!(bandwidth.unwrap().capacity(), 7000);
        assert!(ops.is_none());
        assert!(slot.take().is_none());

        limits.retune_tx(RateLimiterConfig::default()).unwrap();
        assert!(matches!(slot.take(), Some(Posted::Retune(None, None))));
    }

    #[test]
    fn a_pair_without_a_limiter_gets_one_only_for_a_limit() {
        let mut limits = Limits::default();
        let slot = Arc::new(TxSlot::default());
        limits.pairs.push((Arc::clone(&slot), false));

        limits.retune_tx(RateLimiterConfig::default()).unwrap();
        assert!(slot.take().is_none());

        limits.retune_tx(limit(3000)).unwrap();
        // A later change before the pair took its limiter reaches the
        // limiter itself.
        limits.retune_tx(limit(9000)).unwrap();
        let Some(Posted::Install(limiter)) = slot.take() else {
            panic!("no limiter posted");
        };
        assert!(limiter.consume(9000, TokenType::Bytes));
        assert!(!limiter.consume(9000, TokenType::Bytes));
        assert!(limits.pairs[0].1);
    }

    #[test]
    fn ended_pairs_are_forgotten() {
        let mut limits = Limits::default();
        limits.pairs.push((Arc::new(TxSlot::default()), false));
        limits.retune_tx(limit(3000)).unwrap();
        assert!(limits.pairs.is_empty());
    }
}
