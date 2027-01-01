//! The device families the remote process exports: its device stock, and the read path of its
//! ring threads and its device I/O pool.
//!
//! The read families are sharded over 64 copies: a read's counts are two relaxed adds and no
//! lock, whichever ring thread or pool thread serves it.

use std::time::Duration;

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet, ShardedCounter, ShardedHistogram};

/// The copies each read family keeps.
const SHARDS: usize = 64;

/// The waits for a place in the device I/O pool a bucket closes at: 50 µs, 200 µs, 1 ms, 5 ms
/// and 20 ms.
const POOL_WAIT_EDGES: [f64; 5] = [0.000_05, 0.000_2, 0.001, 0.005, 0.02];

/// The waits of an answer for its ring's entry a bucket closes at: 20 µs, 100 µs, 500 µs, 1 ms and
/// 5 ms.
const COMMIT_WAIT_EDGES: [f64; 5] = [0.000_02, 0.000_1, 0.000_5, 0.001, 0.005];

/// Where a device read was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "path")]
pub enum ReadPath {
    /// On the ring thread, from bytes the node held.
    Ring,
    /// Tried on the ring thread, then handed to the device I/O pool.
    RingThenPool,
    /// Handed to the pool without a try.
    Pool,
    /// Tried on the ring thread, then handed to the backing as a read that holds no thread.
    RingThenDetached,
    /// Handed off without a try.
    Detached,
}

/// A step of a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "step")]
pub enum ReadStep {
    /// The one try of a read answered on its ring thread.
    Ring,
    /// A pool thread's read, from its first look at it to its answer (its wait for a pool
    /// thread is a histogram of its own).
    Pool,
    /// From the answer's arrival to the ring thread taking it.
    Back,
    /// Copying the answer out and committing it.
    Commit,
}

/// A thread that serves device reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "kind")]
pub enum ThreadKind {
    /// A ring thread.
    Ring,
    /// A thread of the device I/O pool.
    Pool,
}

/// Why a ring thread enters its ring again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "errno")]
pub enum EnterRetry {
    /// `EAGAIN`: no memory for a request.
    Again,
    /// `EBUSY`: no room for a completion.
    Busy,
    /// `ENOMEM`.
    NoMemory,
}

/// Why a device serves no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "reason")]
pub enum DeviceFailure {
    /// Its ring thread ended, or its ring broke.
    Ring,
    /// The driver refused a command of one of its queues.
    Driver,
    /// The driver ended one of its queues, and no stop asked it to.
    Unasked,
    /// Serving one of its requests panicked.
    Panic,
}

/// What a switch to no elevator did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum ElevatorOutcome {
    /// The device had none.
    Already,
    /// Its elevator was removed.
    Removed,
    /// The write was refused; the device keeps its elevator.
    Unchanged,
}

/// The kind of device a stocked shape serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "shape")]
pub enum StockShape {
    /// The memory devices' shape (and the disks' where the two are one).
    Memory,
    /// The disks' shape.
    Disk,
    /// Another shape a start asked for.
    Other,
}

/// The devices' metrics; the remote process registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_remote_")]
pub struct UblkMetrics {
    /// Starts that took a stocked device.
    device_stock_hits_total: Counter,
    /// Starts that found no stocked device and added their own.
    device_stock_misses_total: Counter,
    /// Refill adds that failed.
    device_stock_refill_failures_total: Counter,
    /// Stocked devices, by the kind their shape serves.
    device_stock_available: Gauge<StockShape, { StockShape::CARDINALITY }>,
    /// The stock's targets, by the kind their shape serves.
    device_stock_target: Gauge<StockShape, { StockShape::CARDINALITY }>,
    /// `START_DEV`s asked again after `ENOMEM`.
    ublk_start_enomem_retries_total: Counter,
    /// The host's ublk devices at the last count.
    ublk_host_devices: Gauge,
    /// The driver's limit of devices.
    ublk_host_device_limit: Gauge,
    /// The devices this process holds.
    ublk_devices_held: Gauge,
    /// Stops that had no turn in time and went ahead without one.
    ublk_late_stops_total: Counter,
    /// Device reads, by where each was answered.
    ublk_reads_total: ShardedCounter<SHARDS, ReadPath, { ReadPath::CARDINALITY }>,
    /// Each pooled read's wait for a place in the device I/O pool.
    #[metric(buckets = POOL_WAIT_EDGES)]
    ublk_read_pool_wait_seconds: ShardedHistogram<SHARDS, 5>,
    /// The time reads spent in each step.
    ublk_read_step_seconds_total: ShardedCounter<SHARDS, ReadStep, { ReadStep::CARDINALITY }>,
    /// The reads that took each step.
    ublk_read_steps_total: ShardedCounter<SHARDS, ReadStep, { ReadStep::CARDINALITY }>,
    /// For each entry of a ring that hands answers to the driver, how long the first of them had
    /// waited for it.
    #[metric(buckets = COMMIT_WAIT_EDGES)]
    ublk_commit_wait_seconds: ShardedHistogram<SHARDS, 5>,
    /// Queues that the driver ended though no stop asked it to: each of their devices failed.
    ublk_queues_ended_unasked_total: Counter,
    /// Devices that failed, each once, by what failed first.
    ublk_device_failures_total: Counter<DeviceFailure, { DeviceFailure::CARDINALITY }>,
    /// Devices of one queue asked for no elevator, by what became of it.
    ublk_elevator_switches_total: Counter<ElevatorOutcome, { ElevatorOutcome::CARDINALITY }>,
    /// The threads of each kind this process runs.
    ublk_threads: Gauge<ThreadKind, { ThreadKind::CARDINALITY }>,
    /// The time those threads spent serving.
    ublk_busy_seconds_total: ShardedCounter<SHARDS, ThreadKind, { ThreadKind::CARDINALITY }>,
    /// Reads handed to the device I/O pool and not yet taken.
    ublk_pool_queued_tasks: Gauge,
    /// The reserved descriptors that block devices are open on.
    ublk_block_slots_in_use: Gauge,
    /// Block devices that were opened with no reserved descriptor free.
    ublk_block_slot_misses_total: Counter,
    /// Entries of a ring that were tried again.
    ublk_ring_enter_retries_total: Counter<EnterRetry, { EnterRetry::CARDINALITY }>,
    /// Ring threads that ended with queues or a broken ring: each of their devices failed.
    ublk_ring_threads_ended_total: Counter,
    /// Entries of a ring thread's ring at which completions waited in the kernel, for want of room
    /// in the ring.
    ublk_ring_overflows_total: Counter,
}

impl std::fmt::Debug for UblkMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UblkMetrics")
            .field("hits", &self.device_stock_hits_total.value())
            .field("misses", &self.device_stock_misses_total.value())
            .finish()
    }
}

impl UblkMetrics {
    /// Counts a take of the stock.
    pub fn stock_take(&self, hit: bool) {
        if hit {
            self.device_stock_hits_total.inc();
        } else {
            self.device_stock_misses_total.inc();
        }
    }

    /// Counts a failed refill add.
    pub fn refill_failed(&self) {
        self.device_stock_refill_failures_total.inc();
    }

    /// Sets the stock of the shapes of `shape`'s kind: `available` devices against `target`.
    pub fn stock_level(&self, shape: StockShape, available: u32, target: u32) {
        self.device_stock_available
            .with(shape)
            .set(i64::from(available));
        self.device_stock_target.with(shape).set(i64::from(target));
    }

    /// The stock of `shape`'s kind as last set: available and target.
    pub fn stock_of(&self, shape: StockShape) -> (i64, i64) {
        (
            self.device_stock_available.get(shape),
            self.device_stock_target.get(shape),
        )
    }

    /// Counts `START_DEV`s asked again.
    pub fn enomem_retries(&self, retries: u32) {
        self.ublk_start_enomem_retries_total.add(u64::from(retries));
    }

    /// Records the host's count and limit.
    pub fn host_room(&self, count: u32, limit: u32) {
        self.ublk_host_devices.set(i64::from(count));
        self.ublk_host_device_limit.set(i64::from(limit));
    }

    /// This process holds one device more.
    pub fn device_taken(&self) {
        self.ublk_devices_held.inc();
    }

    /// This process holds one device less.
    pub fn device_left(&self) {
        self.ublk_devices_held.dec();
    }

    /// Counts a stop that went ahead without its turn.
    pub fn late_stop(&self) {
        self.ublk_late_stops_total.inc();
    }

    /// The stops that went ahead without their turn.
    pub fn late_stops(&self) -> u64 {
        self.ublk_late_stops_total.value()
    }

    /// Takes that found a stocked device, since the process started.
    pub fn hits(&self) -> u64 {
        self.device_stock_hits_total.value()
    }

    /// Counts a read answered by `path`.
    pub fn read(&self, path: ReadPath) {
        self.ublk_reads_total.with(path).inc();
    }

    /// Counts `spent` in `step` by one read.
    pub fn read_step(&self, step: ReadStep, spent: Duration) {
        self.ublk_read_steps_total.with(step).inc();
        self.ublk_read_step_seconds_total
            .with(step)
            .add_duration(spent);
    }

    /// Records a pooled read's wait for a pool thread.
    pub fn pool_wait(&self, waited: Duration) {
        self.ublk_read_pool_wait_seconds.observe_duration(waited);
    }

    /// The pooled reads whose wait for a pool thread was recorded.
    pub fn pool_waits(&self) -> u64 {
        self.ublk_read_pool_wait_seconds.count()
    }

    /// Moves the threads of `kind` this process runs by `change`: +1 as one starts, -1 as one
    /// ends.
    pub fn threads(&self, kind: ThreadKind, change: i64) {
        self.ublk_threads.with(kind).add(change);
    }

    /// The threads of `kind` this process runs now.
    pub fn threads_of(&self, kind: ThreadKind) -> i64 {
        self.ublk_threads.get(kind)
    }

    /// Counts `spent` serving by a thread of `kind`.
    pub fn busy(&self, kind: ThreadKind, spent: Duration) {
        self.ublk_busy_seconds_total.with(kind).add_duration(spent);
    }

    /// Records the reads the pool holds unanswered.
    pub fn pool_queued(&self, tasks: u64) {
        self.ublk_pool_queued_tasks
            .set(i64::try_from(tasks).unwrap_or(i64::MAX));
    }

    /// Moves the reserved descriptors in use by `change`.
    pub fn block_slots_in_use(&self, change: i64) {
        self.ublk_block_slots_in_use.add(change);
    }

    /// Counts a block device that got no reserved descriptor.
    pub fn block_slot_missing(&self) {
        self.ublk_block_slot_misses_total.inc();
    }

    /// The reserved descriptors in use, and the block devices that got none.
    pub fn block_slots(&self) -> (i64, u64) {
        (
            self.ublk_block_slots_in_use.value(),
            self.ublk_block_slot_misses_total.value(),
        )
    }

    /// Counts an entry of a ring that is tried again.
    pub fn enter_retried(&self, why: EnterRetry) {
        self.ublk_ring_enter_retries_total.with(why).inc();
    }

    /// The entries of a ring tried again for `why`.
    pub fn enter_retries_of(&self, why: EnterRetry) -> u64 {
        self.ublk_ring_enter_retries_total.get(why)
    }

    /// Records how long the first of the answers that a ring's entry hands over waited for it.
    pub fn commit_wait(&self, waited: Duration) {
        self.ublk_commit_wait_seconds.observe_duration(waited);
    }

    /// Counts a queue that the driver ended though its device was not being stopped.
    pub fn queue_ended_unasked(&self) {
        self.ublk_queues_ended_unasked_total.inc();
    }

    /// The queues that ended with no stop.
    pub fn queues_ended_unasked(&self) -> u64 {
        self.ublk_queues_ended_unasked_total.value()
    }

    /// Counts a device that failed for `reason`.
    pub fn device_failed(&self, reason: DeviceFailure) {
        self.ublk_device_failures_total.with(reason).inc();
    }

    /// The devices that failed for `reason`.
    pub fn devices_failed(&self, reason: DeviceFailure) -> u64 {
        self.ublk_device_failures_total.get(reason)
    }

    /// Counts a device that was asked for no elevator.
    pub fn elevator_switched(&self, outcome: ElevatorOutcome) {
        self.ublk_elevator_switches_total.with(outcome).inc();
    }

    /// Counts a ring thread that ended with its ring.
    pub fn ring_thread_ended(&self) {
        self.ublk_ring_threads_ended_total.inc();
    }

    /// Counts an entry of a ring that had no room for all its completions.
    pub fn ring_overflowed(&self) {
        self.ublk_ring_overflows_total.inc();
    }

    /// The ring threads that ended with their ring.
    pub fn ring_threads_ended(&self) -> u64 {
        self.ublk_ring_threads_ended_total.value()
    }

    /// Reads answered by `path`, since the process started.
    pub fn reads_of(&self, path: ReadPath) -> u64 {
        self.ublk_reads_total.get(path)
    }

    /// Reads that took `step`, and the nanoseconds they spent in it.
    pub fn steps_of(&self, step: ReadStep) -> (u64, u64) {
        (
            self.ublk_read_steps_total.get(step),
            self.ublk_read_step_seconds_total.get(step),
        )
    }

    /// The nanoseconds threads of `kind` spent serving.
    pub fn busy_of(&self, kind: ThreadKind) -> u64 {
        self.ublk_busy_seconds_total.get(kind)
    }
}

/// The metrics of this process's devices.
pub static METRICS: UblkMetrics = UblkMetrics::new();

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
