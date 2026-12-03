//! The served block devices a VM's drives stand on. A drive's base names its device through an
//! alias in the VM's chain directory, a link to the device's node in `/dev`, which the jailed
//! VMM may not open; the VMM opens a node of the same device in its run directory instead, and
//! the alias is pointed at it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Every alias in `chain_dir` that links a block device node: a served device a drive stands on.
pub(crate) fn served_aliases(chain_dir: &Path) -> Vec<PathBuf> {
    use std::os::unix::fs::FileTypeExt;
    let Ok(entries) = fs::read_dir(chain_dir) else {
        return Vec::new();
    };
    let mut aliases: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_symlink()))
        .map(|entry| entry.path())
        .filter(|path| fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device()))
        .collect();
    aliases.sort();
    aliases
}

/// Points `alias` at `node`: a new link renamed over the old, so the alias is never missing.
pub(crate) fn repoint(alias: &Path, node: &Path) -> io::Result<()> {
    let name = alias
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "an alias with no name"))?;
    let staged = alias.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
    match fs::remove_file(&staged) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    std::os::unix::fs::symlink(node, &staged)?;
    fs::rename(&staged, alias).inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

#[cfg(test)]
#[path = "device_nodes.test.rs"]
mod tests;
