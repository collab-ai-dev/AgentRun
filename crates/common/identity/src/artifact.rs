//! Artifact IDs and assigned object names.

use std::fmt;
use std::str::FromStr;

use crate::error::{IdentityError, Refusal, Result, refuse};
use crate::hash::{SharedHash, v8};
use crate::names::TenantId;
use crate::operation::OperationId;
use crate::sandbox::SandboxId;
use crate::uuid::{Uuid, text_serde};

const KIND: &str = "artifact ID";

/// An artifact ID: `art1-{tenant}-{uuid}` for a private artifact and `art1-pub-{tenant}-{uuid}`
/// for a published one. The owner and the publication never change; a denied read answers as
/// an absence.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtifactId {
    published: bool,
    tenant: TenantId,
    uuid: Uuid,
}

/// The purpose of an artifact an operation makes on a managed cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtifactPurpose {
    ForkSource,
    StartupCheckpoint,
    TemplatePublish,
    TemplatePublishStartup,
    Toolkit,
}

impl ArtifactPurpose {
    /// The purpose's ASCII text in the derivation.
    pub const fn as_str(self) -> &'static str {
        match self {
            ArtifactPurpose::ForkSource => "fork-source",
            ArtifactPurpose::StartupCheckpoint => "startup-checkpoint",
            ArtifactPurpose::TemplatePublish => "template-publish",
            ArtifactPurpose::TemplatePublishStartup => "template-publish-startup",
            ArtifactPurpose::Toolkit => "toolkit",
        }
    }
}

impl ArtifactId {
    /// The artifact ID of these parts.
    pub const fn new(published: bool, tenant: TenantId, uuid: Uuid) -> Self {
        ArtifactId {
            published,
            tenant,
            uuid,
        }
    }

    /// Parses an artifact ID; the tenant must parse.
    pub fn parse(text: &str) -> Result<Self> {
        let Some(rest) = text.strip_prefix("art1-") else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        let (published, rest) = match rest.strip_prefix("pub-") {
            Some(rest) => (true, rest),
            None => (false, rest),
        };
        let Some((tenant, uuid)) = rest.split_once('-') else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        Ok(ArtifactId {
            published,
            tenant: TenantId::parse(tenant)?,
            uuid: Uuid::parse_kind(KIND, uuid)?,
        })
    }

    /// Whether the artifact is published.
    pub const fn is_published(&self) -> bool {
        self.published
    }

    /// The owning tenant.
    pub const fn tenant(&self) -> TenantId {
        self.tenant
    }

    /// The `{uuid}`.
    pub const fn uuid(&self) -> Uuid {
        self.uuid
    }

    /// The recovery checkpoint of sandbox `sandbox` at tenancy `tenancy`, taken by pause
    /// operation `pause`: `v8(H("agentrun-archive-artifact", sandbox, tenancy, pause))`. The
    /// node that publishes it and the API server that commits it derive the same ID.
    pub fn archive(sandbox: SandboxId, tenancy: u64, pause: OperationId) -> Self {
        let d = SharedHash::new("agentrun-archive-artifact")
            .text(&sandbox.to_string())
            .u64(tenancy)
            .uuid(pause.uuid())
            .finish();
        ArtifactId::new(false, sandbox.tenant(), v8(&d))
    }

    /// The artifact of a durable disk version `version`:
    /// `v8(H("agentrun-disk-version-artifact", sandbox, uuid))`, in the tenant's private space. The
    /// node that uploads it and the API server that commits it derive the same ID, from the
    /// parsed ID and never from its text.
    pub fn disk_version(version: crate::disk_version::DiskVersionId) -> Self {
        let d = SharedHash::new("agentrun-disk-version-artifact")
            .text(&version.sandbox().to_string())
            .uuid(version.uuid())
            .finish();
        ArtifactId::new(false, version.tenant(), v8(&d))
    }

    /// An artifact an operation makes on a managed cell:
    /// `v8(H("agentrun-operation-artifact", operation, purpose))`. A retry of the operation
    /// names the same artifact.
    pub fn of_operation(
        published: bool,
        tenant: TenantId,
        operation: OperationId,
        purpose: ArtifactPurpose,
    ) -> Self {
        let d = SharedHash::new("agentrun-operation-artifact")
            .uuid(operation.uuid())
            .text(purpose.as_str())
            .finish();
        ArtifactId::new(published, tenant, v8(&d))
    }

    /// Any other artifact: a random UUIDv7 that the API server or the standalone node mints.
    pub fn new_v7(published: bool, tenant: TenantId) -> Self {
        ArtifactId::new(published, tenant, Uuid::now_v7())
    }
}

impl fmt::Display for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let public = if self.published { "pub-" } else { "" };
        write!(f, "art1-{public}{}-{}", self.tenant, self.uuid)
    }
}

impl fmt::Debug for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ArtifactId({self})")
    }
}

impl FromStr for ArtifactId {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        ArtifactId::parse(text)
    }
}

text_serde!(ArtifactId);

/// An assigned name, `uuid7:{tenant}-{uuid}`: the name the writer of an object that a guest's
/// writes make assigns, with the tenant whose guest wrote the bytes. A name stands for one byte
/// string; the object's blocks carry CRC32C.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssignedName {
    tenant: TenantId,
    uuid: Uuid,
}

impl AssignedName {
    /// A new assigned name: a random UUIDv7.
    pub fn new_v7(tenant: TenantId) -> Self {
        AssignedName {
            tenant,
            uuid: Uuid::now_v7(),
        }
    }

    /// The assigned name of these parts; the UUID must be version 7.
    pub fn new(tenant: TenantId, uuid: Uuid) -> Result<Self> {
        if uuid.version() != 7 {
            return refuse("assigned name", Refusal::InvalidVersion);
        }
        Ok(AssignedName { tenant, uuid })
    }

    /// Parses `uuid7:{tenant}-{uuid}`.
    pub fn parse(text: &str) -> Result<Self> {
        const NAME: &str = "assigned name";
        let Some(rest) = text.strip_prefix("uuid7:") else {
            return refuse(NAME, Refusal::InvalidFormat);
        };
        let Some((tenant, uuid)) = rest.split_once('-') else {
            return refuse(NAME, Refusal::InvalidFormat);
        };
        AssignedName::new(TenantId::parse(tenant)?, Uuid::parse_kind(NAME, uuid)?)
    }

    /// The tenant whose guest wrote the bytes.
    pub const fn tenant(&self) -> TenantId {
        self.tenant
    }

    /// The UUID.
    pub const fn uuid(&self) -> Uuid {
        self.uuid
    }
}

impl fmt::Display for AssignedName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "uuid7:{}-{}", self.tenant, self.uuid)
    }
}

impl fmt::Debug for AssignedName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AssignedName({self})")
    }
}

impl FromStr for AssignedName {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        AssignedName::parse(text)
    }
}

text_serde!(AssignedName);

#[cfg(test)]
#[path = "artifact.test.rs"]
mod tests;
