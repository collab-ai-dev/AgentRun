//! The Redis backend: one Lua script per directory or quota change on one key, a compare-and-set
//! script per deadline write, and reads from the primary. A process connects in the background, 100 ms
//! doubling to 30 s; until then every call fails as unavailable, so no process needs Redis to
//! start. A Redis clock more than 2 s from the process clock refuses the connection.

use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwapOption;
use redis::aio::ConnectionManager;
use redis::{Client, Script};
use snafu::ResultExt;

use crate::backend::{DeadlineWrite, DerivedBackend};
use crate::config::{DerivedConfig, check_clock};
use crate::directory::{Answer, Entry, Version, padded};
use crate::error::{ClientSnafu, Result, UnavailableSnafu};

/// Publishes an entry: `1` for a write, `0` for none, `-1` for another owner at the same tenancy.
/// Tenancy and sequence compare as 20-digit zero-padded strings. A publish that matches the
/// stored copy renews its life.
pub const PUBLISH_SCRIPT: &str = r"
local cur = redis.call('HMGET', KEYS[1], 'tenancy', 'owner', 'seq')
if cur[1] then
  if ARGV[1] < cur[1] then return 0 end
  if ARGV[1] == cur[1] then
    if ARGV[2] ~= cur[2] then return -1 end
    if ARGV[3] < cur[3] then return 0 end
    if ARGV[3] == cur[3] then
      redis.call('EXPIRE', KEYS[1], ARGV[4])
      return 0
    end
  end
end
redis.call('DEL', KEYS[1])
redis.call('HSET', KEYS[1], 'tenancy', ARGV[1], 'owner', ARGV[2], 'seq', ARGV[3], unpack(ARGV, 5))
redis.call('EXPIRE', KEYS[1], ARGV[4])
return 1
";

/// Removes an entry by version; a removal wins a tie.
pub const REMOVE_SCRIPT: &str = r"
local cur = redis.call('HMGET', KEYS[1], 'tenancy', 'owner', 'seq')
if not cur[1] then return 0 end
if ARGV[1] < cur[1] then return 0 end
if ARGV[1] == cur[1] then
  if ARGV[2] ~= cur[2] then return -1 end
  if ARGV[3] < cur[3] then return 0 end
end
redis.call('DEL', KEYS[1])
return 1
";

/// Writes a deadline hash by compare-and-set on its `__fence` field: a lower fence changes
/// nothing. ARGV: the fence (20 digits), whether to replace the hash, the count of fields to set,
/// the field and value pairs, then the fields to remove.
pub const DEADLINE_SCRIPT: &str = r"
local held = redis.call('HGET', KEYS[1], '__fence')
if held and ARGV[1] < held then return 0 end
if ARGV[2] == '1' then redis.call('DEL', KEYS[1]) end
local n = tonumber(ARGV[3])
local i = 4
for k = 1, n do
  redis.call('HSET', KEYS[1], ARGV[i], ARGV[i + 1])
  i = i + 2
end
while i <= #ARGV do
  redis.call('HDEL', KEYS[1], ARGV[i])
  i = i + 1
end
redis.call('HSET', KEYS[1], '__fence', ARGV[1])
return 1
";

/// Charges one sandbox to a quota counter below its ceiling (ARGV[1]): the count after, or `-1`
/// when the counter is full.
pub const QUOTA_ACQUIRE_SCRIPT: &str = r"
local used = tonumber(redis.call('HGET', KEYS[1], 'used') or '0')
if used >= tonumber(ARGV[1]) then return -1 end
return redis.call('HINCRBY', KEYS[1], 'used', 1)
";

/// Moves a quota counter by ARGV[1], never below zero: the count after.
pub const QUOTA_ADJUST_SCRIPT: &str = r"
local used = tonumber(redis.call('HGET', KEYS[1], 'used') or '0') + tonumber(ARGV[1])
if used < 0 then used = 0 end
redis.call('HSET', KEYS[1], 'used', used)
return used
";

/// Overwrites a quota counter under a fence: ARGV is the fence (20 digits), the count, the
/// tenure's `lease_until` and the margin, in milliseconds. A lower fence than the one held, or a
/// tenure within the margin of its end by Redis's own clock, changes nothing.
pub const QUOTA_RECONCILE_SCRIPT: &str = r"
local held = redis.call('HGET', KEYS[1], 'fence')
if held and ARGV[1] < held then return 0 end
local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
if tonumber(ARGV[3]) - now < tonumber(ARGV[4]) then return 0 end
redis.call('HSET', KEYS[1], 'used', ARGV[2], 'fence', ARGV[1])
return 1
";

/// The first wait between two connection attempts.
pub const CONNECT_FIRST: Duration = Duration::from_millis(100);
/// The longest wait between two connection attempts.
pub const CONNECT_MAX: Duration = Duration::from_secs(30);

/// The derived state in Redis.
pub struct RedisBackend {
    manager: ArcSwapOption<ConnectionManager>,
    publish: Script,
    remove: Script,
    deadline: Script,
    quota_acquire: Script,
    quota_adjust: Script,
    quota_reconcile: Script,
}

impl std::fmt::Debug for RedisBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisBackend")
            .field("connected", &self.manager.load().is_some())
            .finish_non_exhaustive()
    }
}

fn boxed(error: redis::RedisError) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(error)
}

fn local_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

impl RedisBackend {
    /// A backend that connects to `url` in the background on the caller's runtime.
    pub fn connect_in_background(url: &str, config: &DerivedConfig) -> Result<Arc<Self>> {
        config.validate()?;
        let client = Client::open(url).map_err(boxed).context(ClientSnafu)?;
        let backend = Arc::new(RedisBackend {
            manager: ArcSwapOption::empty(),
            publish: Script::new(PUBLISH_SCRIPT),
            remove: Script::new(REMOVE_SCRIPT),
            deadline: Script::new(DEADLINE_SCRIPT),
            quota_acquire: Script::new(QUOTA_ACQUIRE_SCRIPT),
            quota_adjust: Script::new(QUOTA_ADJUST_SCRIPT),
            quota_reconcile: Script::new(QUOTA_RECONCILE_SCRIPT),
        });
        let weak = Arc::downgrade(&backend);
        tokio::spawn(async move {
            let mut wait = CONNECT_FIRST;
            loop {
                let Some(this) = weak.upgrade() else { return };
                match this.connect(&client).await {
                    Ok(()) => return,
                    Err(error) => {
                        tracing::warn!(error = ?error, "Redis is not reachable yet");
                    }
                }
                drop(this);
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(CONNECT_MAX);
            }
        });
        Ok(backend)
    }

    /// Whether the background connection has been made.
    pub fn connected(&self) -> bool {
        self.manager.load().is_some()
    }

    async fn connect(&self, client: &Client) -> Result<()> {
        let mut manager = client
            .get_connection_manager()
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        let (secs, micros): (i64, i64) = redis::cmd("TIME")
            .query_async(&mut manager)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        check_clock(secs * 1000 + micros / 1000, local_now_ms())?;
        self.manager.store(Some(Arc::new(manager)));
        Ok(())
    }

    fn connection(&self) -> Result<ConnectionManager> {
        match self.manager.load_full() {
            Some(manager) => Ok(ConnectionManager::clone(&manager)),
            None => UnavailableSnafu {
                reason: "Redis is not connected yet",
            }
            .fail(),
        }
    }
}

impl DerivedBackend for RedisBackend {
    async fn publish(&self, key: &str, entry: &Entry, ttl_secs: u64) -> Result<Answer> {
        let mut conn = self.connection()?;
        let fields = entry.fields();
        let mut invocation = self.publish.key(key);
        invocation
            .arg(padded(entry.version.tenancy))
            .arg(entry.version.owner.text())
            .arg(padded(entry.version.seq))
            .arg(ttl_secs);
        for (name, value) in fields.iter().skip(3) {
            invocation.arg(*name).arg(value);
        }
        let code: i64 = invocation
            .invoke_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Answer::of_code(code)
    }

    async fn remove(&self, key: &str, version: &Version) -> Result<Answer> {
        let mut conn = self.connection()?;
        let code: i64 = self
            .remove
            .key(key)
            .arg(padded(version.tenancy))
            .arg(version.owner.text())
            .arg(padded(version.seq))
            .invoke_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Answer::of_code(code)
    }

    async fn read(&self, key: &str, sandbox_id: &str) -> Result<Option<Entry>> {
        let mut conn = self.connection()?;
        let fields: Vec<(String, String)> = redis::cmd("HGETALL")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        if fields.is_empty() {
            return Ok(None);
        }
        Entry::of_fields(sandbox_id, &fields).map(Some)
    }

    async fn write_deadlines(&self, key: &str, write: &DeadlineWrite) -> Result<bool> {
        let mut conn = self.connection()?;
        let mut invocation = self.deadline.key(key);
        invocation
            .arg(padded(write.fence))
            .arg(if write.replace { "1" } else { "0" })
            .arg(write.set.len());
        for (k, v) in &write.set {
            invocation.arg(k).arg(v);
        }
        for k in &write.remove {
            invocation.arg(k);
        }
        let code: i64 = invocation
            .invoke_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Ok(code == 1)
    }

    async fn read_deadlines(&self, key: &str) -> Result<Vec<(String, String)>> {
        let mut conn = self.connection()?;
        let mut fields: Vec<(String, String)> = redis::cmd("HGETALL")
            .arg(key)
            .query_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        // The fence is stored padded; answer it as a number.
        for (k, v) in fields.iter_mut() {
            if k == crate::backend::FENCE_FIELD {
                *v = v.trim_start_matches('0').to_owned();
                if v.is_empty() {
                    v.push('0');
                }
            }
        }
        fields.sort();
        Ok(fields)
    }

    async fn quota_acquire(&self, key: &str, ceiling: u64) -> Result<Option<u64>> {
        let mut conn = self.connection()?;
        let code: i64 = self
            .quota_acquire
            .key(key)
            .arg(ceiling)
            .invoke_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Ok(u64::try_from(code).ok())
    }

    async fn quota_adjust(&self, key: &str, delta: i64) -> Result<u64> {
        let mut conn = self.connection()?;
        let used: i64 = self
            .quota_adjust
            .key(key)
            .arg(delta)
            .invoke_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Ok(u64::try_from(used).unwrap_or(0))
    }

    async fn quota_reconcile(
        &self,
        key: &str,
        used: u64,
        fence: u64,
        lease_until_ms: i64,
        margin_ms: i64,
    ) -> Result<bool> {
        let mut conn = self.connection()?;
        let code: i64 = self
            .quota_reconcile
            .key(key)
            .arg(padded(fence))
            .arg(used)
            .arg(lease_until_ms)
            .arg(margin_ms)
            .invoke_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Ok(code == 1)
    }

    async fn now_ms(&self) -> Result<i64> {
        let mut conn = self.connection()?;
        let (secs, micros): (i64, i64) = redis::cmd("TIME")
            .query_async(&mut conn)
            .await
            .map_err(boxed)
            .context(ClientSnafu)?;
        Ok(secs * 1000 + micros / 1000)
    }
}

#[cfg(test)]
#[path = "redis.test.rs"]
mod tests;
