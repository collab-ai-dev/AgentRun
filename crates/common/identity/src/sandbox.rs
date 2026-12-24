//! The sandbox ID, `ar1-{tenant}-{id}-{tag}`, and how one is born.

use std::fmt;
use std::str::FromStr;

use crate::base36::{self, U128_WIDTH, is_base36};
use crate::error::{IdentityError, Refusal, Result, refuse};
use crate::hash::{SharedHash, keep, v7};
use crate::names::{NodeTag, TenantId};
use crate::operation::{InstanceId, OperationId};
use crate::uuid::{Uuid, text_serde};

const KIND: &str = "sandbox ID";

/// The length of a sandbox ID: `3 + 1 + 8 + 1 + 25 + 1 + 8`.
pub const SANDBOX_ID_LEN: usize = 47;

/// A sandbox ID. The tenant's sandboxes form one key range; the tag names the birth node and is
/// a routing hint that never decides an owner.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SandboxId {
    tenant: TenantId,
    id: u128,
    tag: NodeTag,
}

impl SandboxId {
    /// The sandbox ID of these parts.
    pub const fn new(tenant: TenantId, id: u128, tag: NodeTag) -> Self {
        SandboxId { tenant, id, tag }
    }

    /// The sandbox ID whose `{id}` is the 128 bits of `uuid`.
    pub fn from_uuid(tenant: TenantId, uuid: Uuid, tag: NodeTag) -> Self {
        SandboxId::new(tenant, u128::from_be_bytes(*uuid.as_bytes()), tag)
    }

    /// Parses a sandbox ID, validating in order: length and separators, characters, range.
    pub fn parse(text: &str) -> Result<Self> {
        let b = text.as_bytes();
        if b.len() != SANDBOX_ID_LEN {
            return refuse(KIND, Refusal::InvalidLength);
        }
        if &b[0..3] != b"ar1" || b[3] != b'-' || b[12] != b'-' || b[38] != b'-' {
            return refuse(KIND, Refusal::InvalidFormat);
        }
        let (tenant, id, tag) = (&b[4..12], &b[13..38], &b[39..47]);
        if !tenant.iter().chain(id).chain(tag).all(|&c| is_base36(c)) {
            return refuse(KIND, Refusal::InvalidCharacter);
        }
        let Some(id) = base36::decode_u128(id) else {
            return refuse(KIND, Refusal::OutOfRange);
        };
        let mut t = [0u8; 8];
        t.copy_from_slice(tenant);
        let mut g = [0u8; 8];
        g.copy_from_slice(tag);
        Ok(SandboxId {
            tenant: TenantId::from_ascii(t)?,
            id,
            tag: NodeTag::from_ascii(g)?,
        })
    }

    /// The tenant.
    pub const fn tenant(&self) -> TenantId {
        self.tenant
    }

    /// The 128-bit `{id}`.
    pub const fn id(&self) -> u128 {
        self.id
    }

    /// The `{id}` as 16 big-endian bytes, its binary form.
    pub const fn id_bytes(&self) -> [u8; 16] {
        self.id.to_be_bytes()
    }

    /// The time hint of the `{id}`, where it is laid out as a UUIDv7. Its writer chose it: it
    /// answers when the ID may have been minted, and decides nothing else.
    pub fn time_hint_ms(&self) -> Option<u64> {
        Uuid::from_bytes(self.id_bytes()).time_hint_ms()
    }

    /// The birth node's tag.
    pub const fn tag(&self) -> NodeTag {
        self.tag
    }

    /// The binary form: `{id}` as 16 big-endian bytes, the tenant's 8 ASCII bytes and the tag's
    /// 8 ASCII bytes.
    pub fn to_binary(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        out[0..16].copy_from_slice(&self.id_bytes());
        out[16..24].copy_from_slice(self.tenant.as_ascii());
        out[24..32].copy_from_slice(self.tag.as_ascii());
        out
    }

    /// The sandbox ID of a binary form.
    pub fn from_binary(bytes: &[u8; 32]) -> Result<Self> {
        let mut id = [0u8; 16];
        id.copy_from_slice(&bytes[0..16]);
        let mut tenant = [0u8; 8];
        tenant.copy_from_slice(&bytes[16..24]);
        let mut tag = [0u8; 8];
        tag.copy_from_slice(&bytes[24..32]);
        Ok(SandboxId {
            tenant: TenantId::from_ascii(tenant)?,
            id: u128::from_be_bytes(id),
            tag: NodeTag::from_ascii(tag)?,
        })
    }

    /// A create attempt of a managed cell (boot, restore or take), and a startup build's
    /// sandbox: `keep(operation, H("agentrun-create-attempt", tenant, operation, instance))`
    /// with the target node's tag. A repeated delivery of one attempt to one node names one
    /// sandbox; two attempts on two nodes never share an ID.
    pub fn create_attempt(
        tenant: TenantId,
        operation: OperationId,
        target_instance: InstanceId,
        target_tag: NodeTag,
    ) -> Self {
        let d = SharedHash::new("agentrun-create-attempt")
            .bytes(tenant.as_ascii())
            .uuid(operation.uuid())
            .uuid(target_instance.uuid())
            .finish();
        SandboxId::from_uuid(tenant, keep(operation.uuid(), &d), target_tag)
    }

    /// A startup build's recorder:
    /// `keep(operation, H("agentrun-build-recorder", tenant, operation, instance))`.
    pub fn build_recorder(
        tenant: TenantId,
        operation: OperationId,
        target_instance: InstanceId,
        target_tag: NodeTag,
    ) -> Self {
        let d = SharedHash::new("agentrun-build-recorder")
            .bytes(tenant.as_ascii())
            .uuid(operation.uuid())
            .uuid(target_instance.uuid())
            .finish();
        SandboxId::from_uuid(tenant, keep(operation.uuid(), &d), target_tag)
    }

    /// A fork child on a managed cell, `slot` its index among the fork's children:
    /// `v7(accepted_at, H("agentrun-fork-child", tenant, operation, accepted_at, slot,
    /// instance))`. A child refused by one candidate takes a new ID on the next.
    pub fn fork_child(
        tenant: TenantId,
        operation: OperationId,
        accepted_at_ms: u64,
        slot: u32,
        target_instance: InstanceId,
        target_tag: NodeTag,
    ) -> Self {
        let d = SharedHash::new("agentrun-fork-child")
            .bytes(tenant.as_ascii())
            .uuid(operation.uuid())
            .u64(accepted_at_ms)
            .u32(slot)
            .uuid(target_instance.uuid())
            .finish();
        SandboxId::from_uuid(tenant, v7(accepted_at_ms, &d), target_tag)
    }

    /// A fork child on a standalone node, `operation` the fork's mutation operation:
    /// `keep(operation, H("agentrun-local-fork-child", tenant, operation, slot, instance))`.
    pub fn local_fork_child(
        tenant: TenantId,
        operation: OperationId,
        slot: u32,
        node_instance: InstanceId,
        node_tag: NodeTag,
    ) -> Self {
        let d = SharedHash::new("agentrun-local-fork-child")
            .bytes(tenant.as_ascii())
            .uuid(operation.uuid())
            .u32(slot)
            .uuid(node_instance.uuid())
            .finish();
        SandboxId::from_uuid(tenant, keep(operation.uuid(), &d), node_tag)
    }

    /// A create on a standalone node: a random UUIDv7 with the node's own tag.
    pub fn standalone_create(tenant: TenantId, node_tag: NodeTag) -> Self {
        SandboxId::from_uuid(tenant, Uuid::now_v7(), node_tag)
    }
}

impl fmt::Display for SandboxId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let id = base36::encode_u128(self.id);
        // The encoder writes base36 ASCII only.
        let id = std::str::from_utf8(&id).unwrap_or_default();
        write!(f, "ar1-{}-{}-{}", self.tenant, id, self.tag)
    }
}

impl fmt::Debug for SandboxId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SandboxId({self})")
    }
}

impl FromStr for SandboxId {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        SandboxId::parse(text)
    }
}

text_serde!(SandboxId);

const _: () = assert!(3 + 1 + 8 + 1 + U128_WIDTH + 1 + 8 == SANDBOX_ID_LEN);

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
