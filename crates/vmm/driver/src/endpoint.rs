//! Borrowed endpoints: a backend never owns a host resource it attaches.
//!
//! The control process holds every owner ([`EndpointOwner`]) for the VM's life and lends a view.
//! Each owner carries the device and inode the node observed at preparation, and a kernel device
//! identity carries the process epoch that allocated it. Before use, every endpoint is compared
//! with a fresh observation; the result, a [`BorrowedEndpoint`], is the only type a backend
//! receives. An endpoint with no observation fails `stale_endpoint` (a conflict).

use std::fmt;
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use agentrun_identity::ProcessEpoch;
use agentrun_vmm_ir::VmDescription;
use serde::{Deserialize, Serialize};

use crate::error::{DriverError, Result, StaleEndpointSnafu};

/// The device and inode of a file: what "the same file" means to the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileIdentity {
    pub dev: u64,
    pub ino: u64,
}

impl FileIdentity {
    /// The identity of a file's metadata.
    pub fn of_metadata(metadata: &Metadata) -> Self {
        FileIdentity {
            dev: metadata.dev(),
            ino: metadata.ino(),
        }
    }

    /// The identity of the file at `path`, following symbolic links.
    pub fn of_path(path: &Path) -> io::Result<Self> {
        std::fs::metadata(path).map(|metadata| FileIdentity::of_metadata(&metadata))
    }

    /// The identity of the file a descriptor holds.
    pub fn of_fd(fd: BorrowedFd<'_>) -> io::Result<Self> {
        let file = File::from(fd.try_clone_to_owned()?);
        file.metadata()
            .map(|metadata| FileIdentity::of_metadata(&metadata))
    }
}

/// What an endpoint is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndpointKind {
    /// A regular file: an image, a writer, a memory file.
    File,
    /// A kernel device the node allocated (a served block device, a memory device).
    Device,
    /// One queue of a jail's TAP.
    TapQueue,
    /// A network namespace.
    Namespace,
    /// A Unix socket of a helper (a filesystem daemon, a pager).
    Socket,
}

/// An endpoint the control process holds for a VM's life.
pub struct EndpointOwner {
    label: String,
    kind: EndpointKind,
    fd: Option<OwnedFd>,
    path: Option<PathBuf>,
    observed: Option<FileIdentity>,
    epoch: Option<ProcessEpoch>,
}

impl EndpointOwner {
    /// An owner of an open descriptor, observed now.
    pub fn from_fd(label: impl Into<String>, kind: EndpointKind, fd: OwnedFd) -> io::Result<Self> {
        let observed = FileIdentity::of_fd(fd.as_fd())?;
        Ok(EndpointOwner {
            label: label.into(),
            kind,
            fd: Some(fd),
            path: None,
            observed: Some(observed),
            epoch: None,
        })
    }

    /// An owner of a path, observed now.
    pub fn from_path(
        label: impl Into<String>,
        kind: EndpointKind,
        path: impl Into<PathBuf>,
    ) -> io::Result<Self> {
        let path = path.into();
        let observed = FileIdentity::of_path(&path)?;
        Ok(EndpointOwner {
            label: label.into(),
            kind,
            fd: None,
            path: Some(path),
            observed: Some(observed),
            epoch: None,
        })
    }

    /// An owner the node never observed: lending it fails.
    pub fn unobserved(
        label: impl Into<String>,
        kind: EndpointKind,
        path: impl Into<PathBuf>,
    ) -> Self {
        EndpointOwner {
            label: label.into(),
            kind,
            fd: None,
            path: Some(path.into()),
            observed: None,
            epoch: None,
        }
    }

    /// Also names the path a descriptor's file was opened at.
    pub fn at_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Records the process epoch that allocated a kernel device.
    pub fn allocated_by(mut self, epoch: ProcessEpoch) -> Self {
        self.epoch = Some(epoch);
        self
    }

    /// The endpoint's label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// What the endpoint is.
    pub fn kind(&self) -> EndpointKind {
        self.kind
    }

    /// The identity observed at preparation.
    pub fn observed(&self) -> Option<FileIdentity> {
        self.observed
    }

    /// Compares the endpoint with a fresh observation and lends it. `epoch` is this control
    /// process's epoch: a device another epoch allocated is stale.
    pub fn lend(&self, epoch: ProcessEpoch) -> Result<BorrowedEndpoint<'_>> {
        let Some(observed) = self.observed else {
            return self.stale("the node never observed it");
        };
        if self.kind == EndpointKind::Device && self.epoch.is_some_and(|e| e != epoch) {
            return self.stale("another process epoch allocated the device");
        }
        let fresh = match (&self.fd, &self.path) {
            (Some(fd), _) => FileIdentity::of_fd(fd.as_fd()),
            (None, Some(path)) => FileIdentity::of_path(path),
            (None, None) => return self.stale("it names neither a descriptor nor a path"),
        };
        match fresh {
            Ok(fresh) if fresh == observed => {}
            Ok(_) => return self.stale("its device and inode changed since preparation"),
            Err(_) => return self.stale("it cannot be observed again"),
        }
        // A descriptor's path, where named, must still reach the same file.
        if let (Some(_), Some(path)) = (&self.fd, &self.path) {
            match FileIdentity::of_path(path) {
                Ok(at_path) if at_path == observed => {}
                _ => return self.stale("its path now names another file"),
            }
        }
        Ok(BorrowedEndpoint {
            owner: self,
            identity: observed,
        })
    }

    fn stale<T>(&self, reason: &'static str) -> Result<T> {
        StaleEndpointSnafu {
            endpoint: self.label.clone(),
            reason,
        }
        .fail()
    }
}

impl fmt::Debug for EndpointOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EndpointOwner")
            .field("label", &self.label)
            .field("kind", &self.kind)
            .field("path", &self.path)
            .field("observed", &self.observed)
            .finish_non_exhaustive()
    }
}

/// An endpoint checked against a fresh observation: the only form a backend receives.
#[derive(Clone, Copy)]
pub struct BorrowedEndpoint<'a> {
    owner: &'a EndpointOwner,
    identity: FileIdentity,
}

impl<'a> BorrowedEndpoint<'a> {
    /// The endpoint's label.
    pub fn label(&self) -> &'a str {
        &self.owner.label
    }

    /// What the endpoint is.
    pub fn kind(&self) -> EndpointKind {
        self.owner.kind
    }

    /// The path, where the endpoint has one.
    pub fn path(&self) -> Option<&'a Path> {
        self.owner.path.as_deref()
    }

    /// The descriptor, where the endpoint is one. A VMM that needs its own copy duplicates it.
    pub fn fd(&self) -> Option<BorrowedFd<'a>> {
        self.owner.fd.as_ref().map(AsFd::as_fd)
    }

    /// The identity the lend checked.
    pub fn identity(&self) -> FileIdentity {
        self.identity
    }
}

impl fmt::Debug for BorrowedEndpoint<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BorrowedEndpoint")
            .field("label", &self.owner.label)
            .field("kind", &self.owner.kind)
            .field("identity", &self.identity)
            .finish()
    }
}

/// A VM's network, in one of two closed forms. No backend opens a TAP by name.
#[derive(Debug)]
pub enum NetworkAttachment<'a> {
    /// No NIC.
    None,
    /// The jail's TAP queues and the hub's namespace path: the VMM inherits a copy of each
    /// queue without entering the namespace.
    JailTaps {
        queues: Vec<BorrowedEndpoint<'a>>,
        namespace: BorrowedEndpoint<'a>,
    },
}

impl NetworkAttachment<'_> {
    /// Checks the attachment against the VM: no NIC takes none, and a NIC takes one TAP queue
    /// for each of its queue pairs and the hub's namespace.
    pub fn check(&self, description: &VmDescription) -> Result<()> {
        let queues_wanted: usize = description
            .spec()
            .nics
            .iter()
            .map(|nic| usize::from(nic.queue_pairs))
            .sum();
        match self {
            NetworkAttachment::None if queues_wanted == 0 => Ok(()),
            NetworkAttachment::None => Err(DriverError::unsupported(
                "the network hand-off",
                "the VM has a NIC and no TAP queue was lent",
            )),
            NetworkAttachment::JailTaps { queues, namespace } => {
                if queues_wanted == 0 {
                    return Err(DriverError::unsupported(
                        "the network hand-off",
                        "TAP queues were lent to a VM with no NIC",
                    ));
                }
                if queues.len() != queues_wanted {
                    return Err(DriverError::unsupported(
                        "the network hand-off",
                        format!(
                            "{} TAP queues for {queues_wanted} queue pairs",
                            queues.len()
                        ),
                    ));
                }
                if queues
                    .iter()
                    .any(|q| q.kind() != EndpointKind::TapQueue || q.fd().is_none())
                {
                    return Err(DriverError::unsupported(
                        "the network hand-off",
                        "a lent queue is not an open TAP queue",
                    ));
                }
                if namespace.kind() != EndpointKind::Namespace {
                    return Err(DriverError::unsupported(
                        "the network hand-off",
                        "the hub's namespace is not a namespace",
                    ));
                }
                Ok(())
            }
        }
    }

    /// The number of TAP queues lent.
    pub fn queue_count(&self) -> usize {
        match self {
            NetworkAttachment::None => 0,
            NetworkAttachment::JailTaps { queues, .. } => queues.len(),
        }
    }
}

#[cfg(test)]
#[path = "endpoint.test.rs"]
mod tests;
