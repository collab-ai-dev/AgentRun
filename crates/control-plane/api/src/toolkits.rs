//! The cell's toolkits, held in memory: a create that mounts one, an export and a build look
//! there and call nothing.
//!
//! The store numbers the writes of toolkits, and they commit in the order of their numbers. One
//! task reads the list again where the store has a higher number. The answer of a write this
//! replica makes names the write's number, and stands beside the list until a list of that number
//! is read. A toolkit this replica does not know, or knows as still building, is refused only
//! after a read that began after the question: another replica may have made it a moment ago.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::{Condition, PublicCode};
use agentrun_identity::TenantId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{StoreToolkit, StoreToolkitCatalog, StoreToolkitState};
use agentrun_internal_api::path::InternalPath;
use ahash::AHashMap;
use arc_swap::ArcSwapOption;
use parking_lot::Mutex;
use tokio::time::Instant;

use crate::error::{ApiError, Result};
use crate::store::StoreClient;

/// How often the list is asked for.
const REFRESH: Duration = Duration::from_secs(5);

/// The shortest time between two reads that callers ask for: whatever IDs tenants invent, the
/// store answers four small questions a second.
const PAUSE: Duration = Duration::from_millis(250);

/// The toolkits of a cell at one moment.
#[derive(Clone, Debug, Default)]
pub struct Toolkits {
    by_id: AHashMap<String, Arc<StoreToolkit>>,
    hosts: Vec<String>,
}

fn unknown() -> ApiError {
    ApiError::refused(PublicCode::NotFound, "the toolkit does not exist")
}

impl From<StoreToolkitCatalog> for Toolkits {
    fn from(catalog: StoreToolkitCatalog) -> Self {
        Toolkits {
            by_id: catalog
                .toolkits
                .into_iter()
                .map(|toolkit| (toolkit.id.clone(), Arc::new(toolkit)))
                .collect(),
            hosts: catalog.hosts,
        }
    }
}

impl Toolkits {
    /// The hosts a build may fetch from.
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }

    /// Whether a build may fetch from `host`.
    pub fn allows(&self, host: &str) -> bool {
        self.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
    }

    /// `tenant`'s toolkit `id`. Another tenant's is none.
    pub fn get(&self, tenant: TenantId, id: &str) -> Option<&Arc<StoreToolkit>> {
        self.by_id
            .get(id)
            .filter(|toolkit| toolkit.tenant_id == tenant.as_str())
    }

    /// `tenant`'s toolkits, the oldest first.
    pub fn of(&self, tenant: TenantId) -> Vec<&StoreToolkit> {
        let mut own: Vec<&StoreToolkit> = self
            .by_id
            .values()
            .map(AsRef::as_ref)
            .filter(|toolkit| toolkit.tenant_id == tenant.as_str())
            .collect();
        own.sort_by(|a, b| (a.created_at, &a.id).cmp(&(b.created_at, &b.id)));
        own
    }

    /// `tenant`'s toolkit `id` as a start or an export takes it: ready, with its image's digest
    /// and size. One that still builds is a retryable conflict, a failed one a conflict; another
    /// tenant's, or none, is not found.
    pub fn usable(&self, tenant: TenantId, id: &str) -> Result<(&StoreToolkit, &str, u64)> {
        let found = self.get(tenant, id).ok_or_else(unknown)?;
        match found.state {
            StoreToolkitState::Ready => {}
            StoreToolkitState::Building => {
                return Err(ApiError::refused_when(
                    PublicCode::LifecycleConflict,
                    Condition::TransientState,
                    format!("the toolkit {id} is still building"),
                ));
            }
            StoreToolkitState::Failed | StoreToolkitState::Deleted => {
                return Err(ApiError::refused(
                    PublicCode::LifecycleConflict,
                    format!("the toolkit {id} is not ready"),
                ));
            }
        }
        match (&found.digest, found.size_bytes) {
            (Some(digest), Some(size)) => Ok((found, digest, size)),
            _ => Err(ApiError::refused(
                PublicCode::Internal,
                format!("the ready toolkit {id} names no image"),
            )),
        }
    }

    fn is_settled(&self, tenant: TenantId, id: &str) -> bool {
        self.get(tenant, id)
            .is_some_and(|toolkit| toolkit.state != StoreToolkitState::Building)
    }
}

#[derive(Debug, Default)]
struct Written {
    /// The mark of the list held.
    mark: Option<FeedMark>,
    /// The rows this replica wrote after that list, with the number of each write.
    rows: AHashMap<String, (u64, Arc<StoreToolkit>)>,
}

/// The last read callers asked for: when it began, and how it failed.
type LastRead = Option<(Instant, Option<ApiError>)>;

/// The toolkits as a replica holds them.
#[derive(Debug)]
pub struct ToolkitCatalog {
    store: Arc<StoreClient>,
    held: ArcSwapOption<Toolkits>,
    /// Held by whoever replaces what is held.
    written: Mutex<Written>,
    /// Held by the caller that reads the list: the others take what it brings.
    asking: tokio::sync::Mutex<LastRead>,
}

impl ToolkitCatalog {
    /// A catalog that holds nothing yet.
    pub fn new(store: Arc<StoreClient>) -> Self {
        ToolkitCatalog {
            store,
            held: ArcSwapOption::empty(),
            written: Mutex::default(),
            asking: tokio::sync::Mutex::default(),
        }
    }

    fn held(&self) -> Arc<Toolkits> {
        self.held.load_full().unwrap_or_default()
    }

    /// The toolkits as the store has them now; what is held where the store does not answer.
    pub async fn now(&self) -> Result<Arc<Toolkits>> {
        match self.fresh().await {
            Err(error) if error.is_unreachable() && self.written.lock().mark.is_some() => {
                Ok(self.held())
            }
            answered => answered,
        }
    }

    /// The toolkits for a use of `tenant`'s `ids`: read again where one of them is not known as
    /// ready or ended.
    pub async fn with(&self, tenant: TenantId, ids: &[&str]) -> Result<Arc<Toolkits>> {
        let held = self.held();
        if ids.iter().all(|id| held.is_settled(tenant, id)) {
            return Ok(held);
        }
        self.fresh().await
    }

    /// The toolkits for a build from `hosts`: read again where one of them is not on the list, as
    /// the operator may have put it there a moment ago.
    pub async fn allowing(&self, hosts: &[String]) -> Result<Arc<Toolkits>> {
        let held = self.held();
        if hosts.iter().all(|host| held.allows(host)) {
            return Ok(held);
        }
        self.now().await
    }

    /// The toolkits of a read that began after this call: one read for all who ask meanwhile.
    async fn fresh(&self) -> Result<Arc<Toolkits>> {
        let asked = Instant::now();
        let mut last = self.asking.lock().await;
        if let Some((began, failed)) = last.as_ref()
            && *began > asked
        {
            return match failed {
                Some(error) => Err(error.for_another()),
                None => Ok(self.held()),
            };
        }
        if let Some((began, _)) = last.as_ref() {
            tokio::time::sleep_until(*began + PAUSE).await;
        }
        let began = Instant::now();
        let read = self.refresh().await;
        *last = Some((began, read.as_ref().err().map(ApiError::for_another)));
        read.map(|()| self.held())
    }

    /// A row this replica wrote, as the store answered it, and the number of the write.
    pub fn wrote(&self, toolkit: &StoreToolkit, revision: Option<u64>) {
        let mut written = self.written.lock();
        let revision = revision.unwrap_or(0);
        let last = written.rows.get(&toolkit.id).map(|(last, _)| *last);
        let listed = written.mark.as_ref().map(|mark| mark.revision);
        if listed.max(last).is_some_and(|known| known >= revision) {
            return;
        }
        let row = Arc::new(toolkit.clone());
        let mut toolkits = self.held().as_ref().clone();
        toolkits.by_id.insert(row.id.clone(), Arc::clone(&row));
        written.rows.insert(row.id.clone(), (revision, row));
        self.held.store(Some(Arc::new(toolkits)));
    }

    /// Asks the store for the list, where it changed since the one held.
    pub async fn refresh(&self) -> Result<()> {
        let held = self.written.lock().mark.clone();
        let changed: Option<StoreToolkitCatalog> = self
            .store
            .changed(&InternalPath::new("/internal/v1/toolkits"), held.as_ref())
            .await?;
        let Some(list) = changed else { return Ok(()) };
        let mut written = self.written.lock();
        // Two reads may pass each other: the older one says nothing new.
        let mark = FeedMark::new(list.epoch.clone(), list.revision);
        if written.mark.as_ref().is_some_and(|held| held.passed(&mark)) {
            return Ok(());
        }
        // What was written in another history of the store is over with it.
        let same = written
            .mark
            .as_ref()
            .is_none_or(|held| held.epoch == mark.epoch);
        written
            .rows
            .retain(|_, (revision, _)| same && *revision > mark.revision);
        written.mark = Some(mark);
        let mut toolkits = Toolkits::from(list);
        for (id, (_, row)) in &written.rows {
            toolkits.by_id.insert(id.clone(), Arc::clone(row));
        }
        self.held.store(Some(Arc::new(toolkits)));
        Ok(())
    }

    /// Keeps the list current. It never ends.
    pub async fn follow(self: Arc<Self>) {
        loop {
            if let Err(error) = self.refresh().await {
                tracing::debug!(error = %error, "the toolkits were not read");
            }
            tokio::time::sleep(REFRESH).await;
        }
    }
}

#[cfg(test)]
#[path = "toolkits.test.rs"]
mod tests;
