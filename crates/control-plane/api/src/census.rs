//! What the nodes of a cell can run of a template version: the classes of its nodes, and how many
//! nodes restore each startup checkpoint.
//!
//! It is counted at each read from the nodes that take creates now, and never stored: hardware and
//! VMMs change under a version that does not. Whether a node restores a checkpoint is asked of the
//! rule that places a create of it, so a read never promises what a create is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_api::models as public;
use agentrun_cp_placement::nodes::NodeList;
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{
    NodeKind, NodeTraits, PlacementConstraints, VirtRequirement, unmet_trait,
};
use ahash::AHashMap;

use crate::create::ready_startup;
use crate::nodes::{NodeEntry, kind_of};
use crate::targets::{Allowed, Memory, Needs, fact_of, is_of_kind, one_origin};

/// A node class: the memory its nodes save, and so what a checkpoint built on one of them is for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Class {
    /// The restore format's family.
    pub family: String,
    /// Its revision.
    pub revision: u64,
    /// The kind of node, where the format names one.
    pub kind: Option<NodeKind>,
    /// The processor its guests see.
    pub cpu_template: String,
}

impl Class {
    /// The class of `node`: its restore format and its current CPU template. None where it states
    /// no format.
    pub fn of(node: &NodeEntry) -> Option<Self> {
        let (family, revision) = node.restore_format.clone()?;
        Some(Class {
            family,
            revision,
            kind: node.kind,
            cpu_template: node.cpu_templates.first()?.clone(),
        })
    }

    /// The class a request names.
    pub fn asked(class: &public::NodeClass) -> Self {
        let format = &class.restore_format;
        Class {
            family: format.family.clone(),
            revision: format.revision,
            kind: format.virt.map(|virt| match virt {
                public::Virtualization::Hardware => NodeKind::Hardware,
                public::Virtualization::Pvm => NodeKind::Pvm,
            }),
            cpu_template: class.cpu_template.clone(),
        }
    }

    /// The class a startup checkpoint was built for.
    pub fn built_for(class: &internal::NodeClass) -> Self {
        let format = &class.restore_format;
        Class {
            family: format.family.clone(),
            revision: format.revision,
            kind: kind_of(format.virt),
            cpu_template: class.cpu_template.clone(),
        }
    }

    /// Whether `node`'s class is the one this names; a class that names no kind names every kind
    /// of its format.
    pub fn names(&self, node: &Class) -> bool {
        self.family == node.family
            && self.revision == node.revision
            && self.cpu_template == node.cpu_template
            && self.kind.is_none_or(|kind| node.kind == Some(kind))
    }

    /// Its public form.
    pub fn public(&self) -> public::NodeClass {
        public::NodeClass {
            restore_format: public::RestoreFormat {
                family: self.family.clone(),
                revision: self.revision,
                virt: self.kind.map(|kind| match kind {
                    NodeKind::Hardware => public::Virtualization::Hardware,
                    NodeKind::Pvm => public::Virtualization::Pvm,
                }),
            },
            cpu_template: self.cpu_template.clone(),
        }
    }

    /// Its form between processes.
    pub fn internal(&self) -> internal::NodeClass {
        internal::NodeClass {
            restore_format: internal::RestoreFormat {
                family: self.family.clone(),
                revision: self.revision,
                virt: self.kind.map(|kind| match kind {
                    NodeKind::Hardware => internal::Virt::Hardware,
                    NodeKind::Pvm => internal::Virt::Pvm,
                }),
                guest_link: None,
            },
            cpu_template: self.cpu_template.clone(),
        }
    }
}

impl std::fmt::Display for Class {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "restore format {} revision {}, CPU template {}",
            self.family, self.revision, self.cpu_template
        )
    }
}

/// The nodes that take a caller's creates now, counted by what they can run.
#[derive(Clone, Debug)]
pub struct Census {
    virt: VirtRequirement,
    /// How many nodes of one class state the same of themselves.
    alike: AHashMap<(Option<Class>, Arc<NodeTraits>), u64>,
}

impl Census {
    /// Counts the `nodes` that `facts` show taking creates, of the kind `virt` asks for. None where
    /// no node is heard, since a count of none would then say something it does not know.
    pub fn of<'a>(
        nodes: impl IntoIterator<Item = &'a NodeEntry>,
        facts: &NodeList,
        virt: VirtRequirement,
    ) -> Option<Self> {
        if facts.is_empty() {
            return None;
        }
        let mut alike: AHashMap<(Option<Class>, Arc<NodeTraits>), u64> = AHashMap::new();
        for node in nodes {
            let Some(fact) = fact_of(facts, node).filter(|fact| fact.placeable) else {
                continue;
            };
            if !is_of_kind(node, facts, virt) {
                continue;
            }
            *alike
                .entry((Class::of(node), Arc::clone(&fact.traits)))
                .or_default() += 1;
        }
        Some(Census { virt, alike })
    }

    /// What a create of the checkpoint `ready` of `record` asks of its node; none where no node the
    /// caller may use restores it.
    fn asks(
        &self,
        record: &internal::StoreTemplateRecord,
        ready: &internal::ReadyArtifactDescriptor,
    ) -> Option<PlacementConstraints> {
        let needs = Needs {
            origin: one_origin(Some(ready), Some(record)).ok()?,
            memory: Some(Memory::of_ready(ready)),
            ..Needs::default()
        };
        let allowed = Allowed {
            virt: self.virt,
            remote_memory: &[],
            rootfs: &[],
        };
        needs.constraints(allowed).ok()
    }

    /// What a create that boots `record` asks of its node; none where no node the caller may use
    /// has a kernel of the version.
    fn boots(&self, record: &internal::StoreTemplateRecord) -> Option<PlacementConstraints> {
        let allowed = Allowed {
            virt: self.virt,
            remote_memory: &[],
            rootfs: &[],
        };
        let needs = crate::create::boot_needs(record).ok()?;
        needs.constraints(allowed).ok()
    }

    /// Whether some node class restores none of the ready checkpoints of `record`: a create of its
    /// startup checkpoint is refused on every node of the class.
    fn leaves_a_class(&self, record: &internal::StoreTemplateRecord) -> bool {
        let ready: Vec<_> = (record.startups.iter())
            .map(|startup| ready_startup(record, startup))
            .collect();
        let (_, coverage) = self.count(record, &ready);
        coverage.iter().any(|class| !class.covered)
    }

    /// How many of `records` some node class restores no checkpoint of.
    pub fn uncovered<'a>(
        &self,
        records: impl IntoIterator<Item = &'a Arc<internal::StoreTemplateRecord>>,
    ) -> usize {
        (records.into_iter())
            .filter(|record| self.leaves_a_class(record))
            .count()
    }

    /// How many nodes restore each of the checkpoints `ready` of `record`, which are none where the
    /// checkpoint is not ready, and for each class whether some node of it restores one. A class
    /// whose nodes neither restore one nor boot the version is left out: none is ever built there.
    pub fn count(
        &self,
        record: &internal::StoreTemplateRecord,
        ready: &[Option<internal::ReadyArtifactDescriptor>],
    ) -> (Vec<u64>, Vec<public::TemplateCoverage>) {
        let mut restoring = vec![0; ready.len()];
        let mut classes: BTreeMap<&Class, (u64, bool)> = BTreeMap::new();
        // The classes that restore one, or build one.
        let mut served: BTreeSet<&Class> = BTreeSet::new();
        let asked: Vec<_> = ready
            .iter()
            .map(|ready| self.asks(record, ready.as_ref()?))
            .collect();
        let boots = self.boots(record);
        for ((class, traits), alike) in &self.alike {
            let mut covered = false;
            for (nodes, asked) in restoring.iter_mut().zip(&asked) {
                if asked
                    .as_ref()
                    .is_some_and(|asked| unmet_trait(traits, asked).is_none())
                {
                    *nodes += alike;
                    covered = true;
                }
            }
            if let Some(class) = class {
                let of = classes.entry(class).or_default();
                of.0 += alike;
                of.1 |= covered;
                let is_built_there =
                    |boot: &PlacementConstraints| unmet_trait(traits, boot).is_none();
                if covered || boots.as_ref().is_some_and(is_built_there) {
                    served.insert(class);
                }
            }
        }
        let coverage = classes
            .into_iter()
            .filter(|(class, _)| served.contains(class))
            .map(|(class, (nodes, covered))| public::TemplateCoverage {
                class: class.public(),
                nodes,
                covered,
            })
            .collect();
        (restoring, coverage)
    }
}

#[cfg(test)]
#[path = "census.test.rs"]
mod tests;
