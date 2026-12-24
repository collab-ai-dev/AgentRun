//! The replica's in-memory tools catalog: the SDK daemon release each tools image runs, read from
//! the store's tools releases at boot (or from the boot snapshot) and every 5 s. A read takes no
//! lock.

use std::sync::Arc;

use agentrun_internal_api::models::ToolsReleases;
use agentrun_internal_api::path::InternalPath;
use ahash::AHashMap;
use arc_swap::ArcSwap;
use http::Method;
use parking_lot::Mutex;

use crate::error::Result;
use crate::store::StoreClient;

/// The tools images the replica knows, by digest.
#[derive(Debug, Default)]
pub struct ToolsCatalog {
    envd: ArcSwap<AHashMap<String, String>>,
    /// The releases installed last, and how often they changed.
    held: Mutex<(u64, Option<ToolsReleases>)>,
}

impl ToolsCatalog {
    /// An empty catalog.
    pub fn new() -> Self {
        Self::default()
    }

    /// Installs the releases the store answered.
    pub fn install(&self, releases: &ToolsReleases) {
        let mut held = self.held.lock();
        if held.1.as_ref() == Some(releases) {
            return;
        }
        let envd = releases
            .releases
            .iter()
            .flat_map(|release| release.images.iter())
            .filter_map(|image| Some((image.digest.clone(), image.envd_version.clone()?)))
            .collect();
        self.envd.store(Arc::new(envd));
        *held = (held.0 + 1, Some(releases.clone()));
    }

    /// The releases the catalog was last installed from, for a boot while the store is away.
    pub fn releases(&self) -> Option<ToolsReleases> {
        self.held.lock().1.clone()
    }

    /// How often the releases changed.
    pub fn changes(&self) -> u64 {
        self.held.lock().0
    }

    /// Reads the store's releases.
    pub async fn read(store: &StoreClient) -> Result<ToolsReleases> {
        let (_, releases) = store
            .call::<ToolsReleases>(
                Method::GET,
                &InternalPath::new("/internal/v1/tools-releases"),
                None,
            )
            .await?;
        Ok(releases)
    }

    /// Reads the store's releases and installs them.
    pub async fn refresh(&self, store: &StoreClient) -> Result<()> {
        self.install(&Self::read(store).await?);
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
