//! The node's shared devices of one kind, each an **instance** with a name and a directory of
//! records of its own ([`crate::records::shared`]).
//!
//! - **One table, one decision.** Everything that is known of an instance is in one table under
//!   one lock, and one function sends a device away ([`SharedDevices::decide`]): where the device
//!   failed, or where nobody uses it any more. Nothing else stops a device, so no two threads can
//!   stop one, and no open can join one that goes.
//! - **States.** `Starting`: a thread founds the device or takes it back, and nothing is decided
//!   until it is through. `Presented`: the device serves. `Leaving`: a thread of its own stops
//!   it. A name is never used again, so an instance that goes is in no way of the next one of the
//!   same key.
//! - **An open** joins the key's presented instance, waits (holding no thread) for the one that
//!   starts, or founds one. The first one is the founder: the device reads under its grants.
//! - **A failed device** first tells its members, whose guests end, and takes no more of them;
//!   then it stops. Its delete waits for every open of the block device, which the members' VMMs
//!   have. An end is never turned back.
//! - **A device that nobody uses** stays for a time where the kind keeps such devices
//!   ([`IdleDevices`]): the next open of the same bytes joins it, its first reads made and its pages
//!   in the host's cache. It reads under its founder's copies, which nothing claims any more once
//!   its last member left, so an open joins it only where it names the same ones. It gives way to a
//!   founding that finds no room, and goes before the process does.
//! - **The records.** The specification is written before the device starts and the device's
//!   record right after; that one goes before the device is stopped. A started device that has no
//!   record here has one as a started disk ([`super::hand`]).
//! - **A new process** lists the directories, takes each device that still stands in hand, and
//!   takes it back by its name on a few threads; backings join theirs by the name they recorded
//!   and wait for nothing. What nobody named by the end of that pass goes.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_ublk::{BlockBacking, DeviceShape};
use arc_swap::ArcSwapOption;
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::plane::{LeftDevice, PlaneDevice, Unserved};
use super::shared::{DeviceReads, FoundingWait, Membership};
use crate::backing::{BackingEvents, Liveness, OpenPlace};
use crate::clock::unix_millis;
use crate::error::{FoundingElsewhereSnafu, IoSnafu, RemoteError, Result, chain_text};
use crate::metrics::METRICS;
use crate::records::backing::{DeviceRecord, DeviceShapeRecord, Grant};
use crate::records::shared::{SHARED_DEVICE, SHARED_SPEC, SharedSource, SharedSpec};
use crate::records::{self, Loaded, RecordDir, RecordVersion};

/// The reason a member's backing ends when its shared device fails, before why it failed.
pub const DEVICE_FAILED: &str = "the shared device failed";
/// How long a new process takes to take one device back, with the open of its chain. The guests'
/// reads of the device wait all that time.
pub const RECOVERY_DEADLINE: Duration = Duration::from_secs(60);
/// How long a new process tries a device whose chain cannot be read for a reason that may pass: an
/// origin that is down, a credential that is not there yet. Its guests stall meanwhile, and the
/// keepers end one whose requests wait for longer than their own bound.
pub const RECOVERY_WAITS: Duration = Duration::from_secs(600);
/// How long until a stop is recorded again where its record was not written.
const RECORD_AGAIN: Duration = Duration::from_secs(1);
/// How long a process that ends waits for the recoveries that already command the driver.
const LEAVE_RECOVERIES: Duration = Duration::from_secs(1);
/// The threads that stop the devices of one kind: a device whose stop finds them all busy waits.
pub const STOP_THREADS: usize = 32;

/// What the reads of a shared device move: the device's own count of answered requests, which a
/// keeper judges for every member alike, and one member's liveness count at a time, handed on
/// when that one leaves. The device's queues move it for each request.
#[derive(Debug, Default)]
pub struct Served(ArcSwapOption<Liveness>, AtomicU64);

impl Served {
    /// The count of a device that `liveness` alone follows.
    #[cfg(test)]
    pub(crate) fn of(liveness: &Arc<Liveness>) -> Arc<Self> {
        Arc::new(Served(
            ArcSwapOption::new(Some(Arc::clone(liveness))),
            AtomicU64::new(0),
        ))
    }

    /// The device answered `n` more requests.
    pub fn add(&self, n: u64) {
        self.1.fetch_add(n, Ordering::Relaxed);
        if let Some(liveness) = self.0.load().as_ref() {
            liveness.add(n);
        }
    }

    /// The requests the device answered under this process.
    pub fn answered(&self) -> u64 {
        self.1.load(Ordering::Relaxed)
    }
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
}

/// What an open asks for: the device of a key, and how to found it.
#[derive(Clone, Debug)]
pub struct Asked {
    /// The bytes and the shape.
    pub key: String,
    /// Whether the device is the key's, which others join, or the open's own.
    pub shares: bool,
    /// What a new process serves it by.
    pub source: SharedSource,
}

/// A device that serves: what a founding or a recovery came to.
#[derive(Debug)]
pub struct Founded {
    /// The device.
    pub device: Box<dyn PlaneDevice>,
    /// Its shape.
    pub shape: DeviceShape,
    /// Its bytes.
    pub size: u64,
    /// The record of its first reads.
    pub reads: Option<DeviceReads>,
    /// A part device's map.
    pub part_map: Option<Arc<agentrun_cow::OwnershipMap>>,
}

/// The devices of a kind that stay started with nobody using them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IdleDevices {
    /// The most of them; 0 keeps none.
    pub most: usize,
    /// How long one of them stays.
    pub time: Duration,
}

/// Where an instance stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A thread founds its device or takes it back.
    Starting,
    /// Its device serves.
    Presented,
    /// A thread stops its device.
    Leaving,
}

/// The end of an instance: its device is gone, or cannot be stopped.
#[derive(Debug, Default)]
pub struct Gone {
    ended: Mutex<Option<std::result::Result<(), String>>>,
    told: Condvar,
}

impl Gone {
    fn tell(&self, ended: std::result::Result<(), String>) {
        *self.ended.lock() = Some(ended);
        self.told.notify_all();
    }

    /// Waits for the end until `deadline`.
    pub fn wait(&self, deadline: Instant) -> Result<()> {
        let mut ended = self.ended.lock();
        while ended.is_none() {
            if self.told.wait_until(&mut ended, deadline).timed_out() && ended.is_none() {
                return Err(RemoteError::refused(
                    "a device is not stopped yet: something has it open",
                    true,
                ));
            }
        }
        match ended.as_ref() {
            Some(Err(reason)) => Err(RemoteError::refused(reason.clone(), true)),
            _ => Ok(()),
        }
    }
}

/// What is known of an instance's device from its record.
#[derive(Clone, Debug)]
pub(super) struct Presented {
    pub(super) record: DeviceRecord,
    pub(super) block: PathBuf,
    pub(super) part_map: Option<Arc<agentrun_cow::OwnershipMap>>,
}

#[derive(Debug)]
struct Instance {
    key: String,
    standing: Standing,
    /// Why it ends. Set once, and told to every member as it is set.
    reason: Option<String>,
    founder: u64,
    members: BTreeMap<u64, (BackingEvents, Arc<Liveness>)>,
    served: Arc<Served>,
    /// None before its device started.
    presented: Option<Presented>,
    reads: Option<DeviceReads>,
    device: Option<Arc<dyn PlaneDevice>>,
    /// The device of a gone process, until the thread that takes it back commands the driver.
    left: Option<Box<dyn LeftDevice>>,
    /// An earlier process started it.
    taken_back: bool,
    /// When a recovery is given up.
    deadline: Option<Instant>,
    /// No try of a recovery begins after this.
    tried_until: Option<Instant>,
    /// Told when the thread that starts it is through.
    started: watch::Sender<bool>,
    gone: Arc<Gone>,
    /// No thread could be had for its stop: asked for again.
    threadless: bool,
    /// Since when nobody uses it, where it stays all the same.
    idle_since: Option<Instant>,
    /// It goes because it was idle: a process that ends waits for that.
    ends_idle: bool,
    /// The copies its founder read under.
    grants: Vec<Grant>,
    /// The answered requests of `served` that were told of.
    told: u64,
}

impl Instance {
    /// The requests that its device answered since this was last asked.
    fn answered_since(&mut self) -> u64 {
        let now = self.served.answered();
        now.saturating_sub(std::mem::replace(&mut self.told, now))
    }

    fn starting(key: &str, founder: u64) -> Self {
        Instance {
            key: key.to_owned(),
            standing: Standing::Starting,
            reason: None,
            founder,
            members: BTreeMap::new(),
            served: Arc::default(),
            presented: None,
            reads: None,
            device: None,
            left: None,
            taken_back: false,
            deadline: None,
            tried_until: None,
            started: watch::channel(false).0,
            gone: Arc::new(Gone::default()),
            threadless: false,
            idle_since: None,
            ends_idle: false,
            grants: Vec::new(),
            told: 0,
        }
    }

    fn enter(&mut self, member: &Member) {
        self.idle_since = None;
        if self.members.is_empty() {
            self.served.0.store(Some(Arc::clone(&member.liveness)));
        }
        let entry = (member.events.clone(), Arc::clone(&member.liveness));
        self.members.insert(member.backing, entry);
    }

    /// `member` goes, and its liveness count with it: the next member's moves from now on.
    fn leave(&mut self, member: u64) {
        let Some((_, liveness)) = self.members.remove(&member) else {
            return;
        };
        let moves_theirs = self
            .served
            .0
            .load()
            .as_ref()
            .is_some_and(|served| Arc::ptr_eq(served, &liveness));
        if moves_theirs {
            let next = self.members.values().next();
            self.served
                .0
                .store(next.map(|(_, liveness)| Arc::clone(liveness)));
        }
    }
}

/// What the table decides of its instances now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// The backings of a gone process are entered yet: an instance with no member may have one
    /// soon.
    Reopening,
    #[default]
    Serving,
    /// The process ends and leaves its devices for the next one.
    Stopping,
}

#[derive(Debug, Default)]
struct Table {
    phase: Phase,
    /// A backing's records could not be read, so its devices are not known: no device of the
    /// gone process is stopped because nobody named it.
    members_unknown: bool,
    /// The instance that an open of the key joins.
    joinable: HashMap<String, String>,
    instances: HashMap<String, Instance>,
    /// The devices whose stop no thread has begun, and the threads that stop devices.
    stops: VecDeque<(String, Arc<dyn PlaneDevice>)>,
    stoppers: usize,
    /// The requests that devices now gone answered since they were last asked for.
    answered: u64,
}

impl Table {
    /// Takes the instance `name` out.
    fn remove(&mut self, name: &str) -> Option<Instance> {
        let mut instance = self.instances.remove(name)?;
        self.answered += instance.answered_since();
        Some(instance)
    }

    /// Whether an open of its key joins the instance `name`.
    fn is_joinable(&self, name: &str) -> bool {
        let instance = self.instances.get(name);
        instance.is_some_and(|i| self.joinable.get(&i.key).is_some_and(|n| n == name))
    }

    /// The instances that nobody uses, the one longest so first.
    fn idle(&self) -> Vec<String> {
        let mut idle: Vec<(Instant, &String)> = (self.instances.iter())
            .filter_map(|(name, instance)| Some((instance.idle_since?, name)))
            .collect();
        idle.sort_unstable();
        idle.into_iter().map(|(_, name)| name.clone()).collect()
    }

    /// No open joins the instance `name` from now on.
    fn close_to_opens(&mut self, name: &str) {
        let key = self.instances.get(name).map(|instance| &instance.key);
        if let Some(key) = key.filter(|key| self.joinable.get(*key).is_some_and(|n| n == name)) {
            self.joinable.remove(key);
        }
    }

    /// The instance `name` ends for `reason`, once: its members are told, and no open joins it.
    fn end(&mut self, name: &str, reason: &str) {
        let Some(instance) = self.instances.get_mut(name) else {
            return;
        };
        if instance.reason.is_some() {
            return;
        }
        instance.reason = Some(reason.to_owned());
        for (events, _) in instance.members.values() {
            events.end(reason);
        }
        if !instance.members.is_empty() {
            tracing::warn!(
                name,
                members = instance.members.len(),
                reason,
                "a shared device ended"
            );
        }
        self.close_to_opens(name);
    }
}

/// The process's shared devices of one kind.
#[derive(Debug)]
pub struct SharedDevices {
    dir: PathBuf,
    /// The most of them that opens join, those that are started now among them.
    most: usize,
    /// Those that stay when nobody uses them.
    keeps: IdleDevices,
    table: Mutex<Table>,
    /// Woken when a thread that starts a device is through.
    started: Condvar,
}

/// A thread that stops devices. One that panics counts among them no longer.
struct Stopper<'a>(&'a SharedDevices);

impl Drop for Stopper<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.table.lock().stoppers -= 1;
        }
    }
}

/// A thread that starts an instance's device. Dropped with no word, it failed.
struct Founding<'a> {
    devices: &'a Arc<SharedDevices>,
    name: &'a str,
    told: bool,
}

impl Founding<'_> {
    fn through(mut self, founded: std::result::Result<(Founded, Presented), Box<Unserved>>) {
        self.told = true;
        self.devices.finished(self.name, founded);
    }
}

impl Drop for Founding<'_> {
    fn drop(&mut self) {
        if !self.told {
            let error = RemoteError::refused("the thread that started the device panicked", true);
            self.devices.finished(self.name, Err(error.into()));
        }
    }
}

/// A name for a new instance of `key`, which sorts by its age and is never used again.
fn new_name(key: &str) -> String {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_max(unix_millis() << 12, Ordering::AcqRel);
    let id = LAST.fetch_add(1, Ordering::AcqRel);
    format!("{key}-{id:016x}")
}

/// The age by which the names sort.
fn age_of(name: &str) -> &str {
    name.rsplit_once('-').map_or(name, |(_, age)| age)
}

impl SharedDevices {
    /// The devices whose records are in `dir`; none yet.
    pub fn new(dir: PathBuf) -> Arc<Self> {
        Self::at_most(dir, usize::MAX)
    }

    /// [`SharedDevices::new`], where no open founds one past `most`.
    pub fn at_most(dir: PathBuf, most: usize) -> Arc<Self> {
        Self::keeping(dir, most, IdleDevices::default())
    }

    /// [`SharedDevices::at_most`], where devices that nobody uses stay as `keeps` says.
    pub fn keeping(dir: PathBuf, most: usize, keeps: IdleDevices) -> Arc<Self> {
        Arc::new(SharedDevices {
            dir,
            most,
            keeps,
            table: Mutex::new(Table::default()),
            started: Condvar::new(),
        })
    }

    /// The directory of the instance `name`.
    pub fn dir_of(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Where the instance `name` stands; none where it is gone.
    pub fn standing(&self, name: &str) -> Option<Standing> {
        let table = self.table.lock();
        table.instances.get(name).map(|instance| instance.standing)
    }

    /// The requests that the devices answered since this was last asked: each device's queues count
    /// for themselves, and nothing that all of them share is written for a request.
    pub(super) fn answered_since(&self) -> u64 {
        let mut table = self.table.lock();
        let gone = std::mem::take(&mut table.answered);
        let standing = table.instances.values_mut().map(Instance::answered_since);
        gone + standing.sum::<u64>()
    }

    /// The instances, by name.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.table.lock().instances.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    /// The backings that use the instance `name`.
    pub fn members(&self, name: &str) -> Vec<u64> {
        let table = self.table.lock();
        let instance = table.instances.get(name);
        instance.map_or_else(Vec::new, |instance| {
            instance.members.keys().copied().collect()
        })
    }

    /// The instances that opens join, or wait for.
    pub fn joinable(&self) -> usize {
        self.table.lock().joinable.len()
    }

    /// The instance that an open of `key` joins or waits for.
    pub fn of_key(&self, key: &str) -> Option<String> {
        self.table.lock().joinable.get(key).cloned()
    }

    /// Answers [`RemoteError::FoundingElsewhere`] where another open founds `key` now, or a
    /// recovery takes its device back. An open asks this of all its keys before it joins any.
    pub fn not_founding(&self, key: &str) -> Result<()> {
        let table = self.table.lock();
        let name = table.joinable.get(key);
        match name.and_then(|name| table.instances.get(name)) {
            Some(instance) if instance.standing == Standing::Starting => {
                Err(founding_elsewhere(key, instance))
            }
            _ => Ok(()),
        }
    }

    /// Joins `member` to the device that `asked` names, or founds it: `found` starts the device,
    /// the reads of which move the count it is given. Another open that founds it now is waited
    /// for by the caller, holding no thread ([`RemoteError::FoundingElsewhere`]). Blocking.
    pub fn found_or_join(
        self: &Arc<Self>,
        asked: Asked,
        member: Member,
        found: impl FnOnce(Arc<Served>) -> std::result::Result<Founded, Box<Unserved>>,
    ) -> Result<Membership> {
        let (name, served) = {
            let mut table = self.table.lock();
            if table.phase == Phase::Stopping {
                return Err(RemoteError::refused("the process ends", true));
            }
            if asked.shares {
                self.end_idle_of_other_copies(&mut table, &asked);
            }
            let standing = table
                .joinable
                .get(&asked.key)
                .filter(|_| asked.shares)
                .cloned();
            let instance = standing
                .as_ref()
                .and_then(|name| table.instances.get_mut(name));
            if let (Some(name), Some(instance)) = (&standing, instance) {
                let presented = instance.presented.clone();
                let Some(presented) =
                    presented.filter(|_| instance.standing == Standing::Presented)
                else {
                    return Err(founding_elsewhere(&asked.key, instance));
                };
                if instance.idle_since.is_some() {
                    METRICS.idle_devices_joined_total.inc();
                }
                instance.enter(&member);
                return Ok(Membership::new(self, name.clone(), member, presented));
            }
            if asked.shares && table.joinable.len() >= self.most {
                let oldest = table.idle().into_iter().next();
                if let Some(oldest) = oldest {
                    self.end_idle(&mut table, &oldest);
                }
            }
            let standing = table.joinable.len();
            if asked.shares && standing >= self.most {
                return Err(RemoteError::refused(
                    format!(
                        "this node serves {standing} shared devices of the {} it may",
                        self.most
                    ),
                    true,
                ));
            }
            let name = new_name(&asked.key);
            let mut instance = Instance::starting(&asked.key, member.backing);
            instance.grants = asked.source.grants();
            instance.enter(&member);
            let served = Arc::clone(&instance.served);
            table.instances.insert(name.clone(), instance);
            if asked.shares {
                table.joinable.insert(asked.key.clone(), name.clone());
            }
            (name, served)
        };
        // The opens behind this one do not wait out its chain's open and its device's start.
        if member.place.trade() {
            METRICS.device_found_place_trades_total.inc();
        }
        let founding = Founding {
            devices: self,
            name: &name,
            told: false,
        };
        let began = Instant::now();
        let founded = self
            .write_spec(&name, asked, member.backing)
            .map_err(Box::<Unserved>::from)
            .and_then(|()| found(served))
            .and_then(|founded| self.record(&name, founded));
        METRICS.device_founds_total.inc();
        METRICS
            .device_found_micros_total
            .add(micros(began.elapsed()));
        let membership = match founded {
            Ok((founded, presented)) => {
                let membership = Membership::new(self, name.clone(), member, presented.clone());
                founding.through(Ok((founded, presented)));
                membership
            }
            Err(unserved) => {
                let Unserved { error, device } = *unserved;
                let reason = RemoteError::refused(chain_text(&error), true);
                founding.through(Err(Box::new(Unserved {
                    error: reason,
                    device,
                })));
                return Err(error);
            }
        };
        Ok(membership)
    }

    fn write_spec(&self, name: &str, asked: Asked, founder: u64) -> Result<()> {
        let dir = self.dir_of(name);
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::create_dir(&dir))
            .context(IoSnafu {
                what: "create the shared device's directory",
                path: &dir,
            })?;
        records::store(
            &dir.join(SHARED_SPEC),
            &SharedSpec {
                version: RecordVersion::CURRENT,
                founder,
                key: asked.key,
                shares: asked.shares,
                source: asked.source,
            },
        )
    }

    /// Writes the record of the device that was started for the instance `name`, by which a new
    /// process takes it back; from then on it is the one record that names the device.
    fn record(
        &self,
        name: &str,
        founded: Founded,
    ) -> std::result::Result<(Founded, Presented), Box<Unserved>> {
        crate::kp::kp_rs3(founded.device.dev_id());
        let identity = founded.device.identity();
        let record = DeviceRecord {
            version: RecordVersion::CURRENT,
            device_id: founded.device.dev_id(),
            shape: DeviceShapeRecord {
                queues: founded.shape.queues,
                queue_depth: founded.shape.queue_depth,
                max_io_bytes: founded.shape.max_io_bytes,
            },
            size: founded.size,
            mark: identity.mark,
            disk_sequence: identity.disk_sequence,
        };
        let recorded = records::store(&self.dir_of(name).join(SHARED_DEVICE), &record)
            .and_then(|()| founded.device.recorded());
        match recorded {
            Ok(()) => {
                let presented = Presented {
                    record,
                    block: founded.device.block_path(),
                    part_map: founded.part_map.clone(),
                };
                Ok((founded, presented))
            }
            Err(error) => Err(Box::new(Unserved {
                error,
                device: Some(founded.device),
            })),
        }
    }

    /// The thread that starts the instance `name` is through.
    fn finished(
        self: &Arc<Self>,
        name: &str,
        founded: std::result::Result<(Founded, Presented), Box<Unserved>>,
    ) {
        let mut table = self.table.lock();
        let Some(instance) = table
            .instances
            .get_mut(name)
            .filter(|instance| instance.standing == Standing::Starting)
        else {
            // Its recovery was given up before this thread took the device.
            return;
        };
        instance.standing = Standing::Presented;
        instance.deadline = None;
        match founded {
            Ok((founded, presented)) => {
                instance.device = Some(Arc::from(founded.device));
                instance.reads = founded.reads;
                instance.presented = Some(presented);
            }
            Err(unserved) => {
                let Unserved { error, device } = *unserved;
                let left = instance.left.take();
                let device = device.or_else(|| left.map(|left| left.give_up()));
                instance.device = device.map(Arc::from);
                table.end(name, &chain_text(&error));
            }
        }
        if let Some(instance) = table.instances.get(name) {
            instance.started.send_replace(true);
        }
        self.decide(&mut table, name);
        drop(table);
        self.started.notify_all();
    }

    /// Sends the device of the instance `name` away where it ends or nobody uses it. The only
    /// place that does.
    fn decide(self: &Arc<Self>, table: &mut Table, name: &str) {
        if table.phase != Phase::Serving {
            return;
        }
        let members_unknown = table.members_unknown;
        let is_joinable = table.is_joinable(name);
        let Some(instance) = table.instances.get_mut(name) else {
            return;
        };
        let stays = is_joinable
            && (instance.idle_since).is_some_and(|since| since.elapsed() < self.keeps.time);
        let is_unused =
            instance.members.is_empty() && !(instance.taken_back && members_unknown) && !stays;
        if instance.standing == Standing::Leaving || !(instance.reason.is_some() || is_unused) {
            return;
        }
        if instance.standing == Standing::Starting {
            // A thread that commands the driver has the device, and decides when it is through.
            let Some(left) = instance.left.take() else {
                return;
            };
            instance.device = Some(Arc::from(left.give_up()));
            instance.started.send_replace(true);
        }
        instance.standing = Standing::Leaving;
        instance.ends_idle |= instance.idle_since.take().is_some();
        let (gone, device) = (Arc::clone(&instance.gone), instance.device.clone());
        table.close_to_opens(name);
        match device {
            Some(device) => {
                let is_run = self.spawn_stop(table, name, device);
                if let Some(instance) = table.instances.get_mut(name) {
                    instance.threadless = !is_run;
                }
            }
            None => {
                table.remove(name);
                self.remove_dir(name);
                gone.tell(Ok(()));
            }
        }
    }

    fn remove_dir(&self, name: &str) {
        if let Err(error) = records::remove_dir(&self.dir_of(name)) {
            tracing::warn!(name, %error, "a shared device's records cannot be removed");
        }
    }

    /// Has the device stopped by one of at most [`STOP_THREADS`] threads; answers whether one
    /// will.
    fn spawn_stop(
        self: &Arc<Self>,
        table: &mut Table,
        name: &str,
        device: Arc<dyn PlaneDevice>,
    ) -> bool {
        table.stops.push_back((name.to_owned(), device));
        if table.stoppers >= STOP_THREADS {
            return true;
        }
        let devices = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("shared-device-stop".to_owned())
            .spawn(move || devices.stop_queued());
        match spawned {
            Ok(_) => table.stoppers += 1,
            Err(error) if table.stoppers == 0 => {
                tracing::warn!(%error, "no thread stops a shared device; it is asked for again");
                table.stops.pop_back();
                return false;
            }
            // Another thread comes to it.
            Err(_) => {}
        }
        true
    }

    /// Stops the devices that wait for it, until none is left.
    fn stop_queued(&self) {
        let _ends = Stopper(self);
        loop {
            let next = {
                let mut table = self.table.lock();
                let next = table.stops.pop_front();
                if next.is_none() {
                    table.stoppers -= 1;
                }
                next
            };
            let Some((name, device)) = next else { return };
            self.stop(&name, device.as_ref());
        }
    }

    /// Stops the leaving instance's device: that it is stopped is recorded first, then the record
    /// by which a new process would take it back goes, then the device.
    fn stop(&self, name: &str, device: &dyn PlaneDevice) {
        let mut is_said = false;
        while let Err(error) = device.begin_stop() {
            if !std::mem::replace(&mut is_said, true) {
                tracing::warn!(
                    name,
                    dev_id = device.dev_id(),
                    %error,
                    "the stop of a shared device cannot begin; it is asked for again"
                );
            }
            std::thread::sleep(RECORD_AGAIN);
            if self.table.lock().phase == Phase::Stopping {
                // The device's record stands, and the next process gives the device up.
                device.leave();
                return;
            }
        }
        if let Err(error) = records::remove(&self.dir_of(name).join(SHARED_DEVICE)) {
            // A new process finds another device by it, or none, and removes it.
            tracing::warn!(name, %error, "a stopped device's record stays");
        }
        let stopped = device.take_down();
        self.remove_dir(name);
        let ended = stopped.map_err(|error| {
            let reason = chain_text(&error);
            tracing::warn!(
                name,
                dev_id = device.dev_id(),
                reason,
                "a shared device cannot be stopped"
            );
            reason
        });
        let instance = self.table.lock().remove(name);
        if let Some(instance) = instance {
            instance.gone.tell(ended);
        }
        self.started.notify_all();
    }

    /// The instance `name`, which nobody uses, goes; answers its end.
    fn end_idle(self: &Arc<Self>, table: &mut Table, name: &str) -> Option<Arc<Gone>> {
        let instance = table.instances.get_mut(name)?;
        instance.idle_since.take()?;
        instance.ends_idle = true;
        let gone = Arc::clone(&instance.gone);
        self.decide(table, name);
        Some(gone)
    }

    /// Ends the idle device of `asked`'s key where the open names other copies than its founder
    /// did: those may be deleted by now.
    fn end_idle_of_other_copies(self: &Arc<Self>, table: &mut Table, asked: &Asked) {
        let Some(name) = table.joinable.get(&asked.key).cloned() else {
            return;
        };
        let is_another = table.instances.get(&name).is_some_and(|instance| {
            let named = asked.source.grants();
            instance.idle_since.is_some() && instance.grants.iter().any(|g| !named.contains(g))
        });
        if is_another {
            self.end_idle(table, &name);
        }
    }

    /// Every device that nobody uses goes; answers their ends.
    pub fn end_all_idle(self: &Arc<Self>) -> Vec<Arc<Gone>> {
        self.end_all_idle_in(&mut self.table.lock())
    }

    fn end_all_idle_in(self: &Arc<Self>, table: &mut Table) -> Vec<Arc<Gone>> {
        let idle = table.idle();
        (idle.iter())
            .filter_map(|name| self.end_idle(table, name))
            .collect()
    }

    /// The devices that stay with nobody using them.
    pub fn idle(&self) -> usize {
        self.table.lock().idle().len()
    }

    /// `member` leaves the instance `name`; answers the instance's end where it goes.
    pub(super) fn leave(self: &Arc<Self>, name: &str, member: u64) -> Option<Arc<Gone>> {
        let mut table = self.table.lock();
        let instance = table.instances.get_mut(name)?;
        instance.leave(member);
        let gone = Arc::clone(&instance.gone);
        let serves = instance.standing == Standing::Presented
            && (instance.device.as_ref()).is_some_and(|device| device.failure().is_none());
        if self.keeps.most > 0 && serves && instance.members.is_empty() {
            instance.idle_since = Some(Instant::now());
        }
        self.decide(&mut table, name);
        let idle = table.idle();
        for name in &idle[..idle.len().saturating_sub(self.keeps.most)] {
            self.end_idle(&mut table, name);
        }
        let is_leaving = table
            .instances
            .get(name)
            .is_none_or(|instance| instance.standing == Standing::Leaving);
        is_leaving.then_some(gone)
    }

    /// The device of the instance `name` while it serves.
    pub(super) fn device(&self, name: &str) -> Option<Arc<dyn PlaneDevice>> {
        let table = self.table.lock();
        let instance = table.instances.get(name)?;
        let serves = instance.standing == Standing::Presented && instance.reason.is_none();
        instance.device.clone().filter(|_| serves)
    }

    /// The record of the instance's first reads, and whether `member` founded it.
    pub(super) fn reads_of(&self, name: &str, member: u64) -> Option<(DeviceReads, bool)> {
        let table = self.table.lock();
        let instance = table.instances.get(name)?;
        Some((instance.reads.clone()?, instance.founder == member))
    }

    /// Ends the instance `name` where its device failed.
    pub(super) fn check_one(self: &Arc<Self>, name: &str) {
        self.check_in(&mut self.table.lock(), name, Instant::now());
    }

    fn check_in(self: &Arc<Self>, table: &mut Table, name: &str, now: Instant) {
        let Some(instance) = table.instances.get_mut(name) else {
            return;
        };
        let device = instance.device.as_ref();
        let reason = match instance.standing {
            Standing::Presented => device
                .and_then(|device| device.failure())
                .map(|why| format!("{DEVICE_FAILED}: {why}")),
            Standing::Starting => instance
                .deadline
                .is_some_and(|deadline| now >= deadline)
                .then(|| "the shared device was not taken back in time".to_owned()),
            Standing::Leaving => {
                if let Some(device) = device.filter(|_| instance.threadless).cloned() {
                    let is_run = self.spawn_stop(table, name, device);
                    if let Some(instance) = table.instances.get_mut(name) {
                        instance.threadless = !is_run;
                    }
                    return;
                }
                None
            }
        };
        let is_idle = instance.idle_since.is_some();
        if let Some(reason) = &reason {
            table.end(name, reason);
        }
        if reason.is_some() || is_idle {
            self.decide(table, name);
        }
    }

    /// Looks at every instance: ends those whose device failed or was not taken back in time.
    pub fn check(self: &Arc<Self>) {
        let mut table = self.table.lock();
        let names: Vec<String> = table.instances.keys().cloned().collect();
        let now = Instant::now();
        for name in names {
            self.check_in(&mut table, &name, now);
        }
    }

    /// Ends the instance `name` for `reason`.
    pub fn end(self: &Arc<Self>, name: &str, reason: &str) {
        let mut table = self.table.lock();
        table.end(name, reason);
        self.decide(&mut table, name);
    }

    /// The process ends: from now on no device is stopped, and none is founded. Those that nobody
    /// uses go now: the next process has no use for them.
    pub fn stopping(self: &Arc<Self>) {
        let mut table = self.table.lock();
        self.end_all_idle_in(&mut table);
        table.phase = Phase::Stopping;
    }

    /// Leaves every device that serves for the next process, once the threads that command the
    /// driver are through, those that stop idle devices among them, or [`LEAVE_RECOVERIES`] is over.
    /// Blocking.
    pub fn leave_devices(&self) {
        let deadline = Instant::now() + LEAVE_RECOVERIES;
        let mut table = self.table.lock();
        let starts = |table: &Table| {
            let mut instances = table.instances.values();
            instances.any(|instance| match instance.standing {
                Standing::Starting => instance.left.is_none(),
                Standing::Leaving => instance.ends_idle,
                Standing::Presented => false,
            })
        };
        while starts(&table) && !self.started.wait_until(&mut table, deadline).timed_out() {}
        let devices: Vec<Arc<dyn PlaneDevice>> = table
            .instances
            .values_mut()
            .filter(|instance| instance.standing == Standing::Presented)
            .filter_map(|instance| instance.device.take())
            .collect();
        drop(table);
        for device in devices {
            device.leave();
        }
    }
}

/// An instance that a gone process left, for [`SharedDevices::take_back`].
#[derive(Debug)]
pub struct LeftInstance {
    pub name: String,
    pub spec: SharedSpec,
    pub record: DeviceRecord,
}

impl SharedDevices {
    /// The process begins to take back what a gone one left: nothing is decided until
    /// [`SharedDevices::end_reopen`].
    pub fn begin_reopen(&self) {
        self.table.lock().phase = Phase::Reopening;
    }

    /// The instances that a gone process left, oldest first, each by its device's record.
    /// Directories that name no device go.
    pub fn left(&self) -> Vec<(String, DeviceRecord)> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        names.sort_unstable_by(|a, b| age_of(a).cmp(age_of(b)));
        let mut left = Vec::with_capacity(names.len());
        for name in names {
            match records::load::<DeviceRecord>(&self.dir_of(&name).join(SHARED_DEVICE)) {
                Loaded::Record(record) => left.push((name, record)),
                // No device was started, or it is one of the started disks.
                Loaded::Absent => self.remove_dir(&name),
                Loaded::OtherMajor(_) | Loaded::Unreadable(_) => {
                    tracing::warn!(name, "a shared device's record cannot be read; it stays");
                }
            }
        }
        left
    }

    /// The device of the instance `name` is gone.
    pub fn is_gone(&self, name: &str) {
        self.remove_dir(name);
    }

    /// Enters the instance `name` of a gone process, its device `left` in hand, to be taken back
    /// until [`RECOVERY_DEADLINE`]; answers what a recovery needs. Where it cannot be taken back
    /// (`refuse` says why, or its specification cannot be read) it ends, and only its stop is
    /// left.
    pub fn enter_left(
        self: &Arc<Self>,
        name: &str,
        record: &DeviceRecord,
        left: Box<dyn LeftDevice>,
        refuse: impl FnOnce(&SharedSpec) -> Option<&'static str>,
    ) -> Option<LeftInstance> {
        let spec = records::load::<SharedSpec>(&self.dir_of(name).join(SHARED_SPEC)).record();
        let mut table = self.table.lock();
        let (key, founder) = match &spec {
            Some(spec) => (spec.key.as_str(), spec.founder),
            None => ("", 0),
        };
        let mut instance = Instance::starting(key, founder);
        instance.taken_back = true;
        instance.grants = (spec.as_ref()).map_or_else(Vec::new, |spec| spec.source.grants());
        instance.presented = Some(Presented {
            record: record.clone(),
            block: left.block_path(),
            part_map: None,
        });
        let refused = match &spec {
            Some(spec) => refuse(spec),
            None => Some("the shared device's specification cannot be read"),
        };
        let spec = match (spec, refused) {
            (Some(spec), None) => spec,
            (_, reason) => {
                let reason = reason.unwrap_or("the shared device is not taken back");
                tracing::warn!(
                    name,
                    dev_id = record.device_id,
                    reason,
                    "a shared device is not taken back"
                );
                instance.standing = Standing::Presented;
                instance.device = Some(Arc::from(left.give_up()));
                table.instances.insert(name.to_owned(), instance);
                table.end(name, reason);
                return None;
            }
        };
        let now = Instant::now();
        instance.deadline = Some(now + RECOVERY_DEADLINE);
        instance.tried_until = Some(now + RECOVERY_WAITS);
        instance.left = Some(left);
        table.instances.insert(name.to_owned(), instance);
        // The oldest of a key is joined, as it was.
        if spec.shares && !table.joinable.contains_key(&spec.key) {
            table.joinable.insert(spec.key.clone(), name.to_owned());
        }
        Some(LeftInstance {
            name: name.to_owned(),
            spec,
            record: record.clone(),
        })
    }

    /// Joins `member` to the instance `name`, which it used in a gone process. Waits for no
    /// recovery: one that fails ends the member.
    pub fn enter(self: &Arc<Self>, name: &str, member: Member) -> Result<Membership> {
        let mut table = self.table.lock();
        let instance = table.instances.get_mut(name).ok_or_else(|| {
            RemoteError::refused(format!("the shared device {name} is gone"), false)
        })?;
        if let Some(reason) = &instance.reason {
            return Err(RemoteError::refused(reason.clone(), false));
        }
        let (Some(presented), false) = (
            instance.presented.clone(),
            instance.standing == Standing::Leaving,
        ) else {
            return Err(RemoteError::refused(
                format!("the shared device {name} serves nobody any more"),
                false,
            ));
        };
        instance.enter(&member);
        Ok(Membership::new(self, name.to_owned(), member, presented))
    }

    /// Takes back the device of the instance `left` on this thread: `prepare` opens what it
    /// serves, `settled` waits for the driver to notice that its server died, and only then is
    /// the driver commanded. A device given up meanwhile is left alone. False where it failed
    /// before any command, for a reason that may pass: the device stays as it is, its members
    /// wait, and it is to be tried again `again` from now.
    pub(super) fn take_back(
        self: &Arc<Self>,
        left: &LeftInstance,
        again: Duration,
        prepare: impl FnOnce(Arc<Served>) -> Result<TakeBack>,
        settled: impl FnOnce() -> Result<()>,
    ) -> bool {
        let founding = Founding {
            devices: self,
            name: &left.name,
            told: false,
        };
        let Some(served) = self.served_of(&left.name) else {
            return true;
        };
        let prepared = prepare(served).and_then(|prepared| {
            if prepared.backing.size() != left.record.size {
                return Err(RemoteError::refused(
                    format!(
                        "device {} serves {} bytes, not the {} its chain holds",
                        left.record.device_id,
                        left.record.size,
                        prepared.backing.size()
                    ),
                    false,
                ));
            }
            settled().map(|()| prepared)
        });
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                // While backings are entered nothing is decided, and the end is all there is to
                // say: the device goes with the last of them.
                founding.given_up();
                let (reason, may_pass) = error.refusal();
                if may_pass && self.waits(&left.name, again) {
                    tracing::warn!(
                        name = left.name,
                        dev_id = left.record.device_id,
                        reason,
                        again_secs = again.as_secs(),
                        "a shared device is not taken back yet: its guests wait"
                    );
                    return false;
                }
                self.end(&left.name, &reason);
                return true;
            }
        };
        let Some(device) = self.command(&left.name) else {
            founding.given_up();
            return true;
        };
        let taken = device.take_back(prepared.backing).map(|device| {
            let presented = Presented {
                record: left.record.clone(),
                block: device.block_path(),
                part_map: prepared.part_map.clone(),
            };
            if let Some((sectors, runtime)) = &prepared.read_ahead {
                device.give_read_ahead(*sectors, &[], runtime);
            }
            let founded = Founded {
                device,
                shape: DeviceShape {
                    queues: left.record.shape.queues,
                    queue_depth: left.record.shape.queue_depth,
                    max_io_bytes: left.record.shape.max_io_bytes,
                },
                size: left.record.size,
                reads: prepared.reads,
                part_map: prepared.part_map,
            };
            (founded, presented)
        });
        founding.through(taken);
        true
    }

    /// Whether the instance `name`, which was not taken back for a reason that may pass, is tried
    /// again `again` from now: its deadline moves behind that try.
    fn waits(&self, name: &str, again: Duration) -> bool {
        let mut table = self.table.lock();
        let next = Instant::now() + again;
        let Some(instance) = (table.instances.get_mut(name)).filter(|i| i.reason.is_none()) else {
            return false;
        };
        let is_tried = instance.tried_until.is_some_and(|until| next < until);
        if is_tried {
            instance.deadline = Some(next + RECOVERY_DEADLINE);
        }
        is_tried
    }

    /// The requests the device of the instance `name` answered under this process; 0 where it is
    /// gone.
    pub fn answered(&self, name: &str) -> u64 {
        self.served_of(name).map_or(0, |served| served.answered())
    }

    fn served_of(&self, name: &str) -> Option<Arc<Served>> {
        let table = self.table.lock();
        table
            .instances
            .get(name)
            .map(|instance| Arc::clone(&instance.served))
    }

    /// The device of the instance `name` for the thread that takes it back now; none where it is
    /// given up, or the process ends.
    fn command(&self, name: &str) -> Option<Box<dyn LeftDevice>> {
        let mut table = self.table.lock();
        if table.phase == Phase::Stopping {
            return None;
        }
        let instance = table.instances.get_mut(name)?;
        instance.left.take_if(|_| instance.reason.is_none())
    }

    /// Every backing of the gone process is entered: what nobody uses goes now, all of it decided
    /// at once. `members_unknown`: some backing could not be read, and no device goes because it
    /// has no member.
    pub fn end_reopen(self: &Arc<Self>, members_unknown: bool) {
        let mut table = self.table.lock();
        if table.phase == Phase::Reopening {
            table.phase = Phase::Serving;
        }
        table.members_unknown = members_unknown;
        let names: Vec<String> = table.instances.keys().cloned().collect();
        for name in names {
            self.decide(&mut table, &name);
        }
    }
}

/// What a device that is taken back serves.
pub(super) struct TakeBack {
    pub(super) backing: Box<dyn BlockBacking>,
    pub(super) reads: Option<DeviceReads>,
    /// A part device's map, which every backing that joins it from now on is given.
    pub(super) part_map: Option<Arc<agentrun_cow::OwnershipMap>>,
    /// The read-ahead it is given once it serves: its 512-byte sectors, and where a later setting
    /// runs.
    pub(super) read_ahead: Option<(u64, Handle)>,
}

impl Founding<'_> {
    /// The device was not taken from the table: it goes from there.
    fn given_up(mut self) {
        self.told = true;
    }
}

fn founding_elsewhere(key: &str, instance: &Instance) -> RemoteError {
    FoundingElsewhereSnafu {
        key: key.to_owned(),
        wait: FoundingWait::new(instance.started.subscribe()),
    }
    .build()
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

/// The directory of the shared devices of `kind` under `run_dir`.
pub fn shared_dir(run_dir: &Path, kind: &str) -> PathBuf {
    run_dir.join(crate::records::shared::SHARED_DIR).join(kind)
}

#[cfg(test)]
#[path = "instances.test.rs"]
mod tests;
