//! The directory of a delta root's imports: each the whole content of a disk version that came
//! from elsewhere, as one sealed file over the image of holes, in a directory of its own. No
//! store is one of them, so what goes over the stores never meets one.
//!
//! No import outlives its process: the next one moves each aside before it admits a start, and
//! removes them behind it.

use std::fs;
use std::path::{Path, PathBuf};

use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::root::{DeltaRoot, create_dir, remove_tree, rename};

/// The directory of the imports in a delta root.
pub const IMPORTS_DIR: &str = "imports";

/// What the name of an import that an earlier process left begins with.
const LEFT_PREFIX: &str = "imported-left-";

fn names(dir: &Path) -> Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).context(IoSnafu {
                op: "list the imports",
                path: dir,
            });
        }
    };
    Ok(entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect())
}

/// Makes the directory `name` for a new import of `root`: a name that no import has yet.
pub fn begin_import(root: &DeltaRoot, name: &str) -> Result<PathBuf> {
    crate::names::check_name(name)?;
    let imports = root.path().join(IMPORTS_DIR);
    create_dir(&imports, 0o700)?;
    let dir = imports.join(name);
    fs::create_dir(&dir).context(IoSnafu {
        op: "make an import's directory",
        path: &dir,
    })?;
    Ok(dir)
}

/// Moves aside every import that an earlier process left in `root`. Answers how many there were.
pub fn leave_imports(root: &DeltaRoot) -> Result<usize> {
    let imports = root.path().join(IMPORTS_DIR);
    let mut left = 0;
    for name in names(&imports)? {
        if name.starts_with(LEFT_PREFIX) {
            continue;
        }
        let aside = imports.join(format!("{LEFT_PREFIX}{name}"));
        rename(&imports.join(&name), &aside)?;
        left += 1;
    }
    Ok(left)
}

/// Removes the imports that were moved aside in `root`. Answers how many went.
pub fn remove_left_imports(root: &DeltaRoot) -> Result<usize> {
    let imports = root.path().join(IMPORTS_DIR);
    let mut removed = 0;
    for name in names(&imports)? {
        if name.starts_with(LEFT_PREFIX) {
            remove_tree(&imports.join(&name))?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
#[path = "imports.test.rs"]
mod tests;
