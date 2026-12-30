//! The disk versions of one sandbox, and those of all sandboxes of the tenant.

use agentrun_api::models::{
    AmendDiskVersionRequest, DiskVersion, DiskVersionList, DiskVersionPage, DiskVersionRules,
    DiskVersionState, DiskVersionUsage, DiskVersionUsageList, TakeDiskVersionRequest,
    TenantDiskVersion,
};
use agentrun_domain::IdempotencyKey;
use agentrun_identity::SandboxId;
use http::Method;

use crate::client::Client;
use crate::endpoint::{Query, segment};
use crate::error::Result;
use crate::page::{Page, PageQuery, Pager};
use crate::sandboxes::push_labels;

/// Which disk versions of the tenant to list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskVersionQuery {
    pub page: PageQuery,
    /// Of this sandbox alone.
    pub sandbox_id: Option<SandboxId>,
    /// Labels that a version has, all of them; at most 16.
    pub labels: Vec<(String, String)>,
    pub state: Option<DiskVersionState>,
    /// Taken at this time or later.
    pub taken_from_ms: Option<u64>,
    /// Taken before this time.
    pub taken_before_ms: Option<u64>,
}

impl DiskVersionQuery {
    fn query(&self) -> Result<Query> {
        self.page.check()?;
        let mut query = Query::default();
        query.push_opt("cursor", self.page.cursor.as_deref());
        query.push_opt("limit", self.page.limit);
        query.push_opt("sandbox_id", self.sandbox_id);
        push_labels(&mut query, &self.labels)?;
        query.push_opt("state", self.state);
        query.push_opt("taken_from_ms", self.taken_from_ms);
        query.push_opt("taken_before_ms", self.taken_before_ms);
        Ok(query)
    }
}

fn versions(id: &SandboxId) -> String {
    format!("/v1/sandboxes/{id}/disk-versions")
}

fn tenant_version(version_id: &str) -> Result<String> {
    Ok(format!(
        "/v1/disk-versions/{}",
        segment("disk version ID", version_id)?
    ))
}

fn version(id: &SandboxId, version_id: &str) -> Result<String> {
    Ok(format!(
        "{}/{}",
        versions(id),
        segment("disk version ID", version_id)?
    ))
}

impl Client {
    /// `POST /v1/sandboxes/{id}/disk-versions`: takes a disk version of a running sandbox.
    ///
    /// The key is the caller's: the same key answers the same disk version, and a repeat under
    /// a new one would cut a second. A take that answers `503` is sent again with its key.
    pub async fn take_disk_version(
        &self,
        id: &SandboxId,
        key: IdempotencyKey,
        request: &TakeDiskVersionRequest,
    ) -> Result<DiskVersion> {
        let keyed = self.with_idempotency_key(key);
        let call = Client::json_body(keyed.keyed(Method::POST, versions(id), &[201])?, request)?;
        self.send(call).await?.json("DiskVersion")
    }

    /// `GET /v1/sandboxes/{id}/disk-versions`: one page of the sandbox's disk versions, oldest
    /// first, with the rules in force.
    pub async fn list_disk_versions(
        &self,
        id: &SandboxId,
        page: &PageQuery,
    ) -> Result<DiskVersionPage> {
        let mut call = self.call(Method::GET, versions(id), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("DiskVersionPage")
    }

    /// Every disk version of the sandbox, page by page.
    pub fn iter_disk_versions(&self, id: &SandboxId, page: PageQuery) -> Pager<DiskVersion> {
        let (client, id) = (self.clone(), *id);
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.list_disk_versions(&id, &page).await?;
                Ok(Page::whole(list.versions, list.next_cursor))
            }
        })
    }

    /// `PUT /v1/sandboxes/{id}/disk-versions/rules`: replaces the whole set of rules, so a rule
    /// that is left out is gone; answers the first page of the list.
    pub async fn set_disk_version_rules(
        &self,
        id: &SandboxId,
        rules: &DiskVersionRules,
    ) -> Result<DiskVersionPage> {
        let path = format!("{}/rules", versions(id));
        let call = Client::json_body(self.keyed(Method::PUT, path, &[200])?, rules)?;
        self.send(call).await?.json("DiskVersionPage")
    }

    /// `PATCH /v1/sandboxes/{id}/disk-versions/{version}`: adds labels, sets or clears the mark
    /// and the end time.
    pub async fn amend_disk_version(
        &self,
        id: &SandboxId,
        version_id: &str,
        request: &AmendDiskVersionRequest,
    ) -> Result<DiskVersion> {
        let path = version(id, version_id)?;
        let call = Client::json_body(self.keyed(Method::PATCH, path, &[200])?, request)?;
        self.send(call).await?.json("DiskVersion")
    }

    /// `DELETE /v1/sandboxes/{id}/disk-versions/{version}`: answers the disk version as it was
    /// last.
    pub async fn delete_disk_version(
        &self,
        id: &SandboxId,
        version_id: &str,
    ) -> Result<DiskVersion> {
        self.send(self.keyed(Method::DELETE, version(id, version_id)?, &[200])?)
            .await?
            .json("DiskVersion")
    }

    /// `GET /v1/disk-versions`: one page of the disk versions of all sandboxes, newest first. A
    /// page may be short or empty and have a next one.
    pub async fn list_tenant_disk_versions(
        &self,
        query: &DiskVersionQuery,
    ) -> Result<DiskVersionList> {
        let mut call = self.call(Method::GET, "/v1/disk-versions".to_string(), &[200]);
        call.query = query.query()?.as_str().to_string();
        self.send(call).await?.json("DiskVersionList")
    }

    /// Every disk version that the query matches, page by page.
    pub fn iter_tenant_disk_versions(&self, query: DiskVersionQuery) -> Pager<TenantDiskVersion> {
        let client = self.clone();
        Pager::new(query.page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let mut query = query.clone();
            query.page.cursor = cursor;
            async move {
                let list = client.list_tenant_disk_versions(&query).await?;
                Ok(Page::whole(list.versions, list.next_cursor))
            }
        })
    }

    /// `GET /v1/disk-versions/{version}`: a disk version as the index has it. Wait here for
    /// `durable`; one that was taken a moment ago may be `404` until its node told of it.
    pub async fn get_disk_version(&self, version_id: &str) -> Result<TenantDiskVersion> {
        self.send(self.call(Method::GET, tenant_version(version_id)?, &[200]))
            .await?
            .json("TenantDiskVersion")
    }

    /// `PATCH /v1/disk-versions/{version}`: changes a disk version by its ID alone.
    pub async fn amend_tenant_disk_version(
        &self,
        version_id: &str,
        request: &AmendDiskVersionRequest,
    ) -> Result<DiskVersion> {
        let path = tenant_version(version_id)?;
        let call = Client::json_body(self.keyed(Method::PATCH, path, &[200])?, request)?;
        self.send(call).await?.json("DiskVersion")
    }

    /// `DELETE /v1/disk-versions/{version}`: drops a disk version by its ID alone; answers it as
    /// it was last.
    pub async fn delete_tenant_disk_version(&self, version_id: &str) -> Result<DiskVersion> {
        self.send(self.keyed(Method::DELETE, tenant_version(version_id)?, &[200])?)
            .await?
            .json("DiskVersion")
    }

    /// `GET /v1/disk-version-usage`: what the disk versions of a page of sandboxes take, and the
    /// durable ones of the tenant together. An estimate.
    pub async fn disk_version_usage(&self, page: &PageQuery) -> Result<DiskVersionUsageList> {
        let mut call = self.call(Method::GET, "/v1/disk-version-usage".to_string(), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("DiskVersionUsageList")
    }

    /// What the disk versions of every sandbox take, page by page.
    pub fn iter_disk_version_usage(&self, page: PageQuery) -> Pager<DiskVersionUsage> {
        let client = self.clone();
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.disk_version_usage(&page).await?;
                Ok(Page::whole(list.disks, list.next_cursor))
            }
        })
    }
}
