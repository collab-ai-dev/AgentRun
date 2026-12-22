//! The state reports of a room that is no engine's: a scale harness gives its mock nodes the
//! production publisher's states and the production encoder, so what a scheduler reads costs and
//! means what a node's reports do.

use std::sync::Arc;

use agentrun_fact_wire::node::v1 as facts;
use agentrun_node::{DrainProgress, HostStanding, RoomStanding};

use crate::error::Result;
use crate::facts::report::{
    CatalogIndex, Published, StateEncoder, StateSnapshot, TenantOrdinals, Vitals, Warm,
};

/// A state as it was published, for the streams of one node.
#[derive(Clone, Debug)]
pub struct FeedState(Published);

impl FeedState {
    /// Rises with each state that differs from the one before.
    pub fn state_seq(&self) -> u64 {
        self.0.state_seq
    }
}

/// Publishes the states of one node: each differs from the last, or is a beat.
#[derive(Debug)]
pub struct StateFeed {
    catalog: CatalogIndex,
    warm: Arc<Warm>,
    vitals: Arc<Vitals>,
    last: Published,
}

impl StateFeed {
    /// The feed of a node that sells the standard catalog at `revision`.
    pub fn new(revision: u64) -> Result<Self> {
        Ok(StateFeed {
            catalog: CatalogIndex::standard(revision)?,
            warm: Arc::default(),
            vitals: Arc::default(),
            last: Published {
                snapshot: Arc::default(),
                state_seq: 0,
                beat_seq: 0,
            },
        })
    }

    /// The catalog, as the node's inventory carries it.
    pub fn catalog(&self) -> &facts::ResourceCatalog {
        self.catalog.wire()
    }

    /// The state of a node with this queue (its revision, the tickets and the offers), host and
    /// room; none where nothing moved since the last and this is no beat.
    pub fn publish(
        &mut self,
        queue: (u64, usize, usize),
        host: &HostStanding,
        room: &RoomStanding,
        beat: bool,
    ) -> Result<Option<FeedState>> {
        let progress = if host.draining {
            DrainProgress::Draining
        } else {
            DrainProgress::Open
        };
        let snapshot = StateSnapshot::of(
            queue,
            host,
            room,
            progress,
            &self.catalog,
            &self.last.snapshot,
            Arc::clone(&self.warm),
            Arc::clone(&self.vitals),
        )?;
        let moved = self.last.state_seq == 0 || *self.last.snapshot != snapshot;
        if !moved && !beat {
            return Ok(None);
        }
        if moved {
            self.last.snapshot = Arc::new(snapshot);
            self.last.state_seq += 1;
        }
        self.last.beat_seq += u64::from(beat);
        Ok(Some(FeedState(self.last.clone())))
    }
}

/// One stream's encoder of a feed's states.
#[derive(Debug)]
pub struct FeedStream {
    encoder: StateEncoder,
    ordinals: TenantOrdinals,
}

impl FeedStream {
    /// A stream of the sections a reader subscribed to.
    pub fn new(sections: impl IntoIterator<Item = i32>) -> Self {
        FeedStream {
            encoder: StateEncoder::new(sections),
            ordinals: TenantOrdinals::default(),
        }
    }

    /// The report of `state`: a full one where nothing was sent or `full` asks it, otherwise the
    /// changes since the last report this stream made.
    pub fn report(&mut self, state: &FeedState, full: bool) -> Result<facts::StateReport> {
        self.encoder.report(&state.0, full, &mut self.ordinals)
    }
}

#[cfg(test)]
#[path = "feed.test.rs"]
mod tests;
