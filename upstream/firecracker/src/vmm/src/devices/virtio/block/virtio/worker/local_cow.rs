// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! What the thread that serves a queue does for a local COW drive, whose engine runs the queue's
//! requests beside that thread.
//!
//! The drain of the queue hands requests over and dispatches the engine once at its end. The
//! engine's event then wakes the thread, which puts what ended on the used ring, publishes the used
//! index once and signals the guest once. A drain that stopped because the engine took no more
//! goes on at that event.
//!
//! An update of the drive first settles its queues: each waits a bounded time for the requests its
//! engine holds. A queue that still holds one refuses the update.

use std::time::Duration;

use event_manager::EventOps;

use super::super::io::local_cow::LocalCowEngine;
use super::super::io::{BlockIoError, FileEngine};
use super::super::local_cow_drive;
use super::super::metrics::BlockDeviceMetrics;
use super::super::{IoErr, VirtioBlockError};
use super::{BlockWorker, ControlMsg, ControlResponse, ThreadedWorker, WorkerHandle, WorkerState};
use crate::devices::virtio::queue::Queue;
use crate::devices::virtio::transport::VirtioInterruptType;
use crate::logger::{IncMetric, error};
use crate::vstate::memory::GuestMemoryMmap;

/// Puts every request of `engine` that ended on the used ring, whose index the caller publishes;
/// answers whether there was one.
pub(super) fn take_ended(
    engine: &mut LocalCowEngine,
    queue: &mut Queue,
    mem: &GuestMemoryMmap,
    metrics: &BlockDeviceMetrics,
) -> bool {
    let mut any = false;
    while let Some((req, result)) = engine.pop() {
        let result = result.map_err(|err| IoErr::FileEngine(BlockIoError::LocalCow(err)));
        let finished = req.finish(mem, result, metrics);
        queue
            .add_used(finished.desc_idx, finished.num_bytes_to_mem)
            .unwrap_or_else(|err| {
                error!(
                    "Failed to add available descriptor head {}: {}",
                    finished.desc_idx, err
                )
            });
        any = true;
    }
    any
}

impl BlockWorker {
    fn local_cow(&mut self) -> Option<&mut LocalCowEngine> {
        match &mut self.resources.disk.file_engine {
            FileEngine::LocalCow(engine) => Some(engine),
            _ => None,
        }
    }

    /// Gives the guest every request that ended.
    pub(super) fn complete_local_cow(&mut self) {
        let FileEngine::LocalCow(engine) = &mut self.resources.disk.file_engine else {
            return;
        };
        let queue = &mut self.resources.queue;
        if !queue.config.ready || !take_ended(engine, queue, &self.active_state.mem, &self.metrics)
        {
            return;
        }
        queue.advance_used_ring_idx();
        if queue.prepare_kick() {
            self.active_state
                .interrupt
                .trigger(VirtioInterruptType::Queue(self.resources.queue_idx))
                .unwrap_or_else(|_| {
                    self.metrics.event_fails.inc();
                });
        }
    }

    /// Serves the engine's event. It is read before the ends are taken: one that comes after the
    /// last was taken makes it readable again.
    pub(super) fn process_local_cow_event(&mut self) {
        let Some(engine) = self.local_cow() else {
            return;
        };
        if let Err(err) = engine.completion_evt().read() {
            error!("Failed to get async completion event: {:?}", err);
            return;
        }
        self.complete_local_cow();
        self.go_on();
    }

    /// Serves the queue again where a drain stopped because the engine took no more.
    fn go_on(&mut self) {
        if self.resources.is_io_engine_throttled {
            self.resources.is_io_engine_throttled = false;
            self.process_queue().unwrap()
        }
    }

    /// Waits at most `wait` for the requests the engine holds, and gives the guest those that
    /// ended; answers whether all did.
    fn settle(&mut self, wait: Duration) -> bool {
        let settled = self
            .local_cow()
            .is_none_or(|engine| engine.drain_within(wait));
        self.complete_local_cow();
        settled
    }

    /// Applies the update that `path` asks of a drive of one queue, which this thread serves, once
    /// its requests ended, for which it waits at most `wait`. New requests wait in the available
    /// ring meanwhile.
    pub(crate) fn update_local_cow(
        &mut self,
        path: &str,
        wait: Duration,
    ) -> Result<(), VirtioBlockError> {
        let settled = self.settle(wait);
        let Some(engine) = self.local_cow() else {
            return Ok(());
        };
        let update = local_cow_drive::cow_update(engine.file(), path)?;
        if !settled {
            return Err(local_cow_drive::still_held(wait));
        }
        local_cow_drive::apply(engine, &update)?;
        self.go_on();
        Ok(())
    }
}

impl WorkerHandle {
    /// Has the worker pause once its requests ended, or after `wait`. Every queue of a drive settles
    /// at once, so the drive waits as long as its slowest queue.
    pub(crate) fn begin_settle(&self, wait: Duration) {
        self.request(ControlMsg::Settle(wait));
    }

    /// Whether the worker, which paused, holds no request.
    pub(crate) fn settled(&self) -> bool {
        match self
            .from_worker
            .recv()
            .expect("Failed to receive block worker response")
        {
            ControlResponse::Settled(settled) => settled,
            response => panic!("Unexpected block worker settle response: {response:?}"),
        }
    }
}

impl ThreadedWorker {
    pub(super) fn settle_worker(&mut self, wait: Duration, ops: &mut EventOps) {
        let mut worker = match std::mem::replace(&mut self.state, WorkerState::Parked) {
            WorkerState::Running(worker) => {
                Self::unregister_runtime_events(&worker.resources, ops);
                worker
            }
            WorkerState::Paused(worker) => worker,
            state => {
                self.state = state;
                panic!("Settle requested while block worker is not active")
            }
        };
        let settled = worker.settle(wait);
        self.state = WorkerState::Paused(worker);
        self.reply(ControlResponse::Settled(settled));
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::os::fd::BorrowedFd;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use agentrun_cow::DeltaHeader;
    use agentrun_cow::engine::submit::{Completion, Op, Wait};
    use agentrun_cow::engine::uring::{Ring, UringFactory};
    use agentrun_cow::engine::{
        EngineOptions, FileIo, FileRole, IoFactory, SubmitCounts, Submitter,
    };
    use vmm_sys_util::eventfd::EventFd;

    use super::super::super::local_cow_drive::SETTLE_WAIT;
    use super::*;
    use crate::devices::virtio::block::virtio::VirtioBlock;
    use crate::devices::virtio::block::virtio::device::FileEngineType;
    use crate::devices::virtio::block::virtio::io::SyncFileEngine;
    use crate::devices::virtio::block::virtio::io::local_cow::tests::{delta_drive, wait_for};
    use crate::devices::virtio::block::virtio::request::{
        RequestHeader, VIRTIO_BLK_S_OK, VIRTIO_BLK_T_OUT,
    };
    use crate::devices::virtio::block::virtio::test_utils::{default_config, set_queue};
    use crate::devices::virtio::device::VirtioDevice;
    use crate::devices::virtio::queue::{VIRTQ_DESC_F_NEXT, VIRTQ_DESC_F_WRITE};
    use crate::devices::virtio::test_utils::{VirtQueue, default_interrupt};
    use crate::test_utils::single_region_mem;
    use crate::vstate::memory::{Bytes, GuestAddress};

    /// The rings of a drive whose requests end unseen while the flag is set: a slow disk.
    #[derive(Clone, Debug, Default)]
    struct Slow(Arc<AtomicBool>);

    impl IoFactory for Slow {
        fn wrap(&self, file: File, role: FileRole) -> Arc<dyn FileIo> {
            UringFactory.wrap(file, role)
        }

        fn submitter(&self) -> std::io::Result<Box<dyn Submitter>> {
            Ok(Box::new(SlowRing {
                ring: Ring::new()?,
                slow: self.clone(),
            }))
        }
    }

    #[derive(Debug)]
    struct SlowRing {
        ring: Ring,
        slow: Slow,
    }

    impl Submitter for SlowRing {
        unsafe fn push(&mut self, op: Op<'_>) {
            // SAFETY: the caller's promise is this one's.
            unsafe { self.ring.push(op) }
        }

        fn push_timer(&mut self, user: u64, after: Duration) {
            self.ring.push_timer(user, after);
        }

        fn untaken(&self) -> usize {
            self.ring.untaken()
        }

        fn enter(&mut self, wait: Wait) -> std::io::Result<()> {
            if !self.slow.0.load(Ordering::Acquire) {
                return self.ring.enter(wait);
            }
            self.ring.enter(Wait::No)?;
            match wait {
                Wait::No => {}
                Wait::One => thread::sleep(Duration::from_millis(1)),
                Wait::OneWithin(wait) => thread::sleep(wait.min(Duration::from_millis(1))),
            }
            Ok(())
        }

        fn abandon(&mut self) -> Vec<u64> {
            self.ring.abandon()
        }

        fn reap(&mut self, into: &mut Vec<Completion>) {
            if !self.slow.0.load(Ordering::Acquire) {
                self.ring.reap(into);
            }
        }

        fn notifier(&self) -> Option<BorrowedFd<'_>> {
            self.ring.notifier()
        }

        fn signal(&self) {
            self.ring.signal();
        }

        fn counts(&self) -> SubmitCounts {
            self.ring.counts()
        }
    }

    /// The writes a queue's descriptor table holds, each of one block.
    const CHAINS: u16 = 64;

    /// A drive of `queues` queues over `drive`, whose rings are `slow`'s.
    fn block(drive: &Path, queues: Option<u16>, slow: &Slow) -> VirtioBlock {
        let mut config = default_config(
            drive.to_str().unwrap().to_string(),
            FileEngineType::LocalCow,
        );
        config.num_queues = queues.and_then(std::num::NonZeroU16::new);
        config.rate_limiter = None;
        let mut block = VirtioBlock::new(config).unwrap();
        // The writer's lock goes with the engines of the drive.
        for resource in block.resources_mut() {
            let nothing = File::open("/dev/null").unwrap();
            resource.disk.file_engine = FileEngine::Sync(SyncFileEngine::from_file(nothing));
        }
        let options = EngineOptions {
            factory: Arc::new(slow.clone()),
            ..EngineOptions::default()
        };
        let mut next = Some(LocalCowEngine::open_with(drive, options).unwrap());
        for resource in block.resources_mut() {
            let engine = next.take().unwrap();
            next = Some(engine.attach().unwrap());
            resource.disk.file_engine = FileEngine::LocalCow(engine);
        }
        drop(next);
        block
    }

    /// Fills the table of `vq` with writes of the first blocks of the disk.
    fn write_chains(vq: &VirtQueue, mem: &GuestMemoryMmap) {
        for chain in 0..CHAINS {
            let place = u64::from(chain);
            let (header, status) = (0x8000 + 16 * place, 0x9000 + place);
            mem.write_obj(
                RequestHeader::new(VIRTIO_BLK_T_OUT, 8 * place),
                GuestAddress(header),
            )
            .unwrap();
            mem.write_obj(0xffu8, GuestAddress(status)).unwrap();
            let desc = 3 * chain;
            let at = |n: u16| &vq.dtable[usize::from(desc + n)];
            at(0).set(header, 16, VIRTQ_DESC_F_NEXT, desc + 1);
            at(1).set(0x10000 + 4096 * place, 4096, VIRTQ_DESC_F_NEXT, desc + 2);
            at(2).set(status, 1, VIRTQ_DESC_F_WRITE, 0);
        }
    }

    /// Puts `count` more writes in the available ring.
    fn offer(vq: &VirtQueue, count: u16) {
        let from = vq.avail.idx.get();
        for n in from..from + count {
            vq.avail.ring[usize::from(n % 256)].set(3 * (n % CHAINS));
        }
        vq.avail.idx.set(from + count);
    }

    fn event(block: &VirtioBlock) -> EventFd {
        let evt = block.resources()[0].disk.file_engine.completion_evt();
        evt.unwrap().try_clone().unwrap()
    }

    /// Serves the events of the drive's engine until the used index is `used`.
    fn serve(block: &mut VirtioBlock, vq: &VirtQueue, used: u16) {
        let evt = event(block);
        while vq.used.idx.get() != used {
            wait_for(&evt);
            block.process_async_completion_event();
        }
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// A child over the writer `parent` of `dir`.
    fn child(dir: &Path, name: &str, parent: &str) -> PathBuf {
        use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};

        let path = dir.join(name);
        let header = DeltaHeader {
            size: 4 << 20,
            sealed: false,
            parent_kind: ParentKind::SealedDelta,
            parent_name: parent.into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&path, &header).unwrap();
        path
    }

    #[test]
    fn test_a_queue_longer_than_the_engine_is_served_by_one_kick() {
        let (_dir, drive) = delta_drive(4 << 20);
        let mut block = block(&drive, None, &Slow::default());
        let mem = single_region_mem(1 << 20);
        let vq = VirtQueue::new(GuestAddress(0), &mem, 256);
        set_queue(&mut block, 0, vq.create_queue());
        write_chains(&vq, &mem);
        block.activate(mem.clone(), default_interrupt()).unwrap();
        offer(&vq, 250);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        serve(&mut block, &vq, 250);
        for chain in 0..u64::from(CHAINS) {
            let status: u8 = mem.read_obj(GuestAddress(0x9000 + chain)).unwrap();
            assert_eq!(u32::from(status), VIRTIO_BLK_S_OK);
        }
        // The next kick is served as well.
        offer(&vq, 1);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        serve(&mut block, &vq, 251);
    }

    #[test]
    fn test_a_drive_that_holds_a_request_refuses_a_cut_at_its_bound_and_goes_on() {
        let (dir, drive) = delta_drive(4 << 20);
        let slow = Slow::default();
        let mut block = block(&drive, None, &slow);
        let mem = single_region_mem(1 << 20);
        let vq = VirtQueue::new(GuestAddress(0), &mem, 256);
        set_queue(&mut block, 0, vq.create_queue());
        write_chains(&vq, &mem);
        block.activate(mem.clone(), default_interrupt()).unwrap();
        let first = child(dir.as_path(), "disk.1.cow", "disk.cow");

        slow.0.store(true, Ordering::Release);
        offer(&vq, 3);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        let asked = Instant::now();
        let refused = block.update_disk_image(first.to_str().unwrap().to_string());
        assert!(refused.unwrap_err().to_string().contains("still holds"));
        assert!(asked.elapsed() >= SETTLE_WAIT, "{:?}", asked.elapsed());
        assert!(asked.elapsed() < 10 * SETTLE_WAIT, "{:?}", asked.elapsed());
        assert_eq!(vq.used.idx.get(), 0);

        slow.0.store(false, Ordering::Release);
        serve(&mut block, &vq, 3);
        block
            .update_disk_image(first.to_str().unwrap().to_string())
            .unwrap();

        // Sealed, the drive leaves what the guest asks in its ring until it has a writer.
        block
            .update_disk_image(first.to_str().unwrap().to_string())
            .unwrap();
        offer(&vq, 2);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        assert_eq!(vq.used.idx.get(), 3);
        let second = child(dir.as_path(), "disk.2.cow", "disk.1.cow");
        block
            .update_disk_image(second.to_str().unwrap().to_string())
            .unwrap();
        serve(&mut block, &vq, 5);
        for chain in 0..5u64 {
            let status: u8 = mem.read_obj(GuestAddress(0x9000 + chain)).unwrap();
            assert_eq!(u32::from(status), VIRTIO_BLK_S_OK);
        }
    }

    #[test]
    fn test_a_seal_waits_for_a_slow_disk() {
        let (_dir, drive) = delta_drive(4 << 20);
        let slow = Slow::default();
        let mut block = block(&drive, None, &slow);
        let mem = single_region_mem(1 << 20);
        let vq = VirtQueue::new(GuestAddress(0), &mem, 256);
        set_queue(&mut block, 0, vq.create_queue());
        write_chains(&vq, &mem);
        block.activate(mem.clone(), default_interrupt()).unwrap();
        slow.0.store(true, Ordering::Release);
        offer(&vq, 3);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        let ends = thread::spawn({
            let slow = slow.clone();
            move || {
                thread::sleep(2 * SETTLE_WAIT);
                slow.0.store(false, Ordering::Release);
            }
        });
        // The path the drive was configured with.
        block
            .update_disk_image(drive.to_str().unwrap().to_string())
            .unwrap();
        ends.join().unwrap();
        // What ended is the guest's before the writer is sealed.
        assert_eq!(vq.used.idx.get(), 3);
        let FileEngine::LocalCow(engine) = &mut block.resources_mut()[0].disk.file_engine else {
            unreachable!()
        };
        assert!(engine.engine().is_sealed());
    }

    #[test]
    fn test_workers_settle_at_once_and_one_that_holds_a_request_refuses_the_cut() {
        let (dir, drive) = delta_drive(4 << 20);
        let slow = Slow::default();
        let mut block = block(&drive, Some(2), &slow);
        block.spawn_worker(Arc::new(vec![])).unwrap();
        let mem = single_region_mem(1 << 20);
        let queues = [0u64, 0x4000].map(|at| VirtQueue::new(GuestAddress(at), &mem, 256));
        for (idx, vq) in queues.iter().enumerate() {
            set_queue(&mut block, idx, vq.create_queue());
            write_chains(vq, &mem);
        }
        let events: Vec<EventFd> = block
            .resources()
            .iter()
            .map(|resource| resource.disk.file_engine.completion_evt().unwrap())
            .map(|evt| evt.try_clone().unwrap())
            .collect();
        block.activate(mem.clone(), default_interrupt()).unwrap();
        let first = child(dir.as_path(), "disk.1.cow", "disk.cow");

        slow.0.store(true, Ordering::Release);
        for (idx, vq) in queues.iter().enumerate() {
            offer(vq, 1);
            block.queue_event(idx).unwrap().write(1).unwrap();
        }
        // Time for both workers to take their write; the cut waits for a held one either way.
        thread::sleep(Duration::from_millis(50));
        let asked = Instant::now();
        let refused = block.update_disk_image(first.to_str().unwrap().to_string());
        assert!(refused.unwrap_err().to_string().contains("still holds"));
        // Both queues held one, and the drive waited for one bound.
        assert!(asked.elapsed() >= SETTLE_WAIT, "{:?}", asked.elapsed());
        assert!(asked.elapsed() < 2 * SETTLE_WAIT, "{:?}", asked.elapsed());

        slow.0.store(false, Ordering::Release);
        for evt in &events {
            evt.write(1).unwrap();
        }
        until("the held writes end", || {
            queues.iter().all(|vq| vq.used.idx.get() == 1)
        });
        block
            .update_disk_image(first.to_str().unwrap().to_string())
            .unwrap();
        for (idx, vq) in queues.iter().enumerate() {
            offer(vq, 200);
            block.queue_event(idx).unwrap().write(1).unwrap();
        }
        until("the child takes the writes", || {
            queues.iter().all(|vq| vq.used.idx.get() == 201)
        });
    }

    #[test]
    fn test_a_reset_waits_for_what_the_kernel_runs() {
        let (_dir, drive) = delta_drive(4 << 20);
        let slow = Slow::default();
        let mut block = block(&drive, None, &slow);
        let mem = single_region_mem(1 << 20);
        let vq = VirtQueue::new(GuestAddress(0), &mem, 256);
        set_queue(&mut block, 0, vq.create_queue());
        write_chains(&vq, &mem);
        block.activate(mem.clone(), default_interrupt()).unwrap();
        slow.0.store(true, Ordering::Release);
        // Writes of the same blocks among them, which wait for one another.
        offer(&vq, 150);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        let ends = thread::spawn({
            let slow = slow.clone();
            move || {
                thread::sleep(Duration::from_millis(50));
                slow.0.store(false, Ordering::Release);
            }
        });
        let asked = Instant::now();
        assert!(block.reset());
        assert!(asked.elapsed() >= Duration::from_millis(40));
        ends.join().unwrap();
        assert_eq!(vq.used.idx.get(), 0);

        // The driver starts the drive again.
        let vq = VirtQueue::new(GuestAddress(0), &mem, 256);
        set_queue(&mut block, 0, vq.create_queue());
        write_chains(&vq, &mem);
        block.activate(mem.clone(), default_interrupt()).unwrap();
        offer(&vq, 1);
        block.queue_event(0).unwrap().write(1).unwrap();
        block.process_queue_event();
        serve(&mut block, &vq, 1);
    }
}
