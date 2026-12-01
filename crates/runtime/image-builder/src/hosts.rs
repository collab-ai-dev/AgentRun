//! Loopback names: a template's `/etc/hosts` names `localhost`.
//!
//! A container runtime writes `/etc/hosts` at each start, so a container image holds an empty
//! one, and a guest booted from it would resolve no `localhost`. Where the image's file names
//! no `localhost`, the build writes the names a container runtime writes, and the guest's host
//! name, ahead of the image's own entries. The template holds the file, so a boot and a restore
//! pay nothing for it.

use crate::content::ContentStore;
use crate::error::{Result, bad_input, refuse};
use crate::tree::{FileData, Metadata, Node, NodeKind, StagingTree};

/// The names written ahead of an image's entries, tab-separated.
pub const LOOPBACK_NAMES: &[u8] = b"127.0.0.1\tlocalhost\n\
::1\tlocalhost\tip6-localhost\tip6-loopback\n\
fe00::0\tip6-localnet\n\
ff00::0\tip6-mcastprefix\n\
ff02::1\tip6-allnodes\n\
ff02::2\tip6-allrouters\n\
127.0.1.1\tsandbox\n";

/// The largest `/etc/hosts` the build reads.
const MAX_HOSTS_BYTES: u64 = 1 << 20;

/// Which `/etc/hosts` a template holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostsSource {
    /// The image's own, which names `localhost`.
    Image,
    /// The one the build wrote.
    Written,
}

impl HostsSource {
    /// The source's text in a build report.
    pub const fn as_str(self) -> &'static str {
        match self {
            HostsSource::Image => "image",
            HostsSource::Written => "written",
        }
    }
}

/// Whether a hosts file names `localhost`: an entry, outside a comment, has it as a name, in
/// any case.
pub fn names_localhost(content: &[u8]) -> bool {
    content.split(|&b| b == b'\n').any(|line| {
        let line = match line.iter().position(|&b| b == b'#') {
            Some(hash) => &line[..hash],
            None => line,
        };
        line.split(|b| b.is_ascii_whitespace())
            .filter(|word| !word.is_empty())
            .skip(1)
            .any(|name| name.eq_ignore_ascii_case(b"localhost"))
    })
}

/// Makes the tree's `/etc/hosts` name `localhost`, reading the image's file inside the tree's
/// root. An image whose file names `localhost` keeps it.
pub fn ensure_loopback_names(
    tree: &mut StagingTree,
    store: &mut ContentStore,
) -> Result<HostsSource> {
    let mut existing = Vec::new();
    let mut meta = Metadata::with_mode(0o644);
    if let Some(id) = tree.find(b"etc/hosts", true)? {
        let node = tree.node(id)?;
        match &node.kind {
            NodeKind::File(FileData::Stored(content)) => {
                existing = store.read_all(content, MAX_HOSTS_BYTES)?;
                meta = node.meta.clone();
            }
            NodeKind::File(FileData::Mapped { .. }) => {
                return bad_input("a hosts file whose bytes the build does not hold");
            }
            _ => return refuse("/etc/hosts", "not a regular file"),
        }
    }
    if names_localhost(&existing) {
        return Ok(HostsSource::Image);
    }
    let mut written = LOOPBACK_NAMES.to_vec();
    written.extend_from_slice(&existing);
    let content = store.store_bytes(&written)?;
    let components = [b"etc".to_vec(), b"hosts".to_vec()];
    let Some(place) = tree.place(&components, Some(&Metadata::with_mode(0o755)))? else {
        return refuse("/etc/hosts", "no place for it");
    };
    tree.put(
        &place,
        Node::new(meta, NodeKind::File(FileData::Stored(content))),
    )?;
    Ok(HostsSource::Written)
}

#[cfg(test)]
#[path = "hosts.test.rs"]
mod tests;
