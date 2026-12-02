// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A running device's limit, set anew.
//!
//! `PUT vm.rate-limit {"id": ..., "rate_limiter_config": {"bandwidth": {...}?,
//! "ops": {...}?}}` replaces the limit of a disk (its limiter group) or of
//! what a NIC sends. The buckets are replaced whole and start full; a bucket
//! left out, or of size or refill time 0, limits nothing, so `{}` frees the
//! device. A device built with no limiter takes one. The VM's configuration
//! keeps the limits its devices were built with, so a restore names its
//! limits again. A NIC that also limits what its guest receives, a device of
//! another kind and an unknown id answer 500.

use std::fs::File;
use std::sync::PoisonError;

use anyhow::anyhow;
use serde::Deserialize;
use virtio_devices::{RateLimiterConfig, TokenBucketConfig};

use super::DeviceManager;
use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{VmOwnership, Vmm};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    id: String,
    rate_limiter_config: Limit,
}

#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Limit {
    #[serde(default)]
    bandwidth: Option<Bucket>,
    #[serde(default)]
    ops: Option<Bucket>,
}

/// A bucket as upstream's limiter configuration names it, with no field
/// more.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Bucket {
    size: u64,
    refill_time: u64,
    #[serde(default)]
    one_time_burst: Option<u64>,
    #[serde(default)]
    burst_rate: Option<u64>,
    #[serde(default)]
    burst_seconds: Option<u64>,
    #[serde(default)]
    burst_recharge_seconds: Option<u64>,
}

impl From<Bucket> for TokenBucketConfig {
    fn from(bucket: Bucket) -> Self {
        TokenBucketConfig {
            size: bucket.size,
            one_time_burst: bucket.one_time_burst,
            refill_time: bucket.refill_time,
            burst_rate: bucket.burst_rate,
            burst_seconds: bucket.burst_seconds,
            burst_recharge_seconds: bucket.burst_recharge_seconds,
        }
    }
}

impl From<Limit> for RateLimiterConfig {
    fn from(limit: Limit) -> Self {
        RateLimiterConfig {
            bandwidth: limit.bandwidth.map(Into::into),
            ops: limit.ops.map(Into::into),
        }
    }
}

impl DeviceManager {
    /// Replaces the limit of the device named `id`.
    fn retune_rate_limiter(&self, id: &str, config: RateLimiterConfig) -> anyhow::Result<()> {
        let handle = self
            .virtio_devices
            .iter()
            .find(|handle| handle.id() == id)
            .ok_or_else(|| anyhow!("no device is named {id}"))?;
        let mut device = handle
            .virtio_device
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        device
            .retune_rate_limiter(config)
            .unwrap_or_else(|| Err(anyhow!("{id} has no limit that changes while it runs")))
    }
}

/// `vm.rate-limit`: the body above, no descriptor.
pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let Body {
        id,
        rate_limiter_config,
    } = json_body(body)?;
    let config = RateLimiterConfig::from(rate_limiter_config);
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        let vm = match &vmm.vm {
            VmOwnership::Owned(vm) => vm,
            VmOwnership::Migration { .. } => return Err(anyhow!("the VM is migrating")),
            VmOwnership::None => return Err(anyhow!("there is no running VM")),
        };
        vm.device_manager()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retune_rate_limiter(&id, config)?;
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_names_whole_buckets() {
        let body: Body = json_body(Some(
            br#"{"id": "disk0", "rate_limiter_config": {"bandwidth": {"size": 1000, "refill_time": 100}}}"#,
        ))
        .unwrap();
        assert_eq!(body.id, "disk0");
        let config = RateLimiterConfig::from(body.rate_limiter_config);
        assert_eq!(
            config,
            RateLimiterConfig {
                bandwidth: Some(TokenBucketConfig {
                    size: 1000,
                    refill_time: 100,
                    ..Default::default()
                }),
                ops: None,
            }
        );
    }

    #[test]
    fn an_empty_limit_frees_the_device() {
        let body: Body = json_body(Some(br#"{"id": "net0", "rate_limiter_config": {}}"#)).unwrap();
        assert_eq!(body.rate_limiter_config, Limit::default());
        assert_eq!(
            RateLimiterConfig::from(body.rate_limiter_config),
            RateLimiterConfig::default()
        );
    }

    #[test]
    fn unknown_fields_and_missing_ones_are_refused() {
        for body in [
            &br#"{"id": "net0"}"#[..],
            br#"{"rate_limiter_config": {}}"#,
            br#"{"id": "net0", "rate_limiter_config": {}, "x": 1}"#,
            br#"{"id": "net0", "rate_limiter_config": {"iops": {}}}"#,
            br#"{"id": "net0", "rate_limiter_config": {"ops": {"size": 1, "refill_time": 1, "x": 1}}}"#,
            br#"{"id": "net0", "rate_limiter_config": {"ops": {"size": 1}}}"#,
        ] {
            json_body::<Body>(Some(body)).unwrap_err();
        }
        json_body::<Body>(None).unwrap_err();
    }

    #[test]
    fn a_descriptor_is_refused() {
        let file = File::open("/dev/null").unwrap();
        let body = br#"{"id": "net0", "rate_limiter_config": {}}"#;
        match accept(Some(body), vec![file]) {
            Err(Refused(why)) => assert!(why.contains("descriptors"), "{why}"),
            Ok(_) => panic!("a descriptor was accepted"),
        }
        match accept(Some(body), vec![]) {
            Ok(Accepted::OnVmm(_)) => {}
            Ok(_) => panic!("answered on the HTTP thread"),
            Err(Refused(why)) => panic!("refused: {why}"),
        }
    }
}
