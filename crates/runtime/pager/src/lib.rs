//! The memory pager: a `userfaultfd` pager that serves a whole memory chain to a VMM, built and
//! off by default; and the planning every restore of layered memory shares with it.
//!
//! - [`GenerationChain`]: which generation owns each page, zero or data, and where a data page
//!   lies in its generation's packed data; a window of it is a part.
//! - [`PageFetch`]: a generation's data pages read from its raw object or its ZFile frames,
//!   through a [`DataReader`] (the range broker), piece by piece.
//! - [`plan_span`]: a fault's span; [`InFlight`]: coalescing of spans in flight; [`PageSet`]:
//!   the removed and served pages.
//! - [`Regions`]: the VMM's handshake regions and address translation.
//! - [`plan_mapping`] and [`join_data_runs`]: restore mapping in pieces over a run table and
//!   the base's data runs; [`file_advice`] and [`device_advice`].
//! - The memory device as a source: [`memory_device_key`], [`PackedRanges`] and
//!   [`DeviceSource`], the bytes a memory device serves.
//! - [`ReadRecord`]: the pages a restore's guest read first, in order, normalized into the runs
//!   of a chain's recorded order.
//! - [`playback_plan`] and its [`windows`]; [`PrefaultLimit`], [`prefault_reads`] and
//!   [`prefault_read`] under [`FairPermits`].
//! - Succession records: [`RemovalJournal`], [`ReadingMark`], [`VmRecord`],
//!   [`capture_journal_length`].
//! - [`Pager`], the fault loop ([`Pager::serve`]) over a [`FaultSource`]; Linux only: its
//!   arming over a [`HandshakeSocket`], a replacement's [`take_over`], and the `userfaultfd` as
//!   the fault source.

#![forbid(unsafe_code)]

mod chain;
mod error;
mod fault;
mod fetch;
mod frames;
mod geometry;
#[cfg(target_os = "linux")]
mod handshake;
mod inflight;
mod mapping;
mod metrics;
mod peer;
mod playback;
mod prefault;
mod reads;
mod sets;
mod source;
mod span;
mod succession;

pub use chain::{GenerationChain, GenerationPages, PageSource};
pub use error::{PagerError, Result};
pub use fault::{
    DEFER_WAIT, EVENTS_PER_READ, FaultEnd, FaultSource, HANDSHAKE_WAIT, INLINE_ZERO_FAULTS, Pager,
    PagerParts, PagerSettings,
};
pub use fetch::{
    DataReader, Fetched, LARGEST_WARM, Landed, PageFetch, PlaybackFetch, Warm, error_chain,
    join_warms,
};
pub use frames::{DECODED_FRAMES_PER_GENERATION, GenerationFrames};
pub use geometry::{GuestRegion, MAX_HANDSHAKE_BYTES, MAX_REGIONS, Regions};
#[cfg(target_os = "linux")]
pub use handshake::{Armed, HandshakeSocket, take_over};
pub use inflight::{Claim, InFlight, Released, SpanGuard};
pub use mapping::{
    ANONYMOUS_HOLE_MIN, BURST_RESTORES_AT, DATA_RUN_JOIN_GAP, DEVICE_BURST_AT, DeviceAdvice,
    FileAdvice, MAX_ANONYMOUS_HOLES, MAX_DATA_RUNS, Piece, device_advice, file_advice,
    join_data_runs, plan_mapping,
};
pub use metrics::{METRICS, PagerMetrics};
pub use peer::{PeerIdentity, read_start_time, staging_name, start_time_of};
pub use playback::{
    DEFAULT_PLAYBACK_MIB, Playback, WINDOW_PAGES, plan_extents, playback_plan, windows,
};
pub use prefault::{
    FairPermits, NODE_PREFAULT_READS, POOL_IDLE, PREFAULT_READ, Permit, PrefaultDevice,
    PrefaultLimit, PrefaultPool, PrefaultStop, Prefaulted, prefault_device, prefault_read,
    prefault_reads,
};
pub use reads::{RECORD_SLOTS, ReadRecord, SEGMENT_SLOTS};
pub use sets::PageSet;
pub use source::{
    DeviceKind, DeviceSource, KeyShape, PackedRanges, WaitingSource, memory_device_key,
};
pub use span::{DEFAULT_SPAN_PAGES, SLOT_PAGES, Span, SpanSource, plan_span, span_pages};
pub use succession::{
    CAPTURE_RETRY, CAPTURE_WAIT, JOURNAL_RECORD, MarkRead, ReadingMark, RecordedRegion,
    RemovalJournal, VmRecord, capture_journal_length, journal_records, load_removals, read_mark,
    write_replacing,
};
