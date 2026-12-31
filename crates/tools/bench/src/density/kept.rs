//! What a guest keeps that its host sees only as the guest's memory: the free lists of its CPUs, the
//! names that its kernel remembers, and its page cache.

use std::sync::Arc;

use agentrun_sdk::SandboxId;
use serde::Serialize;
use tokio::task::JoinSet;

use crate::density::guest::CALL;
use crate::density::place::{Load, agent};
use crate::density::report::Spread;

/// Prints a name and a number of KiB for each. The names stand in the memory that the group of
/// the workload is charged for.
const SCRIPT: &str = r#"awk '$1 == "count:" {n += $2} END {print "free_lists", n * 4}' /proc/zoneinfo
awk '$1 == "slab_reclaimable" {print "names", int($2 / 1024)}' /sys/fs/cgroup/user/memory.stat
awk '$1 == "Buffers:" || $1 == "Cached:" {n += $2} END {print "files", n}' /proc/meminfo
awk '$1 == "SUnreclaim:" {print "kernel_objects", $2}' /proc/meminfo"#;

/// What some guests keep, in KiB.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Kept {
    pub asked: usize,
    /// The free lists of the guest's CPUs: free, and in no report to the host.
    pub free_lists_kib: Option<Spread>,
    /// The names and inodes that the workload met.
    pub names_kib: Option<Spread>,
    pub files_kib: Option<Spread>,
    pub kernel_objects_kib: Option<Spread>,
    pub failures: Vec<String>,
}

/// What one guest answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Answer {
    free_lists: Option<u64>,
    names: Option<u64>,
    files: Option<u64>,
    kernel_objects: Option<u64>,
}

fn parse(output: &str) -> Answer {
    let of = |name: &str| {
        output.lines().find_map(|line| {
            line.strip_prefix(name)?
                .strip_prefix(' ')?
                .trim()
                .parse()
                .ok()
        })
    };
    Answer {
        free_lists: of("free_lists"),
        names: of("names"),
        files: of("files"),
        kernel_objects: of("kernel_objects"),
    }
}

/// Asks the guests of `ids` through their agents, all at once.
pub async fn read(load: &Arc<Load>, ids: &[SandboxId]) -> Kept {
    let mut asked = JoinSet::new();
    for id in ids {
        let (load, id) = (Arc::clone(load), *id);
        asked.spawn(async move { agent(&load, &id, SCRIPT, CALL).await });
    }
    let mut kept = Kept {
        asked: ids.len(),
        ..Kept::default()
    };
    let mut answers = Vec::new();
    for answer in asked.join_all().await {
        match answer {
            Ok(output) => answers.push(parse(&output)),
            Err(why) => kept.failures.push(why),
        }
    }
    let spread =
        |of: fn(&Answer) -> Option<u64>| Spread::of(answers.iter().filter_map(of).collect());
    kept.free_lists_kib = spread(|answer| answer.free_lists);
    kept.names_kib = spread(|answer| answer.names);
    kept.files_kib = spread(|answer| answer.files);
    kept.kernel_objects_kib = spread(|answer| answer.kernel_objects);
    kept
}

#[cfg(test)]
#[path = "kept.test.rs"]
mod tests;
