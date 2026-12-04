//! The toolkit routes.

use agentrun_api::models::{
    Toolkit, ToolkitAccepted, ToolkitDistributionRequest, ToolkitList, ToolkitRequest,
};
use http::Method;

use crate::client::Client;
use crate::endpoint::segment;
use crate::error::Result;
use crate::page::{Page, PageQuery, Pager};

fn path(toolkit_id: &str) -> Result<String> {
    Ok(format!(
        "/v1/toolkits/{}",
        segment("toolkit ID", toolkit_id)?
    ))
}

impl Client {
    /// `POST /v1/toolkits`: starts a toolkit's build; answers the toolkit and its operation.
    pub async fn create_toolkit(&self, request: &ToolkitRequest) -> Result<ToolkitAccepted> {
        let call = Client::json_body(
            self.keyed(Method::POST, "/v1/toolkits".to_string(), &[202])?,
            request,
        )?;
        self.send(call).await?.json("ToolkitAccepted")
    }

    /// `GET /v1/toolkits`: one page of the caller's toolkits.
    pub async fn list_toolkits(&self, page: &PageQuery) -> Result<ToolkitList> {
        let mut call = self.call(Method::GET, "/v1/toolkits".to_string(), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("ToolkitList")
    }

    /// Every toolkit of the caller, page by page.
    pub fn iter_toolkits(&self, page: PageQuery) -> Pager<Toolkit> {
        let client = self.clone();
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.list_toolkits(&page).await?;
                Ok(Page::whole(list.toolkits, list.next_cursor))
            }
        })
    }

    /// `GET /v1/toolkits/{toolkit_id}`.
    pub async fn get_toolkit(&self, toolkit_id: &str) -> Result<Toolkit> {
        self.send(self.call(Method::GET, path(toolkit_id)?, &[200]))
            .await?
            .json("Toolkit")
    }

    /// `DELETE /v1/toolkits/{toolkit_id}`: answers the final record.
    pub async fn delete_toolkit(&self, toolkit_id: &str) -> Result<Toolkit> {
        self.send(self.keyed(Method::DELETE, path(toolkit_id)?, &[200])?)
            .await?
            .json("Toolkit")
    }

    /// `PUT /v1/toolkits/{toolkit_id}/distribution`.
    pub async fn set_toolkit_distribution(
        &self,
        toolkit_id: &str,
        request: &ToolkitDistributionRequest,
    ) -> Result<Toolkit> {
        let path = format!("{}/distribution", path(toolkit_id)?);
        let call = Client::json_body(self.keyed(Method::PUT, path, &[200])?, request)?;
        self.send(call).await?.json("Toolkit")
    }
}
