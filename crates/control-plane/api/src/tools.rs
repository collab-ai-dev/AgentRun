//! The replica's in-memory tools catalog: the SDK daemon release each tools image runs, read from
//! the store's tools releases at boot and with every policy refresh. A read takes no lock.

use std::sync::Arc;

use agentrun_internal_api::models::ToolsReleases;
use agentrun_internal_api::path::InternalPath;
use ahash::AHashMap;
use arc_swap::ArcSwap;
use http::Method;

use crate::error::Result;
use crate::store::StoreClient;

/// The tools images the replica knows, by digest.
#[derive(Debug, Default)]
pub struct ToolsCatalog {
    envd: ArcSwap<AHashMap<String, String>>,
}

impl ToolsCatalog {
    /// An empty catalog.
    pub fn new() -> Self {
        Self::default()
    }

    /// Installs the releases the store answered.
    pub fn install(&self, releases: &ToolsReleases) {
        let envd = releases
            .releases
            .iter()
            .flat_map(|release| release.images.iter())
            .filter_map(|image| Some((image.digest.clone(), image.envd_version.clone()?)))
            .collect();
        self.envd.store(Arc::new(envd));
    }

    /// Reads the store's releases and installs them.
    pub async fn refresh(&self, store: &StoreClient) -> Result<()> {
        let (_, releases) = store
            .call::<ToolsReleases>(
                Method::GET,
                &InternalPath::new("/internal/v1/tools-releases"),
                None,
            )
            .await?;
        self.install(&releases);
        Ok(())
    }

    /// The SDK daemon release of a tools image, if the catalog knows it.
    pub fn envd_release(&self, image: &str) -> Option<String> {
        self.envd.load().get(image).cloned()
    }
}

#[cfg(test)]
#[path = "tools.test.rs"]
mod tests;
