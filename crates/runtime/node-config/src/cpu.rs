//! The `cpu` section: the node's CPU template catalog.

use std::path::PathBuf;

use serde::Deserialize;

use crate::values::Check;

/// The most files a catalog names: as many as a node's registration states it qualified.
pub const CPU_TEMPLATES_MAX: usize = 32;

/// `[cpu]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CpuTemplateSettings {
    /// `cpu.templates`: the catalog's files, each a template in the CPU template helper's format,
    /// absolute. Empty (the default) is no catalog: the node derives one template from its host
    /// CPU and applies none. Order means nothing: a create pins the qualified template that
    /// contains every other.
    pub templates: Vec<PathBuf>,
}

impl CpuTemplateSettings {
    /// Whether the node has a catalog.
    pub fn has_catalog(&self) -> bool {
        !self.templates.is_empty()
    }

    pub(crate) fn check(&self, check: &mut Check) {
        check.at_most("cpu.templates", self.templates.len(), CPU_TEMPLATES_MAX);
        for (index, path) in self.templates.iter().enumerate() {
            check.absolute("cpu.templates", path);
            if self.templates[..index].contains(path) {
                check.fail(
                    "cpu.templates",
                    format!("{} is named twice", path.display()),
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "cpu.test.rs"]
mod tests;
