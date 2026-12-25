//! The Redis backend: one Lua script per directory or quota change on one key, a compare-and-set
//! script per deadline write, and reads from the primary, over the process's one [`Link`].

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use redis::Script;

use crate::backend::{
    DEADLINE_KEY_TTL_SECS, DeadlineAnswer, DeadlineWrite, DerivedBackend, QUOTA_FIRST_TRUST_MS,
    QUOTA_KEY_TTL_SECS, QuotaAnswer, QuotaAsk, QuotaRound,
};
use crate::config::DerivedConfig;
use crate::directory::{Answer, Change, Entry, padded};
use crate::error::Result;
use crate::link::{Link, client_error};
use crate::metrics::CallLabel;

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

/// Writes a deadline hash by compare-and-set on its `__fence` field and on the rows it holds: a
/// lower fence changes nothing (`0`), nor do other rows than expected (`2`). ARGV: the fence (20
/// digits), the rows expected (`-1` replaces the hash), the key's life in seconds, the count of
/// fields to set, the field and value pairs, then the fields to remove.
pub const DEADLINE_SCRIPT: &str = r"
local held = redis.call('HGET', KEYS[1], '__fence')
if held and ARGV[1] < held then return 0 end
if ARGV[2] == '-1' then
  redis.call('DEL', KEYS[1])
elseif redis.call('HLEN', KEYS[1]) - (held and 1 or 0) ~= tonumber(ARGV[2]) then
  return 2
end
local n = tonumber(ARGV[4])
local i = 5
for k = 1, n do
  redis.call('HSET', KEYS[1], ARGV[i], ARGV[i + 1])
  i = i + 2
end
while i <= #ARGV do
  redis.call('HDEL', KEYS[1], ARGV[i])
  i = i + 1
end
redis.call('HSET', KEYS[1], '__fence', ARGV[1])
redis.call('EXPIRE', KEYS[1], ARGV[3])
return 1
";

/// Deletes a deadline hash unless it holds a newer fence than ARGV[1].
pub const DEADLINE_DROP_SCRIPT: &str = r"
local held = redis.call('HGET', KEYS[1], '__fence')
if held and ARGV[1] < held then return 0 end
redis.call('DEL', KEYS[1])
return 1
";

/// Takes charges from a quota counter: ARGV is its ceiling, the charges, the charges given back
/// first, how long a new counter is believed (milliseconds) and the counter's life (seconds).
/// Answers the count after, `-1` when there is no room, `-2` when there is none by a count that is
/// believed no longer.
pub const QUOTA_ACQUIRE_SCRIPT: &str = r"
local cur = redis.call('HMGET', KEYS[1], 'used', 'until')
local held = tonumber(cur[1] or '0')
local used = math.max(held - tonumber(ARGV[3]), 0)
local take = tonumber(ARGV[2])
local room = used + take <= tonumber(ARGV[1])
if room then used = used + take end
if room or used ~= held then redis.call('HSET', KEYS[1], 'used', string.format('%d', used)) end
local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
local believed = tonumber(cur[2] or '0')
if not cur[2] then
  believed = now + tonumber(ARGV[4])
  redis.call('HSET', KEYS[1], 'until', string.format('%d', believed))
end
redis.call('EXPIRE', KEYS[1], ARGV[5])
if room then return used end
if now > believed then return -2 end
return -1
";

/// Gives ARGV[1] charges back to a quota counter, never below zero: the count after. A counter that
/// is not there stays away.
pub const QUOTA_RETURN_SCRIPT: &str = r"
local held = redis.call('HGET', KEYS[1], 'used')
if not held then return 0 end
local used = math.max(tonumber(held) - tonumber(ARGV[1]), 0)
redis.call('HSET', KEYS[1], 'used', string.format('%d', used))
return used
";

/// Overwrites a quota counter under a fence: ARGV is the fence (20 digits), the count, the
/// tenure's `lease_until` and the margin, how long the count is believed (milliseconds) and the
/// counter's life (seconds). A lower fence than the one held, or a tenure within the margin of its
/// end by Redis's own clock, changes nothing.
pub const QUOTA_OVERWRITE_SCRIPT: &str = r"
local held = redis.call('HGET', KEYS[1], 'fence')
if held and ARGV[1] < held then return 0 end
local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
if tonumber(ARGV[3]) - now < tonumber(ARGV[4]) then return 0 end
redis.call('HSET', KEYS[1], 'used', ARGV[2], 'fence', ARGV[1],
  'until', string.format('%d', now + tonumber(ARGV[5])))
redis.call('EXPIRE', KEYS[1], ARGV[6])
return 1
";

/// Notes when the replica ARGV[1] last lived (ARGV[2] is `1`), or forgets it, and drops every
/// replica that said nothing for ARGV[3] milliseconds: the count of those left.
pub const BEAT_SCRIPT: &str = r"
local t = redis.call('TIME')
local now = tonumber(t[1]) * 1000 + math.floor(tonumber(t[2]) / 1000)
if ARGV[2] == '1' then
  redis.call('ZADD', KEYS[1], string.format('%d', now), ARGV[1])
  redis.call('PEXPIRE', KEYS[1], ARGV[3])
else
  redis.call('ZREM', KEYS[1], ARGV[1])
end
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', string.format('%d', now - tonumber(ARGV[3])))
return redis.call('ZCARD', KEYS[1])
";

/// Raises a generation, a string `<epoch>.<revision, 20 digits>`, and publishes it on the channel
/// of its key's name: ARGV is the epoch, the revision and the key's life (seconds). One at or above
/// it in the same epoch stays, and nothing is published.
pub const ANNOUNCE_SCRIPT: &str = r"
local mark = ARGV[1] .. '.' .. ARGV[2]
local held = redis.call('GET', KEYS[1])
if held and #held == #mark and string.sub(held, 1, #ARGV[1] + 1) == ARGV[1] .. '.' and held >= mark then
  return 0
end
redis.call('SET', KEYS[1], mark, 'EX', ARGV[3])
redis.call('PUBLISH', KEYS[1], mark)
return 1
";

/// How long an announced generation is kept for a replica that subscribes later: one that starts
/// after that reads the store's catalog whole anyway.
const GENERATION_KEY_TTL_SECS: u64 = 3_600;

/// The derived state in Redis.
#[derive(Debug)]
pub struct RedisBackend {
    link: Link,
    scripts: Scripts,
}

struct Scripts {
    publish: Script,
    remove: Script,
    deadline: Script,
    deadline_drop: Script,
    quota_acquire: Script,
    quota_return: Script,
    quota_overwrite: Script,
    beat: Script,
    announce: Script,
}

impl std::fmt::Debug for Scripts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Scripts")
    }
}

/// A pipeline whose first commands make sure that the server knows `scripts`: the calls that
/// follow name them by their hashes.
fn loading(scripts: &[&str]) -> redis::Pipeline {
    let mut pipe = redis::pipe();
    for script in scripts {
        pipe.cmd("SCRIPT").arg("LOAD").arg(script).ignore();
    }
    pipe
}

impl RedisBackend {
    /// A backend that connects to `url` in the background on the caller's runtime.
    pub fn connect_in_background(url: &str, config: &DerivedConfig) -> Result<Arc<Self>> {
        config.validate()?;
        Ok(Arc::new(RedisBackend {
            link: Link::open(url, Duration::from_millis(config.deadline_ms))?,
            scripts: Scripts {
                publish: Script::new(PUBLISH_SCRIPT),
                remove: Script::new(REMOVE_SCRIPT),
                deadline: Script::new(DEADLINE_SCRIPT),
                deadline_drop: Script::new(DEADLINE_DROP_SCRIPT),
                quota_acquire: Script::new(QUOTA_ACQUIRE_SCRIPT),
                quota_return: Script::new(QUOTA_RETURN_SCRIPT),
                quota_overwrite: Script::new(QUOTA_OVERWRITE_SCRIPT),
                beat: Script::new(BEAT_SCRIPT),
                announce: Script::new(ANNOUNCE_SCRIPT),
            },
        }))
    }

    /// Whether a connection stands and Redis answers on it.
    pub fn connected(&self) -> bool {
        self.link.connected()
    }
}

impl DerivedBackend for RedisBackend {
    async fn write_directory(
        &self,
        changes: &[(String, Change)],
        ttl_secs: u64,
    ) -> Result<Vec<Result<Answer>>> {
        let mut conn = self.link.connection(CallLabel::DirectoryWrite)?;
        let mut calls = loading(&[PUBLISH_SCRIPT, REMOVE_SCRIPT]);
        for (key, change) in changes {
            let script = match change {
                Change::Publish(_) => &self.scripts.publish,
                Change::Remove { .. } => &self.scripts.remove,
            };
            let version = change.version();
            calls
                .cmd("EVALSHA")
                .arg(script.get_hash())
                .arg(1)
                .arg(key)
                .arg(padded(version.tenancy))
                .arg(version.owner.text())
                .arg(padded(version.seq));
            if let Change::Publish(entry) = change {
                calls.arg(ttl_secs);
                for (name, value) in entry.fields().iter().skip(3) {
                    calls.arg(*name).arg(value);
                }
            }
        }
        // One key that holds another type is that key's error alone.
        calls.ignore_errors();
        let answers: Vec<redis::RedisResult<i64>> = self
            .link
            .ask(CallLabel::DirectoryWrite, calls.query_async(&mut conn))
            .await?;
        Ok(answers
            .into_iter()
            .map(|answer| Answer::of_code(answer.map_err(client_error)?))
            .collect())
    }

    async fn read(&self, key: &str, sandbox_id: &str) -> Result<Option<Entry>> {
        let mut conn = self.link.connection(CallLabel::DirectoryRead)?;
        let mut call = redis::cmd("HGETALL");
        call.arg(key);
        let fields: Vec<(String, String)> = self
            .link
            .ask(CallLabel::DirectoryRead, call.query_async(&mut conn))
            .await?;
        if fields.is_empty() {
            return Ok(None);
        }
        Entry::of_fields(sandbox_id, &fields).map(Some)
    }

    async fn write_deadlines(&self, key: &str, write: &DeadlineWrite) -> Result<DeadlineAnswer> {
        let mut conn = self.link.connection(CallLabel::Deadlines)?;
        let mut invocation = self.scripts.deadline.key(key);
        invocation
            .arg(padded(write.fence))
            .arg(write.over.map_or("-1".to_owned(), |rows| rows.to_string()))
            .arg(DEADLINE_KEY_TTL_SECS)
            .arg(write.set.len());
        for (k, v) in &write.set {
            invocation.arg(k).arg(v);
        }
        for k in &write.remove {
            invocation.arg(k);
        }
        let code: i64 = self
            .link
            .ask(CallLabel::Deadlines, invocation.invoke_async(&mut conn))
            .await?;
        Ok(match code {
            0 => DeadlineAnswer::Fenced,
            1 => DeadlineAnswer::Written,
            _ => DeadlineAnswer::NotAsKnown,
        })
    }

    async fn deadline_rows(&self, keys: &[String]) -> Result<Vec<u64>> {
        let mut conn = self.link.connection(CallLabel::Deadlines)?;
        let mut calls = redis::pipe();
        for key in keys {
            calls
                .cmd("EXPIRE")
                .arg(key)
                .arg(DEADLINE_KEY_TTL_SECS)
                .ignore();
            calls.cmd("HLEN").arg(key);
        }
        let fields: Vec<u64> = self
            .link
            .ask(CallLabel::Deadlines, calls.query_async(&mut conn))
            .await?;
        // A hash that is there holds its fence beside its rows.
        Ok(fields.into_iter().map(|n| n.saturating_sub(1)).collect())
    }

    async fn drop_deadlines(&self, key: &str, fence: u64) -> Result<bool> {
        let mut conn = self.link.connection(CallLabel::Deadlines)?;
        let mut invocation = self.scripts.deadline_drop.key(key);
        invocation.arg(padded(fence));
        let code: i64 = self
            .link
            .ask(CallLabel::Deadlines, invocation.invoke_async(&mut conn))
            .await?;
        Ok(code == 1)
    }

    async fn read_deadlines(&self, key: &str) -> Result<Vec<(String, String)>> {
        let mut conn = self.link.connection(CallLabel::Deadlines)?;
        let mut call = redis::cmd("HGETALL");
        call.arg(key);
        let mut fields: Vec<(String, String)> = self
            .link
            .ask(CallLabel::Deadlines, call.query_async(&mut conn))
            .await?;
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

    async fn quota_acquire(&self, key: &str, ask: QuotaAsk) -> Result<QuotaAnswer> {
        let mut conn = self.link.connection(CallLabel::Quota)?;
        let mut invocation = self.scripts.quota_acquire.key(key);
        invocation
            .arg(ask.ceiling)
            .arg(ask.charges)
            .arg(ask.returned)
            .arg(QUOTA_FIRST_TRUST_MS)
            .arg(QUOTA_KEY_TTL_SECS);
        let code: i64 = self
            .link
            .ask(CallLabel::Quota, invocation.invoke_async(&mut conn))
            .await?;
        Ok(match u64::try_from(code) {
            Ok(used) => QuotaAnswer::Charged(used),
            Err(_) if code == -2 => QuotaAnswer::Uncounted,
            Err(_) => QuotaAnswer::Full,
        })
    }

    async fn quota_return(&self, key: &str, charges: u64) -> Result<u64> {
        let mut conn = self.link.connection(CallLabel::Quota)?;
        let mut invocation = self.scripts.quota_return.key(key);
        invocation.arg(charges);
        let used: i64 = self
            .link
            .ask(CallLabel::Quota, invocation.invoke_async(&mut conn))
            .await?;
        Ok(u64::try_from(used).unwrap_or(0))
    }

    async fn quota_overwrite(&self, counts: &[(String, u64)], round: QuotaRound) -> Result<bool> {
        let mut conn = self.link.connection(CallLabel::Quota)?;
        let mut calls = loading(&[QUOTA_OVERWRITE_SCRIPT]);
        for (key, used) in counts {
            calls
                .cmd("EVALSHA")
                .arg(self.scripts.quota_overwrite.get_hash())
                .arg(1)
                .arg(key)
                .arg(padded(round.fence))
                .arg(used)
                .arg(round.lease_until_ms)
                .arg(round.margin_ms)
                .arg(round.trusted_ms)
                .arg(QUOTA_KEY_TTL_SECS);
        }
        let answers: Vec<i64> = self
            .link
            .ask(CallLabel::Quota, calls.query_async(&mut conn))
            .await?;
        Ok(answers.iter().all(|code| *code == 1))
    }

    async fn beat(&self, key: &str, replica: &str, stays: bool, alive_ms: i64) -> Result<u32> {
        let mut conn = self.link.connection(CallLabel::Replicas)?;
        let mut invocation = self.scripts.beat.key(key);
        invocation.arg(replica).arg(i32::from(stays)).arg(alive_ms);
        self.link
            .ask(CallLabel::Replicas, invocation.invoke_async(&mut conn))
            .await
    }

    async fn announce(&self, key: &str, epoch: &str, revision: u64) -> Result<bool> {
        let mut conn = self.link.connection(CallLabel::Announce)?;
        let mut invocation = self.scripts.announce.key(key);
        invocation
            .arg(epoch)
            .arg(padded(revision))
            .arg(GENERATION_KEY_TTL_SECS);
        let code: i64 = self
            .link
            .ask(CallLabel::Announce, invocation.invoke_async(&mut conn))
            .await?;
        Ok(code == 1)
    }

    async fn hear(&self, key: &str, heard: &(dyn Fn(&str) + Send + Sync)) -> Result<()> {
        // A subscription takes a connection of its own.
        let mut listener = self.link.listen(key).await?;
        // Read after the subscription stands, so nothing falls between the two.
        let mut conn = self.link.connection(CallLabel::Announce)?;
        let held: Option<String> = self
            .link
            .ask(
                CallLabel::Announce,
                redis::cmd("GET").arg(key).query_async(&mut conn),
            )
            .await?;
        if let Some(held) = held {
            heard(&held);
        }
        let mut announced = listener.on_message();
        while let Some(message) = announced.next().await {
            if let Ok(mark) = message.get_payload::<String>() {
                heard(&mark);
            }
        }
        Ok(())
    }

    async fn now_ms(&self) -> Result<i64> {
        let mut conn = self.link.connection(CallLabel::Clock)?;
        let call = redis::cmd("TIME");
        let (secs, micros): (i64, i64) = self
            .link
            .ask(CallLabel::Clock, call.query_async(&mut conn))
            .await?;
        Ok(secs * 1000 + micros / 1000)
    }
}

#[cfg(test)]
#[path = "redis.test.rs"]
mod tests;
