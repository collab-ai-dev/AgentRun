//! What the node's shared devices are keyed by, and a backing's membership of one.
//!
//! One read-only memory device serves each set of generations, whatever chain, checkpoint or
//! tenant names them, and likewise one device each image and each disk base. The first member
//! founds the device (it reads under the founder's grants and tenant), a later open of the same
//! key joins it, and it is stopped when the last member left. [`super::instances`] keeps them.
//!
//! An open asks [`SharedDevices::not_founding`] before it joins any device: where another open
//! founds one of its keys now it is answered [`RemoteError::FoundingElsewhere`], lets its
//! block-file place go, waits on the founding's end holding no thread, and opens again, joining
//! the device by then presented. A founding gives its block-file place back for a founding place
//! where one is free.
//!
//! A device of a whole chain keeps one read record. The kernel's page cache answers a member's
//! read of a page another member read before, so the record is the founder's: its flush
//! publishes it, as `pager.reads` for a memory device and as `worker.reads` for a disk base.
//! Another member's own reads are not known. Its flush publishes the recorded order that its
//! memory device plays back, where it plays one, which is what its own chain began with; else
//! nothing.
//!
//! A flush keeps what the member's directory has: a process that took a device back knows none of
//! the reads before it, and adds its own to them. A process that leaves its devices to the next
//! one flushes first.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{
    ChainObject, GenerationData, MAX_DISK_PREFETCH, MAX_MEMORY_PREFETCH, MemoryChainDocument,
    PageRun,
};
use agentrun_node_channel::remote::v1::DeviceProgress;
use agentrun_pager::PrefaultStop;
use agentrun_pager::ReadRecord;
use agentrun_ublk::{BlockFile, DeviceShape};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use super::instances::{Gone, Member, Presented, SharedDevices};
use crate::backing::{ExpectedVmm, Liveness, PresentedDevice, ServedBacking};
use crate::error::{RemoteError, Result};
use crate::records::RecordVersion;
use crate::records::backing::{
    BackingDevices, DevicePart, DeviceRecord, DiskReadRecord, MEMORY_READS, MemoryReadRecord,
    ROOT_READS,
};
use crate::records::{RecordDir, load};

/// How long a close waits for the devices that go with it: within the wait that its caller gives
/// it. A device that something else has open goes later.
pub const CLOSE_DEVICES: Duration = Duration::from_secs(8);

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

/// The one read record a shared device keeps, and what a flush publishes it as: a memory device's
/// its founder's alone, a disk base's any member's.
#[derive(Clone, Debug)]
pub enum DeviceReads {
    /// A memory device's guests' first reads, in pages, published as `pager.reads`.
    Memory {
        /// The record.
        record: Arc<ReadRecord>,
        /// What the device plays back is what an earlier guest was recorded with.
        plays_recorded: bool,
    },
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
    /// Publishes the record into `records`, behind what stands there.
    pub(super) fn publish(&self, records: &RecordDir) -> Result<()> {
        match self {
            DeviceReads::Memory { record: reads, .. } => {
                let earlier = load::<MemoryReadRecord>(&records.path(MEMORY_READS)).record();
                let (known, runs) = earlier.map_or((0, Vec::new()), |record| {
                    (record.reads, page_runs(&record.runs))
                });
                let record = MemoryReadRecord {
                    version: RecordVersion::CURRENT,
                    reads: u64::try_from(reads.reads()).unwrap_or(u64::MAX).max(known),
                    full: reads.full(),
                    runs: pairs(&reads.runs_after(&runs, MAX_MEMORY_PREFETCH)),
                };
                records.publish(MEMORY_READS, &record)
            }
            DeviceReads::Disk {
                record: reads,
                block_bytes,
            } => {
                let earlier = load::<DiskReadRecord>(&records.path(ROOT_READS)).record();
                let (known, runs) = earlier
                    .filter(|record| record.block_bytes == *block_bytes)
                    .map_or((0, Vec::new()), |record| {
                        (record.reads, page_runs(&record.runs))
                    });
                let record = DiskReadRecord {
                    version: RecordVersion::CURRENT,
                    reads: u64::try_from(reads.reads()).unwrap_or(u64::MAX).max(known),
                    full: reads.full(),
                    block_bytes: *block_bytes,
                    runs: pairs(&reads.runs_after(&runs, MAX_DISK_PREFETCH)),
                };
                records.publish(ROOT_READS, &record)
            }
        }
    }

    /// Publishes into `records`, for a member that did not found the device: of a disk base, the
    /// record; of a memory device, the recorded order that it plays back, and nothing where it
    /// plays none.
    fn publish_joined(&self, records: &RecordDir) -> Result<()> {
        if matches!(self, DeviceReads::Disk { .. }) {
            return self.publish(records);
        }
        let DeviceReads::Memory {
            record: reads,
            plays_recorded: true,
        } = self
        else {
            return Ok(());
        };
        if reads.plan().is_empty() {
            return Ok(());
        }
        let played = MemoryReadRecord {
            version: RecordVersion::CURRENT,
            reads: 0,
            full: false,
            runs: pairs(reads.plan()),
        };
        records.publish(MEMORY_READS, &played)
    }
}

pub(super) fn page_runs(pairs: &[[u64; 2]]) -> Vec<PageRun> {
    let run = |[first_page, pages]: &[u64; 2]| PageRun {
        first_page: *first_page,
        pages: *pages,
    };
    pairs.iter().map(run).collect()
}

fn pairs(runs: &[PageRun]) -> Vec<[u64; 2]> {
    runs.iter().map(|run| [run.first_page, run.pages]).collect()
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

/// One backing's membership of a shared device. It leaves once: as it is closed, or dropped by an
/// open that fails.
#[derive(Debug)]
pub struct Membership {
    devices: Arc<SharedDevices>,
    name: String,
    member: u64,
    records: RecordDir,
    liveness: Arc<Liveness>,
    presented: Presented,
    has_left: AtomicBool,
}

impl Membership {
    /// `member`, which the instance `name` of `devices` has among its own.
    pub(super) fn new(
        devices: &Arc<SharedDevices>,
        name: String,
        member: Member,
        presented: Presented,
    ) -> Self {
        Membership {
            devices: Arc::clone(devices),
            name,
            member: member.backing,
            records: member.records,
            liveness: member.liveness,
            presented,
            has_left: AtomicBool::new(false),
        }
    }

    /// The instance's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The device's record.
    pub fn record(&self) -> &DeviceRecord {
        &self.presented.record
    }

    /// Its block device.
    pub fn block_path(&self) -> &Path {
        &self.presented.block
    }

    /// Looks whether the device failed, which ends every member.
    pub fn check(&self) {
        self.devices.check_one(&self.name);
    }

    /// Opens the block device.
    pub fn open_block(&self) -> Result<BlockFile> {
        open_block(&self.devices, &self.name)
    }

    /// What tells a playback of what the device serves that the device stops; told already where
    /// it goes now.
    pub(super) fn played_back(&self) -> PrefaultStop {
        let stop = PrefaultStop::default();
        match self.devices.device(&self.name) {
            Some(device) => device.plays_back(stop.clone()),
            None => stop.stop(),
        }
        stop
    }

    /// The device and the requests it answered under this process.
    pub fn answered(&self) -> DeviceProgress {
        DeviceProgress {
            device_id: self.presented.record.device_id,
            disk_sequence: self.presented.record.disk_sequence,
            answered: self.devices.answered(&self.name),
        }
    }

    /// Publishes what the next process, which takes the device back, cannot know.
    fn keep_reads(&self) {
        if let Err(error) = self.flush_reads() {
            tracing::warn!(name = self.name, %error, "a device's first reads are not kept for the next process");
        }
    }

    /// Leaves; answers the device's end where it goes with this member.
    fn part(&self) -> Option<Arc<Gone>> {
        if self.has_left.swap(true, Ordering::AcqRel) {
            return None;
        }
        self.devices.leave(&self.name, self.member)
    }
}

impl Drop for Membership {
    fn drop(&mut self) {
        self.part();
    }
}

/// Leaves every device of `memberships`, then waits for those that go, [`CLOSE_DEVICES`] in all.
pub(super) fn close_all(memberships: Vec<Membership>) -> Result<()> {
    let deadline = Instant::now() + CLOSE_DEVICES;
    let going: Vec<Arc<Gone>> = memberships.iter().filter_map(Membership::part).collect();
    let mut first = Ok(());
    for gone in going {
        first = first.and(gone.wait(deadline));
    }
    first
}

impl ServedBacking for Membership {
    fn device(&self) -> Option<PresentedDevice> {
        self.check();
        Some(PresentedDevice {
            record: self.presented.record.clone(),
            block_device: self.presented.block.clone(),
            part_map: self.presented.part_map.clone(),
            base_device: None,
        })
    }

    fn descriptor(&self) -> Result<Option<BlockFile>> {
        self.open_block().map(Some)
    }

    fn expect_vmm(&self, _vmm: ExpectedVmm) -> Result<()> {
        Ok(())
    }

    /// Publishes the device's read record as the founder's. A member that did not found the device
    /// publishes the recorded order that it plays back; a device that keeps no record, nothing.
    fn flush_reads(&self) -> Result<()> {
        match self.devices.reads_of(&self.name, self.member) {
            Some((reads, true)) => reads.publish(&self.records),
            Some((reads, false)) => reads.publish_joined(&self.records),
            None => Ok(()),
        }
    }

    fn devices(&self) -> BackingDevices {
        BackingDevices {
            device: Some(self.name.clone()),
            ..BackingDevices::default()
        }
    }

    fn progress(&self) -> Vec<DeviceProgress> {
        vec![self.answered()]
    }

    fn close(self: Box<Self>) -> Result<()> {
        self.liveness.end();
        close_all(vec![*self])
    }

    fn leave(self: Box<Self>) {
        self.keep_reads();
        self.liveness.end();
        self.part();
    }
}

/// One member of a part's device and of the device of the generations below the part, which
/// the part's device presents as its base: either device that ends ends the member.
#[derive(Debug)]
pub struct Paired {
    /// The membership of the part's device.
    pub part: Membership,
    /// The membership of the device below it.
    pub base: Membership,
}

impl ServedBacking for Paired {
    fn device(&self) -> Option<PresentedDevice> {
        let base = self.base.device()?;
        let mut part = self.part.device()?;
        part.base_device = Some(base.block_device);
        Some(part)
    }

    fn descriptor(&self) -> Result<Option<BlockFile>> {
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

    fn devices(&self) -> BackingDevices {
        BackingDevices {
            device: Some(self.part.name.clone()),
            base: Some(self.base.name.clone()),
            ..BackingDevices::default()
        }
    }

    fn progress(&self) -> Vec<DeviceProgress> {
        vec![self.part.answered(), self.base.answered()]
    }

    fn close(self: Box<Self>) -> Result<()> {
        self.part.liveness.end();
        let Paired { part, base } = *self;
        close_all(vec![part, base])
    }

    fn leave(self: Box<Self>) {
        self.base.keep_reads();
        self.part.liveness.end();
        self.part.part();
        self.base.part();
    }
}

fn open_block(devices: &SharedDevices, name: &str) -> Result<BlockFile> {
    match devices.device(name) {
        Some(device) => device.open_block(),
        None => Err(RemoteError::refused(
            "the shared device serves nothing now; it hands no descriptor over",
            true,
        )),
    }
}

#[cfg(test)]
#[path = "shared.test.rs"]
mod tests;
