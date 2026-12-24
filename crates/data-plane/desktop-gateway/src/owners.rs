//! The owner endpoints a browser may name: the operator's list, or the table of the cell's nodes
//! that the public ingress of the same host keeps. Either changes without a restart, and a browser
//! never chooses a destination that is in neither.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_internal_api::boundary;
use agentrun_internal_api::models::DataPlaneNodeTable;
use agentrun_sdk::Endpoint;
use arc_swap::ArcSwap;
use snafu::ResultExt;

use crate::capability::OwnerEndpoints;
use crate::error::{ReadSnafu, Result, SettingSnafu};

/// Where the endpoints come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnerSource {
    /// The configured list.
    List(OwnerEndpoints),
    /// The node table's file.
    Table(PathBuf),
}

impl OwnerSource {
    /// The endpoints now; `None` for a table that is not there, for the process that writes it may
    /// start after this one.
    pub fn read(&self) -> Result<Option<OwnerEndpoints>> {
        match self {
            OwnerSource::List(list) => Ok(Some(list.clone())),
            OwnerSource::Table(path) => read_table(path),
        }
    }

    /// The table's file, where there is one.
    pub fn table(&self) -> Option<&Path> {
        match self {
            OwnerSource::List(_) => None,
            OwnerSource::Table(path) => Some(path),
        }
    }
}

fn read_table(path: &Path) -> Result<Option<OwnerEndpoints>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => return Err(error).context(ReadSnafu { path }),
    };
    let table = boundary::from_slice::<DataPlaneNodeTable>(&bytes).map_err(|error| {
        SettingSnafu {
            key: "owner_table_file",
            reason: format!("{} is no node table: {error}", path.display()),
        }
        .build()
    })?;
    let mut skipped = 0usize;
    let endpoints = (table.nodes.iter())
        .filter_map(|node| {
            let endpoint = Endpoint::parse(&node.data_plane_address).ok();
            skipped += usize::from(endpoint.is_none());
            endpoint
        })
        .collect();
    if skipped > 0 {
        tracing::warn!(path = %path.display(), skipped, "nodes of the table have no usable address");
    }
    Ok(Some(endpoints))
}

/// The endpoints in use.
#[derive(Debug)]
pub struct Owners(ArcSwap<OwnerEndpoints>);

impl Owners {
    /// These endpoints.
    pub fn new(endpoints: OwnerEndpoints) -> Self {
        Owners(ArcSwap::from_pointee(endpoints))
    }

    /// The endpoints now.
    pub fn now(&self) -> Arc<OwnerEndpoints> {
        self.0.load_full()
    }

    /// Takes `endpoints` in place of what was in use; a session in progress keeps its owner. Answers
    /// whether anything changed.
    pub fn replace(&self, endpoints: OwnerEndpoints) -> bool {
        let changed = **self.0.load() != endpoints;
        if changed {
            tracing::info!(owners = endpoints.len(), "the owner endpoints changed");
            self.0.store(Arc::new(endpoints));
        }
        changed
    }
}

#[cfg(test)]
#[path = "owners.test.rs"]
mod tests;
