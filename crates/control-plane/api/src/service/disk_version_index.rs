//! What a tenant asks of its disk versions without naming a sandbox: the list of all of them, one
//! by its ID, and what they take. The control store's index answers, and no node is asked.
//!
//! A cursor of the list is the place that the page before ended at, the time of the take and the
//! ID, so a page goes on correctly where versions were taken or ended in between.

use std::collections::HashMap;

use agentrun_api::models as public;
use agentrun_domain::{IdempotencyKey, check_version_labels, version_page_limit};
use agentrun_identity::{DiskVersionId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use http::Method;

use super::disk_versions::{invalid, own, public_version};
use super::{ApiService, Reply};
use crate::answer::same_shape;
use crate::data_disk::no_such_version;
use crate::error::{Peer, Result, UnreachableSnafu};
use crate::policy::TenantCaller;
use crate::store::encode;

/// Which disk versions a tenant asks for.
#[derive(Clone, Debug, Default)]
pub struct DiskVersionQuery {
    /// The cursor of the page.
    pub cursor: Option<String>,
    /// The page size.
    pub limit: Option<u32>,
    /// Of this sandbox alone.
    pub sandbox: Option<SandboxId>,
    /// Labels that a version has, all of them.
    pub labels: Vec<(String, String)>,
    /// In this state alone.
    pub state: Option<public::DiskVersionState>,
    /// Taken at this time or later.
    pub taken_from_ms: Option<u64>,
    /// Taken before this time.
    pub taken_before_ms: Option<u64>,
}

/// The version that `text` names: one of another tenant is not there, before anything is asked.
fn version_of(caller: &TenantCaller, text: &str) -> Result<DiskVersionId> {
    DiskVersionId::parse(text)
        .ok()
        .filter(|version| version.sandbox().tenant() == caller.tenant)
        .ok_or_else(|| no_such_version(text))
}

fn cursor_of(place: &internal::DiskVersionIndexPlace) -> String {
    format!("{}.{}", place.taken_at_ms, place.version)
}

/// The place that a cursor names. It has one spelling, the one that it was given in.
fn place_of(caller: &TenantCaller, cursor: &str) -> Result<internal::DiskVersionIndexPlace> {
    cursor
        .split_once('.')
        .and_then(|(at, version)| {
            Some(internal::DiskVersionIndexPlace {
                taken_at_ms: time(at.parse().ok()?)?,
                version: version_of(caller, version).ok()?.to_string(),
            })
        })
        .filter(|place| cursor_of(place) == cursor)
        .ok_or_else(|| invalid("cursor: the next_cursor of the page before, unchanged"))
}

/// A time that the store can compare with its own.
fn time(ms: u64) -> Option<u64> {
    i64::try_from(ms).is_ok().then_some(ms)
}

fn time_of(name: &str, ms: Option<u64>) -> Result<Option<u64>> {
    match ms {
        Some(ms) if time(ms).is_none() => Err(invalid(format!("{name} is out of range"))),
        ms => Ok(ms),
    }
}

fn labels_of(asked: Vec<(String, String)>) -> Result<Option<HashMap<String, String>>> {
    if asked.is_empty() {
        return Ok(None);
    }
    let mut labels = std::collections::BTreeMap::new();
    for (name, value) in asked {
        if labels.get(&name).is_some_and(|other| *other != value) {
            return Err(invalid(format!("the query gives the label {name} twice")));
        }
        labels.insert(name, value);
    }
    check_version_labels(&labels).map_err(invalid)?;
    Ok(Some(labels.into_iter().collect()))
}

fn listed(entry: &internal::DiskVersionIndexEntry) -> Result<public::TenantDiskVersion> {
    let Ok(id) = DiskVersionId::parse(&entry.version.id) else {
        return UnreachableSnafu {
            peer: Peer::Store,
            reason: "it names a disk version by no ID of one",
            sent: true,
        }
        .fail();
    };
    Ok(public::TenantDiskVersion {
        version: public_version(&entry.version)?,
        sandbox_id: id.sandbox().to_string(),
        state: same_shape("the state of a disk version", &entry.state)?,
        ended_at_ms: entry.ended_at_ms,
    })
}

impl ApiService {
    /// One page of the tenant's disk versions, newest first. It may be empty and have a next one.
    pub async fn tenant_disk_versions(
        &self,
        caller: &TenantCaller,
        query: DiskVersionQuery,
    ) -> Result<public::DiskVersionList> {
        if let Some(sandbox) = query.sandbox {
            own(caller, sandbox)?;
        }
        let after = query.cursor.as_deref();
        let asked = internal::DiskVersionIndexQuery {
            tenant_id: caller.tenant.to_string(),
            sandbox_id: query.sandbox.map(|sandbox| sandbox.to_string()),
            labels: labels_of(query.labels)?,
            state: (query.state)
                .map(|state| same_shape("the state of a disk version", &state))
                .transpose()?,
            taken_from_ms: time_of("taken_from_ms", query.taken_from_ms)?,
            taken_before_ms: time_of("taken_before_ms", query.taken_before_ms)?,
            after: after.map(|cursor| place_of(caller, cursor)).transpose()?,
            limit: version_page_limit(query.limit).map_err(invalid)?,
        };
        let path = InternalPath::new("/internal/v1/disk-version-index").verb("query");
        let body = encode("a query of disk versions", &asked)?;
        let (_, page): (_, internal::DiskVersionIndexPage) =
            self.store().call(Method::POST, &path, Some(body)).await?;
        Ok(public::DiskVersionList {
            versions: page.versions.iter().map(listed).collect::<Result<_>>()?,
            next_cursor: page.next.as_ref().map(cursor_of),
        })
    }

    /// What the index has of one disk version.
    pub async fn tenant_disk_version(
        &self,
        caller: &TenantCaller,
        version: &str,
    ) -> Result<public::TenantDiskVersion> {
        let id = version_of(caller, version)?;
        let path = InternalPath::new("/internal/v1/disk-version-index")
            .segment(id)
            .query("tenant_id", caller.tenant);
        let found = self
            .store()
            .find::<internal::DiskVersionIndexEntry>(&path)
            .await?;
        listed(&found.ok_or_else(|| no_such_version(version))?)
    }

    /// Changes a disk version that is named by its ID alone: the call below its sandbox, which
    /// asks for no living one.
    pub async fn amend_tenant_disk_version(
        &self,
        caller: &TenantCaller,
        version: &str,
        request: public::AmendDiskVersionRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::DiskVersion>> {
        let sandbox = version_of(caller, version)?.sandbox();
        self.amend_disk_version(caller, sandbox, version, request, key)
            .await
    }

    /// Drops a disk version that is named by its ID alone.
    pub async fn delete_tenant_disk_version(
        &self,
        caller: &TenantCaller,
        version: &str,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::DiskVersion>> {
        let sandbox = version_of(caller, version)?.sandbox();
        self.delete_disk_version(caller, sandbox, version, key)
            .await
    }

    /// What the tenant's disk versions take: a page of sandboxes by their IDs, and the durable
    /// ones together.
    pub async fn disk_version_usage(
        &self,
        caller: &TenantCaller,
        cursor: Option<&str>,
        limit: Option<u32>,
    ) -> Result<public::DiskVersionUsageList> {
        let after = cursor
            .map(|cursor| {
                SandboxId::parse(cursor)
                    .ok()
                    .filter(|id| id.tenant() == caller.tenant && id.to_string() == cursor)
                    .ok_or_else(|| invalid("cursor: the next_cursor of the page before, unchanged"))
            })
            .transpose()?;
        let path = InternalPath::new("/internal/v1/disk-version-usage")
            .query("tenant_id", caller.tenant)
            .query("limit", version_page_limit(limit).map_err(invalid)?)
            .query_opt("after", after);
        let (_, page): (_, internal::DiskVersionUsagePage) =
            self.store().call(Method::GET, &path, None).await?;
        let disk = |disk| same_shape("the usage of disk versions", disk);
        Ok(public::DiskVersionUsageList {
            disks: page.disks.iter().map(disk).collect::<Result<_>>()?,
            durable: same_shape("the usage of durable disk versions", &page.durable)?,
            next_cursor: page.next,
        })
    }
}
