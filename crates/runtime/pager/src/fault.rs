//! The fault loop: one task a VM on the serving runtime, the one reader of the VMM's
//! `userfaultfd`. Faults it cannot answer at once run as tasks of their own; removals are
//! handled in the loop, so the removal set changes before any later event is dispatched.
//!
//! The loop reads and installs through a [`FaultSource`]: the kernel's `userfaultfd` on Linux,
//! and a fake in tests on any system.
//!
//! The pager holds no permits: a faulting thread is blocked in the kernel until its page is
//! installed, so faults in flight cannot outnumber the threads touching guest memory, and the
//! range broker's foreground places bound the fetches. A loop that waited for a permit would
//! stop reading events, and an unread removal is the one thing that must not happen.
//!
//! Beside the faults the loop installs a restore's plan behind its guest ([`PlaybackInstall`]). That
//! is only an optimisation: a page it leaves out is one that the guest faults in, so nothing that
//! happens to it ends the pager.

use std::ops::Range;
use std::os::fd::AsRawFd;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use agentrun_artifact_format::{GenerationBitmap, PAGE_SIZE};
use agentrun_remote_reads::ReadKind;
use agentrun_uffd_sys::abi::UFFDIO_COPY_MODE_DONTWAKE;
use agentrun_uffd_sys::{Install, UffdEvent, UffdMsg};
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::io::unix::AsyncFd;
use tokio::task::JoinSet;

use crate::chain::GenerationChain;
use crate::error::{DeadlineSnafu, IoSnafu, PagerError, Result};
use crate::fetch::{DataReader, PageFetch};
use crate::geometry::Regions;
use crate::inflight::{Claim, InFlight};
use crate::metrics::PagerMetrics;
use crate::playback::windows;
use crate::reads::ReadRecord;
use crate::sets::PageSet;
use crate::span::{Span, SpanSource, plan_span};
use crate::succession::{ReadingMark, RemovalJournal};

/// Events read at most at once.
pub const EVENTS_PER_READ: usize = 64;
/// Zero faults the loop answers itself in one batch.
pub const INLINE_ZERO_FAULTS: usize = 16;
/// The wait before a deferred install tries again.
pub const DEFER_WAIT: Duration = Duration::from_micros(200);
/// The handshake's one message must come within this of the accept.
pub const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

const ENODEV: i32 = 19;
const EAGAIN: i32 = 11;
const EEXIST: i32 = 17;
const ESRCH: i32 = 3;
const ENOENT: i32 = 2;

/// What a pager reads its events from and installs pages through: a VMM's `userfaultfd`.
pub trait FaultSource: Send + Sync + 'static {
    /// What the runtime's reactor watches for the source's events.
    type Readiness: AsRawFd;

    /// Registers the source with the current runtime's reactor for readability.
    fn readable(this: &Arc<Self>) -> std::io::Result<AsyncFd<Self::Readiness>>;

    /// Reads up to `max` events into `out` without blocking; `WouldBlock` is an empty queue,
    /// `Ok(0)` or `ENODEV` an address space that is gone.
    fn read_events(&self, out: &mut Vec<UffdMsg>, max: usize) -> std::io::Result<usize>;

    /// Installs `src` at `dst` of the served address space, with `mode`.
    fn copy(&self, dst: u64, src: &[u8], mode: u64) -> Install;

    /// Installs zero pages over `[start, start + len)`, with `mode`.
    fn zeropage(&self, start: u64, len: u64, mode: u64) -> Install;

    /// Wakes the threads faulting in `[start, start + len)`.
    fn wake(&self, start: u64, len: u64) -> std::io::Result<()>;
}

/// The settings of a pager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagerSettings {
    /// A fault's span in pages (`remote_memory.prefetch_pages`, 0 read as 64).
    pub span_pages: u64,
    /// One fault, from claim to install (`remote_read.guest_read_deadline_secs`).
    pub deadline: Duration,
}

impl Default for PagerSettings {
    fn default() -> Self {
        PagerSettings {
            span_pages: crate::span::DEFAULT_SPAN_PAGES,
            deadline: Duration::from_secs(30),
        }
    }
}

/// What a pager installs behind its guest's faults, from its arming on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaybackInstall {
    /// The plan, in plan order; empty, nothing is installed.
    pub plan: Vec<Range<u64>>,
    /// Its windows in flight at once: the broker's background streams.
    pub at_once: usize,
}

/// What a pager calls once, just before its first wait: who waits for its receipt may let the guest
/// run from then on.
pub type Arming<'a> = Box<dyn FnOnce() -> Result<()> + Send + 'a>;

/// How a pager ended without failing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultEnd {
    /// The VMM's address space is gone (`ENODEV`, or a read of no event), or its process.
    VmmExited,
}

/// One VM's pager: its chain, its sets and its descriptor.
pub struct Pager<F: FaultSource> {
    chain: GenerationChain,
    fetches: Vec<PageFetch>,
    data: Arc<dyn DataReader>,
    regions: Regions,
    removed: PageSet,
    served: PageSet,
    reads: Arc<ReadRecord>,
    inflight: Arc<InFlight>,
    // Data installs take it for read, removals for write: the install-time removal check is
    // the one ordering point between a copy resolved before a discard and the discard.
    install: RwLock<()>,
    journal: Mutex<Option<RemovalJournal>>,
    mark: Option<ReadingMark>,
    // A removal that could not be journaled leaves the reading mark set for good.
    mark_stuck: Mutex<bool>,
    uffd: Arc<F>,
    playback: PlaybackInstall,
    settings: PagerSettings,
    metrics: &'static PagerMetrics,
}

impl<F: FaultSource> std::fmt::Debug for Pager<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pager")
            .field("pages", &self.chain.pages())
            .field("served", &self.served.count())
            .field("removed", &self.removed.count())
            .finish()
    }
}

/// What a pager starts from.
pub struct PagerParts<F: FaultSource> {
    pub chain: GenerationChain,
    /// Each generation's data reader, base first.
    pub fetches: Vec<PageFetch>,
    pub data: Arc<dyn DataReader>,
    pub regions: Regions,
    pub uffd: F,
    /// The succession records, where the pager keeps them.
    pub journal: Option<RemovalJournal>,
    pub mark: Option<ReadingMark>,
    pub playback: PlaybackInstall,
    pub settings: PagerSettings,
    pub metrics: &'static PagerMetrics,
}

impl<F: FaultSource> std::fmt::Debug for PagerParts<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PagerParts")
            .field("pages", &self.chain.pages())
            .finish()
    }
}

enum Installed {
    Done,
    Deferred,
    Gone,
}

impl<F: FaultSource> Pager<F> {
    /// A pager over `parts`; the regions must hold the chain's image.
    pub fn new(parts: PagerParts<F>) -> Result<Arc<Self>> {
        let pages = parts.chain.pages();
        let held: u64 = parts.regions.regions().iter().map(|r| r.size).sum();
        if held != pages * PAGE_SIZE || parts.fetches.len() < parts.chain.generations().end {
            return Err(PagerError::refused(
                "a pager",
                "regions or readers that do not match the chain",
            ));
        }
        Ok(Arc::new(Pager {
            removed: PageSet::new(pages),
            served: PageSet::new(pages),
            reads: Arc::new(ReadRecord::behind(pages, &parts.playback.plan)),
            inflight: InFlight::new(),
            install: RwLock::new(()),
            journal: Mutex::new(parts.journal),
            mark: parts.mark,
            mark_stuck: Mutex::new(false),
            chain: parts.chain,
            fetches: parts.fetches,
            data: parts.data,
            regions: parts.regions,
            uffd: Arc::new(parts.uffd),
            playback: parts.playback,
            settings: parts.settings,
            metrics: parts.metrics,
        }))
    }

    /// Takes over the pages that the guest discarded under a predecessor, before this one serves.
    pub fn inherit(&self, removed: &GenerationBitmap) -> Result<()> {
        self.removed.insert_bitmap(removed)
    }

    /// The pages the guest discarded.
    pub fn removed(&self) -> &PageSet {
        &self.removed
    }

    /// The pages installed, data or zero.
    pub fn served(&self) -> &PageSet {
        &self.served
    }

    /// The data pages that the guest read first, in order, behind what is played back to it.
    pub fn read_record(&self) -> &Arc<ReadRecord> {
        &self.reads
    }

    /// Wakes every registered region: a fault a predecessor read and never answered is sent
    /// round again.
    pub fn wake_all(&self) -> Result<()> {
        for r in self.regions.regions() {
            self.uffd.wake(r.host, r.size).context(IoSnafu {
                op: "UFFDIO_WAKE of a region",
            })?;
        }
        Ok(())
    }

    /// The fault loop. `armed`, where given, is called just before the first wait, and a failure of
    /// it ends the loop; a takeover wakes every region after it and plays nothing back. It ends once
    /// `vmm_ended` does: the descriptor says nothing of an address space that is gone while this
    /// process holds it.
    pub async fn serve(
        self: &Arc<Self>,
        armed: Option<Arming<'_>>,
        takeover: bool,
        vmm_ended: impl Future<Output = ()>,
    ) -> Result<FaultEnd> {
        let fd = F::readable(&self.uffd).context(IoSnafu {
            op: "register the userfaultfd",
        })?;
        if let Some(armed) = armed {
            armed()?;
        }
        // Ends with the loop, however that ends.
        let mut playback = JoinSet::new();
        if takeover {
            self.wake_all()?;
        } else if !self.playback.plan.is_empty() {
            playback.spawn(Arc::clone(self).play_back());
        }
        let mut tasks: JoinSet<Result<()>> = JoinSet::new();
        let mut events: Vec<UffdMsg> = Vec::with_capacity(EVENTS_PER_READ);
        tokio::pin!(vmm_ended);
        loop {
            tokio::select! {
                biased;
                () = &mut vmm_ended => {
                    tasks.abort_all();
                    return Ok(FaultEnd::VmmExited);
                }
                Some(done) = tasks.join_next(), if !tasks.is_empty() => {
                    match done {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            tasks.abort_all();
                            return Err(error);
                        }
                        Err(join) if join.is_panic() => {
                            tasks.abort_all();
                            return Err(PagerError::refused("a fault task", "it panicked"));
                        }
                        Err(_) => {}
                    }
                }
                ready = fd.readable() => {
                    let mut guard = ready.context(IoSnafu { op: "wait on the userfaultfd" })?;
                    self.set_mark();
                    events.clear();
                    match self.read_and_record(&mut events) {
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            self.clear_mark();
                            guard.clear_ready();
                            continue;
                        }
                        Err(e) if e.raw_os_error() == Some(ENODEV) => {
                            self.clear_mark();
                            tasks.abort_all();
                            return Ok(FaultEnd::VmmExited);
                        }
                        Err(error) => {
                            tasks.abort_all();
                            return Err(error).context(IoSnafu { op: "read the userfaultfd" });
                        }
                        Ok(0) => {
                            self.clear_mark();
                            tasks.abort_all();
                            return Ok(FaultEnd::VmmExited);
                        }
                        Ok(n) if n < EVENTS_PER_READ => guard.clear_ready(),
                        Ok(_) => {}
                    }
                    let removals = events.iter().any(|m| {
                        matches!(m.event(), UffdEvent::Remove { .. } | UffdEvent::Unmap { .. })
                    });
                    if !removals {
                        // A fault read and never answered is sent round by a successor's wake.
                        self.clear_mark();
                    }
                    let mut inline_zeros = 0;
                    for msg in &events {
                        match msg.event() {
                            UffdEvent::Pagefault { address, .. } => {
                                self.metrics.fault();
                                let page = self.regions.page_at(address).ok_or_else(|| {
                                    PagerError::refused("a fault", "outside every region")
                                })?;
                                if inline_zeros < INLINE_ZERO_FAULTS && self.zero_inline(page) {
                                    inline_zeros += 1;
                                    continue;
                                }
                                let pager = Arc::clone(self);
                                tasks.spawn(async move { pager.fault(page).await });
                            }
                            // Recorded as they were read.
                            UffdEvent::Remove { .. } | UffdEvent::Unmap { .. } => {}
                            other => {
                                tasks.abort_all();
                                return Err(PagerError::refused(
                                    "an event",
                                    format!("{other:?}: no such feature is negotiated"),
                                ));
                            }
                        }
                    }
                    if removals {
                        self.fold_journal();
                        self.clear_mark();
                    }
                }
            }
        }
    }

    fn set_mark(&self) {
        if let Some(mark) = &self.mark {
            mark.set();
        }
    }

    fn clear_mark(&self) {
        if let Some(mark) = &self.mark
            && !*self.mark_stuck.lock()
        {
            mark.clear();
        }
    }

    /// Reads the events that wait and records their removals, under the install lock taken for
    /// write. The guest's discard goes on once its event is read: an install between that and the
    /// record would find its page neither removed nor present and bring the discarded bytes back.
    fn read_and_record(&self, events: &mut Vec<UffdMsg>) -> std::io::Result<usize> {
        let _write = self.install.write().unwrap_or_else(|e| e.into_inner());
        let read = self.uffd.read_events(events, EVENTS_PER_READ)?;
        for event in events.iter() {
            if let UffdEvent::Remove { start, end } | UffdEvent::Unmap { start, end } =
                event.event()
            {
                self.remove(start, end);
            }
        }
        Ok(read)
    }

    /// A removal: its whole pages join the removal set and leave the served set, and the
    /// journal records them. The caller holds the install lock for write.
    fn remove(&self, start: u64, end: u64) {
        for range in self.regions.whole_pages(start, end) {
            self.removed.insert(range.clone());
            self.served.remove(range.clone());
            let appended = self
                .journal
                .lock()
                .as_mut()
                .map_or(Ok(()), |j| j.append(range));
            if appended.is_err() {
                *self.mark_stuck.lock() = true;
            }
            self.metrics.removed();
        }
    }

    /// Folds a journal that grew long. The reading mark is set meanwhile: no capture reads the two
    /// records between their change.
    fn fold_journal(&self) {
        if let Some(journal) = self.journal.lock().as_mut().filter(|j| j.is_long())
            && let Err(error) = journal.fold(&self.removed)
        {
            tracing::warn!(%error, "a pager's journal of removals was not folded, and goes on as it is");
        }
    }

    /// Answers a zero fault in the loop where the claim is its own and the install does not
    /// defer; false leaves it to a task.
    fn zero_inline(&self, page: u64) -> bool {
        let Some(span) = self.plan(page) else {
            return false;
        };
        if !span.source.is_zero() {
            return false;
        }
        let Claim::Owner(guard) = self.inflight.claim(span.range()) else {
            return false;
        };
        let range = guard.span();
        let span = Span {
            pages: range.end - range.start,
            ..span
        };
        // A failure is the task's to answer: it meets it again.
        matches!(
            self.install_zero(&span),
            Ok(Installed::Done | Installed::Gone)
        )
    }

    fn plan(&self, page: u64) -> Option<Span> {
        plan_span(
            &self.chain,
            &self.removed,
            &self.served,
            &self.regions,
            page,
            self.settings.span_pages,
        )
    }

    /// One fault, under its deadline: expiry ends the pager and the VM.
    async fn fault(self: Arc<Self>, page: u64) -> Result<()> {
        let deadline = self.settings.deadline;
        match tokio::time::timeout(deadline, self.fault_once(page)).await {
            Ok(result) => result,
            Err(_) => DeadlineSnafu { deadline }.fail(),
        }
    }

    async fn fault_once(&self, page: u64) -> Result<()> {
        loop {
            if self.served.contains(page) {
                self.wake_page(page);
                return Ok(());
            }
            let span = self
                .plan(page)
                .ok_or_else(|| PagerError::refused("a fault", "outside the image"))?;
            let guard = match self.inflight.claim(span.range()) {
                Claim::Wait(released) => {
                    self.metrics.coalesced();
                    released.wait().await;
                    // A page still missing faults again.
                    self.wake_page(page);
                    return Ok(());
                }
                Claim::Owner(guard) => guard,
            };
            let range = guard.span();
            let span = Span {
                pages: range.end - range.start,
                ..span
            };
            let installed = if span.source.is_zero() {
                self.install_zero(&span)?
            } else {
                self.install_data(&span).await?
            };
            drop(guard);
            match installed {
                Installed::Done | Installed::Gone => return Ok(()),
                Installed::Deferred => {
                    // The removal count is raised: wait, resolve again (which is how the fault
                    // learns the pages are now zero) and retry, within the deadline.
                    self.metrics.deferred();
                    tokio::time::sleep(DEFER_WAIT).await;
                }
            }
        }
    }

    fn wake_page(&self, page: u64) {
        if let Some(host) = self.regions.host_of(page) {
            let _ = self.uffd.wake(host, PAGE_SIZE);
        }
    }

    /// Zeros need no removal check before their install: they cannot bring back what was
    /// discarded.
    fn install_zero(&self, span: &Span) -> Result<Installed> {
        let Some(host) = self.regions.host_of(span.first) else {
            return Ok(Installed::Gone);
        };
        let out = self.uffd.zeropage(host, span.pages * PAGE_SIZE, 0);
        let done = out.done / PAGE_SIZE;
        if done > 0 {
            self.count_served(span.first..span.first + done);
            self.metrics.zeroed(done);
        }
        match out.errno {
            None => Ok(Installed::Done),
            Some(EAGAIN) if done == 0 => Ok(Installed::Deferred),
            Some(EAGAIN) => Ok(Installed::Done),
            Some(EEXIST) => {
                self.count_served(span.first + done..span.first + done + 1);
                self.wake_page(span.first + done);
                Ok(Installed::Done)
            }
            Some(ESRCH) | Some(ENOENT) => Ok(Installed::Gone),
            Some(errno) => Err(PagerError::refused(
                "an install",
                format!("UFFDIO_ZEROPAGE answered errno {errno}"),
            )),
        }
    }

    /// Counts the pages of `range`, just filled with zeros, as served, but for those a removal took
    /// since: the kernel holds them no more, and a fault on one counted here would be woken for ever
    /// and never answered. A page removed before is left out with them: its fault is resolved again.
    fn count_served(&self, range: Range<u64>) {
        let _read = self.install.read().unwrap_or_else(|e| e.into_inner());
        self.served.insert_unless(range, &self.removed);
    }

    /// Reads a data span at foreground priority and installs each decoded piece as it arrives
    /// without waking, under the removal check; one wake covers every page installed.
    async fn install_data(&self, span: &Span) -> Result<Installed> {
        let SpanSource::Data {
            generation,
            data_page,
        } = span.source
        else {
            return Ok(Installed::Done);
        };
        let fetch = self
            .fetches
            .get(generation)
            .ok_or_else(|| PagerError::refused("a span", "a generation with no reader"))?;
        let Some(host) = self.regions.host_of(span.first) else {
            return Ok(Installed::Gone);
        };
        let mut installed = 0u64;
        let mut stop: Option<Result<Installed>> = None;
        fetch
            .fetch(
                generation,
                self.data.as_ref(),
                data_page,
                span.pages,
                ReadKind::Guest,
                |at, piece| {
                    let first = span.first + at;
                    let pages = piece.len() as u64 / PAGE_SIZE;
                    let _read = self.install.read().unwrap_or_else(|e| e.into_inner());
                    if self.removed.any_in(first..first + pages) {
                        stop = Some(Ok(Installed::Deferred));
                        return false;
                    }
                    let mut page = first;
                    while let Some(left) = piece
                        .get(((page - first) * PAGE_SIZE) as usize..)
                        .filter(|left| !left.is_empty())
                    {
                        let to = host + (page - span.first) * PAGE_SIZE;
                        let out = self.uffd.copy(to, left, UFFDIO_COPY_MODE_DONTWAKE);
                        let done = out.done / PAGE_SIZE;
                        if done > 0 {
                            self.served.insert(page..page + done);
                            installed += done;
                            page += done;
                        }
                        stop = Some(match out.errno {
                            None if page == first + pages => break,
                            // The kernel stopped at a page that is there, and says which one when
                            // asked again.
                            Some(EAGAIN) if done > 0 => continue,
                            None | Some(EAGAIN) => Ok(Installed::Deferred),
                            Some(EEXIST) => {
                                self.served.insert(page..page + 1);
                                self.wake_page(page);
                                Ok(Installed::Done)
                            }
                            Some(ESRCH) | Some(ENOENT) => Ok(Installed::Gone),
                            Some(errno) => Err(PagerError::refused(
                                "an install",
                                format!("UFFDIO_COPY answered errno {errno}"),
                            )),
                        });
                        return false;
                    }
                    true
                },
            )
            .await?;
        if installed > 0 {
            // The pages already installed are woken however the span ended.
            let _ = self.uffd.wake(host, installed * PAGE_SIZE);
            self.reads.record(span.first, installed);
            self.metrics.served(installed);
        }
        match stop {
            None => Ok(Installed::Done),
            Some(Ok(Installed::Deferred)) if installed > 0 => Ok(Installed::Done),
            Some(other) => other,
        }
    }

    /// Installs the plan window by window, in plan order.
    async fn play_back(self: Arc<Self>) {
        let mut windows = windows(&self.playback.plan).into_iter();
        let mut running = JoinSet::new();
        loop {
            while running.len() < self.playback.at_once.max(1)
                && let Some(window) = windows.next()
            {
                let pager = Arc::clone(&self);
                running.spawn(async move {
                    // One that takes too long ends alone.
                    tokio::time::timeout(pager.settings.deadline, pager.play_window(window))
                        .await
                        .unwrap_or(Ok(()))
                });
            }
            let error: agentrun_error::BoxError = match running.join_next().await {
                None => return,
                Some(Ok(Ok(()))) => continue,
                Some(Ok(Err(error))) => agentrun_error::BoxError::new(error),
                Some(Err(_)) => agentrun_error::BoxError::new(PagerError::refused(
                    "a window of the playback",
                    "its task panicked",
                )),
            };
            tracing::warn!(%error, "a guest's playback ends early: it faults the rest in");
            return;
        }
    }

    /// Installs the data pages of `window` that are not there. Zeros are left to the guest's faults,
    /// which the loop answers with no read.
    async fn play_window(&self, window: Range<u64>) -> Result<()> {
        let mut page = window.start;
        while page < window.end {
            let left = window.end - page;
            let served = self.served.run_from(page, left);
            if served > 0 {
                page += served;
                continue;
            }
            let span = plan_span(
                &self.chain,
                &self.removed,
                &self.served,
                &self.regions,
                page,
                left,
            )
            .ok_or_else(|| PagerError::refused("a playback", "a page outside the image"))?;
            if let SpanSource::Data {
                generation,
                data_page,
            } = span.source
            {
                self.play_span(&span, generation, data_page).await?;
            }
            page += span.pages;
        }
        Ok(())
    }

    /// Reads a data span at background priority and installs what arrives.
    async fn play_span(&self, span: &Span, generation: usize, data_page: u64) -> Result<()> {
        let fetch = self
            .fetches
            .get(generation)
            .ok_or_else(|| PagerError::refused("a playback", "a generation with no reader"))?;
        let mut failed = Ok(());
        fetch
            .fetch(
                generation,
                self.data.as_ref(),
                data_page,
                span.pages,
                ReadKind::Startup { urgent: false },
                |at, piece| match self.play_piece(span.first + at, piece) {
                    Ok(goes_on) => goes_on,
                    Err(error) => {
                        failed = Err(error);
                        false
                    }
                },
            )
            .await?;
        failed
    }

    /// Installs `piece` from page `first` on, but for the pages that are there and those the guest
    /// discarded, under the removal check. Whether the span goes on: not where a discard is under
    /// way or the VMM is gone. An install wakes whoever waits for its pages.
    fn play_piece(&self, first: u64, piece: &[u8]) -> Result<bool> {
        let _read = self.install.read().unwrap_or_else(|e| e.into_inner());
        let end = first + piece.len() as u64 / PAGE_SIZE;
        let mut page = first;
        while page < end {
            if self.served.contains(page) || self.removed.contains(page) {
                page += 1;
                continue;
            }
            let stop = |set: &PageSet| set.first_in(page..end).unwrap_or(end);
            let run = page..stop(&self.served).min(stop(&self.removed));
            let bytes = |page: u64| ((page - first) * PAGE_SIZE) as usize;
            let (Some(host), Some(src)) = (
                self.regions.host_of(page),
                piece.get(bytes(run.start)..bytes(run.end)),
            ) else {
                return Err(PagerError::refused(
                    "a playback",
                    "a page outside the image",
                ));
            };
            let out = self.uffd.copy(host, src, 0);
            let done = out.done / PAGE_SIZE;
            self.served.insert(page..page + done);
            self.metrics.played(done);
            page += done;
            match out.errno {
                None if page >= run.end => {}
                // The kernel stopped at a page that is there, and says which one when asked again.
                Some(EAGAIN) if done > 0 => {}
                // A fault installed it meanwhile.
                Some(EEXIST) => {
                    self.served.insert(page..page + 1);
                    page += 1;
                }
                None | Some(EAGAIN | ESRCH | ENOENT) => return Ok(false),
                Some(errno) => {
                    return Err(PagerError::refused(
                        "a playback",
                        format!("UFFDIO_COPY answered errno {errno}"),
                    ));
                }
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "fault.test.rs"]
mod tests;
