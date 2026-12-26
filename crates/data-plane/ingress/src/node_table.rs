//! The node table: each admitted node's tag and data-plane origin, as an API server answers it.
//! It is kept in a file with no durability barrier, so a restart routes by it before the first
//! refresh; a file that cannot be read is passed over.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::NodeTag;
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{DataPlaneNode, DataPlaneNodeTable};

use crate::config::check_origin_url;

/// An origin in one spelling: `scheme://authority`, lower case, no trailing slash.
pub fn normalize_origin(url: &str) -> Option<String> {
    let uri = check_origin_url("an owner", url).ok()?;
    let scheme = uri.scheme_str()?;
    let authority = uri.authority()?.as_str().to_ascii_lowercase();
    Some(format!("{scheme}://{authority}"))
}

/// The table: tag to origin, and origin to tag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeTable {
    by_tag: ahash::AHashMap<NodeTag, Arc<str>>,
    by_origin: ahash::AHashMap<Arc<str>, NodeTag>,
    nodes: Vec<DataPlaneNode>,
    skipped: usize,
}

impl NodeTable {
    /// The table of an API server's answer; an entry whose tag or origin does not parse is
    /// skipped.
    pub fn new(table: &DataPlaneNodeTable) -> Self {
        let mut out = NodeTable::default();
        for node in &table.nodes {
            let (Ok(tag), Some(origin)) = (
                NodeTag::parse(&node.node_tag),
                normalize_origin(&node.data_plane_address),
            ) else {
                out.skipped += 1;
                continue;
            };
            let shared: Arc<str> = Arc::from(origin.as_str());
            out.by_tag.insert(tag, Arc::clone(&shared));
            out.by_origin.insert(shared, tag);
            out.nodes.push(DataPlaneNode::new(tag.to_string(), origin));
        }
        out.nodes.sort_by(|a, b| a.node_tag.cmp(&b.node_tag));
        out
    }

    /// Whether `other` names the same nodes at the same origins, in whatever order it was read.
    pub fn same_nodes(&self, other: &NodeTable) -> bool {
        self.nodes == other.nodes
    }

    /// The nodes' origins.
    pub fn origins(&self) -> impl Iterator<Item = &Arc<str>> {
        self.by_origin.keys()
    }

    /// The origin of the node with `tag`.
    pub fn origin(&self, tag: NodeTag) -> Option<&Arc<str>> {
        self.by_tag.get(&tag)
    }

    /// The tag of the node at `origin`.
    pub fn tag(&self, origin: &str) -> Option<NodeTag> {
        self.by_origin.get(origin).copied()
    }

    /// The nodes.
    pub fn len(&self) -> usize {
        self.by_tag.len()
    }

    /// Whether the table holds no node.
    pub fn is_empty(&self) -> bool {
        self.by_tag.is_empty()
    }

    /// The entries skipped.
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// The table as the API answers it.
    pub fn to_wire(&self) -> DataPlaneNodeTable {
        DataPlaneNodeTable::new(self.nodes.clone())
    }
}

/// Where the node table is kept between starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeTableFile {
    path: PathBuf,
}

impl NodeTableFile {
    /// The file at `path`.
    pub fn new(path: PathBuf) -> Self {
        NodeTableFile { path }
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The kept table; `None` when there is none or it cannot be read.
    pub fn load(&self) -> Option<NodeTable> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %self.path.display(), error = %error, "cannot read the kept node table; starting without it");
                }
                return None;
            }
        };
        match boundary::from_slice::<DataPlaneNodeTable>(&bytes) {
            Ok(table) => Some(NodeTable::new(&table)),
            Err(error) => {
                tracing::warn!(path = %self.path.display(), error = %error, "the kept node table does not decode; starting without it");
                None
            }
        }
    }

    /// Keeps `table`: written beside the file, then renamed over it, with no durability barrier.
    pub fn store(&self, table: &NodeTable) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(&table.to_wire()).map_err(std::io::Error::other)?;
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut staging = self.path.clone().into_os_string();
        staging.push(".next");
        let staging = PathBuf::from(staging);
        std::fs::write(&staging, bytes)?;
        // Addresses are no secret, and the desktop gateway of the host takes them from here.
        std::fs::set_permissions(&staging, Permissions::from_mode(0o640))?;
        std::fs::rename(&staging, &self.path)
    }
}

#[cfg(test)]
#[path = "node_table.test.rs"]
mod tests;
