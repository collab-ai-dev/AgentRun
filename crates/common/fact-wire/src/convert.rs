//! Checked conversions between the fact plane's messages and scheduling values: resource
//! vectors, remote memory backends and root realizations. Names are sorted and unique on the way
//! in, and an enum must name a known value.

use agentrun_scheduling::{ResourceName, ResourceVector};
use snafu::ResultExt;

use crate::error::{Result, SchedulingSnafu, malformed};
use crate::node::v1 as facts;

/// A resource vector from the wire: names unique and sorted by byte value.
pub fn resource_vector(wire: Option<&facts::ResourceVector>) -> Result<ResourceVector> {
    let Some(wire) = wire else {
        return Ok(ResourceVector::new());
    };
    let entries = wire
        .entries
        .iter()
        .map(|entry| {
            ResourceName::parse(&entry.name)
                .map(|name| (name, entry.quantity))
                .context(SchedulingSnafu)
        })
        .collect::<Result<Vec<_>>>()?;
    ResourceVector::from_sorted(entries).context(SchedulingSnafu)
}

/// A resource vector for the wire.
pub fn wire_resource_vector(vector: &ResourceVector) -> facts::ResourceVector {
    facts::ResourceVector {
        entries: vector
            .iter()
            .map(|(name, quantity)| facts::ResourceEntry {
                name: name.as_str().to_owned(),
                quantity,
            })
            .collect(),
    }
}

/// The name of a remote memory backend.
pub fn memory_backend_name(value: i32) -> Result<&'static str> {
    match facts::MemoryBackend::try_from(value) {
        Ok(facts::MemoryBackend::Device) => Ok("device"),
        _ => malformed("memory backend", "an unknown value"),
    }
}

/// The wire value of a remote memory backend's name.
pub fn wire_memory_backend(name: &str) -> Result<i32> {
    match name {
        "device" => Ok(facts::MemoryBackend::Device as i32),
        _ => malformed("memory backend", "an unknown name"),
    }
}

/// The name of a root realization.
pub fn root_realization_name(value: i32) -> Result<&'static str> {
    match facts::RootRealization::try_from(value) {
        Ok(facts::RootRealization::Served) => Ok("served"),
        Ok(facts::RootRealization::Assembled) => Ok("assembled"),
        _ => malformed("root realization", "an unknown value"),
    }
}

/// The wire value of a root realization's name.
pub fn wire_root_realization(name: &str) -> Result<i32> {
    match name {
        "served" => Ok(facts::RootRealization::Served as i32),
        "assembled" => Ok(facts::RootRealization::Assembled as i32),
        _ => malformed("root realization", "an unknown name"),
    }
}

#[cfg(test)]
#[path = "convert.test.rs"]
mod tests;
