//! What a publication root carries of its checkpoint's memory chain, kept in the hydrated store.
//!
//! A root carries the chain's ownership bitmaps and frame indexes, which a restore reads before its
//! guest runs. They are files of the store before the root's read answers, so the backing that is
//! opened next asks nobody for them; and neither does a later restore, this process after a
//! restart, or a peer that this node serves them to.

use std::io;
use std::path::Path;

use agentrun_artifact_format::{ObjectName, PublicationRoot};
use agentrun_identity::ObjectDigest;

use crate::fill::StoreDirs;
use crate::metrics::METRICS;
use crate::staging::{PublishError, STAGING_DIR, Staging};

/// Keeps what the stored root `root` carries of its memory chain in `store`; answers the objects
/// it wrote. One that is not kept is fetched by whoever reads it, as if the root had not carried
/// it. Blocking.
pub(crate) fn keep(store: &StoreDirs, root: &[u8]) -> usize {
    // A root that does not decode is its reader's to refuse.
    let Ok(decoded) = PublicationRoot::decode(root) else {
        return 0;
    };
    let Some(chain) = &decoded.root().memory_chain else {
        return 0;
    };
    let named: ahash::AHashSet<ObjectName> =
        chain.objects.iter().map(|object| object.name).collect();
    let mut kept = 0;
    for (object, bytes) in decoded.carried() {
        let ObjectName::Content(digest) = object.name else {
            continue;
        };
        if !named.contains(&object.name) || store.holder(&object.name, object.size).is_some() {
            continue;
        }
        let Some(dir) = store.place(&object.name, object.size) else {
            break;
        };
        match write(&dir, digest, bytes) {
            Ok(true) => {
                kept += 1;
                METRICS.carried_objects_kept_total.inc();
            }
            // Another writer has it: a fill that began before the root was read.
            Ok(false) => {}
            Err(PublishError::Digest) => {
                tracing::warn!(object = %object.name, "a root carries bytes that are not the object it names: they are not kept");
            }
            Err(PublishError::Io(error)) => {
                tracing::debug!(object = %object.name, %error, "an object a root carries is not kept");
                break;
            }
        }
    }
    kept
}

/// Writes `bytes` as the object `digest` of the store directory `dir`; answers whether it did.
fn write(dir: &Path, digest: ObjectDigest, bytes: &[u8]) -> Result<bool, PublishError> {
    let name = ObjectName::Content(digest);
    let staged = dir.join(STAGING_DIR).join(name.to_string());
    let claimed = Staging::claim(&staged, bytes.len() as u64, true).map_err(PublishError::Io)?;
    let Some(mut staging) = claimed else {
        return Ok(false);
    };
    // What an ended writer left is a prefix of the same bytes.
    let left = usize::try_from(staging.whole)
        .ok()
        .and_then(|whole| bytes.get(whole..))
        .ok_or_else(|| PublishError::Io(io::ErrorKind::InvalidData.into()))?;
    staging.append(left).map_err(PublishError::Io)?;
    staging.publish(&dir.join(name.to_string()), &name)?;
    Ok(true)
}

#[cfg(test)]
#[path = "carried.test.rs"]
mod tests;
