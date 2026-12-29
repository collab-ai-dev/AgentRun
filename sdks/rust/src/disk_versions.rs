//! The disk versions of one sandbox.

use agentrun_api::models::{
    AmendDiskVersionRequest, DiskVersion, DiskVersionPage, DiskVersionRules, TakeDiskVersionRequest,
};
use agentrun_domain::IdempotencyKey;
use agentrun_identity::SandboxId;
use http::Method;

use crate::client::Client;
use crate::endpoint::segment;
use crate::error::Result;
use crate::page::{Page, PageQuery, Pager};

fn versions(id: &SandboxId) -> String {
    format!("/v1/sandboxes/{id}/disk-versions")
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
}
