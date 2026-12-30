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
//! publishes it, as `pager.reads` for a memory device and as `worker.reads` for a disk base, and
//! another member's publishes nothing.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{ChainObject, GenerationData, MemoryChainDocument};
use agentrun_node_channel::remote::v1::DeviceProgress;
use agentrun_pager::PrefaultStop;
use agentrun_pager::ReadRecord;
use agentrun_ublk::{BlockFile, DeviceShape};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use super::instances::{Gone, Member, Presented, SharedDevices};
use crate::backing::{ExpectedVmm, Liveness, PresentedDevice, ServedBacking};
use crate::error::{RemoteError, Result};
use crate::records::RecordDir;
use crate::records::RecordVersion;
use crate::records::backing::{
    BackingDevices, DevicePart, DeviceRecord, DiskReadRecord, MEMORY_READS, MemoryReadRecord,
    ROOT_READS,
};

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

    /// What a playback of the device opens it by, which does not hold the device.
    pub(super) fn to_play_back(&self) -> Playable {
        Playable {
            devices: Arc::clone(&self.devices),
            name: self.name.clone(),
        }
    }

    /// The device and the requests it answered under this process.
    pub fn answered(&self) -> DeviceProgress {
        DeviceProgress {
            device_id: self.presented.record.device_id,
            disk_sequence: self.presented.record.disk_sequence,
            answered: self.devices.answered(&self.name),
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

    /// Publishes the device's read record as the founder's; a member that did not found the
    /// device, or a device that keeps none, publishes nothing.
    fn flush_reads(&self) -> Result<()> {
        match self.devices.founders_reads(&self.name, self.member) {
            Some(reads) => reads.publish(&self.records),
            None => Ok(()),
        }
    }

    fn in_flight(&self) -> u64 {
        self.check();
        self.devices
            .device(&self.name)
            .map_or(0, |device| device.in_flight())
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

    fn in_flight(&self) -> u64 {
        self.part.in_flight().saturating_add(self.base.in_flight())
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

/// A shared device that a playback is to read, whether it still stands by then or not.
#[derive(Debug)]
pub(super) struct Playable {
    devices: Arc<SharedDevices>,
    name: String,
}

impl Playable {
    /// Opens the device to read it back; the device's stop ends the playback through the answered
    /// stop first.
    pub(super) fn open(&self) -> Result<(BlockFile, PrefaultStop)> {
        let block = open_block(&self.devices, &self.name)?;
        let stop = PrefaultStop::default();
        match self.devices.device(&self.name) {
            Some(device) => {
                device.plays_back(stop.clone());
                Ok((block.read_through(device.dev_id()), stop))
            }
            None => Err(RemoteError::refused("the shared device goes", true)),
        }
    }
}

#[cfg(test)]
#[path = "shared.test.rs"]
mod tests;
