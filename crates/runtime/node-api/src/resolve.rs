//! What turns a start's registered template or published checkpoint into what the engine
//! fetches: the template's VM and disk, or the checkpoint's closure files and chained disks.
//! Resolving reads the artifact's publication root from where it is published, through the
//! node's remote process ([`PublishedResolver`]).
//!
//! An authorized descriptor is checked from local state before anything is fetched: the agent
//! wire major the checkpoint's guest speaks must be one the node restores, and its CPU template
//! the node's own where the node states one; either refusal is `infeasible`. A `ready`
//! descriptor is read from its root; a `held` one only peers hold, which this node does not
//! import; a `sealed` or `committed` one only its producing node holds.

use std::sync::Arc;

use agentrun_domain::Size;
use agentrun_error::{BoxError, InternalCode};
use agentrun_identity::{ContentDigest, ObjectDigest, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{PublishedCheckpoint, PublishedReader};
use agentrun_node::{RemoteCheckpoint, RemoteDisk, TemplatePull};

use crate::error::NodeApiError;

/// Resolves the artifacts a start names that the node may not hold.
pub trait ArtifactResolver: Send + Sync + std::fmt::Debug {
    /// The checkpoint an authorized descriptor names, as the engine fetches it for the start
    /// of `sandbox`: its closure's files and the disks the publication stores as chains, read
    /// before `deadline_unix_ms`.
    fn checkpoint(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        sandbox: SandboxId,
        deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError>;

    /// The registered template `registered` names, booted under `reference`: where it is
    /// published, its VM and its writable disk's base, read before `deadline_unix_ms`.
    fn template(
        &self,
        registered: &internal::RegisteredTemplateRef,
        reference: &str,
        deadline_unix_ms: u64,
    ) -> Result<TemplatePull, BoxError>;
}

/// The node's resolver: a published checkpoint through the root its durable location names.
#[derive(Debug)]
pub struct PublishedResolver {
    reader: Arc<PublishedReader>,
    agent_majors: Vec<u32>,
    cpu_template: Option<String>,
}

fn boxed(error: NodeApiError) -> BoxError {
    BoxError::new(error)
}

/// The major of a `major.minor` agent wire.
fn wire_major(wire: &str) -> Option<u32> {
    let (major, minor) = wire.split_once('.')?;
    minor.parse::<u32>().ok()?;
    major.parse().ok()
}

impl PublishedResolver {
    /// The resolver over `reader`, admitting every agent wire and CPU template.
    pub fn new(reader: Arc<PublishedReader>) -> Self {
        PublishedResolver {
            reader,
            agent_majors: Vec::new(),
            cpu_template: None,
        }
    }

    /// The same resolver checking a descriptor against the agent wires the node restores
    /// (`major.minor` each) and its CPU template (none where empty).
    pub fn with_node(mut self, agent_wires: &[String], cpu_template: &str) -> Self {
        self.agent_majors = agent_wires.iter().filter_map(|w| wire_major(w)).collect();
        self.cpu_template = (!cpu_template.is_empty()).then(|| cpu_template.to_owned());
        self
    }

    fn check_local(&self, agent_wire: &str, cpu_template: &str) -> Result<(), NodeApiError> {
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

impl ArtifactResolver for PublishedResolver {
    fn checkpoint(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        sandbox: SandboxId,
        deadline_unix_ms: u64,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError> {
        let Some(ready) = &descriptor.ready else {
            if descriptor.held.is_some() {
                return Err(boxed(NodeApiError::unsupported(
                    "a checkpoint only peers hold: this node imports no closure from a peer",
                )));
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
        self.check_local(&ready.agent_wire, &ready.cpu_template)
            .map_err(boxed)?;
        let artifact = agentrun_identity::ArtifactId::parse(&ready.artifact_id)
            .map_err(|error| boxed(NodeApiError::invalid(format!("artifact: {error}"))))?;
        // The control plane authorized the read: the node evaluates no grant, and checks only
        // what the root binds.
        let manifest = ContentDigest::parse(&ready.manifest_digest)
            .map_err(|error| boxed(NodeApiError::invalid(format!("manifest digest: {error}"))))?;
        let chain = |chain: Option<&String>| -> Result<Option<ObjectDigest>, BoxError> {
            chain
                .map(|text| {
                    ObjectDigest::parse(text).map_err(|error| {
                        boxed(NodeApiError::invalid(format!("chain document: {error}")))
                    })
                })
                .transpose()
        };
        let size = match (ready.vcpus, ready.mem_mib) {
            (Some(vcpus), Some(mem_mib)) => Size::new(vcpus, mem_mib).ok(),
            _ => None,
        };
        self.reader
            .checkpoint(&PublishedCheckpoint {
                artifact,
                manifest,
                location: &ready.object_url,
                reader: sandbox.tenant(),
                sandbox,
                rootfs_chain: chain(ready.rootfs_chain.as_ref().map(|c| &c.document_digest))?,
                memory_chain: chain(ready.memory_chain.as_ref().map(|c| &c.document_digest))?,
                cpu_template: &ready.cpu_template,
                size,
                disk_mib: ready.disk_mib,
                deadline_unix_ms,
            })
            .map_err(BoxError::new)
    }

    fn template(
        &self,
        registered: &internal::RegisteredTemplateRef,
        _reference: &str,
        _deadline_unix_ms: u64,
    ) -> Result<TemplatePull, BoxError> {
        // The reference names the template's durable location and the copy of each object its
        // manifests name, so its objects are readable; what this node lacks is the VM of a
        // registered guest runtime (a tools image and a kernel by digest, a whole-disk root).
        let reason = match (&registered.durable_location, &registered.copies) {
            (None, _) | (_, None) => "its reference names no durable location or no copies",
            _ => "this node builds no VM of a registered guest runtime",
        };
        Err(boxed(NodeApiError::unsupported(format!(
            "the pull of registered template {}: {reason}",
            registered.artifact_id
        ))))
    }
}

#[cfg(test)]
#[path = "resolve.test.rs"]
mod tests;
