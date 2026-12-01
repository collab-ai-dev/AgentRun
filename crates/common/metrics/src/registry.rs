//! The registry: every family a process renders, sorted by name.

use std::fmt;
use std::sync::{PoisonError, RwLock};

use crate::counter::Counter;
use crate::descriptor::Descriptor;
use crate::family::{Collection, MetricFamily, MetricKind};

/// The family that counts the families a registry refused for a name conflict.
const NAME_CONFLICTS: Descriptor = Descriptor::new(
    "agentrun_metrics_name_conflicts_total",
    "Families not registered because a family registered before them holds their name or one of their sample names",
);

/// The sample names a family of each kind writes: its name with each suffix.
const HISTOGRAM_SUFFIXES: [&str; 4] = ["", "_bucket", "_sum", "_count"];

/// The families one process renders. Families are statics, registered once at start; the
/// registry keeps them sorted by name, so the encoder writes them in that order.
///
/// A family whose name, or one of whose sample names (a histogram's `_bucket`, `_sum` and
/// `_count`), is already taken is a name conflict: it is counted in
/// `agentrun_metrics_name_conflicts_total`, which every registry renders, and it is not written.
pub struct Registry {
    families: RwLock<Vec<&'static dyn MetricFamily>>,
    conflicts: Counter,
}

impl Registry {
    /// An empty registry. It is `const`, so a process may keep its registry in a `static`.
    pub const fn new() -> Self {
        Self {
            families: RwLock::new(Vec::new()),
            conflicts: Counter::new(NAME_CONFLICTS),
        }
    }

    /// Registers a family. Returns `false`, and writes nothing more, when the family is already
    /// registered or its name conflicts with a registered family's; a conflict is counted.
    pub fn register(&self, family: &'static dyn MetricFamily) -> bool {
        let mut families = self
            .families
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if families
            .iter()
            .any(|registered| std::ptr::addr_eq(*registered, family))
        {
            return false;
        }
        let builtin: &dyn MetricFamily = &self.conflicts;
        let taken = families
            .iter()
            .map(|registered| *registered as &dyn MetricFamily)
            .chain(std::iter::once(builtin))
            .any(|registered| names_overlap(registered, family));
        if taken {
            self.conflicts.inc();
            return false;
        }
        let name = family.descriptor().name();
        let at = families.partition_point(|registered| registered.descriptor().name() < name);
        families.insert(at, family);
        true
    }

    /// Registers every family of a collection. Returns the number registered.
    pub fn register_collection(&self, collection: &'static dyn Collection) -> usize {
        let mut registered = 0;
        collection.visit(&mut |family| {
            if self.register(family) {
                registered += 1;
            }
        });
        registered
    }

    /// The families refused for a name conflict since the registry was made.
    pub fn name_conflicts(&self) -> u64 {
        self.conflicts.value()
    }

    /// The number of families registered, without the registry's own.
    pub fn len(&self) -> usize {
        self.families
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether no family is registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Calls `visitor` with every family, the registry's own included, in the order of their names.
    pub fn visit(&self, visitor: &mut dyn FnMut(&dyn MetricFamily)) {
        let families = self.families.read().unwrap_or_else(PoisonError::into_inner);
        let builtin: &dyn MetricFamily = &self.conflicts;
        let builtin_name = builtin.descriptor().name();
        let mut builtin_written = false;
        for family in families.iter() {
            if !builtin_written && builtin_name < family.descriptor().name() {
                visitor(builtin);
                builtin_written = true;
            }
            visitor(*family);
        }
        if !builtin_written {
            visitor(builtin);
        }
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Registry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registry")
            .field("families", &self.len())
            .field("name_conflicts", &self.name_conflicts())
            .finish()
    }
}

fn sample_suffixes(kind: MetricKind) -> &'static [&'static str] {
    match kind {
        MetricKind::Histogram => &HISTOGRAM_SUFFIXES,
        MetricKind::Counter | MetricKind::Gauge => &HISTOGRAM_SUFFIXES[..1],
    }
}

/// Whether two families would write a line of one name.
fn names_overlap(a: &dyn MetricFamily, b: &dyn MetricFamily) -> bool {
    let (a_name, b_name) = (a.descriptor().name(), b.descriptor().name());
    sample_suffixes(a.kind()).iter().any(|a_suffix| {
        sample_suffixes(b.kind()).iter().any(|b_suffix| {
            a_name.len() + a_suffix.len() == b_name.len() + b_suffix.len()
                && a_name
                    .bytes()
                    .chain(a_suffix.bytes())
                    .eq(b_name.bytes().chain(b_suffix.bytes()))
        })
    })
}

#[cfg(test)]
#[path = "registry.test.rs"]
mod tests;
