//! The check of stored objects: whether copies at the node's durable origin hold the bytes their
//! names state. The API server asks for it before a registration may name an object that another
//! tenant's artifacts hold: whoever brings the bytes may name them.

use std::fmt;
use std::sync::Arc;

use agentrun_error::InternalCode;
use agentrun_identity::ObjectDigest;
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{PublishedReader, StatedObject};
use snafu::ResultExt;
use tokio::sync::Semaphore;

use crate::error::{IdentitySnafu, NodeApiError, Result};

/// The checks a node runs at once: each reads up to gigabytes.
const CHECKS_AT_ONCE: usize = 2;

/// What checks objects of the node's durable origin.
pub struct ObjectChecks {
    reader: Arc<PublishedReader>,
    /// The origins the node reads.
    origins: Vec<String>,
    places: Semaphore,
}

impl fmt::Debug for ObjectChecks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectChecks")
            .field("origins", &self.origins)
            .finish_non_exhaustive()
    }
}

impl ObjectChecks {
    /// The check over `reader`, for objects of `origins`.
    pub fn new(reader: Arc<PublishedReader>, origins: Vec<String>) -> Self {
        ObjectChecks {
            reader,
            origins,
            places: Semaphore::new(CHECKS_AT_ONCE),
        }
    }

    /// The names of `request` whose copy holds their bytes.
    pub(crate) async fn verify(
        &self,
        request: internal::NodeObjectVerification,
    ) -> Result<Vec<String>> {
        if !self.origins.contains(&request.origin) {
            return Err(NodeApiError::refused(
                InternalCode::ArtifactUnavailable,
                format!("the node reads no origin {}", request.origin),
            ));
        }
        let Ok(_place) = self.places.try_acquire() else {
            return Err(NodeApiError::refused(
                InternalCode::CapacityUnavailable,
                "every place of the check of stored objects is taken: ask again",
            ));
        };
        let deadline = u64::try_from(request.deadline_at).unwrap_or_default();
        let objects = request
            .objects
            .iter()
            .map(|object| {
                Ok(StatedObject {
                    key: format!("objects/{}.{}", object.name, object.copy),
                    digest: ObjectDigest::parse(&object.name).context(IdentitySnafu {
                        what: "object name",
                    })?,
                    size: object.size_bytes,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let reader = Arc::clone(&self.reader);
        let holds = tokio::task::spawn_blocking(move || reader.verify_objects(&objects, deadline))
            .await
            .map_err(|error| {
                NodeApiError::refused(
                    InternalCode::ArtifactUnavailable,
                    format!("the check ended: {error}"),
                )
            })?
            .map_err(|error| {
                NodeApiError::refused(InternalCode::ArtifactUnavailable, error.to_string())
            })?;
        Ok(request
            .objects
            .into_iter()
            .zip(holds)
            .filter_map(|(object, holds)| holds.then_some(object.name))
            .collect())
    }
}

#[cfg(test)]
#[path = "objects.test.rs"]
mod tests;
