//! What the cell sells and what is asked of it: the node classes, the shapes of the creates and
//! the order they come in.

use agentrun_launch::Charge;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::draw::{key, mix};
use crate::error::{IoSnafu, JsonSnafu, Result, refuse};

/// Quantities of the two resources a scenario prices; each create also claims one sandbox slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Resources {
    pub(crate) vcpus: u64,
    pub(crate) memory_mib: u64,
}

impl Resources {
    /// The charge of one sandbox of this shape.
    pub(crate) fn charge(self) -> Charge {
        Charge::new(1, self.vcpus * 1_000, self.memory_mib, DISK_MIB, 1)
    }
}

/// Nodes of one kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NodeClass {
    pub(crate) name: String,
    /// Its part of the nodes, in percent.
    pub(crate) percent: f64,
    /// What a node has.
    pub(crate) resources: Resources,
    /// What it sells of its vCPUs and memory over what it has; the run's factor where absent.
    #[serde(default)]
    pub(crate) oversubscription: Option<f64>,
    #[serde(default)]
    pub(crate) capabilities: Vec<String>,
}

/// Creates of one shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Workload {
    pub(crate) name: String,
    /// Its part of the creates, in percent; none where the phases name it.
    #[serde(default)]
    pub(crate) percent: f64,
    pub(crate) resources: Resources,
    /// A capability its node must have.
    #[serde(default)]
    pub(crate) requires: Option<String>,
}

/// Creates of one shape in a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Phase {
    pub(crate) workload: String,
    pub(crate) count: u64,
}

/// A cell and its creates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scenario {
    pub(crate) schema: u32,
    pub(crate) node_classes: Vec<NodeClass>,
    pub(crate) workloads: Vec<Workload>,
    /// The creates in order; drawn by the workloads' percentages where empty.
    #[serde(default)]
    pub(crate) phases: Vec<Phase>,
    /// The shape whose remaining fit is sampled.
    pub(crate) probe: Resources,
}

/// The sandbox slots of a node, and its network slots: never the scarce resource of a scenario.
const SANDBOX_SLOTS: u64 = 4_096;

/// The disk of a sandbox; a node has it for each of its slots.
const DISK_MIB: u64 = 4_096;

const BUILT_IN: [(&str, &str); 7] = [
    ("small", include_str!("scenarios/small.json")),
    ("mixed", include_str!("scenarios/mixed.json")),
    (
        "fragmentation",
        include_str!("scenarios/fragmentation.json"),
    ),
    (
        "heterogeneous",
        include_str!("scenarios/heterogeneous.json"),
    ),
    ("large-fleet", include_str!("scenarios/large-fleet.json")),
    ("business-mix", include_str!("scenarios/business-mix.json")),
    ("turnover", include_str!("scenarios/turnover.json")),
];

impl Scenario {
    /// The scenario of a built-in name, or of a file.
    pub(crate) fn load(name: &str) -> Result<Self> {
        let built_in = BUILT_IN.iter().find(|(known, _)| *known == name);
        let text = match built_in {
            Some((_, text)) => (*text).to_owned(),
            None => std::fs::read_to_string(name).context(IoSnafu {
                what: "reading the scenario",
            })?,
        };
        let scenario: Scenario = serde_json::from_str(&text).context(JsonSnafu {
            what: "decoding the scenario",
        })?;
        scenario.check()?;
        Ok(scenario)
    }

    fn check(&self) -> Result<()> {
        let whole = |of: f64| (of - 100.0).abs() < 0.01;
        if self.schema != 1 {
            return refuse("the scenario", "a schema other than 1");
        }
        if self.node_classes.is_empty() || self.workloads.is_empty() {
            return refuse("the scenario", "no node class, or no workload");
        }
        if !whole(self.node_classes.iter().map(|class| class.percent).sum()) {
            return refuse("the scenario", "node classes that are not 100 % together");
        }
        if self.phases.is_empty() && !whole(self.workloads.iter().map(|load| load.percent).sum()) {
            return refuse("the scenario", "workloads that are not 100 % together");
        }
        for phase in &self.phases {
            if !self
                .workloads
                .iter()
                .any(|load| load.name == phase.workload)
            {
                return refuse(
                    "the scenario",
                    format!("a phase of the unknown workload {}", phase.workload),
                );
            }
        }
        Ok(())
    }

    /// The creates its phases count; none where the run decides.
    pub(crate) fn creates(&self) -> Option<u64> {
        (!self.phases.is_empty()).then(|| self.phases.iter().map(|phase| phase.count).sum())
    }

    /// The class of each of `nodes` nodes: each class by its largest remainder, spread over the
    /// nodes.
    pub(crate) fn classes(&self, nodes: usize) -> Vec<usize> {
        let mut left: Vec<(usize, f64)> = self
            .node_classes
            .iter()
            .enumerate()
            .map(|(index, class)| (index, class.percent * nodes as f64 / 100.0))
            .collect();
        let shares: Vec<f64> = left.iter().map(|(_, share)| *share).collect();
        (0..nodes)
            .map(|at| {
                // The class furthest behind its part of the nodes so far.
                let behind = |(index, given): &(usize, f64)| {
                    shares[*index] * (at + 1) as f64 / nodes as f64 - (shares[*index] - given)
                };
                let mut best = 0;
                for of in 1..left.len() {
                    if behind(&left[of]) > behind(&left[best]) + 1e-9 {
                        best = of;
                    }
                }
                left[best].1 -= 1.0;
                left[best].0
            })
            .collect()
    }

    /// The room a node of `class` sells, at the run's `factor`.
    pub(crate) fn sells(&self, class: usize, factor: f64) -> Charge {
        let class = &self.node_classes[class];
        let factor = class.oversubscription.unwrap_or(factor);
        let sold = |of: u64| (of as f64 * factor).round() as u64;
        Charge::new(
            SANDBOX_SLOTS,
            sold(class.resources.vcpus * 1_000),
            sold(class.resources.memory_mib),
            SANDBOX_SLOTS * DISK_MIB,
            SANDBOX_SLOTS,
        )
    }

    /// The workload of create `index` of a run of `seed`.
    pub(crate) fn workload(&self, seed: u64, index: u64) -> usize {
        if !self.phases.is_empty() {
            let mut upto = 0;
            for phase in &self.phases {
                upto += phase.count;
                if index < upto {
                    return self
                        .workloads
                        .iter()
                        .position(|load| load.name == phase.workload)
                        .unwrap_or(0);
                }
            }
        }
        let at = (mix(key(&[seed, 0x5348, index])) % 10_000) as f64 / 100.0;
        let mut upto = 0.0;
        for (of, load) in self.workloads.iter().enumerate() {
            upto += load.percent;
            if at < upto {
                return of;
            }
        }
        self.workloads.len() - 1
    }
}

#[cfg(test)]
#[path = "scenario.test.rs"]
mod tests;
