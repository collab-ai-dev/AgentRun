//! The derived state a replica holds: Redis where `[redis]` is configured, its own view alone
//! otherwise. Either way it is a weak dependency: a failed read falls through to the tag node.

use std::future::Future;
use std::sync::Arc;

use agentrun_cp_derived::backend::DeadlineWrite;
use agentrun_cp_derived::redis::RedisBackend;
use agentrun_cp_derived::{
    Answer, DerivedBackend, DerivedState, Entry, MemoryBackend, NoBackend, QuotaAnswer, QuotaAsk,
    QuotaRound, Version,
};

/// The backend this replica's derived state runs over.
#[derive(Clone, Debug)]
pub enum AnyBackend {
    /// None: the replica's own view is its directory.
    Alone(NoBackend),
    /// Memory that a test looks into.
    Memory(MemoryBackend),
    /// Redis, connected in the background.
    Redis(Arc<RedisBackend>),
}

/// This replica's derived state.
pub type Derived = DerivedState<AnyBackend>;

impl DerivedBackend for AnyBackend {
    fn is_shared(&self) -> bool {
        match self {
            AnyBackend::Alone(b) => b.is_shared(),
            AnyBackend::Memory(b) => b.is_shared(),
            AnyBackend::Redis(b) => b.is_shared(),
        }
    }

    fn publish(
        &self,
        key: &str,
        entry: &Entry,
        ttl_secs: u64,
    ) -> impl Future<Output = agentrun_cp_derived::Result<Answer>> + Send {
        let this = self.clone();
        let (key, entry) = (key.to_owned(), entry.clone());
        async move {
            match &this {
                AnyBackend::Alone(b) => b.publish(&key, &entry, ttl_secs).await,
                AnyBackend::Memory(b) => b.publish(&key, &entry, ttl_secs).await,
                AnyBackend::Redis(b) => b.publish(&key, &entry, ttl_secs).await,
            }
        }
    }

    fn remove(
        &self,
        key: &str,
        version: &Version,
    ) -> impl Future<Output = agentrun_cp_derived::Result<Answer>> + Send {
        let this = self.clone();
        let (key, version) = (key.to_owned(), version.clone());
        async move {
            match &this {
                AnyBackend::Alone(b) => b.remove(&key, &version).await,
                AnyBackend::Memory(b) => b.remove(&key, &version).await,
                AnyBackend::Redis(b) => b.remove(&key, &version).await,
            }
        }
    }

    fn read(
        &self,
        key: &str,
        sandbox_id: &str,
    ) -> impl Future<Output = agentrun_cp_derived::Result<Option<Entry>>> + Send {
        let this = self.clone();
        let (key, sandbox_id) = (key.to_owned(), sandbox_id.to_owned());
        async move {
            match &this {
                AnyBackend::Alone(b) => b.read(&key, &sandbox_id).await,
                AnyBackend::Memory(b) => b.read(&key, &sandbox_id).await,
                AnyBackend::Redis(b) => b.read(&key, &sandbox_id).await,
            }
        }
    }

    fn write_deadlines(
        &self,
        key: &str,
        write: &DeadlineWrite,
    ) -> impl Future<Output = agentrun_cp_derived::Result<bool>> + Send {
        let this = self.clone();
        let (key, write) = (key.to_owned(), write.clone());
        async move {
            match &this {
                AnyBackend::Alone(b) => b.write_deadlines(&key, &write).await,
                AnyBackend::Memory(b) => b.write_deadlines(&key, &write).await,
                AnyBackend::Redis(b) => b.write_deadlines(&key, &write).await,
            }
        }
    }

    fn read_deadlines(
        &self,
        key: &str,
    ) -> impl Future<Output = agentrun_cp_derived::Result<Vec<(String, String)>>> + Send {
        let this = self.clone();
        let key = key.to_owned();
        async move {
            match &this {
                AnyBackend::Alone(b) => b.read_deadlines(&key).await,
                AnyBackend::Memory(b) => b.read_deadlines(&key).await,
                AnyBackend::Redis(b) => b.read_deadlines(&key).await,
            }
        }
    }

    fn quota_acquire(
        &self,
        key: &str,
        ask: QuotaAsk,
    ) -> impl Future<Output = agentrun_cp_derived::Result<QuotaAnswer>> + Send {
        let this = self.clone();
        let key = key.to_owned();
        async move {
            match &this {
                AnyBackend::Alone(b) => b.quota_acquire(&key, ask).await,
                AnyBackend::Memory(b) => b.quota_acquire(&key, ask).await,
                AnyBackend::Redis(b) => b.quota_acquire(&key, ask).await,
            }
        }
    }

    fn quota_return(
        &self,
        key: &str,
        charges: u64,
    ) -> impl Future<Output = agentrun_cp_derived::Result<u64>> + Send {
        let this = self.clone();
        let key = key.to_owned();
        async move {
            match &this {
                AnyBackend::Alone(b) => b.quota_return(&key, charges).await,
                AnyBackend::Memory(b) => b.quota_return(&key, charges).await,
                AnyBackend::Redis(b) => b.quota_return(&key, charges).await,
            }
        }
    }

    fn quota_overwrite(
        &self,
        counts: &[(String, u64)],
        round: QuotaRound,
    ) -> impl Future<Output = agentrun_cp_derived::Result<bool>> + Send {
        let this = self.clone();
        let counts = counts.to_vec();
        async move {
            match &this {
                AnyBackend::Alone(b) => b.quota_overwrite(&counts, round).await,
                AnyBackend::Memory(b) => b.quota_overwrite(&counts, round).await,
                AnyBackend::Redis(b) => b.quota_overwrite(&counts, round).await,
            }
        }
    }

    fn now_ms(&self) -> impl Future<Output = agentrun_cp_derived::Result<i64>> + Send {
        let this = self.clone();
        async move {
            match &this {
                AnyBackend::Alone(b) => b.now_ms().await,
                AnyBackend::Memory(b) => b.now_ms().await,
                AnyBackend::Redis(b) => b.now_ms().await,
            }
        }
    }
}
