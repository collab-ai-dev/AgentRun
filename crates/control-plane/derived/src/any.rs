//! The store a process was configured with: none, its own memory, or Redis.

#[cfg(feature = "redis")]
use std::sync::Arc;

use crate::backend::{
    DeadlineAnswer, DeadlineWrite, DerivedBackend, MemoryBackend, NoBackend, QuotaAnswer, QuotaAsk,
    QuotaRound,
};
use crate::directory::{Answer, Change, Entry};
use crate::error::Result;
#[cfg(feature = "redis")]
use crate::redis::RedisBackend;

/// The store a process's derived state runs over.
#[derive(Clone, Debug)]
pub enum AnyBackend {
    /// None: the process's own view is all there is.
    Alone(NoBackend),
    /// Memory that one process or a test looks into.
    Memory(MemoryBackend),
    /// Redis, connected in the background.
    #[cfg(feature = "redis")]
    Redis(Arc<RedisBackend>),
}

macro_rules! each {
    ($self:expr, $store:ident => $call:expr) => {
        match $self {
            AnyBackend::Alone($store) => $call,
            AnyBackend::Memory($store) => $call,
            #[cfg(feature = "redis")]
            AnyBackend::Redis($store) => $call,
        }
    };
}

impl DerivedBackend for AnyBackend {
    fn is_shared(&self) -> bool {
        each!(self, store => store.is_shared())
    }

    async fn write_directory(
        &self,
        changes: &[(String, Change)],
        ttl_secs: u64,
    ) -> Result<Vec<Result<Answer>>> {
        each!(self, store => store.write_directory(changes, ttl_secs).await)
    }

    async fn read(&self, key: &str, sandbox_id: &str) -> Result<Option<Entry>> {
        each!(self, store => store.read(key, sandbox_id).await)
    }

    async fn write_deadlines(&self, key: &str, write: &DeadlineWrite) -> Result<DeadlineAnswer> {
        each!(self, store => store.write_deadlines(key, write).await)
    }

    async fn deadline_rows(&self, keys: &[String]) -> Result<Vec<u64>> {
        each!(self, store => store.deadline_rows(keys).await)
    }

    async fn drop_deadlines(&self, key: &str, fence: u64) -> Result<bool> {
        each!(self, store => store.drop_deadlines(key, fence).await)
    }

    async fn read_deadlines(&self, key: &str) -> Result<Vec<(String, String)>> {
        each!(self, store => store.read_deadlines(key).await)
    }

    async fn quota_acquire(&self, key: &str, ask: QuotaAsk) -> Result<QuotaAnswer> {
        each!(self, store => store.quota_acquire(key, ask).await)
    }

    async fn quota_return(&self, key: &str, charges: u64) -> Result<u64> {
        each!(self, store => store.quota_return(key, charges).await)
    }

    async fn quota_overwrite(&self, counts: &[(String, u64)], round: QuotaRound) -> Result<bool> {
        each!(self, store => store.quota_overwrite(counts, round).await)
    }

    async fn beat(&self, key: &str, replica: &str, stays: bool, alive_ms: i64) -> Result<u32> {
        each!(self, store => store.beat(key, replica, stays, alive_ms).await)
    }

    async fn announce(&self, key: &str, epoch: &str, revision: u64) -> Result<bool> {
        each!(self, store => store.announce(key, epoch, revision).await)
    }

    async fn hear(&self, key: &str, heard: &(dyn Fn(&str) + Send + Sync)) -> Result<()> {
        each!(self, store => store.hear(key, heard).await)
    }

    async fn now_ms(&self) -> Result<i64> {
        each!(self, store => store.now_ms().await)
    }
}
