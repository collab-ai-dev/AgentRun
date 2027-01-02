//! The table of backings this process serves: opens, closes, the list, and the reopening of
//! every backing an earlier process left.
//!
//! - A lock for each (kind, sandbox, execution): an open tries it without waiting; held
//!   ("already opening or closing"): refused, retryable. A close waits for it at most 20 s, then
//!   closes what the open or close that held it left: usually nothing.
//! - A backing of the same control incarnation already open: refused, not retryable. One of an
//!   earlier incarnation, or records an ended or unreopenable backing left, is closed first.
//! - Records are written before the backing answers ready; where the answer cannot be written
//!   they are removed.
//! - A close is idempotent; a backing named and since replaced is left alone. It waits 10 s for
//!   the backing's tasks, then abandons them.
//! - Opens, closes and takeovers run on the block-file pool ([`BlockFilePool`]): an open takes
//!   one of its places, makes its records directory at once on its thread (clearing and making it
//!   again only where an earlier open left one), and gives the place back there as its work
//!   ends. Each first open is counted and logged by its steps: its room, its wait for a place,
//!   its time from its connection's accept to its start, its work, its devices' share of that
//!   work, its answer's wait for its task, and its waits for foundings.
//! - A first open whose shared device another open founds now is answered so by the driver: it
//!   lets its place and its records go, waits for that founding's end holding no thread (at most
//!   20 s), and opens again, joining the device by then standing.
//! - At a start every backing with records is given the devices again that its records name
//!   (`devices.json`): memory backings first, then root backings. It waits for none of them: the
//!   driver takes the devices back meanwhile, and one that cannot be taken back ends its
//!   backings, whenever that is known. A record that cannot be read stays; a directory that holds
//!   a specification and names no device is removed.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1 as wire;
use agentrun_ublk::BlockFile;
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::sync::watch;

use super::pool::{BLOCK_FILE_PLACES, BlockFilePool, FOUNDING_PLACES, IDLE_END, OpenPlace};
use super::{
    BackingDriver, BackingEvents, BackingKey, BackingKind, BackingPaths, ExpectedVmm, Liveness,
    OpenContext, ServedBacking, ServedHandle,
};
use crate::clock::unix_millis;
use crate::driver::shared::{FOUNDING_WAIT, FoundingWait};
use crate::error::{IoSnafu, RemoteError, Result, TaskSnafu};
use crate::metrics::METRICS;
use crate::records::backing::{
    BackingDevices, DEVICES, MEMORY_ARMED, MEMORY_DEVICE, MEMORY_ERROR, MEMORY_OWNER,
    MEMORY_PROGRESS, MEMORY_SPEC, MemoryBackingOwner, MemoryBackingSpec, PART_DESCRIPTOR,
    PresentedMemoryDevice, Progress, ROOT_BACKING, ROOT_ERROR, ROOT_OWNER, ROOT_PROGRESS,
    ROOT_SPEC, RootfsBacking, RootfsBackingOwner, RootfsBackingSpec, TakeOver,
};
use crate::records::{self, Loaded, RecordDir, RecordVersion, RecordWaker, RecordWakes};

/// How long a close waits for a backing's tasks before it abandons them.
pub const CLOSE_WAIT: Duration = Duration::from_secs(10);

/// The end of a backing that was closed.
const CLOSED: &str = "closed";

/// How long a close waits for an open or a close of its backing in progress: a close's own
/// waits, for its writer and for its device.
pub const BUSY_WAIT: Duration = Duration::from_secs(20);

/// What the table needs of its process.
#[derive(Clone, Debug)]
pub struct BackingsSettings {
    /// The system directory the records are under.
    pub system_dir: PathBuf,
    /// This process.
    pub pid: i32,
    pub start_time: u64,
    /// The read admission the process writes into each specification.
    pub read_admission: Option<serde_json::Value>,
    /// How often a liveness record is written at most.
    pub liveness_interval: Duration,
}

struct Entry {
    id: u64,
    incarnation: String,
    served: ServedHandle,
    events: BackingEvents,
    liveness: Arc<Liveness>,
    waker: RecordWaker,
    writer: Option<tokio::task::JoinHandle<()>>,
    /// Of a backing that a gone process opened: what writes its end into its records. No
    /// connection of the control process hears of it.
    ending: Option<tokio::task::JoinHandle<()>>,
}

impl Entry {
    /// Ends the liveness writer and waits for its last write, so nothing writes into the
    /// records' directory after this.
    async fn end_writer(&mut self) {
        self.liveness.end();
        if let Some(writer) = self.writer.take() {
            let _ = tokio::time::timeout(CLOSE_WAIT, writer).await;
        }
    }

    /// Waits for the last word of its end, where that is written: nothing writes into the
    /// records' directory after this.
    async fn end_ending(&mut self) {
        if let Some(ending) = self.ending.take() {
            let _ = tokio::time::timeout(CLOSE_WAIT, ending).await;
        }
    }
}

/// What an open answers.
#[derive(Debug)]
pub enum OpenedKind {
    /// A memory backing: its owner record's bytes.
    Memory { owner: Vec<u8> },
    /// A root backing.
    Rootfs,
}

/// An open backing, as its connection holds it.
#[derive(Debug)]
pub struct Opened {
    pub key: BackingKey,
    pub id: u64,
    pub kind: OpenedKind,
    /// The presented device, opened for the control process (a root backing's).
    pub descriptor: Option<BlockFile>,
    /// Records published since the open.
    pub wakes: RecordWakes,
    /// The backing's end.
    pub ended: watch::Receiver<Option<String>>,
    /// The backing.
    pub served: ServedHandle,
}

/// What a start's reopening came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Backings that have their devices again.
    pub reopened: Vec<BackingKey>,
    /// Backings whose device is gone or is not taken back: ended.
    pub ended: Vec<BackingKey>,
    /// Directories removed: a specification with no device behind it.
    pub removed: Vec<BackingKey>,
    /// Directories left as they are: unreadable, another major's, or already ended.
    pub left: Vec<PathBuf>,
}

/// The backings this process serves.
pub struct Backings {
    paths: BackingPaths,
    driver: Arc<dyn BackingDriver>,
    settings: BackingsSettings,
    next_id: AtomicU64,
    entries: Mutex<HashMap<BackingKey, Entry>>,
    busy: Mutex<HashSet<BackingKey>>,
    /// Woken each time a key's lock is let go.
    released: tokio::sync::Notify,
    /// The places of the block-file pool.
    block_files: Arc<tokio::sync::Semaphore>,
    /// The places foundings trade theirs for.
    foundings: Arc<tokio::sync::Semaphore>,
    pool: Arc<BlockFilePool>,
    /// The records of an earlier process that [`Backings::recover`] went through.
    reopened: AtomicU64,
}

/// What a job on the block-file pool answered, and where its time went.
struct Placed<T> {
    value: T,
    /// Waiting for a place.
    waited: Duration,
    /// Working on its thread.
    worked: Duration,
    /// From the work's end to the answer's task running again.
    answered: Duration,
}

/// Where a first open's time went.
#[derive(Debug, Default)]
struct OpenSteps {
    /// From its connection's accept to its start.
    start: Duration,
    room: Duration,
    place: Duration,
    work: Duration,
    device: Duration,
    answer: Duration,
    founding_waits: u32,
    founding_wait: Duration,
}

impl OpenSteps {
    fn add<T>(&mut self, placed: &Placed<T>) {
        self.place += placed.waited;
        self.work += placed.worked;
        self.answer += placed.answered;
    }

    /// Waits for the founding `wait` names, at most [`FOUNDING_WAIT`]: a founding still running
    /// after that refuses the open, retryable.
    async fn wait_founding(&mut self, key: &BackingKey, wait: FoundingWait) -> Result<()> {
        let began = Instant::now();
        let ended = wait.wait(FOUNDING_WAIT).await;
        let waited = began.elapsed();
        self.founding_waits += 1;
        self.founding_wait += waited;
        METRICS.device_found_waits_total.inc();
        METRICS.device_found_wait_micros_total.add(micros(waited));
        if ended {
            return Ok(());
        }
        Err(RemoteError::refused(
            format!(
                "{key}'s device is still being founded by another open after {} s",
                FOUNDING_WAIT.as_secs()
            ),
            true,
        ))
    }

    /// Counts the open and logs its steps.
    fn ended(&self, key: &BackingKey, served: bool) {
        METRICS.backing_opens_total.inc();
        METRICS
            .backing_open_room_micros_total
            .add(micros(self.room));
        METRICS
            .backing_open_wait_micros_total
            .add(micros(self.place));
        METRICS
            .backing_open_work_micros_total
            .add(micros(self.work));
        METRICS
            .backing_open_device_micros_total
            .add(micros(self.device));
        METRICS
            .backing_open_answer_micros_total
            .add(micros(self.answer));
        tracing::debug!(
            %key,
            served,
            start_us = micros(self.start),
            room_us = micros(self.room),
            place_us = micros(self.place),
            work_us = micros(self.work),
            device_us = micros(self.device),
            answer_us = micros(self.answer),
            founding_waits = self.founding_waits,
            founding_wait_us = micros(self.founding_wait),
            "a backing's first open ended"
        );
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

/// The VMM of a pager whose records name none.
const NOBODY: TakeOver = TakeOver {
    pid: 0,
    start_time: 0,
    uid: 0,
};

/// Makes a backing's records directory at once: one an earlier open left is cleared and made
/// again, and a missing parent is made.
fn make_records_dir(dir: &Path) -> Result<()> {
    let made = match std::fs::create_dir(dir) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            records::remove_dir(dir)?;
            std::fs::create_dir(dir)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(dir),
        made => made,
    };
    made.context(IoSnafu {
        what: "create the records' directory",
        path: dir,
    })
}

impl std::fmt::Debug for Backings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Backings")
            .field("paths", &self.paths)
            .field("serving", &self.entries.lock().len())
            .finish_non_exhaustive()
    }
}

struct Busy<'a> {
    table: &'a Backings,
    key: BackingKey,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.table.busy.lock().remove(&self.key);
        self.table.released.notify_waiters();
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn invalid(reason: impl Into<String>) -> RemoteError {
    RemoteError::refused(reason, false)
}

/// Runs `work` on a thread of `pool` once it has one of `places`; see [`Backings::on_block_file`].
async fn run_on_block_file<T: Send + 'static>(
    places: &Arc<tokio::sync::Semaphore>,
    foundings: &Arc<tokio::sync::Semaphore>,
    pool: &Arc<BlockFilePool>,
    work: impl FnOnce(&OpenPlace) -> T + Send + 'static,
) -> Result<Placed<T>> {
    let asked = Instant::now();
    let permit = Arc::clone(places)
        .acquire_owned()
        .await
        .map_err(|_| RemoteError::refused("the block-file pool closed", true))?;
    let waited = asked.elapsed();
    let place = OpenPlace::block_file(permit, Arc::clone(foundings));
    let (sender, receiver) = tokio::sync::oneshot::channel();
    // The pool gives the place back on its thread once it counts that thread idle.
    pool.run(Box::new(move || {
        let began = Instant::now();
        let value = work(&place);
        let worked = began.elapsed();
        let _ = sender.send((value, worked, Instant::now()));
        place
    }))
    .map_err(|error| RemoteError::refused(format!("no block-file thread: {error}"), true))?;
    let (value, worked, ended) = receiver
        .await
        .map_err(|_| RemoteError::refused("a block-file job ended without its answer", true))?;
    Ok(Placed {
        value,
        waited,
        worked,
        answered: ended.elapsed(),
    })
}

impl Backings {
    /// A table serving through `driver`.
    pub fn new(driver: Arc<dyn BackingDriver>, settings: BackingsSettings) -> Arc<Self> {
        Arc::new(Backings {
            paths: BackingPaths::new(&settings.system_dir),
            driver,
            next_id: AtomicU64::new(unix_millis().saturating_mul(1024)),
            settings,
            entries: Mutex::new(HashMap::new()),
            busy: Mutex::new(HashSet::new()),
            released: tokio::sync::Notify::new(),
            block_files: Arc::new(tokio::sync::Semaphore::new(BLOCK_FILE_PLACES)),
            foundings: Arc::new(tokio::sync::Semaphore::new(FOUNDING_PLACES)),
            pool: BlockFilePool::new("remote-block-file", IDLE_END),
            reopened: AtomicU64::new(0),
        })
    }

    /// Runs `work` on a thread of the block-file pool, outside every runtime, once it has a
    /// place: an open reads its chain through a broker, which blocks such a thread on the
    /// serving runtime, and a device's start and stop wait for the kernel. The place goes back
    /// on that thread as the work ends, not when this task next runs.
    async fn on_block_file<T: Send + 'static>(
        &self,
        work: impl FnOnce(&OpenPlace) -> T + Send + 'static,
    ) -> Result<Placed<T>> {
        run_on_block_file(&self.block_files, &self.foundings, &self.pool, work).await
    }

    /// Closes `served` on a block-file thread in a task of its own: the member leaves its
    /// device whoever waits for the answer, also where the close waits long for its place and
    /// the caller is gone by then.
    fn close_apart(
        &self,
        served: Box<dyn ServedBacking>,
    ) -> tokio::task::JoinHandle<Result<Placed<Result<()>>>> {
        let (places, foundings, pool) = (
            Arc::clone(&self.block_files),
            Arc::clone(&self.foundings),
            Arc::clone(&self.pool),
        );
        tokio::spawn(async move {
            run_on_block_file(&places, &foundings, &pool, move |_| served.close()).await
        })
    }

    /// The block-file pool.
    pub fn block_file_pool(&self) -> &Arc<BlockFilePool> {
        &self.pool
    }

    /// Where the records are.
    pub fn paths(&self) -> &BackingPaths {
        &self.paths
    }

    /// The driver.
    pub fn driver(&self) -> &Arc<dyn BackingDriver> {
        &self.driver
    }

    /// How many of an earlier process's backings were gone through: it moves while they are
    /// reopened.
    pub fn reopened(&self) -> u64 {
        self.reopened.load(Ordering::Relaxed)
    }

    /// Backings served now.
    pub fn serving(&self) -> usize {
        self.entries.lock().len()
    }

    fn take_busy(&self, key: &BackingKey) -> Option<Busy<'_>> {
        self.busy.lock().insert(key.clone()).then(|| Busy {
            table: self,
            key: key.clone(),
        })
    }

    fn try_busy(&self, key: &BackingKey) -> Result<Busy<'_>> {
        self.take_busy(key).ok_or_else(|| {
            RemoteError::refused(format!("{key} is already opening or closing"), true)
        })
    }

    /// Takes `key`'s lock once the open or close that holds it lets it go, waiting at most
    /// [`BUSY_WAIT`].
    async fn wait_busy(&self, key: &BackingKey) -> Result<Busy<'_>> {
        let deadline = tokio::time::Instant::now() + BUSY_WAIT;
        loop {
            let mut released = std::pin::pin!(self.released.notified());
            // Registered before the try, so a release between the two is not lost.
            released.as_mut().enable();
            if let Some(busy) = self.take_busy(key) {
                return Ok(busy);
            }
            if tokio::time::timeout_at(deadline, released).await.is_err() {
                return Err(RemoteError::refused(
                    format!(
                        "{key} is still opening or closing after {} s",
                        BUSY_WAIT.as_secs()
                    ),
                    true,
                ));
            }
        }
    }

    fn mint_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::AcqRel)
    }

    /// Mints no ID at or below `id` from now on (a reopened backing keeps its own).
    fn reserve_past(&self, id: u64) {
        self.next_id
            .fetch_max(id.saturating_add(1), Ordering::AcqRel);
    }

    fn check_dir(&self, key: &BackingKey, state_dir: &Path) -> Result<PathBuf> {
        let dir = self.paths.dir(key);
        if state_dir != dir {
            return Err(invalid(format!(
                "the state directory {} is not {}",
                state_dir.display(),
                dir.display()
            )));
        }
        Ok(dir)
    }

    /// Opens a memory backing from its specification's bytes.
    pub async fn open_memory(self: &Arc<Self>, spec: &[u8]) -> Result<Opened> {
        self.open_memory_accepted(spec, Instant::now()).await
    }

    /// Opens a memory backing from its specification's bytes, asked on a connection accepted at
    /// `accepted`.
    pub async fn open_memory_accepted(
        self: &Arc<Self>,
        spec: &[u8],
        accepted: Instant,
    ) -> Result<Opened> {
        let started = Instant::now();
        let mut steps = OpenSteps {
            start: started.saturating_duration_since(accepted),
            ..OpenSteps::default()
        };
        let mut spec: MemoryBackingSpec = serde_json::from_slice(spec)
            .map_err(|e| invalid(format!("an undecodable memory specification: {e}")))?;
        let key = BackingKey {
            kind: BackingKind::Memory,
            sandbox: spec.sandbox,
            execution: spec.execution,
        };
        let dir = self.check_dir(&key, &spec.state_dir)?;
        if spec.listener_path.parent() != Some(dir.as_path()) {
            return Err(invalid(
                "the listener is not directly inside the state directory",
            ));
        }
        if spec.take_over.is_some() {
            return Err(invalid("a first open carries no takeover"));
        }
        spec.version = RecordVersion::CURRENT;
        spec.read_admission = self.settings.read_admission.clone();
        let busy = self.try_busy(&key)?;
        self.make_room(&busy, &spec.incarnation).await?;
        steps.room = started.elapsed();
        let id = self.mint_id();
        let (served, owner, records, events, liveness, waker) = loop {
            let (records, liveness, events, waker) = self.prepare(&dir);
            let this = Arc::clone(self);
            let job = {
                let (records, liveness, events) =
                    (records.clone(), Arc::clone(&liveness), events.clone());
                let (spec, dir) = (spec.clone(), dir.clone());
                move |place: &OpenPlace| {
                    let opened = make_records_dir(&dir).and_then(|()| {
                        records.write(MEMORY_SPEC, &spec)?;
                        let began = Instant::now();
                        let served = this.driver.open_memory(
                            &spec,
                            OpenContext {
                                backing: id,
                                records: records.clone(),
                                liveness,
                                events,
                                resume: None,
                                place: place.clone(),
                            },
                        )?;
                        let device = began.elapsed();
                        match this.write_memory_records(&records, &spec, id, served.as_ref()) {
                            Ok(owner) => Ok((served, owner, device)),
                            Err(error) => {
                                let _ = served.close();
                                Err(error)
                            }
                        }
                    });
                    // An open that serves nothing lets its records go on its own thread.
                    if opened.is_err() {
                        let _ = records::remove_dir(&dir);
                    }
                    opened
                }
            };
            let placed = self.on_block_file(job).await?;
            steps.add(&placed);
            match placed.value {
                Ok((served, owner, device)) => {
                    steps.device += device;
                    break (served, owner, records, events, liveness, waker);
                }
                Err(RemoteError::FoundingElsewhere { wait, .. }) => {
                    if let Err(error) = steps.wait_founding(&key, wait).await {
                        steps.ended(&key, false);
                        return Err(error);
                    }
                }
                Err(error) => {
                    steps.ended(&key, false);
                    return Err(error);
                }
            }
        };
        steps.ended(&key, true);
        let ending = Ending::Memory {
            records,
            owner: owner.clone(),
        };
        let owner = serde_json::to_vec(&owner).context(crate::error::JsonSnafu {
            what: "a memory backing's owner",
        })?;
        Ok(self.register(
            key,
            id,
            spec.incarnation,
            served,
            events,
            liveness,
            waker,
            dir.join(MEMORY_PROGRESS),
            OpenedKind::Memory { owner },
            ending,
        ))
    }

    /// Opens a root backing from its specification's bytes.
    pub async fn open_rootfs(self: &Arc<Self>, spec: &[u8]) -> Result<Opened> {
        self.open_rootfs_accepted(spec, Instant::now()).await
    }

    /// Opens a root backing from its specification's bytes, asked on a connection accepted at
    /// `accepted`.
    pub async fn open_rootfs_accepted(
        self: &Arc<Self>,
        spec: &[u8],
        accepted: Instant,
    ) -> Result<Opened> {
        let started = Instant::now();
        let mut steps = OpenSteps {
            start: started.saturating_duration_since(accepted),
            ..OpenSteps::default()
        };
        let mut spec: RootfsBackingSpec = serde_json::from_slice(spec)
            .map_err(|e| invalid(format!("an undecodable root specification: {e}")))?;
        let key = BackingKey {
            kind: BackingKind::Rootfs,
            sandbox: spec.sandbox,
            execution: spec.execution,
        };
        let dir = self.paths.dir(&key);
        if spec.owner_path.parent() != Some(dir.as_path()) {
            return Err(invalid(format!(
                "the owner path {} is not directly inside {}",
                spec.owner_path.display(),
                dir.display()
            )));
        }
        spec.version = RecordVersion::CURRENT;
        spec.read_admission = self.settings.read_admission.clone();
        let busy = self.try_busy(&key)?;
        self.make_room(&busy, &spec.incarnation).await?;
        steps.room = started.elapsed();
        let id = self.mint_id();
        let (served, descriptor, ending, events, liveness, waker) = loop {
            let (records, liveness, events, waker) = self.prepare(&dir);
            let this = Arc::clone(self);
            let job = {
                let (records, liveness, events) =
                    (records.clone(), Arc::clone(&liveness), events.clone());
                let (spec, dir) = (spec.clone(), dir.clone());
                move |place: &OpenPlace| {
                    let opened = make_records_dir(&dir).and_then(|()| {
                        records.write(ROOT_SPEC, &spec)?;
                        records.write(
                            ROOT_BACKING,
                            &RootfsBacking {
                                version: RecordVersion::CURRENT,
                                backing: id,
                                pid: this.settings.pid,
                                start_time: this.settings.start_time,
                                sandbox: spec.sandbox,
                                execution: spec.execution,
                                incarnation: spec.incarnation.clone(),
                                ended: false,
                            },
                        )?;
                        let began = Instant::now();
                        let served = this.driver.open_rootfs(
                            &spec,
                            OpenContext {
                                backing: id,
                                records: records.clone(),
                                liveness,
                                events,
                                resume: None,
                                place: place.clone(),
                            },
                        )?;
                        let device = began.elapsed();
                        let written = this
                            .write_root_records(&records, &spec, id, served.as_ref())
                            .and_then(|ending| Ok((served.descriptor()?, ending)));
                        match written {
                            Ok((descriptor, ending)) => Ok((served, descriptor, ending, device)),
                            Err(error) => {
                                let _ = served.close();
                                Err(error)
                            }
                        }
                    });
                    if opened.is_err() {
                        let _ = records::remove_dir(&dir);
                    }
                    opened
                }
            };
            let placed = self.on_block_file(job).await?;
            steps.add(&placed);
            match placed.value {
                Ok((served, descriptor, ending, device)) => {
                    steps.device += device;
                    break (served, descriptor, ending, events, liveness, waker);
                }
                Err(RemoteError::FoundingElsewhere { wait, .. }) => {
                    if let Err(error) = steps.wait_founding(&key, wait).await {
                        steps.ended(&key, false);
                        return Err(error);
                    }
                }
                Err(error) => {
                    steps.ended(&key, false);
                    return Err(error);
                }
            }
        };
        steps.ended(&key, true);
        let mut opened = self.register(
            key,
            id,
            spec.incarnation,
            served,
            events,
            liveness,
            waker,
            dir.join(ROOT_PROGRESS),
            OpenedKind::Rootfs,
            ending,
        );
        opened.descriptor = descriptor;
        Ok(opened)
    }

    /// Closes what stands in an open's way: a backing of an earlier incarnation, or one that
    /// ended, or records left with no backing. A live backing of the same incarnation refuses
    /// the open.
    async fn make_room(&self, busy: &Busy<'_>, incarnation: &str) -> Result<()> {
        let key = &busy.key;
        let existing = self
            .entries
            .lock()
            .get(key)
            .map(|e| (e.incarnation.clone(), e.events.ended().is_some()));
        match existing {
            Some((held, false)) if held == incarnation => Err(invalid(format!(
                "{key} is already open for this control incarnation"
            ))),
            Some(_) => self.close_entry(busy).await,
            // Records an earlier open left are cleared by this open's own thread, where its
            // directory's make finds them.
            None => Ok(()),
        }
    }

    /// The parts of a backing whose records go into `dir`, which its open makes on its thread.
    fn prepare(&self, dir: &Path) -> (RecordDir, Arc<Liveness>, BackingEvents, RecordWaker) {
        let (waker, _) = RecordWaker::new();
        let (events, _) = BackingEvents::new();
        (
            RecordDir::new(dir.to_path_buf(), waker.clone()),
            Liveness::new(),
            events,
            waker,
        )
    }

    fn write_memory_records(
        &self,
        records: &RecordDir,
        spec: &MemoryBackingSpec,
        id: u64,
        served: &dyn ServedBacking,
    ) -> Result<MemoryBackingOwner> {
        if let Some(device) = served.device() {
            records.write(DEVICES, &served.devices())?;
            if let (Some(part), Some(map)) = (
                spec.device.as_ref().and_then(|d| d.part.as_ref()),
                device.part_map.as_deref(),
            ) {
                write_part_descriptor(records, spec, part, map, device.base_device.is_some())?;
            }
            records.publish(
                MEMORY_DEVICE,
                &PresentedMemoryDevice {
                    version: RecordVersion::CURRENT,
                    backing: id,
                    device_id: device.record.device_id,
                    block_device: device.block_device,
                    part: spec.device.as_ref().and_then(|d| d.part.clone()),
                    // The base the opener maps, or the device of the generations below the part
                    // that the part's device presents.
                    base: spec
                        .device
                        .as_ref()
                        .and_then(|d| d.base.clone())
                        .or_else(|| device.base_device.clone()),
                },
            )?;
        }
        let owner = MemoryBackingOwner {
            version: RecordVersion::CURRENT,
            backing: id,
            pid: self.settings.pid,
            start_time: self.settings.start_time,
            sandbox: spec.sandbox,
            execution: spec.execution,
            incarnation: spec.incarnation.clone(),
            listener_path: spec.listener_path.clone(),
            ended: false,
        };
        records.write(MEMORY_OWNER, &owner)?;
        Ok(owner)
    }

    fn write_root_records(
        &self,
        records: &RecordDir,
        spec: &RootfsBackingSpec,
        id: u64,
        served: &dyn ServedBacking,
    ) -> Result<Ending> {
        let device = served
            .device()
            .ok_or_else(|| RemoteError::refused("a root backing presents no device", true))?;
        records.write(DEVICES, &served.devices())?;
        let lowers = served.lowers();
        let owner = RootfsBackingOwner {
            version: RecordVersion::CURRENT,
            backing: id,
            pid: self.settings.pid,
            start_time: self.settings.start_time,
            sandbox: spec.sandbox,
            execution: spec.execution,
            incarnation: spec.incarnation.clone(),
            ended: false,
            device_id: device.record.device_id,
            block_device: device.block_device.clone(),
            base: device.block_device,
            lower_bases: lowers.iter().map(|(_, path)| path.clone()).collect(),
            lower_devices: lowers.iter().map(|(id, _)| *id).collect(),
        };
        let name = spec.owner_path.file_name().map_or_else(
            || ROOT_OWNER.to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        records.write(&name, &owner)?;
        Ok(Ending::Root {
            records: records.clone(),
            owner_name: name,
            owner,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn register(
        &self,
        key: BackingKey,
        id: u64,
        incarnation: String,
        served: Box<dyn ServedBacking>,
        events: BackingEvents,
        liveness: Arc<Liveness>,
        waker: RecordWaker,
        progress: PathBuf,
        kind: OpenedKind,
        ending: Ending,
    ) -> Opened {
        let served: ServedHandle = Arc::new(Mutex::new(Some(served)));
        let writer = tokio::spawn(
            Arc::clone(&liveness).write_loop(progress, self.settings.liveness_interval),
        );
        let ending = tokio::spawn(ending.write_at_end(events.subscribe()));
        let opened = Opened {
            key: key.clone(),
            id,
            kind,
            descriptor: None,
            wakes: waker.subscribe(),
            ended: events.subscribe(),
            served: Arc::clone(&served),
        };
        self.entries.lock().insert(
            key,
            Entry {
                id,
                incarnation,
                served,
                events,
                liveness,
                waker,
                writer: Some(writer),
                ending: Some(ending),
            },
        );
        opened
    }

    /// Takes back an open whose answer could not be written: the backing closes and its
    /// records go, as with a close: a later open of the key finds them gone, not going.
    pub async fn abandon(&self, key: &BackingKey, id: u64) {
        if let Err(error) = self.close(key, Some(id)).await {
            tracing::warn!(%key, %error, "an unanswered open was not closed");
        }
    }

    /// Closes `key`'s backing, the one named `backing` where given. An open or a close of it in
    /// progress is waited for first, and the close then closes what that left: usually nothing.
    pub async fn close(&self, key: &BackingKey, backing: Option<u64>) -> Result<()> {
        let busy = self.wait_busy(key).await?;
        let current = self.entries.lock().get(key).map(|e| e.id);
        match (current, backing) {
            (Some(id), Some(named)) if id != named => Ok(()),
            (Some(_), _) => self.close_entry(&busy).await,
            (None, _) => {
                let dir = self.paths.dir(key);
                tokio::task::spawn_blocking(move || records::remove_dir(&dir))
                    .await
                    .context(TaskSnafu)?
            }
        }
    }

    /// Closes the backing of the key that `busy` holds, to the end of its records.
    async fn close_entry(&self, busy: &Busy<'_>) -> Result<()> {
        let key = &busy.key;
        let Some(mut entry) = self.entries.lock().remove(key) else {
            return Ok(());
        };
        let begun = tokio::time::Instant::now();
        entry.events.end(CLOSED);
        entry.end_writer().await;
        entry.end_ending().await;
        let writer = begun.elapsed();
        let served = entry.served.lock().take();
        if let Some(served) = served {
            // A close is never dropped: a member that does not leave keeps its device for good.
            // Its records go once it ended.
            let mut closing = self.close_apart(served);
            let closed = match tokio::time::timeout(CLOSE_WAIT, &mut closing).await {
                Ok(closed) => closed,
                Err(_) => {
                    tracing::warn!(%key, "a backing's close did not end in 10 s; it is waited for");
                    closing.await
                }
            };
            match closed {
                Ok(Ok(Placed { value: Ok(()), .. })) => {}
                Ok(Ok(Placed {
                    value: Err(error), ..
                })) => {
                    tracing::warn!(%key, %error, "a backing's close failed");
                }
                Ok(Err(error)) => tracing::warn!(%key, %error, "a backing's close did not run"),
                Err(error) => tracing::warn!(%key, %error, "a backing's close ended its task"),
            }
        }
        let device = begun.elapsed().saturating_sub(writer);
        let dir = self.paths.dir(key);
        let removed = tokio::task::spawn_blocking(move || records::remove_dir(&dir))
            .await
            .context(TaskSnafu)?;
        tracing::debug!(
            %key,
            writer_ms = millis(writer),
            device_ms = millis(device),
            took_ms = millis(begun.elapsed()),
            "a backing is closed"
        );
        removed
    }

    /// Hands `vmm` to the backing.
    pub fn expect_vmm(&self, served: &ServedHandle, vmm: ExpectedVmm) -> Result<()> {
        match served.lock().as_ref() {
            Some(served) => served.expect_vmm(vmm),
            None => Err(RemoteError::refused("the backing ended", false)),
        }
    }

    /// Publishes the read record of the backing of `kind` serving `sandbox`'s `execution`;
    /// whether one serves it.
    pub async fn flush_reads(
        &self,
        kind: BackingKind,
        sandbox: agentrun_identity::SandboxId,
        execution: u64,
    ) -> Result<bool> {
        let key = BackingKey {
            kind,
            sandbox,
            execution,
        };
        let Some(served) = self.entries.lock().get(&key).map(|e| Arc::clone(&e.served)) else {
            return Ok(false);
        };
        tokio::task::spawn_blocking(move || match served.lock().as_ref() {
            Some(served) => served.flush_reads().map(|()| true),
            None => Ok(false),
        })
        .await
        .context(TaskSnafu)?
    }

    /// Every backing with records, as `List` answers it. A backing whose records name no backing
    /// this process serves ended, unless an open or a close of its key runs: an open writes its
    /// records before it serves, and a backing whose open runs has not ended.
    ///
    /// It is asked each second. What this process serves, it knows without a look at the records,
    /// whose specifications hold whole chain documents.
    pub fn list(&self) -> Vec<wire::BackingSummary> {
        let mut out = Vec::new();
        for kind in [BackingKind::Memory, BackingKind::Rootfs] {
            for (key, dir) in self.record_dirs(kind) {
                let summary = self.served_summary(&key).or_else(|| {
                    let read = match kind {
                        BackingKind::Memory => summarize_memory(&dir),
                        BackingKind::Rootfs => summarize_root(&dir),
                    };
                    // One whose open ended meanwhile is served by now.
                    self.served_summary(&key).or(read)
                });
                let unread = summary.is_none();
                // No run may stand on what no record tells and nobody opens or closes.
                if unread && (self.is_busy(&key) || !dir.is_dir()) {
                    continue;
                }
                let (incarnation, id, ended) = summary.unwrap_or_default();
                let since = match self.end_of(&key, id) {
                    Some(_) if unread => {
                        Some(format!("its records in {} cannot be read", dir.display()))
                    }
                    since => since,
                };
                let recorded = || ended.then(|| "its records say so".to_owned());
                let end_reason = since.or_else(recorded);
                let ended = end_reason.is_some();
                let devices = if ended {
                    Vec::new()
                } else {
                    self.progress_of(&key, id)
                };
                out.push(wire::BackingSummary {
                    kind: match kind {
                        BackingKind::Memory => wire::BackingKind::Memory,
                        BackingKind::Rootfs => wire::BackingKind::Rootfs,
                    } as i32,
                    sandbox: key.sandbox.to_string(),
                    execution: key.execution,
                    incarnation,
                    backing: id,
                    ended,
                    devices,
                    end_reason: end_reason.unwrap_or_default(),
                });
            }
        }
        out
    }

    /// The backing of `key` that this process serves, as [`summarize_memory`] answers one, where
    /// no open or close of the key runs: such a one may be about to replace it.
    fn served_summary(&self, key: &BackingKey) -> Option<(String, u64, bool)> {
        if self.is_busy(key) {
            return None;
        }
        let entries = self.entries.lock();
        let entry = entries.get(key)?;
        Some((entry.incarnation.clone(), entry.id, false))
    }

    /// Whether an open or a close of `key` runs.
    fn is_busy(&self, key: &BackingKey) -> bool {
        self.busy.lock().contains(key)
    }

    /// The devices backing `id` of `key` reads through and the requests each answered, where it
    /// is the one served.
    fn progress_of(&self, key: &BackingKey, id: u64) -> Vec<wire::DeviceProgress> {
        let served = self
            .entries
            .lock()
            .get(key)
            .filter(|entry| entry.id == id)
            .map(|entry| Arc::clone(&entry.served));
        let progress = served.and_then(|served| served.lock().as_ref().map(|s| s.progress()));
        progress.unwrap_or_default()
    }

    /// Why backing `id` of `key`, whose records were read, ended, if it did. The key's lock is looked
    /// at before the served backings: an open serves its backing before it lets the lock go, so
    /// an open that runs is never missed by both looks. Records that name no backing yet (0)
    /// ended unless an open of the key runs: no served backing has that number.
    fn end_of(&self, key: &BackingKey, id: u64) -> Option<String> {
        if self.is_busy(key) {
            return None;
        }
        match self.entries.lock().get(key) {
            Some(entry) if entry.id == id => entry.events.ended(),
            _ => Some("no backing of this process has its records".to_owned()),
        }
    }

    fn record_dirs(&self, kind: BackingKind) -> Vec<(BackingKey, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(self.paths.kind_dir(kind)) else {
            return Vec::new();
        };
        let mut dirs: Vec<(BackingKey, PathBuf)> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| {
                let name = e.file_name();
                let key = BackingKey::parse_dir(kind, name.to_str()?)?;
                Some((key, e.path()))
            })
            .collect();
        dirs.sort();
        dirs
    }

    /// Gives every backing that an earlier process left its devices again: memory backings, then
    /// root backings. Answers before the devices are taken back.
    pub async fn recover(self: &Arc<Self>) -> Recovered {
        let driver = Arc::clone(&self.driver);
        if tokio::task::spawn_blocking(move || driver.begin_reopen())
            .await
            .is_err()
        {
            tracing::warn!("the look for a gone process's devices panicked");
        }
        let mut recovered = Recovered::default();
        let mut members_unknown = false;
        for kind in [BackingKind::Memory, BackingKind::Rootfs] {
            for (key, dir) in self.record_dirs(kind) {
                if self.entries.lock().contains_key(&key) {
                    continue;
                }
                let this = Arc::clone(self);
                let found = {
                    let key = key.clone();
                    let dir = dir.clone();
                    self.on_block_file(move |place| this.reopen(&key, &dir, place))
                        .await
                        .map(|placed| placed.value)
                };
                self.reopened.fetch_add(1, Ordering::Relaxed);
                match found {
                    Ok(Reopen::Served(served)) => {
                        let (mut entry, progress, ending) = *served;
                        let liveness = Arc::clone(&entry.liveness);
                        entry.writer = Some(tokio::spawn(
                            liveness.write_loop(progress, self.settings.liveness_interval),
                        ));
                        entry.ending =
                            Some(tokio::spawn(ending.write_at_end(entry.events.subscribe())));
                        self.entries.lock().insert(key.clone(), entry);
                        recovered.reopened.push(key);
                    }
                    Ok(Reopen::Ended(reason)) => {
                        tracing::warn!(%key, %reason, "a backing does not get its devices again; it ended");
                        recovered.ended.push(key);
                    }
                    Ok(Reopen::Removed) => recovered.removed.push(key),
                    Ok(Reopen::Left) => recovered.left.push(dir),
                    Ok(Reopen::Unread) => {
                        tracing::warn!(%key, "a backing's records cannot be read; the devices of the last process that nobody uses stay");
                        members_unknown = true;
                        recovered.left.push(dir);
                    }
                    Err(error) => {
                        tracing::warn!(%key, %error, "a backing's reopening panicked");
                        members_unknown = true;
                        recovered.left.push(dir);
                    }
                }
            }
        }
        self.driver.end_reopen(members_unknown);
        recovered
    }

    fn reopen(&self, key: &BackingKey, dir: &Path, place: &OpenPlace) -> Reopen {
        match key.kind {
            BackingKind::Memory => self.reopen_memory(dir, place),
            BackingKind::Rootfs => self.reopen_root(dir, place),
        }
    }

    fn reopen_memory(&self, dir: &Path, place: &OpenPlace) -> Reopen {
        let mut spec = match records::load::<MemoryBackingSpec>(&dir.join(MEMORY_SPEC)) {
            Loaded::Record(spec) => spec,
            Loaded::Absent => return Reopen::Left,
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => return unread(dir, MEMORY_OWNER),
        };
        let owner = match records::load::<MemoryBackingOwner>(&dir.join(MEMORY_OWNER)) {
            Loaded::Record(owner) => owner,
            Loaded::Absent => return remove(dir),
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => return unread(dir, MEMORY_OWNER),
        };
        if owner.ended {
            return Reopen::Left;
        }
        let devices = match records::load::<BackingDevices>(&dir.join(DEVICES)) {
            Loaded::Record(devices) => Some(devices),
            Loaded::Absent => None,
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => return unread(dir, MEMORY_OWNER),
        };
        match (&spec.device, &devices) {
            (Some(_), None) => return remove(dir),
            (Some(_), Some(_)) => {}
            (None, _) => {
                // No guest ran before its pager was armed.
                if !dir.join(MEMORY_ARMED).exists() {
                    return remove(dir);
                }
                // One whose VMM no record names is refused as it is opened.
                let vmm = agentrun_pager::Records::in_dir(dir).vmm();
                spec.take_over = Some(vmm.map_or(NOBODY, |vmm| TakeOver {
                    pid: vmm.pid,
                    start_time: vmm.start_time,
                    uid: vmm.uid,
                }));
            }
        }
        let progress = dir.join(MEMORY_PROGRESS);
        let (records, liveness, events, waker) = self.reopen_parts(dir, &progress);
        let id = owner.backing;
        self.reserve_past(id);
        let served = self.driver.open_memory(
            &spec,
            OpenContext {
                backing: id,
                records: records.clone(),
                liveness: Arc::clone(&liveness),
                events: events.clone(),
                resume: devices,
                place: place.clone(),
            },
        );
        let served = match served {
            Ok(served) => served,
            Err(error) => {
                let reason = crate::error::chain_text(&error);
                Ending::Memory { records, owner }.write(&reason);
                return Reopen::Ended(reason);
            }
        };
        let owner = MemoryBackingOwner {
            pid: self.settings.pid,
            start_time: self.settings.start_time,
            ..owner
        };
        // Its guest has its device: a record that still names the gone process ends no guest.
        if let Err(error) = records.write(MEMORY_OWNER, &owner) {
            tracing::warn!(dir = %dir.display(), %error, "a backing's records still name the process before");
        }
        Reopen::Served(Box::new((
            Entry {
                id,
                incarnation: owner.incarnation.clone(),
                served: Arc::new(Mutex::new(Some(served))),
                events,
                liveness,
                waker,
                writer: None,
                ending: None,
            },
            progress,
            Ending::Memory { records, owner },
        )))
    }

    fn reopen_root(&self, dir: &Path, place: &OpenPlace) -> Reopen {
        let spec = match records::load::<RootfsBackingSpec>(&dir.join(ROOT_SPEC)) {
            Loaded::Record(spec) => spec,
            Loaded::Absent => return Reopen::Left,
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => return unread(dir, ROOT_OWNER),
        };
        let owner_name = spec.owner_path.file_name().map_or_else(
            || ROOT_OWNER.to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let devices = match records::load::<BackingDevices>(&dir.join(DEVICES)) {
            Loaded::Record(devices) => devices,
            Loaded::Absent => return remove(dir),
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => return unread(dir, ROOT_OWNER),
        };
        let owner = match records::load::<RootfsBackingOwner>(&dir.join(&owner_name)) {
            Loaded::Record(owner) => owner,
            Loaded::Absent => return remove(dir),
            Loaded::OtherMajor(_) | Loaded::Unreadable(_) => return unread(dir, ROOT_OWNER),
        };
        if owner.ended {
            return Reopen::Left;
        }
        let progress = dir.join(ROOT_PROGRESS);
        let (records, liveness, events, waker) = self.reopen_parts(dir, &progress);
        let id = owner.backing;
        self.reserve_past(id);
        let served = self.driver.open_rootfs(
            &spec,
            OpenContext {
                backing: id,
                records: records.clone(),
                liveness: Arc::clone(&liveness),
                events: events.clone(),
                resume: Some(devices),
                place: place.clone(),
            },
        );
        let served = match served {
            Ok(served) => served,
            Err(error) => {
                let reason = crate::error::chain_text(&error);
                let ending = Ending::Root {
                    records,
                    owner_name,
                    owner,
                };
                ending.write(&reason);
                return Reopen::Ended(reason);
            }
        };
        let backing = RootfsBacking {
            version: RecordVersion::CURRENT,
            backing: id,
            pid: self.settings.pid,
            start_time: self.settings.start_time,
            sandbox: owner.sandbox,
            execution: owner.execution,
            incarnation: owner.incarnation.clone(),
            ended: false,
        };
        let owner = RootfsBackingOwner {
            pid: self.settings.pid,
            start_time: self.settings.start_time,
            ..owner
        };
        let written = records
            .write(ROOT_BACKING, &backing)
            .and_then(|()| records.write(&owner_name, &owner));
        if let Err(error) = written {
            tracing::warn!(dir = %dir.display(), %error, "a backing's records still name the process before");
        }
        Reopen::Served(Box::new((
            Entry {
                id,
                incarnation: owner.incarnation.clone(),
                served: Arc::new(Mutex::new(Some(served))),
                events,
                liveness,
                waker,
                writer: None,
                ending: None,
            },
            progress,
            Ending::Root {
                records,
                owner_name,
                owner,
            },
        )))
    }

    fn reopen_parts(
        &self,
        dir: &Path,
        progress: &Path,
    ) -> (RecordDir, Arc<Liveness>, BackingEvents, RecordWaker) {
        let (waker, _) = RecordWaker::new();
        let (events, _) = BackingEvents::new();
        let count = records::load::<Progress>(progress)
            .record()
            .map_or(0, |p| p.count);
        (
            RecordDir::new(dir.to_path_buf(), waker.clone()),
            Liveness::starting_at(count),
            events,
            waker,
        )
    }

    /// The process stops: every backing stops serving, all at once, and their devices are left
    /// for the next process. The records stay.
    pub async fn leave_all(self: &Arc<Self>) {
        self.driver.stopping();
        let entries: Vec<(BackingKey, Entry)> = self.entries.lock().drain().collect();
        let mut leaving = tokio::task::JoinSet::new();
        for (key, mut entry) in entries {
            leaving.spawn(async move {
                if let Some(ending) = entry.ending.take() {
                    ending.abort();
                }
                entry.end_writer().await;
                // Nothing here waits for a device: the driver leaves them all at the end.
                match entry.served.lock().take() {
                    Some(served) => served.leave(),
                    None => tracing::debug!(%key, "a backing was closed as the process stops"),
                }
            });
        }
        while leaving.join_next().await.is_some() {}
        let driver = Arc::clone(&self.driver);
        if tokio::task::spawn_blocking(move || driver.leave_devices())
            .await
            .is_err()
        {
            tracing::warn!("the devices were not left for the next process");
        }
    }

    /// The handle of `key`'s backing, if one is served.
    pub fn served(&self, key: &BackingKey) -> Option<(u64, ServedHandle)> {
        self.entries
            .lock()
            .get(key)
            .map(|e| (e.id, Arc::clone(&e.served)))
    }

    /// The records' waker of `key`'s backing, if one is served.
    pub fn waker(&self, key: &BackingKey) -> Option<RecordWaker> {
        self.entries.lock().get(key).map(|e| e.waker.clone())
    }
}

enum Reopen {
    /// It has its devices, its liveness record is this one, and its end is written so.
    Served(Box<(Entry, PathBuf, Ending)>),
    Ended(String),
    Removed,
    /// It ended before.
    Left,
    /// Its records do not tell which devices it uses.
    Unread,
}

/// The answer for the records in `dir` that cannot be read: what they use is unknown, unless the
/// owner's record says that the backing ended.
fn unread(dir: &Path, owner: &str) -> Reopen {
    if records::has_ended(&dir.join(owner)) {
        Reopen::Left
    } else {
        Reopen::Unread
    }
}

/// How the end of a backing is written: its reason, then its owner's record. A later process then
/// takes none of its devices back, and says why it ended.
#[derive(Debug)]
enum Ending {
    Memory {
        records: RecordDir,
        owner: MemoryBackingOwner,
    },
    Root {
        records: RecordDir,
        owner_name: String,
        owner: RootfsBackingOwner,
    },
}

impl Ending {
    fn write(self, reason: &str) {
        let written = match self {
            Ending::Memory { records, owner } => {
                let owner = MemoryBackingOwner {
                    ended: true,
                    ..owner
                };
                records::store_bytes(&records.path(MEMORY_ERROR), reason.as_bytes())
                    .and(records.write(MEMORY_OWNER, &owner))
            }
            Ending::Root {
                records,
                owner_name,
                owner,
            } => {
                let owner = RootfsBackingOwner {
                    ended: true,
                    ..owner
                };
                records::store_bytes(&records.path(ROOT_ERROR), reason.as_bytes())
                    .and(records.write(&owner_name, &owner))
            }
        };
        if let Err(error) = written {
            tracing::warn!(%error, reason, "a backing's end was not recorded");
        }
    }

    /// Writes it once the backing ends for another reason than its close.
    async fn write_at_end(self, mut ended: watch::Receiver<Option<String>>) {
        let reason = match ended.wait_for(Option::is_some).await {
            Ok(ended) => ended.clone().filter(|reason| reason != CLOSED),
            Err(_) => None,
        };
        if let Some(reason) = reason {
            let _ = tokio::task::spawn_blocking(move || self.write(&reason)).await;
        }
    }
}

fn remove(dir: &Path) -> Reopen {
    match records::remove_dir(dir) {
        Ok(()) => Reopen::Removed,
        Err(_) => Reopen::Left,
    }
}

/// A memory backing's records: the incarnation, the backing and whether its record says it
/// ended. A specification with no owner yet names no backing (0), which the list judges.
fn summarize_memory(dir: &Path) -> Option<(String, u64, bool)> {
    let spec = records::load::<MemoryBackingSpec>(&dir.join(MEMORY_SPEC)).record()?;
    match records::load::<MemoryBackingOwner>(&dir.join(MEMORY_OWNER)).record() {
        Some(owner) => Some((owner.incarnation, owner.backing, owner.ended)),
        None => Some((spec.incarnation, 0, false)),
    }
}

/// A root backing's records, as [`summarize_memory`] answers them.
fn summarize_root(dir: &Path) -> Option<(String, u64, bool)> {
    let spec = records::load::<RootfsBackingSpec>(&dir.join(ROOT_SPEC)).record()?;
    match records::load::<RootfsBacking>(&dir.join(ROOT_BACKING)).record() {
        Some(backing) => Some((backing.incarnation, backing.backing, backing.ended)),
        None => Some((spec.incarnation, 0, false)),
    }
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;

/// Writes the descriptor of the part `part` of `spec`'s chain, whose map is `map`, beside the
/// record presenting its device: a sealed delta naming the part, over the base the part is
/// mapped over (`memory.base` where the spec names none, a device's descriptor where the part's
/// device presents its base), with no payload. One a crash left is replaced.
fn write_part_descriptor(
    records: &RecordDir,
    spec: &MemoryBackingSpec,
    part: &crate::records::backing::DevicePart,
    map: &agentrun_cow::OwnershipMap,
    base_device: bool,
) -> Result<()> {
    let digest = agentrun_identity::ContentDigest::parse(&part.chain)
        .map_err(|_| RemoteError::refused("a part names no chain document", false))?;
    let parent_name = spec
        .device
        .as_ref()
        .and_then(|device| device.base.as_deref())
        .and_then(|base| base.file_name())
        .map_or_else(
            || PART_BASE.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    let header = agentrun_cow::DeltaHeader {
        size: map.size(),
        sealed: true,
        parent_kind: if base_device {
            agentrun_cow::delta::ParentKind::DeviceDescriptor
        } else {
            agentrun_cow::delta::ParentKind::RawFile
        },
        parent_name,
        flush_policy: agentrun_cow::delta::FlushPolicy::Order,
        payload_cache: agentrun_cow::delta::PayloadCache::PageCache,
        level: 0,
        part_kind: agentrun_cow::delta::PartKind::RemoteDescriptor,
        allocate_ahead: 0,
        rebase: false,
        remote: Some(agentrun_cow::delta::RemotePart {
            digest: *digest.as_bytes(),
            first: part.first,
            last: part.last,
        }),
    };
    let path = records.path(PART_DESCRIPTOR);
    crate::records::remove(&path)?;
    agentrun_cow::file::write_descriptor(&path, &header, map)
        .map(drop)
        .map_err(|error| RemoteError::refused(format!("a part's descriptor: {error}"), true))
}

/// The base a part's descriptor names where the spec names none: the memory base of a VM's
/// directory.
const PART_BASE: &str = "memory.base";
