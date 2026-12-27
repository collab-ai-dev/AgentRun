//! Live mounts: a provider's volume the guest mounts over NFSv3 from a server of the node. Their
//! data stays out of every checkpoint. This module holds the room each provider gives, the
//! guest's mount of each, its port, and the remount generation a restored guest mounts at.

use std::collections::{BTreeMap, HashMap};

use agentrun_domain::{GuestPath, ProviderName};
use agentrun_identity::{ExecutionGeneration, MountSessionId, SandboxId, Tenancy};
use parking_lot::Mutex;

use crate::declaration::{CacheLookups, LiveCache, MountName};
use crate::error::{NoRoomSnafu, Result, UnregisteredSnafu, conflict, invalid};

/// The gateway port of the first live mount; the `i`-th, in name order, is at `2049 + i`.
pub const NFS_BASE_PORT: u16 = 2049;

/// The options every live mount takes: NFSv3, hard, no locks or ACLs, a superblock of its own,
/// no devices or set-id, synchronous writes.
pub const NFS_BASE_OPTIONS: &str = "vers=3,hard,nolock,noacl,nosharecache,nodev,nosuid,sync";

/// The options of an uncached live mount.
pub const NFS_UNCACHED_OPTIONS: &str = "noac,lookupcache=none";

/// The gateway port of the `index`-th live mount, in name order.
pub fn gateway_port(index: usize) -> Result<u16> {
    match u16::try_from(index)
        .ok()
        .and_then(|i| NFS_BASE_PORT.checked_add(i))
    {
        Some(port) => Ok(port),
        None => invalid("the live mounts", "more mounts than gateway ports"),
    }
}

/// The options of a live mount as the agent mounts it: a cached one keeps what `cache` says, so
/// the guest may see another writer's change up to its bound late (60 s where it names none).
pub fn nfs_options(read_only: bool, cache: Option<LiveCache>) -> String {
    let mut options = String::from(NFS_BASE_OPTIONS);
    if read_only {
        options.push_str(",ro");
    }
    options.push(',');
    match cache {
        Some(cache) => options.push_str(&cache.options()),
        None => options.push_str(NFS_UNCACHED_OPTIONS),
    }
    options
}

/// The generation a live mount is mounted at: the run's tenancy above the node's execution
/// generation. A restore on another node, whose execution generations start again, raises the
/// tenancy, so a mount from before it is always of an earlier generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RemountGeneration {
    tenancy: Tenancy,
    execution: ExecutionGeneration,
}

impl RemountGeneration {
    /// The generation of a run.
    pub const fn new(tenancy: Tenancy, execution: ExecutionGeneration) -> Self {
        RemountGeneration { tenancy, execution }
    }

    /// The tenancy.
    pub const fn tenancy(&self) -> Tenancy {
        self.tenancy
    }

    /// The execution generation.
    pub const fn execution(&self) -> ExecutionGeneration {
        self.execution
    }

    /// The generation as the guest wire carries it: the tenancy in the high 32 bits, the
    /// execution generation in the low, each held to its half, so a later generation is a
    /// larger number.
    pub fn wire(&self) -> u64 {
        let tenancy = self.tenancy.0.min(u64::from(u32::MAX));
        let execution = self.execution.0.min(u64::from(u32::MAX));
        (tenancy << 32) | execution
    }
}

/// A live mount as the agent mounts it, after readiness and the scratch disks: an empty
/// read-only tmpfs where none is, then the export over it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GuestLiveMount {
    pub name: MountName,
    pub guest_path: GuestPath,
    /// The gateway's port the guest reaches the mount's server at.
    pub gateway_port: u16,
    pub read_only: bool,
    /// Whether the node's rule caches the mount.
    pub cached: bool,
    /// The bound of a cached mount's attributes its declaration names; the guest's default where
    /// none.
    pub cache_secs: Option<u32>,
    /// Which lookups a cached mount keeps, where its declaration names it; every one where none.
    pub cache_lookups: Option<CacheLookups>,
    /// The full option string.
    pub options: String,
    /// A mount of an earlier generation is detached and mounted again.
    pub generation: RemountGeneration,
}

/// A forward the network admission opens: the guest's gateway port to the mount's server.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Forward {
    pub mount: MountName,
    pub gateway_port: u16,
    /// The server's port on the node's loopback.
    pub server_port: u16,
}

/// The places of one sandbox.
#[derive(Debug)]
struct Places {
    /// One entry for each live mount, sorted.
    providers: Vec<ProviderName>,
    /// The sandbox is still to move here: its admission takes these over.
    awaited: bool,
}

#[derive(Debug, Default)]
struct RoomState {
    counts: BTreeMap<ProviderName, u32>,
    held: HashMap<SandboxId, Places>,
    /// The places sessions keep: their sandboxes ended and their servers are still to be
    /// released.
    owed: BTreeMap<MountSessionId, ProviderName>,
}

impl RoomState {
    fn take(&mut self, sandbox: SandboxId, places: Places) {
        for provider in &places.providers {
            *self.counts.entry(provider.clone()).or_default() += 1;
        }
        self.held.insert(sandbox, places);
    }

    fn give_back(&mut self, sandbox: &SandboxId) -> Option<Places> {
        let places = self.held.remove(sandbox)?;
        for provider in &places.providers {
            self.free(provider);
        }
        Some(places)
    }

    fn free(&mut self, provider: &ProviderName) {
        if let Some(count) = self.counts.get_mut(provider) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.counts.remove(provider);
            }
        }
    }
}

/// The room each live mount provider gives on this node: at most `max_mounts` live mounts. A
/// sandbox holds its count from admission to its end, paused or running, so its resume here
/// finds room. Where the server of a sandbox that ended is still to be released, its session
/// keeps the place ([`LiveRoom::owe`]). The engine rebuilds the counts from the sandbox rows
/// after a restart, and reconciliation the places that sessions keep.
#[derive(Debug)]
pub struct LiveRoom {
    limits: BTreeMap<ProviderName, u32>,
    state: Mutex<RoomState>,
}

impl LiveRoom {
    /// The room of these providers and limits.
    pub fn new(limits: impl IntoIterator<Item = (ProviderName, u32)>) -> Self {
        LiveRoom {
            limits: limits.into_iter().collect(),
            state: Mutex::new(RoomState::default()),
        }
    }

    fn wanted(providers: &[ProviderName]) -> BTreeMap<&ProviderName, u32> {
        let mut wanted: BTreeMap<&ProviderName, u32> = BTreeMap::new();
        for provider in providers {
            *wanted.entry(provider).or_default() += 1;
        }
        wanted
    }

    fn fits(&self, state: &RoomState, providers: &[ProviderName]) -> Result<()> {
        for (provider, n) in LiveRoom::wanted(providers) {
            let Some(limit) = self.limits.get(provider) else {
                return UnregisteredSnafu {
                    provider: provider.to_string(),
                }
                .fail();
            };
            let held = state.counts.get(provider).copied().unwrap_or(0);
            if held.saturating_add(n) > *limit {
                return NoRoomSnafu {
                    provider: provider.to_string(),
                    reason: "the provider serves its most live mounts here",
                }
                .fail();
            }
        }
        Ok(())
    }

    /// Whether the providers have room for these mounts, taking none: a take before it moves
    /// stock.
    pub fn check(&self, providers: &[ProviderName]) -> Result<()> {
        self.fits(&self.state.lock(), providers)
    }

    /// Takes the places of a sandbox that is to move here, for every provider or none. Its
    /// admission takes them over, whatever it then asks for; [`LiveRoom::end_awaited`] ends them.
    pub fn await_sandbox(&self, sandbox: SandboxId, providers: &[ProviderName]) -> Result<()> {
        self.hold(sandbox, providers, true)
    }

    /// Gives back the places of a sandbox that did not move here; `false` where none awaited it.
    pub fn end_awaited(&self, sandbox: &SandboxId) -> bool {
        let mut state = self.state.lock();
        let awaited = state.held.get(sandbox).is_some_and(|places| places.awaited);
        awaited && state.give_back(sandbox).is_some()
    }

    /// Takes a sandbox's count: one per live mount, for every provider or none. A sandbox that
    /// holds the same count already holds it; another count is a conflict.
    pub fn admit(&self, sandbox: SandboxId, providers: &[ProviderName]) -> Result<()> {
        self.hold(sandbox, providers, false)
    }

    fn hold(&self, sandbox: SandboxId, providers: &[ProviderName], awaited: bool) -> Result<()> {
        let mut providers = providers.to_vec();
        providers.sort();
        let mut state = self.state.lock();
        if let Some(held) = state.held.get(&sandbox).filter(|held| !held.awaited) {
            if held.providers == providers {
                return Ok(());
            }
            return conflict(
                format!("the live mount count of sandbox {sandbox}"),
                "the sandbox holds another count",
            );
        }
        let before = state.give_back(&sandbox);
        let fits = self.fits(&state, &providers);
        match (&fits, before) {
            // What awaited the sandbox stays as it was.
            (Err(_), Some(places)) => state.take(sandbox, places),
            (Ok(()), _) if !providers.is_empty() => {
                state.take(sandbox, Places { providers, awaited });
            }
            _ => {}
        }
        fits
    }

    /// Records a count a sandbox held before a restart, past the limits: the room was given
    /// when the sandbox was admitted.
    pub fn restore(&self, sandbox: SandboxId, providers: &[ProviderName]) {
        let mut providers = providers.to_vec();
        providers.sort();
        let mut state = self.state.lock();
        if providers.is_empty() || state.held.contains_key(&sandbox) {
            return;
        }
        state.take(
            sandbox,
            Places {
                providers,
                awaited: false,
            },
        );
    }

    /// Gives a sandbox's count back at its end; `false` where it held none.
    pub fn give_back(&self, sandbox: &SandboxId) -> bool {
        self.state.lock().give_back(sandbox).is_some()
    }

    /// Has `session` keep a place of `provider`: one of those that `sandbox` holds, so the count
    /// stays as it is, or one more where it names none. A session keeps one place at most.
    pub fn owe(
        &self,
        sandbox: Option<&SandboxId>,
        session: &MountSessionId,
        provider: &ProviderName,
    ) {
        let mut state = self.state.lock();
        if state.owed.contains_key(session) {
            return;
        }
        let taken = sandbox
            .and_then(|sandbox| state.held.get_mut(sandbox))
            .and_then(|places| {
                let at = places.providers.iter().position(|held| held == provider)?;
                Some(places.providers.remove(at))
            });
        if taken.is_none() {
            *state.counts.entry(provider.clone()).or_default() += 1;
        }
        state.owed.insert(session.clone(), provider.clone());
    }

    /// Gives back the place `session` keeps; `false` where it keeps none.
    pub fn settled(&self, session: &MountSessionId) -> bool {
        let mut state = self.state.lock();
        let Some(provider) = state.owed.remove(session) else {
            return false;
        };
        state.free(&provider);
        true
    }

    /// The sessions that keep a place.
    pub fn owed(&self) -> Vec<MountSessionId> {
        self.state.lock().owed.keys().cloned().collect()
    }

    /// The places of a provider taken on this node: one for each live mount of a sandbox, and
    /// one for each session that keeps one.
    pub fn held(&self, provider: &ProviderName) -> u32 {
        self.state.lock().counts.get(provider).copied().unwrap_or(0)
    }

    /// Whether a sandbox holds a count.
    pub fn holds(&self, sandbox: &SandboxId) -> bool {
        self.state.lock().held.contains_key(sandbox)
    }

    /// The room a provider has left, where the node registers it.
    pub fn room(&self, provider: &ProviderName) -> Option<u32> {
        let limit = self.limits.get(provider)?;
        Some(limit.saturating_sub(self.held(provider)))
    }
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
