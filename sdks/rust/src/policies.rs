//! The network policy version routes.

use agentrun_api::models::{NetworkPolicyDocument, NetworkPolicyVersion, NetworkPolicyVersionList};
use http::Method;

use crate::client::Client;
use crate::endpoint::{Query, segment};
use crate::error::Result;
use crate::page::{Page, PageQuery, Pager};

/// The filters of a policy version list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PolicyQuery {
    pub page: PageQuery,
    /// Only the versions of this policy.
    pub policy_id: Option<String>,
}

/// How a publication answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    /// `true` for a new version (`201`), `false` where the version already holds the same
    /// content (`200`).
    pub created: bool,
    pub version: NetworkPolicyVersion,
}

fn path(policy_id: &str, version: &str) -> Result<String> {
    Ok(format!(
        "/v1/network-policies/{}/versions/{}",
        segment("policy ID", policy_id)?,
        segment("policy version", version)?
    ))
}

impl Client {
    /// `GET /v1/network-policies`: one page of the tenant's versions.
    pub async fn list_network_policy_versions(
        &self,
        query: &PolicyQuery,
    ) -> Result<NetworkPolicyVersionList> {
        query.page.check()?;
        let mut text = Query::default();
        text.push_opt("cursor", query.page.cursor.as_deref());
        text.push_opt("limit", query.page.limit);
        text.push_opt("policy_id", query.policy_id.as_deref());
        let mut call = self.call(Method::GET, "/v1/network-policies".to_string(), &[200]);
        call.query = text.as_str().to_string();
        self.send(call).await?.json("NetworkPolicyVersionList")
    }

    /// Every version the query matches, page by page.
    pub fn iter_network_policy_versions(&self, query: PolicyQuery) -> Pager<NetworkPolicyVersion> {
        let client = self.clone();
        Pager::new(query.page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let mut query = query.clone();
            query.page.cursor = cursor;
            async move {
                let list = client.list_network_policy_versions(&query).await?;
                Ok(Page::whole(list.versions, list.next_cursor))
            }
        })
    }

    /// `PUT /v1/network-policies/{policy_id}/versions/{version}`: publishes a version.
    /// Content-idempotent, so it carries no key and is retried freely; another content under a
    /// held version answers `409`.
    pub async fn publish_network_policy_version(
        &self,
        policy_id: &str,
        version: &str,
        document: &NetworkPolicyDocument,
    ) -> Result<Published> {
        let call = Client::json_body(
            self.call(Method::PUT, path(policy_id, version)?, &[200, 201]),
            document,
        )?;
        let answer = self.send(call).await?;
        Ok(Published {
            created: answer.status == 201,
            version: answer.json("NetworkPolicyVersion")?,
        })
    }

    /// `GET /v1/network-policies/{policy_id}/versions/{version}`.
    pub async fn get_network_policy_version(
        &self,
        policy_id: &str,
        version: &str,
    ) -> Result<NetworkPolicyVersion> {
        self.send(self.call(Method::GET, path(policy_id, version)?, &[200]))
            .await?
            .json("NetworkPolicyVersion")
    }

    /// `DELETE /v1/network-policies/{policy_id}/versions/{version}`: retires the version; running
    /// sandboxes keep it.
    pub async fn retire_network_policy_version(
        &self,
        policy_id: &str,
        version: &str,
    ) -> Result<NetworkPolicyVersion> {
        self.send(self.keyed(Method::DELETE, path(policy_id, version)?, &[200])?)
            .await?
            .json("NetworkPolicyVersion")
    }

    /// `POST /v1/network-policies/{policy_id}/versions/{version}/revoke`: irreversible.
    pub async fn revoke_network_policy_version(
        &self,
        policy_id: &str,
        version: &str,
    ) -> Result<NetworkPolicyVersion> {
        let path = format!("{}/revoke", path(policy_id, version)?);
        self.send(self.keyed(Method::POST, path, &[200])?)
            .await?
            .json("NetworkPolicyVersion")
    }
}
