//! Node identity: the node ID, the incarnation, the process epoch, the node tag drawn once for
//! the node ID, and the owner lease key that signs the owner claim every VMM keeps.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::{InstanceId, NodeId, NodeTag, ProcessEpoch, SandboxId, TenantId};
use agentrun_node_store::{NodeIdentityRow, NodeStore, WriterUse};
use agentrun_vmm_ir::{OwnerClaim, OwnerKey};
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{IoSnafu, Result, StoreSnafu};

/// The owner lease key's file in the system directory.
pub const OWNER_KEY_FILE: &str = "owner.key";

/// The owner lease key's length.
const OWNER_KEY_LEN: usize = 32;

/// `N` random bytes from the kernel.
pub fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn io_error(what: &'static str, path: &Path) -> impl FnOnce(io::Error) -> crate::EngineError {
    let path = path.to_path_buf();
    move |error| IoSnafu { what, path }.into_error(error)
}

use snafu::IntoError;

/// Loads the owner lease key from `<system_dir>/owner.key`, creating it once: 32 random bytes,
/// mode 0600, written to a file of its own and linked into place, so two starts never hold two
/// keys. A key file that is a symlink, gives access to its group or others, or is not 32 bytes
/// refuses the start.
pub fn load_or_create_owner_key(system_dir: &Path) -> Result<OwnerKey> {
    let path = system_dir.join(OWNER_KEY_FILE);
    match read_owner_key(&path) {
        Ok(key) => return Ok(key),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("read the owner key", &path)(error)),
    }
    fs::create_dir_all(system_dir).map_err(io_error("create", system_dir))?;
    let staged = staged_path(system_dir);
    let bytes: [u8; OWNER_KEY_LEN] =
        random_bytes().map_err(io_error("draw the owner key", &path))?;
    let write = || -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)?;
        file.write_all(&bytes)?;
        match fs::hard_link(&staged, &path) {
            Ok(()) => Ok(()),
            // Another start linked its key first: that key stands.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error),
        }
    };
    let written = write();
    let _ = fs::remove_file(&staged);
    written.map_err(io_error("create the owner key", &path))?;
    read_owner_key(&path).map_err(io_error("read the owner key", &path))
}

fn staged_path(system_dir: &Path) -> PathBuf {
    system_dir.join(format!(".{OWNER_KEY_FILE}.{}.staged", std::process::id()))
}

fn read_owner_key(path: &Path) -> io::Result<OwnerKey> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the owner key is not a regular file",
        ));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the owner key gives access to its group or to others",
        ));
    }
    let bytes = fs::read(path)?;
    let key: [u8; OWNER_KEY_LEN] = bytes.as_slice().try_into().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the owner key holds {} bytes, not 32", bytes.len()),
        )
    })?;
    Ok(OwnerKey::from_bytes(key))
}

/// The node's tag and whether the control plane accepted it: shared by every copy of the
/// identity, so a tag drawn again before acceptance is the one every later start mints with.
#[derive(Debug)]
struct Tag {
    held: Mutex<(NodeTag, bool)>,
}

/// The node's identity for one process.
#[derive(Clone, Debug)]
pub struct NodeIdentity {
    node_id: NodeId,
    instance: InstanceId,
    process_epoch: ProcessEpoch,
    tag: Arc<Tag>,
    owner_key: OwnerKey,
}

impl NodeIdentity {
    /// The identity of `node_id` in incarnation `instance`: the tag the node database holds for
    /// the node ID, or one drawn now and stored; a new process epoch.
    pub fn establish(
        store: &NodeStore,
        node_id: NodeId,
        instance: InstanceId,
        owner_key: OwnerKey,
    ) -> Result<Self> {
        let stored = store
            .node()
            .read(|view| view.identity(&node_id))
            .context(StoreSnafu)?;
        let (node_tag, tag_accepted) = match stored {
            Some(row) => (row.node_tag, row.accepted),
            None => {
                let tag = draw_tag()?;
                store
                    .node()
                    .write(WriterUse::Registration, |txn| {
                        txn.put_identity(&NodeIdentityRow {
                            node_id: node_id.clone(),
                            node_tag: tag,
                            accepted: false,
                        })
                    })
                    .context(StoreSnafu)?;
                (tag, false)
            }
        };
        Ok(NodeIdentity {
            node_id,
            instance,
            process_epoch: ProcessEpoch::new_v7(),
            tag: Arc::new(Tag {
                held: Mutex::new((node_tag, tag_accepted)),
            }),
            owner_key,
        })
    }

    /// The node ID.
    pub fn node_id(&self) -> &NodeId {
        &self.node_id
    }

    /// The incarnation.
    pub fn instance(&self) -> InstanceId {
        self.instance
    }

    /// This process's epoch.
    pub fn process_epoch(&self) -> ProcessEpoch {
        self.process_epoch
    }

    /// The node tag: the last part of every sandbox ID the node mints.
    pub fn node_tag(&self) -> NodeTag {
        self.tag.held.lock().0
    }

    /// Whether the control plane accepted the tag.
    pub fn tag_accepted(&self) -> bool {
        self.tag.held.lock().1
    }

    /// Draws the tag again, as a registration that finds it bound to another node does before
    /// the control plane accepted it. Refused once the tag was accepted. Every copy of the
    /// identity sees the new tag.
    pub fn redraw_tag(&self, store: &NodeStore) -> Result<NodeTag> {
        let mut held = self.tag.held.lock();
        if held.1 {
            return Err(crate::EngineError::invalid(
                "the node tag was accepted and is never drawn again",
            ));
        }
        let tag = draw_tag()?;
        self.store_tag(store, tag, false)?;
        held.0 = tag;
        Ok(tag)
    }

    /// Records that the control plane accepted the tag.
    pub fn accept_tag(&self, store: &NodeStore) -> Result<()> {
        let mut held = self.tag.held.lock();
        if held.1 {
            return Ok(());
        }
        self.store_tag(store, held.0, true)?;
        held.1 = true;
        Ok(())
    }

    fn store_tag(&self, store: &NodeStore, tag: NodeTag, accepted: bool) -> Result<()> {
        store
            .node()
            .write(WriterUse::Registration, |txn| {
                txn.put_identity(&NodeIdentityRow {
                    node_id: self.node_id.clone(),
                    node_tag: tag,
                    accepted,
                })
            })
            .context(StoreSnafu)
    }

    /// The owner lease key.
    pub fn owner_key(&self) -> &OwnerKey {
        &self.owner_key
    }

    /// Signs the owner claim of a start of `sandbox` at `generation`, with a new nonce.
    pub fn sign_claim(
        &self,
        sandbox: SandboxId,
        tenant: Option<TenantId>,
        generation: u64,
    ) -> Result<OwnerClaim> {
        let nonce: [u8; 32] = random_bytes().map_err(io_error(
            "draw an owner claim's nonce",
            Path::new("/dev/urandom"),
        ))?;
        Ok(OwnerClaim::sign(
            &self.owner_key,
            sandbox,
            tenant,
            generation,
            nonce,
        ))
    }
}

fn draw_tag() -> Result<NodeTag> {
    let bytes: [u8; 8] =
        random_bytes().map_err(io_error("draw the node tag", Path::new("/dev/urandom")))?;
    let space = 36u64.pow(8);
    let value = u64::from_be_bytes(bytes) % space;
    NodeTag::from_value(value)
        .ok_or_else(|| crate::EngineError::invalid("a node tag outside its range"))
}

#[cfg(test)]
#[path = "identity.test.rs"]
mod tests;
