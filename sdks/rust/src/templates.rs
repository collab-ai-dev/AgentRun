//! The template and warm profile routes.

use agentrun_api::models::{
    Operation, Template, TemplateDistribution, TemplateDistributionRequest, TemplateList,
    TemplateRegistration, TemplateStartupRequest, TemplateVersion, TemplateVersionList,
    WarmProfile, WarmProfileList, WarmProfileRequest,
};
use agentrun_identity::TemplateName;
use http::Method;

use crate::client::Client;
use crate::endpoint::{Query, encode, segment};
use crate::error::Result;
use crate::page::{Page, PageQuery, Pager};

/// How a registration answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    /// `true` for a new version (`201`), `false` for the version that already holds the same
    /// content (`200`).
    pub created: bool,
    pub version: TemplateVersion,
}

fn path(name: &TemplateName) -> String {
    format!(
        "/v1/templates/{}/{}",
        encode(&name.tenant().to_string()),
        encode(name.name())
    )
}

impl Client {
    /// `GET /v1/templates`: one page of the caller's own names, each at its latest version.
    pub async fn list_templates(&self, page: &PageQuery) -> Result<TemplateList> {
        let mut call = self.call(Method::GET, "/v1/templates".to_string(), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("TemplateList")
    }

    /// Every template of the caller, page by page.
    pub fn iter_templates(&self, page: PageQuery) -> Pager<Template> {
        let client = self.clone();
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.list_templates(&page).await?;
                Ok(Page::whole(list.templates, list.next_cursor))
            }
        })
    }

    /// `PUT /v1/templates/{owner}/{name}`: registers a version. Content-idempotent: the same
    /// content answers the version that holds it, so it carries no key and is retried freely.
    pub async fn register_template(
        &self,
        name: &TemplateName,
        registration: &TemplateRegistration,
    ) -> Result<Registered> {
        let call = Client::json_body(
            self.call(Method::PUT, path(name), &[200, 201]),
            registration,
        )?;
        let answer = self.send(call).await?;
        Ok(Registered {
            created: answer.status == 201,
            version: answer.json("TemplateVersion")?,
        })
    }

    /// `GET /v1/templates/{owner}/{name}`: one version, else the latest.
    pub async fn get_template(
        &self,
        name: &TemplateName,
        version: Option<u64>,
    ) -> Result<TemplateVersion> {
        let mut query = Query::default();
        query.push_opt("version", version);
        let mut call = self.call(Method::GET, path(name), &[200]);
        call.query = query.as_str().to_string();
        self.send(call).await?.json("TemplateVersion")
    }

    /// `DELETE /v1/templates/{owner}/{name}?version=N`: deletes one version.
    pub async fn delete_template_version(
        &self,
        name: &TemplateName,
        version: u64,
    ) -> Result<TemplateVersion> {
        let mut query = Query::default();
        query.push("version", version);
        let mut call = self.keyed(Method::DELETE, path(name), &[200])?;
        call.query = query.as_str().to_string();
        self.send(call).await?.json("TemplateVersion")
    }

    /// `GET /v1/templates/{owner}/{name}/versions`: one page of versions, oldest first.
    pub async fn list_template_versions(
        &self,
        name: &TemplateName,
        page: &PageQuery,
    ) -> Result<TemplateVersionList> {
        let mut call = self.call(Method::GET, format!("{}/versions", path(name)), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("TemplateVersionList")
    }

    /// Every version of a template the caller may read, page by page.
    pub fn iter_template_versions(
        &self,
        name: TemplateName,
        page: PageQuery,
    ) -> Pager<TemplateVersion> {
        let client = self.clone();
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let name = name.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.list_template_versions(&name, &page).await?;
                Ok(Page::whole(list.versions, list.next_cursor))
            }
        })
    }

    /// `POST /v1/templates/{owner}/{name}/startup`: prepares a startup checkpoint.
    pub async fn prepare_template_startup(
        &self,
        name: &TemplateName,
        request: &TemplateStartupRequest,
    ) -> Result<Operation> {
        let call = Client::json_body(
            self.keyed(Method::POST, format!("{}/startup", path(name)), &[202])?,
            request,
        )?;
        self.send(call).await?.json("Operation")
    }

    /// `PUT /v1/templates/{owner}/{name}/distribution`.
    pub async fn set_template_distribution(
        &self,
        name: &TemplateName,
        request: &TemplateDistributionRequest,
    ) -> Result<TemplateDistribution> {
        let call = Client::json_body(
            self.keyed(Method::PUT, format!("{}/distribution", path(name)), &[200])?,
            request,
        )?;
        self.send(call).await?.json("TemplateDistribution")
    }

    /// `GET /v1/templates/{owner}/{name}/distribution`.
    pub async fn get_template_distribution(
        &self,
        name: &TemplateName,
    ) -> Result<TemplateDistribution> {
        self.send(self.call(Method::GET, format!("{}/distribution", path(name)), &[200]))
            .await?
            .json("TemplateDistribution")
    }

    /// `DELETE /v1/templates/{owner}/{name}/distribution`.
    pub async fn withdraw_template_distribution(
        &self,
        name: &TemplateName,
    ) -> Result<TemplateDistribution> {
        self.send(self.keyed(
            Method::DELETE,
            format!("{}/distribution", path(name)),
            &[200],
        )?)
        .await?
        .json("TemplateDistribution")
    }

    /// `GET /v1/warm-profiles`: one page of warm profiles.
    pub async fn list_warm_profiles(&self, page: &PageQuery) -> Result<WarmProfileList> {
        let mut call = self.call(Method::GET, "/v1/warm-profiles".to_string(), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("WarmProfileList")
    }

    /// Every warm profile, page by page.
    pub fn iter_warm_profiles(&self, page: PageQuery) -> Pager<WarmProfile> {
        let client = self.clone();
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.list_warm_profiles(&page).await?;
                Ok(Page::whole(list.profiles, list.next_cursor))
            }
        })
    }

    /// `PUT /v1/warm-profiles/{profile_id}`.
    pub async fn set_warm_profile(
        &self,
        profile_id: &str,
        request: &WarmProfileRequest,
    ) -> Result<WarmProfile> {
        let path = format!("/v1/warm-profiles/{}", segment("profile ID", profile_id)?);
        let call = Client::json_body(self.keyed(Method::PUT, path, &[200])?, request)?;
        self.send(call).await?.json("WarmProfile")
    }

    /// `GET /v1/warm-profiles/{profile_id}`.
    pub async fn get_warm_profile(&self, profile_id: &str) -> Result<WarmProfile> {
        let path = format!("/v1/warm-profiles/{}", segment("profile ID", profile_id)?);
        self.send(self.call(Method::GET, path, &[200]))
            .await?
            .json("WarmProfile")
    }

    /// `DELETE /v1/warm-profiles/{profile_id}`: answers the final profile.
    pub async fn delete_warm_profile(&self, profile_id: &str) -> Result<WarmProfile> {
        let path = format!("/v1/warm-profiles/{}", segment("profile ID", profile_id)?);
        self.send(self.keyed(Method::DELETE, path, &[200])?)
            .await?
            .json("WarmProfile")
    }
}
