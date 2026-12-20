//! Shared devices: one read-only memory device for each set of generations, whatever chain,
//! checkpoint or tenant names them, and likewise one device for each image and each disk base.
//! The first member founds the device (it reads under the founder's grants and tenant); a later
//! open of the same key joins it; the last member to leave stops and deletes it.
//!
//! A shared device whose queue fails tells its members before it stops: its state moves to
//! ended, each member's backing ends (its keeper ends the member's VM), no new start joins it,
//! and the next open founds another device. The device's stop runs on a thread of its own: the
//! delete waits for every open of the block device, which each member's VMM keeps until it is
//! ended. An end is never turned back.
//!
//! A first open asks [`SharedDevices::not_founding`] before it takes a key's founding lock: where
//! another open founds the key now it is answered [`RemoteError::FoundingElsewhere`], lets its
//! block-file place go, waits on the founding's end holding no thread, and opens again, joining
//! the device by then standing. A reopen waits for the lock in place. One open founds a key at a
//! time; it gives its block-file place back for a founding place where one is free.
//!
//! A device of a whole chain keeps one read record. The kernel's page cache answers a member's
//! read of a page another member read before, so the record is the founder's: its flush
//! publishes it, as `pager.reads` for a memory device and as `worker.reads` for a disk base, and
//! another member's publishes nothing.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{ChainObject, GenerationData, MemoryChainDocument};
use agentrun_pager::ReadRecord;
use agentrun_ublk::{DeviceShape, DeviceState, Leave, MemoryDevice};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use super::PlaneDevice;
use crate::backing::{
    BackingEvents, ExpectedVmm, Liveness, OpenPlace, PresentedDevice, ServedBacking,
};
use crate::error::{FoundingElsewhereSnafu, RemoteError, Result};
use crate::metrics::METRICS;
use crate::records::RecordDir;
use crate::records::RecordVersion;
use crate::records::backing::{
    DevicePart, DeviceRecord, DiskReadRecord, MEMORY_READS, MemoryReadRecord, ROOT_READS,
};

/// The reason a member's backing ends when its shared device fails.
pub const DEVICE_FAILED: &str = "the shared device failed";

/// The key of the memory device presenting `part` (or the whole chain) of `document` in
/// `shape`: the first 16 bytes, in lowercase hex, of a SHA-256 over `part` or `whole`, the
/// chain's geometry as JSON, each presented generation's objects (digest bytes, then size as
/// u64 little-endian), then the queue count, the queue depth and the largest request, each
/// little-endian. Two checkpoints whose chains hold the same generations map one device.
pub fn device_key(
    document: &MemoryChainDocument,
    part: Option<&DevicePart>,
    shape: DeviceShape,
) -> String {
    match part {
        Some(part) => key_of(
            b"part",
            document,
            part.first as usize,
            part.last as usize,
            shape,
        ),
        None => key_of(
            b"whole",
            document,
            0,
            document.generations.len().saturating_sub(1),
            shape,
        ),
    }
}

/// The key of the device that presents the generations of `document` below `first` as a whole
/// chain of their own: the base a part from `first` lies over. Its key is the key of a whole
/// chain of those generations, so a template's own device and the base of every part above it
/// are one device.
pub fn below_key(document: &MemoryChainDocument, first: u32, shape: DeviceShape) -> String {
    key_of(
        b"whole",
        document,
        0,
        (first as usize).saturating_sub(1),
        shape,
    )
}

/// The key of a device of `kind` presenting generations `first` to `last` of `document`.
fn key_of(
    kind: &[u8],
    document: &MemoryChainDocument,
    first: usize,
    last: usize,
    shape: DeviceShape,
) -> String {
    let mut hash = Sha256::new();
    hash.update(kind);
    let regions: Vec<String> = document
        .regions
        .iter()
        .map(|region| {
            format!(
                "{{\"guest_base\":{},\"len\":{}}}",
                region.guest_base, region.len
            )
        })
        .collect();
    hash.update(format!("{{\"page_size\":4096,\"regions\":[{}]}}", regions.join(",")).as_bytes());
    let mut object = |object: &ChainObject| {
        hash.update(object.name.to_string().as_bytes());
        hash.update(object.size.to_le_bytes());
    };
    for generation in document
        .generations
        .iter()
        .skip(first)
        .take(last.saturating_sub(first) + 1)
    {
        object(&generation.owned);
        object(&generation.zero);
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object: data } => object(data),
            GenerationData::Zfile {
                object: data,
                index,
                ..
            } => {
                object(data);
                object(index);
            }
        }
    }
    hash.update(shape.queues.to_le_bytes());
    hash.update(shape.queue_depth.to_le_bytes());
    hash.update(shape.max_io_bytes.to_le_bytes());
    let digest = hash.finalize();
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The one read record a shared device keeps, and what its founder's flush publishes it as.
#[derive(Clone, Debug)]
pub enum DeviceReads {
    /// A memory device's guests' first reads, in pages, published as `pager.reads`.
    Memory(Arc<ReadRecord>),
    /// A disk base's first reads, in units of `block_bytes`, published as `worker.reads`, at
    /// most a disk chain's prefetch bound of runs.
    Disk {
        /// The record.
        record: Arc<ReadRecord>,
        /// Its unit.
        block_bytes: u64,
    },
}

impl DeviceReads {
    /// Publishes the record into `records`.
    fn publish(&self, records: &RecordDir) -> Result<()> {
        match self {
            DeviceReads::Memory(reads) => {
                let record = MemoryReadRecord {
                    version: RecordVersion::CURRENT,
                    reads: u64::try_from(reads.reads()).unwrap_or(u64::MAX),
                    full: reads.full(),
                    runs: reads
                        .runs()
                        .iter()
                        .map(|run| [run.first_page, run.pages])
                        .collect(),
                };
                records.publish(MEMORY_READS, &record)
            }
            DeviceReads::Disk {
                record: reads,
                block_bytes,
            } => {
                let record = DiskReadRecord {
                    version: RecordVersion::CURRENT,
                    reads: u64::try_from(reads.reads()).unwrap_or(u64::MAX),
                    full: reads.full(),
                    block_bytes: *block_bytes,
                    runs: reads
                        .runs_at_most(agentrun_artifact_format::MAX_DISK_PREFETCH)
                        .iter()
                        .map(|run| [run.first_page, run.pages])
                        .collect(),
                };
                records.publish(ROOT_READS, &record)
            }
        }
    }
}

/// A device a founder brought up: the device, its record, and its read record where it keeps one.
#[derive(Debug)]
pub struct Founded {
    /// The device.
    pub device: Box<dyn PlaneDevice>,
    /// Its record.
    pub record: DeviceRecord,
    /// The record of its first reads.
    pub reads: Option<DeviceReads>,
    /// A part device's map.
    pub part_map: Option<Arc<agentrun_cow::OwnershipMap>>,
}

/// A backing that founds or joins a shared device.
#[derive(Clone, Debug)]
pub struct Member {
    /// The backing's ID.
    pub backing: u64,
    /// Its records' directory.
    pub records: RecordDir,
    /// Its end.
    pub events: BackingEvents,
    /// Its liveness.
    pub liveness: Arc<Liveness>,
    /// The block-file place its open holds, which a founding trades.
    pub place: OpenPlace,
    /// Whether its open is a first open (not a reopen of a device an earlier process served):
    /// one told another open founds the device lets its place go and waits holding no thread,
    /// where a reopen waits in place.
    pub first: bool,
}

/// The longest an open told another founds its device waits for that founding's end.
pub const FOUNDING_WAIT: Duration = Duration::from_secs(20);

/// The end of a founding another open runs now, which an open told so waits on holding no
/// thread.
#[derive(Clone, Debug)]
pub struct FoundingWait {
    ended: watch::Receiver<bool>,
}

impl FoundingWait {
    /// The wait of a founding whose end `ended` turns true.
    pub fn new(ended: watch::Receiver<bool>) -> Self {
        FoundingWait { ended }
    }

    /// Waits for the founding's end, at most `most`; answers whether it ended.
    pub async fn wait(mut self, most: Duration) -> bool {
        matches!(
            tokio::time::timeout(most, self.ended.wait_for(|ended| *ended)).await,
            Ok(Ok(_)) | Ok(Err(_))
        )
    }
}

/// A founding of one key in progress: its end is told as it is dropped, founded or not.
struct FoundingNow<'a> {
    devices: &'a SharedDevices,
    key: &'a str,
    ended: watch::Sender<bool>,
}

impl Drop for FoundingNow<'_> {
    fn drop(&mut self) {
        self.devices.in_progress.lock().remove(self.key);
        let _ = self.ended.send(true);
    }
}

/// One shared device: its state and members, and the device while it stands.
#[derive(Debug)]
pub struct SharedDevice {
    key: String,
    record: DeviceRecord,
    block: PathBuf,
    reads: Option<DeviceReads>,
    /// A part device's map, which each member's descriptor records.
    part_map: Option<Arc<agentrun_cow::OwnershipMap>>,
    state: Mutex<MemoryDevice<u64>>,
    members: Mutex<HashMap<u64, BackingEvents>>,
    device: Mutex<Option<Box<dyn PlaneDevice>>>,
}

impl SharedDevice {
    /// The device's key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The device's record.
    pub fn record(&self) -> &DeviceRecord {
        &self.record
    }

    /// Where it stands.
    pub fn state(&self) -> DeviceState {
        self.state.lock().state()
    }

    /// Its members.
    pub fn members(&self) -> Vec<u64> {
        self.state.lock().members().copied().collect()
    }

    fn failed(&self) -> bool {
        self.device
            .lock()
            .as_ref()
            .is_some_and(|device| device.failed())
    }
}

/// The process's shared devices of one kind, by key.
#[derive(Debug, Default)]
pub struct SharedDevices {
    by_key: Mutex<HashMap<String, Arc<SharedDevice>>>,
    founding: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// The keys an open founds now, each with the end its waiters watch.
    in_progress: Mutex<HashMap<String, watch::Receiver<bool>>>,
}

impl SharedDevices {
    /// Answers [`RemoteError::FoundingElsewhere`] where another open founds `key` now: a first
    /// open asks this before it takes the key's founding lock, and waits holding no thread.
    pub fn not_founding(&self, key: &str) -> Result<()> {
        match self.in_progress.lock().get(key) {
            Some(ended) => FoundingElsewhereSnafu {
                key: key.to_owned(),
                wait: FoundingWait {
                    ended: ended.clone(),
                },
            }
            .fail(),
            None => Ok(()),
        }
    }

    /// Whether an open founds `key` now.
    pub fn founding(&self, key: &str) -> bool {
        self.in_progress.lock().contains_key(key)
    }

    /// The shared device of `key` that a start may join now.
    pub fn presented(&self, key: &str) -> Option<Arc<SharedDevice>> {
        self.by_key
            .lock()
            .get(key)
            .filter(|shared| shared.state() == DeviceState::Presented)
            .cloned()
    }

    /// The shared device of `key` whose device is `dev_id`, as a replacement process found it.
    fn presented_as(&self, key: &str, dev_id: u32) -> Option<Arc<SharedDevice>> {
        self.presented(key)
            .filter(|shared| shared.record.device_id == dev_id)
    }

    /// Joins `member` to `shared`: answers the member's backing, or none where the device
    /// ended since it was found.
    pub fn join(
        self: &Arc<Self>,
        shared: &Arc<SharedDevice>,
        member: &Member,
    ) -> Option<Box<dyn ServedBacking>> {
        // The state's lock is held while the member is recorded, so an end that follows
        // tells it.
        let mut state = shared.state.lock();
        if state.join(member.backing).is_err() {
            return None;
        }
        shared
            .members
            .lock()
            .insert(member.backing, member.events.clone());
        drop(state);
        Some(Box::new(Membership {
            devices: Arc::clone(self),
            shared: Arc::clone(shared),
            member: member.backing,
            records: member.records.clone(),
            liveness: Arc::clone(&member.liveness),
        }))
    }

    /// Founds the device of `key`, or joins the one founded meanwhile, under the key's own
    /// lock: two opens of one set of generations never found two devices. `found` brings the
    /// device up; it runs only where no presented device of the key stands. A first open asks
    /// after a founding in progress again here, before it takes the key's lock: the opens of a
    /// root backing's other devices took time since it first asked.
    pub fn found_or_join(
        self: &Arc<Self>,
        key: &str,
        member: Member,
        resumed: Option<u32>,
        found: impl FnOnce() -> Result<Founded>,
    ) -> Result<Box<dyn ServedBacking>> {
        let lock = Arc::clone(
            self.founding
                .lock()
                .entry(key.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        );
        if member.first && resumed.is_none() {
            self.not_founding(key)?;
        }
        let asked = Instant::now();
        let _founding = lock.lock();
        METRICS
            .device_found_lock_micros_total
            .add(micros(asked.elapsed()));
        let standing = match resumed {
            Some(dev_id) => self.presented_as(key, dev_id),
            None => self.presented(key),
        };
        if let Some(shared) = standing
            && let Some(joined) = self.join(&shared, &member)
        {
            return Ok(joined);
        }
        let (ended, watched) = watch::channel(false);
        self.in_progress.lock().insert(key.to_owned(), watched);
        let now = FoundingNow {
            devices: self,
            key,
            ended,
        };
        // The opens behind this one do not wait out its chain's open and its device's start.
        if member.place.trade() {
            METRICS.device_found_place_trades_total.inc();
        }
        let began = Instant::now();
        let founded = found();
        drop(now);
        METRICS.device_founds_total.inc();
        METRICS
            .device_found_micros_total
            .add(micros(began.elapsed()));
        let Founded {
            device,
            record,
            reads,
            part_map,
        } = founded?;
        let block = device.block_path();
        let mut members = HashMap::new();
        members.insert(member.backing, member.events.clone());
        let shared = Arc::new(SharedDevice {
            key: key.to_owned(),
            record,
            block,
            reads,
            part_map,
            state: Mutex::new(MemoryDevice::found(
                key.to_owned(),
                device.dev_id(),
                member.backing,
                resumed.is_none(),
            )),
            members: Mutex::new(members),
            device: Mutex::new(Some(device)),
        });
        self.by_key
            .lock()
            .insert(key.to_owned(), Arc::clone(&shared));
        Ok(Box::new(Membership {
            devices: Arc::clone(self),
            shared,
            member: member.backing,
            records: member.records,
            liveness: member.liveness,
        }))
    }

    /// Ends `shared`: its members are told, no start joins it, the next open founds another
    /// device, and the device stops on a thread of its own. A second end tells nobody.
    pub fn end(&self, shared: &Arc<SharedDevice>, reason: &str) {
        let told = shared.state.lock().end();
        if told.is_empty() {
            return;
        }
        {
            let mut by_key = self.by_key.lock();
            if by_key
                .get(&shared.key)
                .is_some_and(|held| Arc::ptr_eq(held, shared))
            {
                by_key.remove(&shared.key);
            }
        }
        tracing::warn!(key = %shared.key, members = told.len(), reason, "a shared device ended");
        {
            let members = shared.members.lock();
            for member in told {
                if let Some(events) = members.get(&member) {
                    events.end(reason);
                }
            }
        }
        if let Some(device) = shared.device.lock().take() {
            let spawned = std::thread::Builder::new()
                .name("shared-device-stop".into())
                .spawn(move || {
                    if let Err(error) = device.take_down() {
                        tracing::warn!(%error, "an ended shared device was not taken down");
                    }
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "no thread stops an ended shared device");
            }
        }
    }

    /// Ends every shared device whose queue failed.
    pub fn check(&self) {
        let devices: Vec<Arc<SharedDevice>> = self.by_key.lock().values().cloned().collect();
        for shared in devices {
            if shared.failed() {
                self.end(&shared, DEVICE_FAILED);
            }
        }
    }

    /// The devices standing, by key.
    pub fn standing(&self) -> Vec<Arc<SharedDevice>> {
        self.by_key.lock().values().cloned().collect()
    }

    /// `member` leaves `shared`; the last member's leave answers the device, which the caller
    /// stops or leaves started.
    fn leave(&self, shared: &Arc<SharedDevice>, member: u64) -> Option<Box<dyn PlaneDevice>> {
        let left = shared.state.lock().leave(&member);
        shared.members.lock().remove(&member);
        match left {
            Leave::LastLeft => {
                let mut by_key = self.by_key.lock();
                if by_key
                    .get(&shared.key)
                    .is_some_and(|held| Arc::ptr_eq(held, shared))
                {
                    by_key.remove(&shared.key);
                }
                drop(by_key);
                shared.device.lock().take()
            }
            Leave::Stay | Leave::NotMember => None,
        }
    }
}

/// One member's backing over a shared device.
#[derive(Debug)]
struct Membership {
    devices: Arc<SharedDevices>,
    shared: Arc<SharedDevice>,
    member: u64,
    records: RecordDir,
    liveness: Arc<Liveness>,
}

impl Membership {
    fn check(&self) {
        if self.shared.failed() {
            self.devices.end(&self.shared, DEVICE_FAILED);
        }
    }
}

impl ServedBacking for Membership {
    fn device(&self) -> Option<PresentedDevice> {
        self.check();
        Some(PresentedDevice {
            record: self.shared.record.clone(),
            block_device: self.shared.block.clone(),
            part_map: self.shared.part_map.clone(),
            base_device: None,
        })
    }

    fn descriptor(&self) -> Result<Option<OwnedFd>> {
        match self.shared.device.lock().as_ref() {
            Some(device) => device.open_block().map(Some),
            None => Err(RemoteError::refused(
                "the shared device ended; it hands no descriptor over",
                true,
            )),
        }
    }

    fn expect_vmm(&self, _vmm: ExpectedVmm) -> Result<()> {
        Ok(())
    }

    /// Publishes the device's read record as the founder's; a member that did not found the
    /// device, or a device that keeps none, publishes nothing.
    fn flush_reads(&self) -> Result<()> {
        let Some(reads) = &self.shared.reads else {
            return Ok(());
        };
        if *self.shared.state.lock().founder() != self.member {
            return Ok(());
        }
        reads.publish(&self.records)
    }

    fn in_flight(&self) -> u64 {
        self.check();
        self.shared
            .device
            .lock()
            .as_ref()
            .map_or(0, |device| device.in_flight())
    }

    fn close(self: Box<Self>) -> Result<()> {
        self.liveness.end();
        match self.devices.leave(&self.shared, self.member) {
            Some(device) => device.take_down(),
            None => Ok(()),
        }
    }

    fn leave(self: Box<Self>) {
        self.liveness.end();
        if let Some(device) = self.devices.leave(&self.shared, self.member) {
            device.leave();
        }
    }
}

/// One member of a part's device and of the device of the generations below the part, which
/// the part's device presents as its base: either device that ends ends the member.
#[derive(Debug)]
pub struct Paired {
    /// The membership of the part's device.
    pub part: Box<dyn ServedBacking>,
    /// The membership of the device below it.
    pub base: Box<dyn ServedBacking>,
}

impl ServedBacking for Paired {
    fn device(&self) -> Option<PresentedDevice> {
        let base = self.base.device()?;
        let mut part = self.part.device()?;
        part.base_device = Some(base.block_device);
        Some(part)
    }

    fn descriptor(&self) -> Result<Option<OwnedFd>> {
        self.part.descriptor()
    }

    fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<()> {
        self.part.expect_vmm(vmm)?;
        self.base.expect_vmm(vmm)
    }

    /// The base's reads are the image's: the part's device records none.
    fn flush_reads(&self) -> Result<()> {
        self.base.flush_reads()
    }

    fn in_flight(&self) -> u64 {
        self.part.in_flight().saturating_add(self.base.in_flight())
    }

    fn close(self: Box<Self>) -> Result<()> {
        let part = self.part.close();
        let base = self.base.close();
        part.and(base)
    }

    fn leave(self: Box<Self>) {
        self.part.leave();
        self.base.leave();
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "shared.test.rs"]
mod tests;
