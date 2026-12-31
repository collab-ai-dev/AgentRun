//! Remote reads: how a node reads bytes it does not hold.
//!
//! - [`RangeBroker`]: a read answers from a complete local object, the sparse cache
//!   ([`SparseCache`], each chunk checked by its CRC32C and fetched again alone when it fails), a
//!   flight already fetching its chunks ([`Flight`]), or a new flight a fetch fills from the plan's
//!   remote sources. A chunk crosses once. A guest's warm hands the flights it waited on back to
//!   its read ([`Delivered`]), which takes their bytes whether or not their runs are written yet.
//! - [`RemoteSource`]: the durable origin ([`OriginSource`]), an object-storage origin
//!   ([`ObjectStorageSource`]) or a peer, each behind one trait so the fetch logic runs against
//!   fakes in tests.
//! - [`SourcePlan`]: the built-in plan; attempts, races, hedges of one silent origin, retries
//!   within a deadline.
//! - [`RequestScheduler`]: every broker of a process draws its requests from one, demand outside
//!   every budget; [`StartupFloor`] follows the origin.
//! - Miss widening and streams ([`Streams`]), readahead, the window budget and write-behind rooms
//!   ([`ByteRoom`]).
//! - Peer discovery data ([`Discovery`], [`Holder`], [`PeerEndpoint`]) and [`ProviderChoice`].
//! - [`BrokerObject`]: an object as the `ByteSource` layer readers read through.
//! - [`METRICS`]: every broker's read counts by its kind, and the scheduler's floor holds.
//! - [`Settling`]: the objects restores still settle, which a fill waits for (at most 60 s).
//! - [`BlockingLane`]: the permits of work on the brokers' runtime's blocking threads (reads the
//!   kernel would make wait, a warm's looks, cache writes); past them work queues as a task.

#![forbid(unsafe_code)]

mod broker;
mod budget;
mod byte_source;
mod cache;
mod contents;
mod delivered;
mod discovery;
mod engine;
mod error;
mod fetch;
mod flight;
mod interests;
mod lane;
mod local;
mod metrics;
mod nowait;
mod object;
mod plan;
mod provider;
mod recover;
mod requests;
mod scheduler;
mod settling;
mod source;
mod staged;
mod stream;

pub use broker::{
    BrokerConfig, BrokerSettings, PeerSources, RangeBroker, ReadStats, ReadStatsSnapshot, ReadTerms,
};
pub use budget::{ByteRoom, RoomGuard};
pub use byte_source::BrokerObject;
pub use cache::{
    ABSENT_MEMORY, CacheCounters, ChunkStore, EvictionReport, Forgotten, SparseCache, WRITE_PIECE,
    WholeCopy, evict_oldest, evict_over, present_runs, run_records,
};
pub use delivered::Delivered;
pub use discovery::{
    Discovery, Holder, INVENTORY_VALIDITY, Interest, InterestKind, InventoryClock,
    MAX_EXPIRY_AHEAD, MAX_HINTS, MAX_INTERESTS, MAX_INVENTORY_DIGESTS, MAX_MEMBERS,
    MAX_SEED_DIGESTS, MAX_SEED_PEERS, MAX_SEEDED_DIGESTS, PeerEndpoint, ProviderInventory,
    SEED_TTL, Seed,
};
pub use engine::{
    BACKGROUND_WRITE_BEHIND, Engine, EngineSettings, GUEST_WRITE_BEHIND, HedgeTokens, RACES,
    WINDOW_BUDGET,
};
pub use error::{ReadError, Result};
pub use flight::{Flight, FlightEnd};
pub use interests::{IDLE, InterestCounts, POST_EVERY, RENEW_AHEAD, TRACKED};
pub use lane::{
    BACKGROUND_CACHE_WRITES, BlockingLane, CACHE_LOOKS, GUEST_CACHE_WRITES, WAITING_READ_THREADS,
};
pub use local::{CompleteDirectory, CompleteObjects, Naming};
pub use metrics::{EngineMetrics, METRICS, ReadsKind};
pub use nowait::{read_exact_nowait, read_up_to_nowait, refuses_waits};
pub use object::{BrokerKind, CHUNK, ObjectRef, ReadKind};
pub use plan::{PlanMode, SourcePlan, built_in};
pub use provider::{
    InFlight, ProviderChoice, ProviderOutcome, ProviderRecord, Providers, SplitMix64,
};
pub use requests::{Joined, Want, join_wants};
pub use scheduler::{
    BACKGROUND_BUDGET, BACKGROUND_CLASSES, DEMAND_CEILING, DemandCeiling, FLOOR_INTERVAL,
    FloorChange, FloorRules, FloorTimes, GuestWait, MEMORY_FILL_FLOOR, Permit, RequestClass,
    RequestScheduler, STARTUP_FLOOR, STARTUP_FLOOR_MAX, STARTUP_FLOOR_MIN, SchedulerSettings,
    SchedulerSnapshot, StartupFloor,
};
pub use settling::{SETTLE_WAIT_LIMIT, Settling, SettlingHold};
pub use source::{
    BoxFuture, FetchRequest, MissingReport, ObjectStorageAuth, ObjectStorageSource, OriginSource,
    Priority, ProviderKey, RemoteSource, SourceBody, SourceFailure, SourceFault, SourceKind,
};
pub use staged::{STAGING_DIR, StagedFile, copying_mark, is_at, remove_staged, staged_in};
pub use stream::{Streams, Widening, WindowRules};
