//! The node's one publisher: it builds the node's state once and shares it with every stream.
//!
//! What placement moves is read from memory at each move the engine tells of, at most every
//! [`APART`], so any number of moves meanwhile is one state. At each beat the node's vitals and
//! its inventory are read in the reads lane, beside the loop: a read that takes long delays no
//! state and no beat, which states what is known. A stream follows [`StatePublisher::subscribe`]
//! and encodes only what differs from what it sent last.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_fact_wire::Inventory;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_node::{Engine, LaneKind};
use agentrun_placement_actor::PlacementActor;
use agentrun_scheduling::{Holding, HoldingFlags, NodeSnapshot};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;
use snafu::{OptionExt, ResultExt};
use tokio::sync::{mpsc, watch};

use crate::error::{FactWireSnafu, NotServingSnafu, Result};
use crate::facts::report::{CatalogIndex, Published, StateSnapshot, Vitals, Warm};
use crate::server::Shared;

/// The least time between two states built for moves.
const APART: Duration = Duration::from_millis(5);

/// What the node holds and what it is, as one beat read them.
#[derive(Debug)]
pub(crate) struct Reading {
    pub(crate) vitals: Vitals,
    pub(crate) inventory: facts::NodeInventory,
}

/// The node's inventory, as it is sent and as the node judges its creates by it.
#[derive(Clone, Debug)]
struct Stated {
    inventory: Arc<facts::NodeInventory>,
    traits: Arc<NodeSnapshot>,
}

/// What the publisher published last.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub(crate) published: Published,
    /// The inventory: a stream sends it again where its revision moved.
    pub(crate) inventory: Arc<facts::NodeInventory>,
    /// The node as its inventory and its holdings state it: what a create's constraints are
    /// judged by, as a scheduler that read the reports judges them.
    pub(crate) traits: Arc<NodeSnapshot>,
}

#[derive(Debug, Default)]
struct Building {
    vitals: Option<Arc<Vitals>>,
    stated: Option<Stated>,
    warm: Arc<Warm>,
    warm_version: Option<u64>,
    beat_seq: u64,
}

/// The node's publisher.
#[derive(Debug)]
pub(crate) struct StatePublisher {
    catalog: Arc<CatalogIndex>,
    building: Mutex<Building>,
    latest: watch::Sender<Option<Arc<State>>>,
    running: AtomicBool,
}

impl StatePublisher {
    pub(crate) fn new(catalog: Arc<CatalogIndex>) -> Self {
        StatePublisher {
            catalog,
            building: Mutex::new(Building::default()),
            latest: watch::Sender::new(None),
            running: AtomicBool::new(false),
        }
    }

    /// The states published from now on; none before the first.
    pub(crate) fn subscribe(&self) -> watch::Receiver<Option<Arc<State>>> {
        self.latest.subscribe()
    }

    /// Keeps what a beat read.
    pub(crate) fn keep(&self, reading: Reading) -> Result<()> {
        let mut building = self.building.lock();
        let vitals = match &building.vitals {
            Some(kept) if **kept == reading.vitals => Arc::clone(kept),
            _ => Arc::new(reading.vitals),
        };
        let same_vitals = building
            .vitals
            .as_ref()
            .is_some_and(|kept| Arc::ptr_eq(kept, &vitals));
        let kept = building
            .stated
            .as_ref()
            .filter(|kept| *kept.inventory == reading.inventory);
        let stated = match kept {
            Some(kept) if same_vitals => kept.clone(),
            kept => Stated {
                traits: Arc::new(traits(&reading.inventory, &vitals)?),
                inventory: kept.map_or_else(
                    || Arc::new(reading.inventory.clone()),
                    |kept| Arc::clone(&kept.inventory),
                ),
            },
        };
        building.stated = Some(stated);
        building.vitals = Some(vitals);
        Ok(())
    }

    /// Builds the state now and publishes it where it differs from the last, or at a beat.
    /// Nothing is published before the node's vitals were read once.
    pub(crate) fn publish<D: Driver + 'static>(
        &self,
        engine: &Engine<D>,
        actor: &PlacementActor<Engine<D>>,
        beat: bool,
    ) -> Result<()> {
        // Held to the end: the states are published in the order they were read in.
        let mut building = self.building.lock();
        if beat {
            building.beat_seq += 1;
        }
        let (Some(vitals), Some(stated)) = (building.vitals.clone(), building.stated.clone())
        else {
            return Ok(());
        };
        // The stock's ages move with time alone, and are stated at the beat.
        let version = engine.warm_index().version();
        if beat || building.warm_version != Some(version) {
            let warm = Warm::read(engine);
            if *building.warm != warm {
                building.warm = Arc::new(warm);
            }
            building.warm_version = Some(version);
        }
        let last = self.latest.borrow().clone();
        let empty = StateSnapshot::default();
        let before = last
            .as_ref()
            .map_or(&empty, |last| &*last.published.snapshot);
        let snapshot = StateSnapshot::read(
            engine,
            actor,
            &self.catalog,
            before,
            Arc::clone(&building.warm),
            vitals,
        )?;
        let published = match &last {
            Some(last) if *last.published.snapshot == snapshot => Published {
                beat_seq: building.beat_seq,
                ..last.published.clone()
            },
            last => Published {
                snapshot: Arc::new(snapshot),
                state_seq: last.as_ref().map_or(0, |last| last.published.state_seq) + 1,
                beat_seq: building.beat_seq,
            },
        };
        let moved = beat
            || last.is_none_or(|last| {
                last.published.state_seq != published.state_seq
                    || !Arc::ptr_eq(&last.traits, &stated.traits)
            });
        if moved {
            self.latest.send_replace(Some(Arc::new(State {
                published,
                inventory: stated.inventory,
                traits: stated.traits,
            })));
        }
        Ok(())
    }
}

/// The node as its inventory and its holdings state it.
fn traits(inventory: &facts::NodeInventory, vitals: &Vitals) -> Result<NodeSnapshot> {
    let inventory = Inventory::decode(inventory, None).context(FactWireSnafu)?;
    Ok(NodeSnapshot {
        holdings: vitals.holdings.as_ref().map(|holdings| {
            holdings
                .templates
                .keys()
                .map(|template| {
                    let held = Holding {
                        flags: HoldingFlags::default(),
                        hash: 0,
                    };
                    (Arc::from(template.as_str()), held)
                })
                .collect()
        }),
        holdings_cut: vitals
            .holdings
            .as_ref()
            .is_some_and(|holdings| holdings.cut),
        holdings_revision: vitals
            .holdings
            .as_ref()
            .map_or(0, |holdings| holdings.revision),
        images: Arc::new(
            vitals
                .images
                .iter()
                .filter_map(|(image, mapped)| {
                    Some((agentrun_identity::ArtifactId::parse(image).ok()?, *mapped))
                })
                .collect(),
        ),
        ..inventory.snapshot()
    })
}

impl<D: Driver + 'static> Shared<D> {
    /// Publishes the node's state as it is now.
    pub(crate) fn publish_now(&self, beat: bool) {
        if let Err(error) = self.publisher.publish(&self.engine, &self.actor, beat) {
            tracing::error!(%error, "the node's state was not published");
        }
    }

    /// The node's last state, once the first was published; the publisher runs from the first
    /// call on.
    pub(crate) async fn state(self: &Arc<Self>) -> Result<Arc<State>> {
        run(self);
        let mut states = self.publisher.subscribe();
        let first = tokio::time::timeout(
            self.settings.opening_wait,
            states.wait_for(|state| state.is_some()),
        );
        match first.await {
            Ok(Ok(state)) => state.clone(),
            Ok(Err(_)) | Err(_) => None,
        }
        .context(NotServingSnafu { phase: "opening" })
    }
}

/// Starts the publisher on the process's runtime, once. It ends with the node's interfaces.
fn run<D: Driver + 'static>(shared: &Arc<Shared<D>>) {
    if shared.publisher.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let weak = Arc::downgrade(shared);
    let mut moves = shared.engine.moves().subscribe();
    let mut beat = tokio::time::interval(shared.settings.beat_interval);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tokio::spawn(async move {
        let (done, mut readings) = mpsc::channel::<Result<Reading>>(1);
        let mut reading = false;
        loop {
            tokio::select! {
                biased;
                _ = beat.tick() => {
                    let Some(shared) = weak.upgrade() else { return };
                    if !shared.engine.is_alive() {
                        return;
                    }
                    shared.publish_now(true);
                    if !reading {
                        reading = true;
                        let done = done.clone();
                        tokio::spawn(async move {
                            let _ = done.send(shared.read_vitals().await).await;
                        });
                    }
                }
                Some(read) = readings.recv() => {
                    reading = false;
                    let Some(shared) = weak.upgrade() else { return };
                    match read.and_then(|read| shared.publisher.keep(read)) {
                        Ok(()) => shared.publish_now(false),
                        Err(error) => {
                            tracing::warn!(%error, "what the node holds was not read");
                        }
                    }
                }
                moved = moves.changed() => {
                    let (Ok(()), Some(shared)) = (moved, weak.upgrade()) else { return };
                    shared.publish_now(false);
                    drop(shared);
                    tokio::time::sleep(APART).await;
                }
            }
        }
    });
}

impl<D: Driver + 'static> Shared<D> {
    /// Reads what the node holds and what it is.
    async fn read_vitals(&self) -> Result<Reading> {
        let sources = self.report_sources();
        let vitals = self
            .run(LaneKind::Reads, move |engine| {
                Vitals::read(engine, &sources)
            })
            .await?;
        Ok(Reading {
            vitals,
            inventory: self.inventory().await?,
        })
    }
}

#[cfg(test)]
#[path = "publisher.test.rs"]
mod tests;
