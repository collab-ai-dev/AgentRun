//! What a create reads of the store, kept for a short time: a registered template version a
//! reader may read, and a network policy version's metadata. A kept answer lives 5 s (a release or
//! a revoked grant reaches a create at most that late); at most 2,048 answers are kept in two
//! generations, so the hot ones survive a turn. A template write this replica makes forgets the
//! kept reads it changed, so its next create sees its own write.

use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::RegisteredPin;
use agentrun_error::PublicCode;
use agentrun_identity::TenantId;
use agentrun_internal_api::models::{
    NetworkPolicyMetadata, NetworkPolicyRecord, StoreTemplateRecord,
};
use agentrun_internal_api::path::InternalPath;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::clock::Clock;
use crate::error::{ApiError, Result};
use crate::metrics::{REPLICA_METRICS, TemplateReadSource};
use crate::store::StoreClient;

/// How long a kept read answers.
pub const KEPT_FOR: Duration = Duration::from_secs(5);

/// The reads kept in one generation.
pub const KEPT_PER_GENERATION: usize = 2_048;

/// Two generations of kept answers.
#[derive(Debug)]
struct Kept<V> {
    young: AHashMap<String, (u64, Arc<V>)>,
    old: AHashMap<String, (u64, Arc<V>)>,
}

impl<V> Default for Kept<V> {
    fn default() -> Self {
        Kept {
            young: AHashMap::new(),
            old: AHashMap::new(),
        }
    }
}

impl<V> Kept<V> {
    fn get(&mut self, key: &str, now_ns: u64) -> Option<Arc<V>> {
        let fresh = |at: u64| now_ns.saturating_sub(at) < KEPT_FOR.as_nanos() as u64;
        if let Some((at, value)) = self.young.get(key) {
            return fresh(*at).then(|| Arc::clone(value));
        }
        let (at, value) = self.old.remove(key)?;
        if !fresh(at) {
            return None;
        }
        self.put(key.to_owned(), at, Arc::clone(&value));
        Some(value)
    }

    fn put(&mut self, key: String, at: u64, value: Arc<V>) {
        if self.young.len() >= KEPT_PER_GENERATION {
            self.old = std::mem::take(&mut self.young);
        }
        self.young.insert(key, (at, value));
    }
}

/// The kept reads of a replica.
#[derive(Debug)]
pub struct Catalog {
    store: Arc<StoreClient>,
    clock: Arc<dyn Clock>,
    templates: Mutex<Kept<StoreTemplateRecord>>,
    policies: Mutex<Kept<NetworkPolicyMetadata>>,
}

impl Catalog {
    /// A catalog reading `store`.
    pub fn new(store: Arc<StoreClient>, clock: Arc<dyn Clock>) -> Self {
        Catalog {
            store,
            clock,
            templates: Mutex::new(Kept::default()),
            policies: Mutex::new(Kept::default()),
        }
    }

    /// The store the catalog reads.
    pub fn store(&self) -> &Arc<StoreClient> {
        &self.store
    }

    /// The template version `pin` names that `reader` may read: the version it pins, else the
    /// latest. A version the reader may not read is not found.
    pub async fn template(
        &self,
        reader: TenantId,
        pin: &RegisteredPin,
    ) -> Result<Arc<StoreTemplateRecord>> {
        let name = pin.name();
        let key = format!("{reader}|{}|{:?}", name, pin.version());
        let now = self.clock.monotonic_ns();
        let reads = &REPLICA_METRICS.template_reads_total;
        if let Some(kept) = self.templates.lock().get(&key, now) {
            reads.with(TemplateReadSource::Catalog).inc();
            return Ok(kept);
        }
        reads.with(TemplateReadSource::Store).inc();
        let mut path = InternalPath::new("/internal/v1/templates")
            .segment(name.tenant())
            .segment(name.name())
            .query("reader", reader);
        if let Some(version) = pin.version() {
            path = path.query("version", version);
        }
        let record: StoreTemplateRecord = self.store.find(&path).await?.ok_or_else(|| {
            ApiError::refused(
                PublicCode::NotFound,
                format!("the template {pin} is not the caller's to read"),
            )
        })?;
        let record = Arc::new(record);
        self.templates.lock().put(key, now, Arc::clone(&record));
        Ok(record)
    }

    /// Forgets every kept read of the template `name`, of every reader and pin: this replica
    /// wrote the name, and its next create reads the write.
    pub fn forget_template(&self, name: &agentrun_identity::TemplateName) {
        let marker = format!("|{name}|");
        let mut kept = self.templates.lock();
        kept.young.retain(|key, _| !key.contains(&marker));
        kept.old.retain(|key, _| !key.contains(&marker));
    }

    /// Forgets every kept read of a version that holds the startup checkpoint `artifact`: this
    /// replica deleted the checkpoint, and its next restore finds it gone.
    pub fn forget_startup(&self, artifact: &str) {
        let holds = |record: &StoreTemplateRecord| {
            record
                .startups
                .iter()
                .any(|startup| startup.artifact_id == artifact)
        };
        let mut kept = self.templates.lock();
        kept.young.retain(|_, (_, record)| !holds(record.as_ref()));
        kept.old.retain(|_, (_, record)| !holds(record.as_ref()));
    }

    /// A network policy version's metadata: its content digest and its state.
    pub async fn policy_version(
        &self,
        tenant: TenantId,
        policy_id: &str,
        version: &str,
    ) -> Result<Arc<NetworkPolicyMetadata>> {
        let key = format!("{tenant}|{policy_id}|{version}");
        let now = self.clock.monotonic_ns();
        if let Some(kept) = self.policies.lock().get(&key, now) {
            return Ok(kept);
        }
        let path = InternalPath::new("/internal/v1/tenants")
            .segment(tenant)
            .fixed("network-policies")
            .segment(policy_id)
            .fixed("versions")
            .segment(version);
        let record: NetworkPolicyRecord = match self.store.find(&path).await? {
            Some(record) => record,
            None => {
                return Err(ApiError::refused(
                    PublicCode::NotFound,
                    format!("the network policy {policy_id}@{version} does not exist"),
                ));
            }
        };
        let metadata = Arc::new(record.metadata);
        self.policies.lock().put(key, now, Arc::clone(&metadata));
        Ok(metadata)
    }
}

#[cfg(test)]
#[path = "catalog.test.rs"]
mod tests;
