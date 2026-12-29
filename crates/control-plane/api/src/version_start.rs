//! A create whose data disk begins as a disk version, where the node that took the version is not
//! the one that starts it.
//!
//! The version's ID names its node, and the create goes there without a read of the store: the
//! node has the files, or says at once that the version is gone. Only where that node cannot
//! take the create, or said that it has not the version, is the version's record read. A durable
//! version then starts on any node that reads its origin.

use std::time::Duration;

use agentrun_cp_placement::engine::Reason;
use agentrun_error::PublicCode;
use agentrun_identity::{DiskVersionId, OperationId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_scheduling::RejectionCode;

use super::{CreateBoundary, Start, invalid, wait::Waited};
use crate::data_disk::{DataDisk, version_gone};
use crate::error::{ApiError, Result};
use crate::metrics::Doubt;
use crate::owner::{Unresolved, unresolved};

use crate::registry::TagNode;
use crate::targets;
use crate::times::{CREATE_METRICS, VersionElsewhere};

/// The longest a create waits for the record of its version: less than its own wait, so that a
/// store that does not answer leaves it the time to go to the version's node.
const RECORD_WAIT: Duration = Duration::from_secs(2);

/// How often a create that waits for its version's node looks whether that node can take it.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// The same after the store could not say whether the version is durable: many creates may wait,
/// and a store that does not answer is not helped by all of them.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// What the control store says of a version.
#[derive(Debug)]
pub(super) enum Recorded {
    /// It is durable: what a node needs to start it.
    Durable(Box<internal::NodeDurableVersion>),
    /// The store knows no such version.
    None,
    /// The store did not answer in time, or cannot be read.
    Unread,
}

/// Whether `start` has the record of the version its data disk begins as.
pub(super) fn has_record(start: &Start) -> bool {
    let versions = match &start.start {
        internal::NodeStart::NodeBootConfigured(s) => s.disk_versions.as_ref(),
        internal::NodeStart::NodeBootRegistered(s) => s.disk_versions.as_ref(),
        _ => None,
    };
    versions.is_some_and(|versions| versions.durable.is_some())
}

/// Whether a create ended because the node it went to has not the version it names.
pub(super) fn is_not_here(why: &Reason) -> bool {
    matches!(
        why,
        Reason::Rejected {
            code: RejectionCode::DiskVersionNotFound,
            ..
        }
    )
}

/// The refusal of a create whose version may exist: no node has it at hand, and the store that
/// would say so cannot be read.
pub(super) fn record_unread() -> ApiError {
    ApiError::refused(
        PublicCode::CapacityUnavailable,
        "whether the disk version this create starts a disk from is durable could not be read: \
         send the create again",
    )
}

fn lost_at_its_origin() -> ApiError {
    ApiError::refused(
        PublicCode::NotFound,
        "the disk version this create starts a disk from was lost at its origin, and no node has it",
    )
}

/// The start goes on with the record of its data disk's version: to any node that reads the
/// version's origin or, where the root of `disk` begins as another version, to that one's node.
pub(super) fn from_record(
    start: &mut Start,
    disk: &DataDisk,
    record: internal::NodeDurableVersion,
    why: VersionElsewhere,
) -> Result<()> {
    if record.objects.iter().any(|object| object.copy.is_none()) {
        return Err(lost_at_its_origin());
    }
    let origin = &record.origin_id;
    if start
        .needs
        .origin
        .as_ref()
        .is_some_and(|ours| ours != origin)
    {
        return Err(invalid(
            "the disk version and the template are kept at two origins, and a node reads one",
        ));
    }
    start.needs.origin = Some(origin.clone());
    if disk.root_from_version.is_none() {
        start.needs.node = None;
    }
    let versions = match &mut start.start {
        internal::NodeStart::NodeBootConfigured(s) => s.disk_versions.as_mut(),
        internal::NodeStart::NodeBootRegistered(s) => s.disk_versions.as_mut(),
        _ => None,
    };
    if let Some(versions) = versions {
        versions.durable = Some(record);
    }
    CREATE_METRICS
        .create_version_elsewhere_total
        .with(why)
        .inc();
    Ok(())
}

impl CreateBoundary {
    /// What the store says of `version`, the one the data disk of `disk` begins as. A version of
    /// another size than the disk is refused with the right one.
    async fn recorded(
        &self,
        tenant: TenantId,
        disk: &DataDisk,
        version: DiskVersionId,
        waited: &Waited,
    ) -> Result<Recorded> {
        let path = InternalPath::new("/internal/v1/disk-versions")
            .segment(version)
            .query("tenant_id", tenant);
        let read = self
            .catalog
            .store()
            .find::<internal::DiskVersionRecord>(&path);
        let record = match tokio::time::timeout(RECORD_WAIT.min(waited.share()), read).await {
            Ok(Ok(Some(record))) => record,
            Ok(Ok(None)) => return Ok(Recorded::None),
            Ok(Err(error)) => {
                tracing::warn!(%version, %error, "the record of a disk version was not read");
                return Ok(Recorded::Unread);
            }
            Err(_) => {
                tracing::warn!(%version, "the record of a disk version was not read in time");
                return Ok(Recorded::Unread);
            }
        };
        let size_bytes = record.version.data_disk_bytes.unwrap_or(0);
        if size_bytes != disk.size_bytes {
            return Err(invalid(format!(
                "data_disk.size_gib: the disk version is of a disk of {} GiB, and a disk that \
                 begins as it has that size",
                size_bytes >> 30
            )));
        }
        Ok(Recorded::Durable(Box::new(internal::NodeDurableVersion {
            version_id: record.version.id,
            size_bytes,
            origin_id: record.origin_id,
            document: record.document,
            objects: record.objects,
        })))
    }

    /// Sends the start to the node of the version that a disk of it begins as. Where that node
    /// left the cell, or this replica cannot say which it is, a durable version of the data disk
    /// starts elsewhere.
    pub(super) async fn send_to_version(
        &self,
        tenant: TenantId,
        start: &mut Start,
        disk: &DataDisk,
        waited: &Waited,
    ) -> Result<()> {
        let Some(version) = disk.origin() else {
            return Ok(());
        };
        let sandbox = version.sandbox();
        let found = self.owner.registry().tag_node(&sandbox);
        let found = tokio::time::timeout(waited.share(), found).await;
        let doubt = match found {
            Ok(TagNode::Node(node)) => {
                start.needs.node = Some(node.node_id.clone());
                return Ok(());
            }
            Ok(TagNode::Unknown) => None,
            Ok(TagNode::NotCallable(_)) => Some(Doubt::NotAdmitted),
            Ok(TagNode::Behind) | Err(_) => Some(Doubt::TableBehind),
        };
        // A root begins on its version's node alone.
        let recorded = match disk.root_from_version {
            Some(_) => Recorded::None,
            None => self.recorded(tenant, disk, version, waited).await?,
        };
        match (recorded, doubt) {
            (Recorded::Durable(record), doubt) => {
                let why = doubt.map_or(VersionElsewhere::Left, |_| VersionElsewhere::Doubt);
                from_record(start, disk, *record, why)
            }
            (_, Some(doubt)) => Err(unresolved(Unresolved::OwnerUnavailable(doubt))),
            (Recorded::None, None) => Err(version_gone()),
            (Recorded::Unread, None) => Err(record_unread()),
        }
    }

    /// Lets the start go elsewhere where the node of its data disk's version is full or silent
    /// and the version is durable. One that is not, or whose record cannot be read, waits for
    /// its node.
    pub(super) async fn past_a_full_node(
        &self,
        tenant: TenantId,
        start: &mut Start,
        disk: &DataDisk,
        native: bool,
        waited: &Waited,
    ) -> Result<()> {
        let (Some(node), Some(version)) = (&start.needs.node, disk.may_be_elsewhere()) else {
            return Ok(());
        };
        if disk.root_from_version.is_some() {
            return Ok(());
        }
        let (resources, _) = self.resources(start, native)?;
        if targets::has_room(&self.placer.node_facts(), node, &resources) {
            return Ok(());
        }
        match self.recorded(tenant, disk, version, waited).await? {
            // Its own node may have what the origin lost.
            Recorded::Durable(record) if record.objects.iter().all(|o| o.copy.is_some()) => {
                from_record(start, disk, *record, VersionElsewhere::NoRoom)
            }
            _ => Ok(()),
        }
    }

    /// Waits beside the placement of `operation` until the node of the data disk's version can
    /// take nothing, while nothing was sent for the create and the version is durable, and
    /// answers the version's record then: the create leaves the queue for that node and goes
    /// elsewhere. It never ends for any other create.
    ///
    /// A node that dies takes creates for as long as it is not known to be silent. One that was
    /// pinned to it in that time would wait for it to its own end.
    pub(super) async fn node_fails(
        &self,
        tenant: TenantId,
        start: &Start,
        second: Option<(&DataDisk, DiskVersionId)>,
        operation: OperationId,
        native: bool,
        waited: &Waited,
    ) -> Box<internal::NodeDurableVersion> {
        let resources = self.resources(start, native);
        let (Some(node), Some((disk, version)), Ok((resources, _))) =
            (&start.needs.node, second, resources)
        else {
            return std::future::pending().await;
        };
        if disk.root_from_version.is_some() {
            return std::future::pending().await;
        }
        // The room that the create itself takes at its node is no reason to leave it.
        let is_stuck = || {
            !targets::has_room(&self.placer.node_facts(), node, &resources)
                && !self.placer.is_sent(operation)
        };
        let mut look = LOOK_EVERY;
        loop {
            tokio::time::sleep(look).await;
            if !is_stuck() {
                continue;
            }
            match self.recorded(tenant, disk, version, waited).await {
                Ok(Recorded::Durable(record))
                    if record.objects.iter().all(|object| object.copy.is_some()) =>
                {
                    if is_stuck() {
                        return record;
                    }
                }
                Ok(Recorded::Unread) => look = LOOK_AGAIN,
                // It is on its node alone, or its node says what is wrong with the create.
                _ => return std::future::pending().await,
            }
        }
    }

    /// Makes the start ready for its one second placement, after a node said that a version is
    /// not there: with the record of the data disk's version. An error is the create's answer.
    pub(super) async fn once_more(
        &self,
        tenant: TenantId,
        start: &mut Start,
        disk: &DataDisk,
        version: DiskVersionId,
        waited: &Waited,
    ) -> Result<()> {
        match self.recorded(tenant, disk, version, waited).await? {
            Recorded::Durable(record) => {
                from_record(start, disk, *record, VersionElsewhere::NotHere)
            }
            Recorded::None => Err(version_gone()),
            Recorded::Unread => Err(record_unread()),
        }
    }
}
