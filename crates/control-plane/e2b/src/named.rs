//! The creates that a client named by an `Idempotency-Key`: the one state the facade keeps, in the replica
//! that served them.
//!
//! A named create belongs to its entry and not to the request that brought it: it goes on when that client
//! leaves, for the same call sent again is on its way. An entry says what became of its create for
//! [`KEPT_FOR`]; one whose create was refused, and so made nothing, is not kept. Two replicas share nothing: a
//! create sent again through another one is another create.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::TenantId;
use ahash::AHashMap;
use axum::http::HeaderMap;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::error::{FacadeError, Result, invalid};
use crate::wire::models::Sandbox;

/// The header that names a create.
pub const IDEMPOTENCY_KEY_HEADER: &str = "idempotency-key";

/// How long an entry answers for its create, from the create's end.
pub const KEPT_FOR: Duration = Duration::from_secs(600);

/// The most entries of one tenant. A new one takes the place of the oldest whose create has ended.
pub const NAMED_PER_TENANT_MAX: usize = 256;

/// The most bytes of a key.
const KEY_BYTES_MAX: usize = 255;

/// The name a client gave a create.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CreateKey(Box<str>);

impl CreateKey {
    /// The key of a request, or none where it names none.
    pub fn of(headers: &HeaderMap) -> Result<Option<Self>> {
        let mut named = headers.get_all(IDEMPOTENCY_KEY_HEADER).iter();
        let Some(key) = named.next() else {
            return Ok(None);
        };
        let is_key = |text: &&str| {
            (1..=KEY_BYTES_MAX).contains(&text.len())
                && text
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        };
        match (key.to_str().ok().filter(is_key), named.next()) {
            (Some(key), None) => Ok(Some(CreateKey(key.into()))),
            _ => invalid("the Idempotency-Key header is not one key of 1 to 255 of [a-z0-9-]"),
        }
    }

    /// The key as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a create asks: the same for two bodies that differ in nothing but the order of their maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked([u8; 32]);

impl Asked {
    /// What `body` asks.
    pub fn of<T: Serialize>(body: &T) -> Result<Self> {
        let value =
            serde_json::to_value(body).or_else(|_| invalid("the body cannot be written again"))?;
        let mut text = Vec::new();
        write_sorted(&value, &mut text);
        Ok(Asked(Sha256::digest(&text).into()))
    }
}

/// Writes `value` with the members of every map in the order of their names.
fn write_sorted(value: &Value, text: &mut Vec<u8>) {
    match value {
        Value::Object(map) => {
            let mut members: Vec<_> = map.iter().collect();
            members.sort_unstable_by_key(|(name, _)| name.as_str());
            text.push(b'{');
            for (name, member) in members {
                write_sorted(&Value::String(name.clone()), text);
                text.push(b':');
                write_sorted(member, text);
                text.push(b',');
            }
            text.push(b'}');
        }
        Value::Array(items) => {
            text.push(b'[');
            for item in items {
                write_sorted(item, text);
                text.push(b',');
            }
            text.push(b']');
        }
        leaf => text.extend_from_slice(leaf.to_string().as_bytes()),
    }
}

/// What became of a named create.
#[derive(Clone, Debug)]
pub enum Fate {
    /// It goes on.
    Running,
    /// It made this sandbox. The answer holds no ticket: each reader gets a fresh one.
    Made(Box<Sandbox>),
    /// It ended, and may have left a sandbox: this is what its caller was told.
    InDoubt(String),
}

/// What a call with a key finds.
#[derive(Debug)]
pub enum Named {
    /// Nothing: the create is the caller's to run.
    New(Entry),
    /// The same create, and what becomes of it. The channel closes where the create was refused.
    Same(watch::Receiver<Fate>),
    /// Another create.
    Other,
    /// No place: every entry of the tenant is of a create that runs.
    Full,
}

#[derive(Debug)]
struct Kept {
    key: CreateKey,
    asked: Asked,
    fate: watch::Receiver<Fate>,
}

impl Kept {
    fn is_running(&self) -> bool {
        // A sender that is gone settled it, or removed the entry.
        matches!(*self.fate.borrow(), Fate::Running)
    }
}

#[derive(Debug, Default)]
struct OfTenant {
    by_key: AHashMap<CreateKey, u64>,
    /// By number, which is the order they came in.
    entries: BTreeMap<u64, Kept>,
}

impl OfTenant {
    fn remove(&mut self, number: u64) {
        if let Some(kept) = self.entries.remove(&number) {
            self.by_key.remove(&kept.key);
        }
    }
}

#[derive(Debug, Default)]
struct Table {
    next: u64,
    /// When each entry goes whose create has ended, the first first. An entry that went earlier leaves its
    /// line here.
    ends: VecDeque<(Instant, TenantId, u64)>,
    tenants: AHashMap<TenantId, OfTenant>,
}

impl Table {
    /// Drops what has been kept long enough. A create that runs is kept whatever its age.
    fn expire(&mut self, now: Instant) {
        while let Some((_, tenant, number)) = self.ends.pop_front_if(|(end, ..)| *end <= now) {
            self.remove(tenant, number);
        }
    }

    fn remove(&mut self, tenant: TenantId, number: u64) {
        if let Some(of_tenant) = self.tenants.get_mut(&tenant) {
            of_tenant.remove(number);
            if of_tenant.entries.is_empty() {
                self.tenants.remove(&tenant);
            }
        }
    }
}

/// The named creates of a replica.
#[derive(Debug, Default)]
pub struct NamedCreates {
    table: Mutex<Table>,
}

impl NamedCreates {
    /// The create of `tenant` that `key` names, or an entry for a new one that asks `asked`.
    pub fn name(self: &Arc<Self>, tenant: TenantId, key: &CreateKey, asked: Asked) -> Named {
        let now = Instant::now();
        let mut table = self.table.lock();
        let table = &mut *table;
        table.expire(now);
        let number = table.next;
        let of_tenant = table.tenants.entry(tenant).or_default();
        if let Some(kept) = of_tenant
            .by_key
            .get(key)
            .and_then(|number| of_tenant.entries.get(number))
        {
            return if kept.asked == asked {
                Named::Same(kept.fate.clone())
            } else {
                Named::Other
            };
        }
        if of_tenant.entries.len() >= NAMED_PER_TENANT_MAX {
            let ended = of_tenant
                .entries
                .iter()
                .find(|(_, kept)| !kept.is_running());
            let Some(ended) = ended.map(|(number, _)| *number) else {
                return Named::Full;
            };
            of_tenant.remove(ended);
        }
        let (fate, read) = watch::channel(Fate::Running);
        of_tenant.by_key.insert(key.clone(), number);
        of_tenant.entries.insert(
            number,
            Kept {
                key: key.clone(),
                asked,
                fate: read,
            },
        );
        table.next += 1;
        Named::New(Entry {
            creates: Arc::clone(self),
            tenant,
            number,
            fate,
            is_settled: false,
        })
    }
}

/// The entry of a create that runs. Dropped before the create ended, it says that the outcome is not known.
#[derive(Debug)]
pub struct Entry {
    creates: Arc<NamedCreates>,
    tenant: TenantId,
    number: u64,
    fate: watch::Sender<Fate>,
    is_settled: bool,
}

impl Entry {
    /// Says what became of the create.
    pub fn settle(mut self, made: &Result<Sandbox>) {
        match made {
            Ok(sandbox) => {
                let mut sandbox = sandbox.clone();
                sandbox.envd_access_token.clear();
                self.end(Fate::Made(Box::new(sandbox)));
            }
            Err(error) if error.leaves_in_doubt() => self.end(Fate::InDoubt(told(error))),
            // It made nothing: the next call with the key runs. Who waits reads the channel's end.
            Err(_) => {
                self.is_settled = true;
                self.creates.table.lock().remove(self.tenant, self.number);
            }
        }
    }

    /// The create ended so: the entry stays for a while.
    fn end(&mut self, fate: Fate) {
        self.is_settled = true;
        self.fate.send_replace(fate);
        // Under the lock, so that the lines stand in the order of their times.
        let mut table = self.creates.table.lock();
        let gone_at = Instant::now() + KEPT_FOR;
        table.ends.push_back((gone_at, self.tenant, self.number));
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        if !self.is_settled {
            self.end(Fate::InDoubt(
                "the create ended without an answer".to_owned(),
            ));
        }
    }
}

/// What the caller of a create that failed was told.
fn told(error: &FacadeError) -> String {
    error.answer().message
}

#[cfg(test)]
#[path = "named.test.rs"]
mod tests;
