//! Where the node keeps what it holds of published closures.

use std::path::{Path, PathBuf};

use agentrun_publication::store::{OBJECTS_DIR, ROOTS_DIR};

use crate::compose::PUBLISHED_DIR;

/// Where the node keeps what it may serve a peer. Every user of what the node holds takes it from
/// here: the provider, the inventory it states, the imports (which link what is there before they
/// fetch) and the backings. So the node states nothing that its provider would not serve.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldDirs {
    /// Complete objects, each a file named by its name.
    pub objects: Vec<PathBuf>,
    /// Chain documents, which are objects named by their content.
    pub documents: Vec<PathBuf>,
    /// Publication roots.
    pub roots: Vec<PathBuf>,
}

impl HeldDirs {
    /// The hydration store; the publication store at `store`; and the one of the data directory
    /// that holds `imports_root`, where the node installs the closures it imported from a peer. The
    /// last two are one directory where the artifact root is the data directory.
    pub fn new(hydration_dirs: &[PathBuf], store: &Path, imports_root: &Path) -> Self {
        let mut stores = vec![store.to_path_buf()];
        if let Some(data) = imports_root.parent() {
            let installed = data.join(PUBLISHED_DIR);
            if installed != store {
                stores.push(installed);
            }
        }
        let of_stores = |name: &str| stores.iter().map(|store| store.join(name)).collect();
        let kept: Vec<PathBuf> = of_stores(OBJECTS_DIR);
        HeldDirs {
            objects: [hydration_dirs, &kept].concat(),
            documents: [&kept, hydration_dirs].concat(),
            roots: of_stores(ROOTS_DIR),
        }
    }

    /// These, and the objects of the templates that the node file declares, which lie whole in
    /// `template_dirs`.
    pub fn with_templates(mut self, template_dirs: &[PathBuf]) -> Self {
        for dir in template_dirs {
            if !self.objects.contains(dir) {
                self.objects.push(dir.clone());
            }
        }
        self
    }
}

#[cfg(test)]
#[path = "held_dirs.test.rs"]
mod tests;
