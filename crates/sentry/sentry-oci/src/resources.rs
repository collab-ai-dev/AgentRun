//! `linux.resources`: the refusals, and the conversion to the files of a version 2 cgroup, written
//! in the order of the conversion table.

use std::collections::BTreeMap;

use agentrun_sentry_memory::MemorySoftLimit;
use serde::Deserialize;
use serde_json::Value;

use crate::error::{Error, refused};

/// `linux.resources` as a spec or `update` gives it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    /// Accepted and not applied: the sentry serves `/dev` itself.
    pub devices: Option<Value>,
    pub memory: Option<Memory>,
    pub cpu: Option<Cpu>,
    pub pids: Option<Pids>,
    #[serde(rename = "blockIO")]
    pub block_io: Option<BlockIo>,
    pub hugepage_limits: Option<Vec<HugepageLimit>>,
    pub network: Option<Value>,
    pub rdma: Option<BTreeMap<String, Value>>,
    pub unified: Option<BTreeMap<String, String>>,
}

/// `memory`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub limit: Option<i64>,
    pub reservation: Option<i64>,
    pub swap: Option<i64>,
    pub kernel: Option<i64>,
    #[serde(rename = "kernelTCP")]
    pub kernel_tcp: Option<i64>,
    pub swappiness: Option<u64>,
    #[serde(rename = "disableOOMKiller")]
    pub disable_oom_killer: Option<bool>,
    pub use_hierarchy: Option<bool>,
    pub check_before_update: Option<bool>,
}

/// `cpu`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cpu {
    pub shares: Option<u64>,
    pub quota: Option<i64>,
    pub burst: Option<u64>,
    pub period: Option<u64>,
    pub realtime_runtime: Option<i64>,
    pub realtime_period: Option<u64>,
    pub cpus: Option<String>,
    pub mems: Option<String>,
    pub idle: Option<i64>,
}

/// `pids`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Pids {
    pub limit: Option<i64>,
}

/// `blockIO`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockIo {
    pub weight: Option<u16>,
    /// Accepted and not applied.
    pub leaf_weight: Option<u16>,
    pub weight_device: Option<Vec<Value>>,
    pub throttle_read_bps_device: Option<Vec<Value>>,
    pub throttle_write_bps_device: Option<Vec<Value>>,
    #[serde(rename = "throttleReadIOPSDevice")]
    pub throttle_read_iops_device: Option<Vec<Value>>,
    #[serde(rename = "throttleWriteIOPSDevice")]
    pub throttle_write_iops_device: Option<Vec<Value>>,
}

/// One entry of `hugepageLimits`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HugepageLimit {
    pub page_size: String,
    pub limit: u64,
}

/// One write of a cgroup file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CgroupWrite {
    pub file: String,
    pub value: String,
}

impl CgroupWrite {
    fn new(file: &str, value: impl Into<String>) -> CgroupWrite {
        CgroupWrite {
            file: file.to_owned(),
            value: value.into(),
        }
    }

    /// Whether a missing file skips this write: a `0` of `memory.swap.max` where the guest has
    /// no swap.
    pub fn skips_when_missing(&self) -> bool {
        self.file == "memory.swap.max" && self.value == "0"
    }
}

fn max_or(value: i64) -> String {
    if value < 0 {
        "max".to_owned()
    } else {
        value.to_string()
    }
}

/// Checks the resources and converts them to the writes of their cgroup files, in order.
pub fn plan(resources: &Resources) -> Result<Vec<CgroupWrite>, Error> {
    check(resources)?;
    let mut out = Vec::new();
    let unified = resources.unified.as_ref();
    if let Some(m) = &resources.memory {
        if let Some(r) = m.reservation {
            out.push(CgroupWrite::new("memory.low", max_or(r)));
        }
        if let Some(limit) = m.limit.filter(|l| *l != 0) {
            out.push(CgroupWrite::new("memory.max", max_or(limit)));
            if !unified.is_some_and(|u| u.contains_key("memory.high")) {
                let high = if limit < 0 {
                    "max".to_owned()
                } else {
                    MemorySoftLimit::below(limit.unsigned_abs()).0.to_string()
                };
                out.push(CgroupWrite::new("memory.high", high));
            }
        }
        if let Some(swap) = m.swap {
            let limit = m.limit.unwrap_or(0);
            let value = match swap {
                0 if limit == -1 => Some("max".to_owned()),
                0 => None,
                -1 => Some("max".to_owned()),
                s => {
                    if limit <= 0 {
                        return Err(refused(
                            "linux.resources.memory.swap needs a memory limit above 0",
                        ));
                    }
                    if s < limit {
                        return Err(refused(format!(
                            "linux.resources.memory.swap {s} is below the memory limit {limit}: swap counts memory plus swap"
                        )));
                    }
                    Some((s - limit).to_string())
                }
            };
            if let Some(v) = value {
                out.push(CgroupWrite::new("memory.swap.max", v));
            }
        }
    }
    if let Some(c) = &resources.cpu {
        if let Some(shares) = c.shares.filter(|s| *s != 0) {
            let weight = 1 + (shares.clamp(2, 262_144) - 2) * 9999 / 262_142;
            out.push(CgroupWrite::new("cpu.weight", weight.to_string()));
        }
        let quota = c.quota.unwrap_or(0);
        let period = c.period.unwrap_or(0);
        if quota != 0 || period != 0 {
            let quota = if quota <= 0 {
                "max".to_owned()
            } else {
                quota.to_string()
            };
            let period = if period == 0 { 100_000 } else { period };
            out.push(CgroupWrite::new("cpu.max", format!("{quota} {period}")));
        }
        if let Some(burst) = c.burst {
            out.push(CgroupWrite::new("cpu.max.burst", burst.to_string()));
        }
        if let Some(idle) = c.idle {
            out.push(CgroupWrite::new("cpu.idle", idle.to_string()));
        }
        if let Some(cpus) = c.cpus.as_deref().filter(|s| !s.is_empty()) {
            out.push(CgroupWrite::new("cpuset.cpus", cpus));
        }
        if let Some(mems) = c.mems.as_deref().filter(|s| !s.is_empty()) {
            out.push(CgroupWrite::new("cpuset.mems", mems));
        }
    }
    if let Some(limit) = resources.pids.as_ref().and_then(|p| p.limit) {
        let value = if limit > 0 {
            limit.to_string()
        } else {
            "max".to_owned()
        };
        out.push(CgroupWrite::new("pids.max", value));
    }
    if let Some(weight) = resources
        .block_io
        .as_ref()
        .and_then(|b| b.weight)
        .filter(|w| *w != 0)
    {
        let w = u32::from(weight).clamp(10, 1000);
        let value = 1 + (w - 10) * 9999 / 990;
        out.push(CgroupWrite::new("io.weight", format!("default {value}")));
    }
    for (key, value) in unified.into_iter().flatten() {
        out.push(CgroupWrite::new(key, value.as_str()));
    }
    Ok(out)
}

/// The refusals of `linux.resources`, each naming its property.
fn check(r: &Resources) -> Result<(), Error> {
    if r.hugepage_limits.iter().flatten().any(|h| h.limit != 0) {
        return Err(refused(
            "linux.resources.hugepageLimits is not supported by the sentry, which serves no huge page",
        ));
    }
    if r.rdma.as_ref().is_some_and(|m| !m.is_empty()) {
        return Err(refused(
            "linux.resources.rdma is not supported by the sentry",
        ));
    }
    if r.network.is_some() {
        return Err(refused(
            "linux.resources.network is not supported by the sentry",
        ));
    }
    if let Some(m) = &r.memory {
        if m.disable_oom_killer == Some(true) {
            return Err(refused(
                "linux.resources.memory.disableOOMKiller is not supported by the sentry",
            ));
        }
        if m.swappiness.is_some_and(|s| s != 0) {
            return Err(refused(
                "linux.resources.memory.swappiness is not supported by the sentry: cgroup version 2 has none",
            ));
        }
    }
    if let Some(c) = &r.cpu {
        if c.realtime_runtime.is_some_and(|v| v != 0) {
            return Err(refused(
                "linux.resources.cpu.realtimeRuntime is not supported by the sentry",
            ));
        }
        if c.realtime_period.is_some_and(|v| v != 0) {
            return Err(refused(
                "linux.resources.cpu.realtimePeriod is not supported by the sentry",
            ));
        }
    }
    if let Some(b) = &r.block_io {
        for (name, rules) in [
            ("weightDevice", &b.weight_device),
            ("throttleReadBpsDevice", &b.throttle_read_bps_device),
            ("throttleWriteBpsDevice", &b.throttle_write_bps_device),
            ("throttleReadIOPSDevice", &b.throttle_read_iops_device),
            ("throttleWriteIOPSDevice", &b.throttle_write_iops_device),
        ] {
            if rules.as_ref().is_some_and(|v| !v.is_empty()) {
                return Err(refused(format!(
                    "linux.resources.blockIO.{name} is not supported by the sentry"
                )));
            }
        }
    }
    for key in r.unified.iter().flat_map(|u| u.keys()) {
        if key.contains('/') || key.starts_with('.') || !key.contains('.') {
            return Err(refused(format!(
                "linux.resources.unified: \"{key}\" is not a cgroup file"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "resources.test.rs"]
mod tests;
