//! Block device nodes a jailed VMM opens. A served device a drive or a memory writer stands on
//! lives in `/dev`, which no ruleset grants: a symbolic link to it is checked where it leads, and a
//! hard link of a node of `/dev` crosses filesystems. So the node makes a node of the same device
//! number where the VMM's ruleset grants the `ioctl`s of device nodes (its delta directory), owned
//! by user 0 and read by a group: each served alias of a VM's chain directory becomes such a node
//! in place, read by every VMM's group, and a restore's memory device gets one read by the
//! restoring VMM's own group alone. The VMM itself never makes a node.
//!
//! A node is made with `mknodat`, on Linux only; elsewhere the making is refused `unsupported`.
//! A data directory a node is made in must not be mounted `nodev`.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The mode of a shared node: user 0 and its group read it.
pub const NODE_MODE: u32 = 0o440;

/// Every alias at the top of `chain_dir` that links a block device: a served device a drive or a
/// memory writer stands on, not yet a node of its own.
pub fn served_aliases(chain_dir: &Path) -> Vec<PathBuf> {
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

/// Makes `alias`, a link to a block device, a node of that device under the same name: the node
/// is made beside it, given to its readers by `share` (its group and mode), and renamed over the
/// link, so the alias is never missing and never names a node its readers cannot open.
pub fn alias_as_node(alias: &Path, share: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let name = alias
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "an alias with no name"))?;
    let staged = alias.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
    let made = make_device_node(alias, &staged, None)
        .and_then(|()| share(&staged))
        .and_then(|()| fs::rename(&staged, alias));
    made.inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

/// Makes each served alias of `chain_dir` a node of its device, read by every VMM's `group`
/// (mode [`NODE_MODE`]).
pub fn give_served_devices(chain_dir: &Path, group: u32) -> io::Result<()> {
    for alias in served_aliases(chain_dir) {
        alias_as_node(&alias, |node| share_node(node, group)).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("make {} a node of its device: {error}", alias.display()),
            )
        })?;
    }
    Ok(())
}

/// Makes `node` a block device node of the device `device` names (followed where it is a link),
/// in place of any file of that name: owned by this process, read by its `group` (mode
/// [`NODE_MODE`]) where one is given, else by its owner alone.
pub fn make_device_node(device: &Path, node: &Path, group: Option<u32>) -> io::Result<()> {
    let meta = fs::metadata(device)?;
    if !meta.file_type().is_block_device() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is no block device", device.display()),
        ));
    }
    match fs::remove_file(node) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    make_block_node(node, meta.rdev())?;
    match group {
        Some(gid) => share_node(node, gid),
        None => Ok(()),
    }
}

/// Gives `node` to `group` to read, mode [`NODE_MODE`]; the node is never followed.
pub fn share_node(node: &Path, group: u32) -> io::Result<()> {
    std::os::unix::fs::lchown(node, None, Some(group))?;
    fs::set_permissions(node, fs::Permissions::from_mode(NODE_MODE))
}

/// Makes `node` a block device node of device `number`, read by its owner alone until it is
/// shared.
#[cfg(target_os = "linux")]
fn make_block_node(node: &Path, number: u64) -> io::Result<()> {
    rustix::fs::mknodat(
        rustix::fs::CWD,
        node,
        rustix::fs::FileType::BlockDevice,
        rustix::fs::Mode::from_raw_mode(0o400),
        number,
    )
    .map_err(io::Error::from)
}

/// Block device nodes are made on Linux only.
#[cfg(not(target_os = "linux"))]
fn make_block_node(_node: &Path, _number: u64) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a block device node is made on Linux only",
    ))
}

#[cfg(test)]
#[path = "device_nodes.test.rs"]
mod tests;
