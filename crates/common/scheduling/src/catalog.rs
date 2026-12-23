//! The resource catalog: what each resource a node sells means, built by one function on both
//! ends, and the digest a create's meanings name.
//!
//! A descriptor's digest is the SHA-256 of its canonical form: the canonical JSON (keys sorted
//! by byte value, no insignificant whitespace, integers only) of its fields and the catalog
//! profile revision. Two catalogs agree on a resource when their descriptors' digests are equal.

use std::fmt;

use agentrun_identity::{ContentDigest, canon};
use serde_json::json;
use snafu::ResultExt;

use crate::error::{IdentitySnafu, Result, invalid};
use crate::resource::{
    DISK, MEMORY, NATIVE_NETWORK_SLOTS, ResourceMeaning, ResourceName, SANDBOX, VCPU,
};

/// The revision of the catalog profile both ends build descriptors at.
pub const CATALOG_PROFILE_REVISION: u32 = 2;

/// One MiB, the quantum of byte resources.
pub const MIB: u64 = 1 << 20;

/// The unit of a resource's quantities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResourceUnit {
    /// Thousandths of a CPU.
    Millicores,
    /// Bytes.
    Bytes,
    /// A count.
    Count,
}

/// How a resource is divided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AllocationModel {
    /// Any multiple of the quantum.
    DivisibleScalar,
    /// Whole units only.
    IntegralScalar,
}

/// What a running sandbox is charged of a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccountingPolicy {
    /// Its request.
    ReserveRequest,
    /// Its limit.
    ReserveLimit,
    /// The larger of its request and its limit.
    ReserveMax,
}

macro_rules! text_enum {
    ($name:ident { $($variant:ident => $text:literal),* $(,)? }) => {
        impl $name {
            /// The value's text in the canonical form.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)*
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

text_enum!(ResourceUnit {
    Millicores => "millicores",
    Bytes => "bytes",
    Count => "count",
});

text_enum!(AllocationModel {
    DivisibleScalar => "divisible_scalar",
    IntegralScalar => "integral_scalar",
});

text_enum!(AccountingPolicy {
    ReserveRequest => "reserve_request",
    ReserveLimit => "reserve_limit",
    ReserveMax => "reserve_max",
});

/// What one resource of a catalog means.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceDescriptor {
    /// The resource.
    pub name: ResourceName,
    /// The unit of its quantities.
    pub unit: ResourceUnit,
    /// Quantities are multiples of it; at least 1.
    pub quantum: u64,
    /// The family of capacity it draws on.
    pub capacity_family: String,
    /// How it is divided.
    pub allocation: AllocationModel,
    /// What a running sandbox is charged of it.
    pub accounting: AccountingPolicy,
}

impl ResourceDescriptor {
    /// Checks the descriptor: a quantum of at least 1 and a capacity family named.
    pub fn validate(self) -> Result<Self> {
        if self.quantum == 0 {
            return invalid("resource descriptor", "a quantum of zero");
        }
        if self.capacity_family.is_empty() {
            return invalid("resource descriptor", "no capacity family");
        }
        Ok(self)
    }

    /// The canonical form: canonical JSON of the fields and the profile revision.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        let body = json!({
            "accounting": self.accounting.as_str(),
            "allocation": self.allocation.as_str(),
            "capacity_family": self.capacity_family,
            "name": self.name.as_str(),
            "profile_revision": CATALOG_PROFILE_REVISION,
            "quantum": self.quantum,
            "unit": self.unit.as_str(),
        });
        canon(&body).context(IdentitySnafu {
            what: "resource descriptor",
        })
    }

    /// The SHA-256 of the canonical form.
    pub fn digest(&self) -> Result<[u8; 32]> {
        Ok(*ContentDigest::of_bytes(&self.canonical_bytes()?).as_bytes())
    }

    /// The meaning a create names for this resource.
    pub fn meaning(&self) -> Result<ResourceMeaning> {
        Ok(ResourceMeaning {
            name: self.name.clone(),
            descriptor_digest: self.digest()?,
        })
    }
}

/// The descriptors every node sells and every create names, in catalog order: `sandbox`, `vcpu`,
/// `memory`, `disk`, `native_network_slots`.
pub fn standard_catalog() -> Result<Vec<ResourceDescriptor>> {
    let descriptor = |name: &str,
                      unit: ResourceUnit,
                      quantum: u64,
                      family: &str,
                      allocation: AllocationModel,
                      accounting: AccountingPolicy|
     -> Result<ResourceDescriptor> {
        Ok(ResourceDescriptor {
            name: ResourceName::parse(name)?,
            unit,
            quantum,
            capacity_family: family.to_owned(),
            allocation,
            accounting,
        })
    };
    use AccountingPolicy::{ReserveLimit, ReserveRequest};
    use AllocationModel::{DivisibleScalar, IntegralScalar};
    Ok(vec![
        descriptor(
            SANDBOX,
            ResourceUnit::Count,
            1,
            "sandbox",
            IntegralScalar,
            ReserveRequest,
        )?,
        descriptor(
            VCPU,
            ResourceUnit::Millicores,
            1_000,
            "cpu",
            DivisibleScalar,
            ReserveLimit,
        )?,
        descriptor(
            MEMORY,
            ResourceUnit::Bytes,
            MIB,
            "memory",
            DivisibleScalar,
            ReserveLimit,
        )?,
        descriptor(
            DISK,
            ResourceUnit::Bytes,
            MIB,
            "disk",
            DivisibleScalar,
            ReserveLimit,
        )?,
        descriptor(
            NATIVE_NETWORK_SLOTS,
            ResourceUnit::Count,
            1,
            "network",
            IntegralScalar,
            ReserveRequest,
        )?,
    ])
}

/// Whether a node's catalog meanings (sorted by name) agree with every meaning a create names:
/// each named resource is in the catalog with the same descriptor digest.
pub fn catalog_agrees(catalog: &[ResourceMeaning], meanings: &[ResourceMeaning]) -> bool {
    meanings.iter().all(|meaning| {
        catalog
            .binary_search_by(|entry| entry.name.cmp(&meaning.name))
            .is_ok_and(|index| catalog[index].descriptor_digest == meaning.descriptor_digest)
    })
}

/// What the standard catalog means by each of the resources `asked`, in their order; one it
/// does not name is left out.
pub fn standard_meanings<'a>(
    asked: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<ResourceMeaning>> {
    let catalog = standard_catalog()?;
    asked
        .into_iter()
        .filter_map(|name| catalog.iter().find(|known| known.name.as_str() == name))
        .map(ResourceDescriptor::meaning)
        .collect()
}

/// The first resource that `catalog` and the sender of a request read differently, where the
/// request asks for the resources `asked`: one of another descriptor, one the catalog does not
/// name, one the sender gave no meaning of, or a meaning of a resource it does not ask for.
pub fn disagreement<'a>(
    catalog: &[ResourceMeaning],
    asked: impl Iterator<Item = &'a str> + Clone,
    meanings: &'a [ResourceMeaning],
) -> Option<&'a str> {
    let unnamed = asked
        .clone()
        .find(|name| !meanings.iter().any(|given| given.name.as_str() == *name));
    unnamed.or_else(|| {
        meanings
            .iter()
            .find(|given| {
                !catalog_agrees(catalog, std::slice::from_ref(given))
                    || !asked.clone().any(|name| name == given.name.as_str())
            })
            .map(|given| given.name.as_str())
    })
}

#[cfg(test)]
#[path = "catalog.test.rs"]
mod tests;
