//! What turns a start's registered template or published checkpoint into what the engine
//! fetches: the template's VM and disk, or the checkpoint's closure files and chained disks.
//! Resolving reads the artifact's publication root from where it is published, through the
//! node's remote process ([`PublishedResolver`]).
//!
//! An authorized descriptor is checked from local state before anything is fetched: the agent
//! wire major the checkpoint's guest speaks must be one the node restores, and its CPU template
//! the node's own where the node states one; either refusal is `infeasible`. A `ready`
//! descriptor is read from its root; a `held` one only peers hold, and its root is the one the
//! hold imported into the node's publication store; a `sealed` or `committed` one only its
//! producing node holds.

use std::sync::Arc;

use agentrun_domain::Size;
use agentrun_error::{BoxError, InternalCode};
use agentrun_identity::{ContentDigest, ObjectDigest, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{MAX_SOURCE_ADDRESSES, SeedPeer, is_endpoint_id};
use agentrun_node::subsystems::{PublishedCheckpoint, PublishedReader};
use agentrun_node::{RegisteredRoot, RemoteCheckpoint, RemoteDisk};

use crate::error::NodeApiError;

/// Resolves the artifacts a start names that the node may not hold.
pub trait ArtifactResolver: Send + Sync + std::fmt::Debug {
    /// The checkpoint an authorized descriptor names, as the engine fetches it for the start
    /// of `sandbox`: its closure's files and the disks the publication stores as chains, read
    /// before `deadline_unix_ms`. One whose memory `mode` restores is refused where the node does
    /// not read it; a cold boot takes the disks alone, which every node reads.
    fn checkpoint(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        sandbox: SandboxId,
        mode: internal::ResumeMode,
        deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError>;

    /// The documents of the registered template `registered` names, booted under
    /// `reference`, read before `deadline_unix_ms`: the engine builds its VM from them.
    fn template(
        &self,
        registered: &internal::RegisteredTemplateRef,
        reference: &str,
        deadline_unix_ms: u64,
    ) -> Result<RegisteredRoot, BoxError>;

    /// The canonical bytes of the inline network policy that the checkpoint an authorized
    /// descriptor names carries, read before `deadline_unix_ms` for the start of `sandbox`; none
    /// where it carries none, or this node resolves none.
    fn network_policy(
        &self,
        _descriptor: &internal::AuthorizedArtifactDescriptor,
        _sandbox: SandboxId,
        _deadline_unix_ms: u64,
    ) -> Result<Option<Vec<u8>>, BoxError> {
        Ok(None)
    }

    /// A startup checkpoint a push of template targets names, as a restore of it would fetch it
    /// for `sandbox`, read before `deadline_unix_ms` with no grant: what its lay-out writes and
    /// fills.
    fn startup(
        &self,
        _startup: &internal::RegisteredStartupRef,
        _sandbox: SandboxId,
        _deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError> {
        Err(boxed(NodeApiError::unsupported(
            "a pushed startup checkpoint: this node resolves none",
        )))
    }
}

/// The node's resolver: a published checkpoint through the root its durable location names.
#[derive(Debug)]
pub struct PublishedResolver {
    reader: Arc<PublishedReader>,
    agent_majors: Vec<u32>,
    cpu_template: Option<String>,
    format: Option<internal::RestoreFormat>,
}

/// The memory base a descriptor names; it ranks nodes alone, so one that does not read is none.
fn base_of(named: Option<&str>) -> Option<agentrun_identity::ArtifactId> {
    named.and_then(|named| agentrun_identity::ArtifactId::parse(named).ok())
}

fn boxed(error: NodeApiError) -> BoxError {
    BoxError::new(error)
}

/// A holder as a seed names it; one with no address, or one that does not parse, is left out: the
/// remote process refuses a seed with such a peer whole.
fn seed_peer(holder: &internal::PeerHolder) -> Option<SeedPeer> {
    let direct_addresses = holder
        .direct_addresses
        .iter()
        .map(|address| address.parse())
        .take(MAX_SOURCE_ADDRESSES)
        .collect::<Result<Vec<std::net::SocketAddr>, _>>()
        .ok()
        .filter(|addresses| !addresses.is_empty() && is_endpoint_id(&holder.endpoint_id))?;
    Some(SeedPeer {
        endpoint: holder.endpoint_id.clone(),
        node_instance: format!(
            "{}/{}",
            holder.instance.node_id, holder.instance.instance_uid
        ),
        direct_addresses,
    })
}

/// The major of a `major.minor` agent wire.
fn wire_major(wire: &str) -> Option<u32> {
    let (major, minor) = wire.split_once('.')?;
    minor.parse::<u32>().ok()?;
    major.parse().ok()
}

/// The digest of a chain document a descriptor names.
fn document_digest(text: Option<&String>) -> Result<Option<ObjectDigest>, BoxError> {
    text.map(|text| {
        ObjectDigest::parse(text)
            .map_err(|error| boxed(NodeApiError::invalid(format!("chain document: {error}"))))
    })
    .transpose()
}

fn artifact_of(text: &str) -> Result<agentrun_identity::ArtifactId, BoxError> {
    agentrun_identity::ArtifactId::parse(text)
        .map_err(|error| boxed(NodeApiError::invalid(format!("artifact: {error}"))))
}

fn manifest_of(text: &str) -> Result<ContentDigest, BoxError> {
    ContentDigest::parse(text)
        .map_err(|error| boxed(NodeApiError::invalid(format!("manifest digest: {error}"))))
}

/// The published checkpoint `ready` names, as the reader is asked for it. The control plane
/// authorized the read: the node evaluates no grant, and checks only what the root binds.
fn published<'a>(
    ready: &'a internal::ReadyArtifactDescriptor,
    sandbox: SandboxId,
    deadline_unix_ms: u64,
    holders: &'a [SeedPeer],
) -> Result<PublishedCheckpoint<'a>, BoxError> {
    let size = match (ready.vcpus, ready.mem_mib) {
        (Some(vcpus), Some(mem_mib)) => Size::new(vcpus, mem_mib).ok(),
        _ => None,
    };
    Ok(PublishedCheckpoint {
        artifact: artifact_of(&ready.artifact_id)?,
        manifest: manifest_of(&ready.manifest_digest)?,
        location: &ready.object_url,
        reader: sandbox.tenant(),
        sandbox,
        rootfs_chain: document_digest(ready.rootfs_chain.as_ref().map(|c| &c.document_digest))?,
        memory_chain: document_digest(ready.memory_chain.as_ref().map(|c| &c.document_digest))?,
        cpu_template: &ready.cpu_template,
        memory_base: base_of(ready.memory_base.as_deref()),
        size,
        disk_mib: ready.disk_mib,
        deadline_unix_ms,
        holders,
        held_root: None,
    })
}

/// The checkpoint only peers hold that `held` names, as the reader is asked for it: its root is
/// the one the hold imported into the node's publication store.
fn imported<'a>(
    held: &'a internal::HeldArtifactDescriptor,
    sandbox: SandboxId,
    deadline_unix_ms: u64,
    holders: &'a [SeedPeer],
) -> Result<PublishedCheckpoint<'a>, BoxError> {
    let root = ObjectDigest::parse(&held.root)
        .map_err(|error| boxed(NodeApiError::invalid(format!("root: {error}"))))?;
    Ok(PublishedCheckpoint {
        artifact: artifact_of(&held.artifact_id)?,
        manifest: manifest_of(&held.manifest_digest)?,
        location: "",
        reader: sandbox.tenant(),
        sandbox,
        rootfs_chain: document_digest(held.rootfs_chain.as_ref().map(|c| &c.document_digest))?,
        memory_chain: document_digest(held.memory_chain.as_ref().map(|c| &c.document_digest))?,
        cpu_template: &held.cpu_template,
        memory_base: base_of(held.memory_base.as_deref()),
        size: Size::new(held.vcpus, held.mem_mib).ok(),
        disk_mib: Some(held.disk_mib),
        deadline_unix_ms,
        holders,
        held_root: Some(root),
    })
}

impl PublishedResolver {
    /// The resolver over `reader`, admitting every agent wire and CPU template.
    pub fn new(reader: Arc<PublishedReader>) -> Self {
        PublishedResolver {
            reader,
            agent_majors: Vec::new(),
            cpu_template: None,
            format: None,
        }
    }

    /// The same resolver checking a descriptor against the agent wires the node restores
    /// (`major.minor` each), its CPU template (none where empty) and its restore format.
    pub fn with_node(
        mut self,
        agent_wires: &[String],
        cpu_template: &str,
        format: internal::RestoreFormat,
    ) -> Self {
        self.format = Some(format);
        self.agent_majors = agent_wires.iter().filter_map(|w| wire_major(w)).collect();
        self.cpu_template = (!cpu_template.is_empty()).then(|| cpu_template.to_owned());
        self
    }

    /// Refuses, before anything is read or admitted, a memory that this node does not restore, so
    /// that placement takes another node.
    fn check_memory(
        &self,
        agent_wire: &str,
        cpu_template: &str,
        saved: &internal::RestoreFormat,
    ) -> Result<(), NodeApiError> {
        if let Some(own) = &self.format {
            crate::facts::inventory::check_format(own, saved)?;
        }
        if !self.agent_majors.is_empty() {
            let major = wire_major(agent_wire).ok_or_else(|| {
                NodeApiError::invalid(format!("the descriptor's agent wire {agent_wire:?}"))
            })?;
            if !self.agent_majors.contains(&major) {
                return Err(NodeApiError::refused(
                    InternalCode::Infeasible,
                    format!(
                        "the checkpoint's guest speaks agent wire {major}, which this node does not restore"
                    ),
                ));
            }
        }
        if let Some(own) = &self.cpu_template
            && own != cpu_template
        {
            return Err(NodeApiError::refused(
                InternalCode::Infeasible,
                format!("the checkpoint's CPU template {cpu_template} is not this node's"),
            ));
        }
        Ok(())
    }
}

impl PublishedResolver {
    /// A checkpoint only peers hold: the closure the hold imported, its root read from the
    /// node's publication store; what the import left out is read from the holders.
    fn held(
        &self,
        held: &internal::HeldArtifactDescriptor,
        sandbox: SandboxId,
        mode: internal::ResumeMode,
        deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError> {
        if mode == internal::ResumeMode::MemoryRestore {
            self.check_memory(&held.agent_wire, &held.cpu_template, &held.restore_format)
                .map_err(boxed)?;
        }
        let holders = held
            .holders
            .iter()
            .filter_map(seed_peer)
            .collect::<Vec<_>>();
        let asked = imported(held, sandbox, deadline_unix_ms, &holders)?;
        self.reader.checkpoint(&asked).map_err(BoxError::new)
    }
}

impl ArtifactResolver for PublishedResolver {
    fn checkpoint(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        sandbox: SandboxId,
        mode: internal::ResumeMode,
        deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError> {
        let Some(ready) = &descriptor.ready else {
            if let Some(held) = &descriptor.held {
                return self.held(held, sandbox, mode, deadline_unix_ms);
            }
            if descriptor.sealed.is_some() || descriptor.committed.is_some() {
                return Err(boxed(NodeApiError::refused(
                    InternalCode::NotHeld,
                    "a checkpoint only the node that sealed it holds",
                )));
            }
            return Err(boxed(NodeApiError::invalid(
                "the artifact descriptor names no artifact",
            )));
        };
        if mode == internal::ResumeMode::MemoryRestore {
            self.check_memory(
                &ready.agent_wire,
                &ready.cpu_template,
                &ready.restore_format,
            )
            .map_err(boxed)?;
        }
        // The holders the descriptor names: the restore reads from them from its first read.
        let holders = ready
            .holders
            .iter()
            .flatten()
            .filter_map(seed_peer)
            .collect::<Vec<_>>();
        let asked = published(ready, sandbox, deadline_unix_ms, &holders)?;
        self.reader.checkpoint(&asked).map_err(BoxError::new)
    }

    fn network_policy(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        sandbox: SandboxId,
        deadline_unix_ms: u64,
    ) -> Result<Option<Vec<u8>>, BoxError> {
        let ready = descriptor.ready.as_ref();
        let held = descriptor.held.as_ref().filter(|_| ready.is_none());
        let named = (ready.and_then(|ready| ready.holders.as_ref()))
            .or_else(|| held.map(|held| &held.holders));
        let holders = named.into_iter().flatten().filter_map(seed_peer);
        let holders = holders.collect::<Vec<_>>();
        let asked = match (ready, held) {
            (Some(ready), _) => published(ready, sandbox, deadline_unix_ms, &holders)?,
            (None, Some(held)) => imported(held, sandbox, deadline_unix_ms, &holders)?,
            (None, None) => return Ok(None),
        };
        self.reader.network_policy(&asked).map_err(BoxError::new)
    }

    fn template(
        &self,
        registered: &internal::RegisteredTemplateRef,
        reference: &str,
        deadline_unix_ms: u64,
    ) -> Result<RegisteredRoot, BoxError> {
        if registered.artifact_id != reference {
            return Err(boxed(NodeApiError::invalid(
                "the start names another template than its reference",
            )));
        }
        // The pinned tools' agent must speak a wire this node speaks.
        if let Some(tools) = &registered.tools
            && !self.agent_majors.is_empty()
        {
            let major = wire_major(&tools.agent_wire).ok_or_else(|| {
                boxed(NodeApiError::invalid(format!(
                    "the tools' agent wire {:?}",
                    tools.agent_wire
                )))
            })?;
            if !self.agent_majors.contains(&major) {
                return Err(boxed(NodeApiError::refused(
                    InternalCode::Infeasible,
                    format!(
                        "the template's tools speak agent wire {major}, which this node does not"
                    ),
                )));
            }
        }
        self.reader.registered(registered, deadline_unix_ms)
    }

    fn startup(
        &self,
        startup: &internal::RegisteredStartupRef,
        sandbox: SandboxId,
        deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError> {
        self.check_memory(
            &startup.agent_wire,
            &startup.cpu_template,
            &startup.restore_format,
        )
        .map_err(boxed)?;
        let artifact = artifact_of(&startup.artifact_id)?;
        self.reader
            .checkpoint(&PublishedCheckpoint {
                artifact,
                manifest: manifest_of(&startup.manifest_digest)?,
                location: &startup.object_url,
                reader: sandbox.tenant(),
                sandbox,
                rootfs_chain: document_digest(
                    startup.rootfs_chain.as_ref().map(|c| &c.document_digest),
                )?,
                memory_chain: document_digest(
                    startup.memory_chain.as_ref().map(|c| &c.document_digest),
                )?,
                cpu_template: &startup.cpu_template,
                // It is a startup checkpoint: its own base.
                memory_base: Some(artifact),
                size: Size::new(startup.vcpus, startup.mem_mib).ok(),
                disk_mib: Some(startup.disk_mib),
                deadline_unix_ms,
                holders: &[],
                held_root: None,
            })
            .map_err(BoxError::new)
    }
}

#[cfg(test)]
#[path = "resolve.test.rs"]
mod tests;
