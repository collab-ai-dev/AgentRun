//! The derived state of a run: the memory backend, whose clock is the run's; and beside it, where
//! the run names a Redis, that Redis with the production scripts. Each quota and deadline call
//! then goes to both, and an answer or a counter that differs is a finding
//! ([`SimDerived::take_differences`]).
//!
//! Redis reads its own clock, which no run moves. So before a quota call the end of a counter's
//! trust is set as far from Redis's clock as the memory backend's is from the run's, and what the
//! script wrote of it is read back after.
//!
//! Every key of a run carries a prefix of its own, and they go with the run. Nothing else in the
//! database is read or changed.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::directory::{Answer, Change, Entry};
use agentrun_cp_derived::redis::RedisBackend;
use agentrun_cp_derived::{
    DeadlineAnswer, DeadlineWrite, DerivedBackend, DerivedConfig, MemoryBackend, QuotaAnswer,
    QuotaAsk, QuotaRound,
};
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{ConfigSnafu, DerivedSnafu, RedisSnafu, Result, RuntimeSnafu};
use crate::store::run_name;
use crate::time::SimClock;

type Derived<T> = agentrun_cp_derived::Result<T>;

/// The prefix of the keys in memory.
const MEMORY_PREFIX: &str = "sim";

/// What is added to a time that has not come, so that the moment a call takes on Redis's clock
/// does not make it past.
const AHEAD_MS: i64 = 30_000;

/// How far from the memory backend's a written time may be, [`AHEAD_MS`] and a slow call counted.
const SLACK_MS: i64 = 2 * AHEAD_MS;

/// The keys one round of a scan asks for, and one delete names.
const SCANNED: usize = 512;

/// The derived state of a run. Cloning shares it.
#[derive(Clone, Debug)]
pub struct SimDerived {
    memory: MemoryBackend,
    clock: SimClock,
    beside: Option<Arc<Beside>>,
}

/// The Redis beside the memory backend.
struct Beside {
    /// The scripts' connection lives here.
    runtime: tokio::runtime::Runtime,
    scripts: Arc<RedisBackend>,
    /// For what the run asks beside the scripts.
    plain: Mutex<redis::Connection>,
    prefix: String,
    differences: Mutex<Vec<String>>,
}

impl Debug for Beside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Beside")
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

impl SimDerived {
    /// An empty derived state in memory, whose clock is `clock`.
    pub fn new(clock: SimClock) -> Self {
        SimDerived {
            memory: MemoryBackend::new(clock.now_i64()),
            clock,
            beside: None,
        }
    }

    /// The same, with the Redis at `url` beside it, under a prefix no other run has.
    pub fn beside(clock: SimClock, url: &str) -> Result<Self> {
        let prefix = format!("agentrun-sim-{}", run_name("-"));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("sim-redis")
            .enable_all()
            .build()
            .context(RuntimeSnafu)?;
        let scripts = {
            let _entered = runtime.enter();
            RedisBackend::connect_in_background(url, &DerivedConfig::admin_worker(prefix.clone()))
                .context(DerivedSnafu {
                what: "the Redis of the run",
            })?
        };
        let plain = redis::Client::open(url)
            .and_then(|client| client.get_connection_with_timeout(Duration::from_secs(5)))
            .context(RedisSnafu {
                what: "a connection",
            })?;
        let beside = Beside {
            runtime,
            scripts,
            plain: Mutex::new(plain),
            prefix,
            differences: Mutex::default(),
        };
        let mut waited = 0;
        while !beside.scripts.connected() {
            if waited == 100 {
                return ConfigSnafu {
                    reason: "the Redis of the run did not answer within 5 s",
                }
                .fail();
            }
            waited += 1;
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(SimDerived {
            beside: Some(Arc::new(beside)),
            ..Self::new(clock)
        })
    }

    /// The prefix of the run's keys.
    pub fn prefix(&self) -> &str {
        self.beside
            .as_ref()
            .map_or(MEMORY_PREFIX, |beside| &beside.prefix)
    }

    /// Whether every call fails from now on.
    pub fn set_outage(&self, away: bool) {
        self.memory.fail_next(if away { usize::MAX / 2 } else { 0 });
    }

    /// Loses everything the run wrote, as a store that restarts without its data does.
    pub fn lose(&self) {
        self.memory.flush();
        if let Some(beside) = &self.beside
            && let Err(error) = beside.delete_all()
        {
            beside.differs(format!("the run's keys were not deleted: {error}"));
        }
    }

    /// The charges the counter under `key` holds.
    pub fn quota_used(&self, key: &str) -> u64 {
        self.tick();
        let left = self.left(key);
        if let Some(beside) = &self.beside {
            beside.check_counter("a look at", key, self.memory.quota(key), left);
        }
        self.memory.quota(key).map_or(0, |counter| counter.used)
    }

    /// What Redis answered or held otherwise than the memory backend since the last call.
    pub fn take_differences(&self) -> Vec<String> {
        self.beside.as_ref().map_or_else(Vec::new, |beside| {
            std::mem::take(&mut *beside.differences.lock())
        })
    }

    fn tick(&self) {
        self.memory.set_now(self.clock.now_i64());
    }

    /// How much longer the counter under `key` is believed; `None` where there is none.
    fn left(&self, key: &str) -> Option<i64> {
        let until = self.memory.trusted_until(key)?;
        Some(until - self.clock.now_i64())
    }

    /// The answer of the call `what`: the memory backend's, or where a Redis runs beside it that
    /// of `ask`, which must be the same. A call the memory backend failed reaches no Redis.
    fn both<T: Debug + PartialEq>(
        &self,
        what: &str,
        key: &str,
        expected: Derived<T>,
        ask: impl FnOnce(&Beside) -> Derived<T>,
    ) -> Derived<T> {
        let Some(beside) = &self.beside else {
            return expected;
        };
        let expected = expected?;
        let answer = ask(beside);
        match &answer {
            Ok(answer) if *answer == expected => {}
            Ok(answer) => beside.differs(format!(
                "{what} {key}: the memory backend answers {expected:?} and Redis {answer:?}"
            )),
            Err(error) => beside.differs(format!("{what} {key}: Redis failed: {error}")),
        }
        answer
    }
}

impl Beside {
    fn differs(&self, what: String) {
        self.differences.lock().push(what);
    }

    /// Waits for a call of the scripts: the run stands still for as long.
    fn wait<T>(&self, call: impl Future<Output = Derived<T>>) -> Derived<T> {
        self.runtime.block_on(call)
    }

    /// Asks the plain connection; what goes wrong is a finding.
    fn plain<T>(
        &self,
        ask: impl FnOnce(&mut redis::Connection) -> redis::RedisResult<T>,
    ) -> Option<T> {
        match ask(&mut self.plain.lock()) {
            Ok(answer) => Some(answer),
            Err(error) => {
                self.differs(format!("the plain connection failed: {error}"));
                None
            }
        }
    }

    fn now_ms(&self) -> i64 {
        let time: Option<(i64, i64)> = self.plain(|conn| redis::cmd("TIME").query(conn));
        time.map_or(0, |(secs, micros)| secs * 1_000 + micros / 1_000)
    }

    /// Makes the counter under `key` believed for `left` more; one that the memory backend no
    /// longer has goes.
    fn set_left(&self, key: &str, left: Option<i64>) {
        let Some(left) = left else {
            self.plain(|conn| redis::cmd("DEL").arg(key).query::<i64>(conn));
            return;
        };
        let ahead = if left >= 0 { AHEAD_MS } else { 0 };
        let until = self.now_ms() + left + ahead;
        self.plain(|conn| {
            let held: bool = redis::cmd("EXISTS").arg(key).query(conn)?;
            if held {
                redis::cmd("HSET")
                    .arg(key)
                    .arg("until")
                    .arg(until)
                    .query::<i64>(conn)?;
            }
            Ok(())
        });
    }

    /// Reads the counter under `key` back: it is the memory backend's, believed as long.
    fn check_counter(
        &self,
        after: &str,
        key: &str,
        expected: Option<agentrun_cp_derived::QuotaRecord>,
        left: Option<i64>,
    ) {
        type Fields = (Option<u64>, Option<String>, Option<i64>);
        let held: Option<Fields> = self.plain(|conn| {
            redis::cmd("HMGET")
                .arg(key)
                .arg("used")
                .arg("fence")
                .arg("until")
                .query(conn)
        });
        let Some((used, fence, until)) = held else {
            return;
        };
        let fence = fence.map_or(Some(0), |fence| fence.parse::<u64>().ok());
        let counted = expected.map(|counter| (Some(counter.used), Some(counter.fence)));
        if counted.unwrap_or((None, Some(0))) != (used, fence) {
            self.differs(format!(
                "{after} {key}: the memory backend holds {expected:?} and Redis {used:?} charges at fence {fence:?}"
            ));
        }
        let until = until.map(|until| until - self.now_ms());
        let near = match (left, until) {
            (Some(left), Some(until)) => (left - until).abs() <= SLACK_MS,
            (None, None) => true,
            _ => false,
        };
        if !near {
            self.differs(format!(
                "{after} {key}: the memory backend believes the counter for {left:?} ms more and Redis for {until:?}"
            ));
        }
    }

    /// Deletes the keys of the run, and no other.
    fn delete_all(&self) -> redis::RedisResult<()> {
        let mut conn = self.plain.lock();
        let mut cursor = 0u64;
        loop {
            let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(format!("{}:*", self.prefix))
                .arg("COUNT")
                .arg(SCANNED)
                .query(&mut *conn)?;
            for some in keys.chunks(SCANNED) {
                redis::cmd("DEL").arg(some).query::<i64>(&mut *conn)?;
            }
            if next == 0 {
                return Ok(());
            }
            cursor = next;
        }
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        if let Err(error) = self.delete_all() {
            eprintln!("the keys {}:* are left in Redis: {error}", self.prefix);
        }
    }
}

impl DerivedBackend for SimDerived {
    // The run's replicas write no directory, tell no beat and hear no announcement: those calls
    // stay in memory.
    async fn write_directory(
        &self,
        changes: &[(String, Change)],
        ttl_secs: u64,
    ) -> Derived<Vec<Derived<Answer>>> {
        self.tick();
        self.memory.write_directory(changes, ttl_secs).await
    }

    async fn read(&self, key: &str, sandbox_id: &str) -> Derived<Option<Entry>> {
        self.tick();
        self.memory.read(key, sandbox_id).await
    }

    async fn write_deadlines(&self, key: &str, write: &DeadlineWrite) -> Derived<DeadlineAnswer> {
        self.tick();
        let expected = self.memory.write_deadlines(key, write).await;
        self.both("a write of the deadlines", key, expected, |beside| {
            beside.wait(beside.scripts.write_deadlines(key, write))
        })
    }

    async fn deadline_rows(&self, keys: &[String]) -> Derived<Vec<u64>> {
        self.tick();
        let expected = self.memory.deadline_rows(keys).await;
        self.both("the rows of", &keys.join(" "), expected, |beside| {
            beside.wait(beside.scripts.deadline_rows(keys))
        })
    }

    async fn drop_deadlines(&self, key: &str, fence: u64) -> Derived<bool> {
        self.tick();
        let expected = self.memory.drop_deadlines(key, fence).await;
        self.both("a drop of the deadlines", key, expected, |beside| {
            beside.wait(beside.scripts.drop_deadlines(key, fence))
        })
    }

    async fn read_deadlines(&self, key: &str) -> Derived<Vec<(String, String)>> {
        self.tick();
        let sorted = |rows: Vec<(String, String)>| {
            let rows: BTreeMap<String, String> = rows.into_iter().collect();
            rows.into_iter().collect::<Vec<_>>()
        };
        let expected = self.memory.read_deadlines(key).await.map(sorted);
        self.both("a read of the deadlines", key, expected, |beside| {
            beside.wait(beside.scripts.read_deadlines(key)).map(sorted)
        })
    }

    async fn quota_acquire(&self, key: &str, ask: QuotaAsk) -> Derived<QuotaAnswer> {
        self.tick();
        let before = self.left(key);
        let expected = self.memory.quota_acquire(key, ask).await;
        self.both("an acquire of", key, expected, |beside| {
            beside.set_left(key, before);
            let answer = beside.wait(beside.scripts.quota_acquire(key, ask))?;
            beside.check_counter(
                "after an acquire of",
                key,
                self.memory.quota(key),
                self.left(key),
            );
            Ok(answer)
        })
    }

    async fn quota_return(&self, key: &str, charges: u64) -> Derived<u64> {
        self.tick();
        let before = self.left(key);
        let expected = self.memory.quota_return(key, charges).await;
        self.both("a return to", key, expected, |beside| {
            beside.set_left(key, before);
            beside.wait(beside.scripts.quota_return(key, charges))
        })
    }

    async fn quota_overwrite(&self, counts: &[(String, u64)], round: QuotaRound) -> Derived<bool> {
        self.tick();
        let before: Vec<Option<i64>> = counts.iter().map(|(key, _)| self.left(key)).collect();
        let expected = self.memory.quota_overwrite(counts, round).await;
        let tenure_left = round.lease_until_ms - self.clock.now_i64();
        self.both(
            "a reconcile at fence",
            &round.fence.to_string(),
            expected,
            |beside| {
                for ((key, _), left) in counts.iter().zip(before) {
                    beside.set_left(key, left);
                }
                let ahead = if tenure_left >= round.margin_ms {
                    AHEAD_MS
                } else {
                    0
                };
                let there = QuotaRound {
                    lease_until_ms: beside.now_ms() + tenure_left + ahead,
                    ..round
                };
                let answer = beside.wait(beside.scripts.quota_overwrite(counts, there))?;
                for (key, _) in counts {
                    beside.check_counter(
                        "after a reconcile of",
                        key,
                        self.memory.quota(key),
                        self.left(key),
                    );
                }
                Ok(answer)
            },
        )
    }

    async fn beat(&self, key: &str, replica: &str, stays: bool, alive_ms: i64) -> Derived<u32> {
        self.tick();
        self.memory.beat(key, replica, stays, alive_ms).await
    }

    async fn announce(&self, key: &str, epoch: &str, revision: u64) -> Derived<bool> {
        self.memory.announce(key, epoch, revision).await
    }

    async fn hear(&self, key: &str, heard: &(dyn Fn(&str) + Send + Sync)) -> Derived<()> {
        self.memory.hear(key, heard).await
    }

    async fn now_ms(&self) -> Derived<i64> {
        self.tick();
        self.memory.now_ms().await
    }
}

#[cfg(test)]
#[path = "derived.test.rs"]
mod tests;
