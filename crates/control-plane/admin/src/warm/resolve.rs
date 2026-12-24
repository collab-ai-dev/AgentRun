//! Which key each profile's source names now: asked of the API servers, which own what a source
//! means, and remembered for a while.
//!
//! A tenant is resolved whole or not at all, by one API server a round: its keys are judged against
//! each other ("does anybody still want this one?"), and half of them from memory and half fresh
//! could show a move that is none. Its remembered keys are used while every one of them is young,
//! did not move at the last question, is of the profile as it is now, and holds its count. A
//! refusal and a silence are not remembered: the profile names no key this round.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::time::Duration;

use agentrun_internal_api::models::{StoreWarmProfile, WarmResolution, WarmResolutionState};

use super::plan::{StockTable, TenantWants};
use super::{KeyOf, frozen_key};
use crate::error::CallResult;

/// One question: a profile, by its place, and the server it is asked at.
#[derive(Clone, Copy, Debug)]
pub struct Question<'a> {
    pub profile: &'a StoreWarmProfile,
    /// Which API server is asked first: the same one for a tenant's questions of one round, and
    /// another in the next, so a server with an old catalog cannot hold a tenant for ever.
    pub pin: u64,
}

/// The key a profile's source named when it was asked last.
#[derive(Clone, Debug)]
struct Resolved {
    /// The profile as it was asked about.
    of: StoreWarmProfile,
    running: String,
    frozen: String,
    at: Duration,
    /// The answer before named another key.
    moved: bool,
}

impl Resolved {
    fn is_of(&self, profile: &StoreWarmProfile) -> bool {
        self.of.created_at == profile.created_at
            && self.of.count == profile.count
            && self.of.frozen_count == profile.frozen_count
            && self.of.source == profile.source
            && self.of.network == profile.network
    }
}

/// What an answer says of a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Named {
    /// A key, and whether the answer before named another.
    Key { moved: bool },
    /// The source names none, and why.
    Refused(WarmResolutionState, String),
    /// Nobody answered.
    Silent,
}

/// The keys every profile's source named when it was asked last.
#[derive(Debug, Default)]
pub struct Sources {
    held: BTreeMap<KeyOf, Resolved>,
    /// The tenant asked last: the next round goes on behind it, so one that is cut off does not
    /// cut off the same tenants each time.
    after: Option<String>,
}

fn id_of(profile: &StoreWarmProfile) -> KeyOf {
    (profile.tenant_id.clone(), profile.id.clone())
}

/// A tenant's hash: the same for every process.
fn hash(tenant: &str) -> u64 {
    let step = |h: u64, b: u8| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    tenant.bytes().fold(0xcbf2_9ce4_8422_2325, step)
}

/// A tenant's fixed addition to a resolution's lifetime, up to half as long again: tenants that
/// were asked about together do not all come due together.
pub fn jitter(tenant: &str, ttl: Duration) -> Duration {
    let half = ttl.as_millis() / 2;
    Duration::from_millis(u64::try_from(u128::from(hash(tenant)) % (half + 1)).unwrap_or(0))
}

/// Whether a profile asks for stock: one that does not names nothing, and is not asked about.
pub fn wants_stock(profile: &StoreWarmProfile) -> bool {
    profile.count > 0
}

impl Sources {
    /// Forgets the profiles that are gone.
    pub fn keep(&mut self, profiles: &BTreeSet<(&str, &str)>) {
        (self.held).retain(|(tenant, id), _| profiles.contains(&(tenant.as_str(), id.as_str())));
    }

    /// Forgets what a tenant's sources named: one of them moved.
    pub fn forget(&mut self, tenant: &str) {
        self.held.retain(|(of, _), _| of != tenant);
    }

    /// The keys `profile` names, where its source named one: the running and the frozen one.
    pub fn keys(&self, profile: &StoreWarmProfile) -> Option<(&str, &str)> {
        let held = self.held.get(&id_of(profile))?;
        Some((held.running.as_str(), held.frozen.as_str()))
    }

    /// What the profiles of one tenant want, by what their sources named last.
    pub fn wants<'a>(&'a self, profiles: &[(usize, &StoreWarmProfile)]) -> TenantWants<'a> {
        let mut wants = TenantWants::default();
        for (at, profile) in profiles {
            if wants_stock(profile) {
                wants.add(*at, profile, self.keys(profile));
            }
        }
        wants
    }

    /// Whether what is remembered of a whole tenant is good for one more round.
    fn is_fresh(
        &self,
        tenant: &str,
        profiles: &[(usize, &StoreWarmProfile)],
        table: &StockTable<'_>,
        pending: impl Fn(&str, &str) -> u64,
        now: Duration,
        ttl: Duration,
    ) -> bool {
        if ttl.is_zero() {
            return false;
        }
        let life = ttl + jitter(tenant, ttl);
        let mut asked = profiles.iter().filter(|(_, profile)| wants_stock(profile));
        let is_young = asked.all(|(_, profile)| {
            let held = self.held.get(&id_of(profile));
            held.is_some_and(|held| {
                held.is_of(profile) && !held.moved && now.saturating_sub(held.at) < life
            })
        });
        is_young
            && self.wants(profiles).keys.iter().all(|(key, want)| {
                let made = table.get(tenant, key).map_or(0, |s| s.ready + s.creating);
                made + pending(tenant, key) >= want.count
            })
    }

    /// The questions of a round: every profile that wants stock of every tenant that is due. The
    /// tenants go on behind the one asked last.
    #[allow(clippy::too_many_arguments)]
    pub fn questions<'a>(
        &self,
        tenants: &BTreeMap<&'a str, Vec<(usize, &'a StoreWarmProfile)>>,
        table: &StockTable<'_>,
        pending: impl Fn(&str, &str) -> u64 + Copy,
        now: Duration,
        ttl: Duration,
        round: u64,
    ) -> Vec<Question<'a>> {
        let after = self.after.as_deref().unwrap_or_default();
        let behind = tenants.range::<str, _>((Bound::Excluded(after), Bound::Unbounded));
        let before = tenants.range::<str, _>((Bound::Unbounded, Bound::Included(after)));
        let in_turn = behind.chain(before);
        let mut questions = Vec::new();
        for (tenant, profiles) in in_turn {
            if self.is_fresh(tenant, profiles, table, pending, now, ttl) {
                continue;
            }
            let pin = hash(tenant).wrapping_add(round);
            let asked = profiles.iter().filter(|(_, profile)| wants_stock(profile));
            questions.extend(asked.map(|(_, profile)| Question { profile, pin }));
        }
        questions
    }

    /// Takes the answer to a question, asked at `now`.
    pub fn answered(
        &mut self,
        profile: &StoreWarmProfile,
        answer: CallResult<WarmResolution>,
        now: Duration,
    ) -> Named {
        let id = id_of(profile);
        if self.after.as_deref() != Some(profile.tenant_id.as_str()) {
            self.after = Some(profile.tenant_id.clone());
        }
        let before = self.held.remove(&id);
        let resolution = match answer {
            Ok(resolution) => resolution,
            Err(error) => {
                tracing::debug!(tenant = %profile.tenant_id, profile = %profile.id, error = %error, "a warm source was not resolved");
                return Named::Silent;
            }
        };
        let running = match (resolution.state, resolution.key) {
            (WarmResolutionState::Ready, Some(key)) => key,
            (WarmResolutionState::Ready, None) => return Named::Silent,
            (state, _) => return Named::Refused(state, resolution.message),
        };
        let moved = before.is_some_and(|before| before.running != running);
        let resolved = Resolved {
            of: profile.clone(),
            frozen: frozen_key(&running),
            running,
            at: now,
            moved,
        };
        self.held.insert(id, resolved);
        Named::Key { moved }
    }
}

#[cfg(test)]
#[path = "resolve.test.rs"]
mod tests;
