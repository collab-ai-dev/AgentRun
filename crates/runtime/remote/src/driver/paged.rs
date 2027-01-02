//! Memory backings without a device: a pager of its own answers each guest's page faults, for a
//! host whose kernel serves no block device from user space.
//!
//! - **The open** answers at once. The chain's indexes are read while the VMM starts; the socket is
//!   bound once the control process says which process it may be, and the receipt
//!   (`pager.armed.json`) is published as the fault loop begins: no guest runs before it.
//! - **The pager** is a task of the serving runtime that ends with its VMM. What it fails for ends
//!   the backing, and with it the guest.
//! - **A new process** takes each guest over by the records that its pager left, where
//!   [`PagerTerms::takes_over`] allows it. The guests' descriptors are in the VMMs, where the
//!   process reaches only before it holds itself to a ruleset: it takes them all at its start
//!   ([`left_guests`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::MemoryChainDocument;
use agentrun_pager::LeftGuests;
use agentrun_remote_reads::ReadTerms;
use tokio::runtime::Handle;

use super::reading::Reading;
use crate::backing::{BackingDriver, BackingKind, BackingPaths, OpenContext, ServedBacking};
use crate::error::{RemoteError, Result, UnsupportedSnafu};
use crate::fill::FillSources;
use crate::peer::client::PeerClient;
use crate::records::backing::{MemoryBackingSpec, RootfsBackingSpec};

/// How guests are paged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagerTerms {
    /// A new process takes over the guests that a gone one paged (`remote_memory.pager_recovery`).
    pub takes_over: bool,
}

/// The guests that an earlier process with the records under `system_dir` paged. To be asked while
/// the process may still trace their VMMs.
pub fn left_guests(system_dir: &Path) -> LeftGuests {
    let kind = BackingPaths::new(system_dir).kind_dir(BackingKind::Memory);
    let dirs = std::fs::read_dir(kind).into_iter().flatten().flatten();
    LeftGuests::of(dirs.map(|dir| dir.path()))
}

/// What serves backings on a host with no device plane: memory by pagers, and no root.
pub struct Paging {
    reading: Reading,
    terms: PagerTerms,
    left: Arc<LeftGuests>,
}

impl std::fmt::Debug for Paging {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paging")
            .field("terms", &self.terms)
            .finish_non_exhaustive()
    }
}

impl Paging {
    /// Pagers under `terms` that read through `sources` and the complete stores `complete` under
    /// `reads`, and run on `runtime`; `peers` reads the holders that discovery names.
    pub fn new(
        terms: PagerTerms,
        sources: FillSources,
        complete: &[PathBuf],
        reads: ReadTerms,
        runtime: Handle,
        peers: Option<Arc<PeerClient>>,
    ) -> Self {
        let mut reading = Reading::new(sources, complete, reads, runtime);
        reading.set_peers(peers);
        Paging {
            reading,
            terms,
            left: Arc::default(),
        }
    }

    /// The same, taking the guests of an earlier process over from `left`.
    pub fn with_left(mut self, left: Arc<LeftGuests>) -> Self {
        self.left = left;
        self
    }
}

impl BackingDriver for Paging {
    fn open_memory(
        &self,
        spec: &MemoryBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        if spec.device.is_some() {
            return UnsupportedSnafu {
                what: "a memory device on this host",
            }
            .fail();
        }
        open(&self.reading, Some(self.terms), &self.left, spec, ctx)
    }

    fn open_rootfs(
        &self,
        _spec: &RootfsBackingSpec,
        _ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        UnsupportedSnafu {
            what: "a remote root on this host",
        }
        .fail()
    }

    fn pages_memory(&self) -> bool {
        cfg!(target_os = "linux")
    }

    fn end_reopen(&self, _members_unknown: bool) {
        self.left.clear();
    }

    fn check_devices(&self) {
        self.reading.generations.sweep();
    }
}

/// Opens the memory backing that `spec` names without a device, or takes its guest over where
/// `spec` says so, from `left`; `terms` is none where the node allows no pager.
pub(super) fn open(
    reading: &Reading,
    terms: Option<PagerTerms>,
    left: &LeftGuests,
    spec: &MemoryBackingSpec,
    ctx: OpenContext,
) -> Result<Box<dyn ServedBacking>> {
    let Some(terms) = terms else {
        return Err(RemoteError::refused(
            "the pager of guests' faults is off: a memory backing needs a memory device",
            false,
        ));
    };
    if spec.take_over.is_some() && !terms.takes_over {
        return Err(RemoteError::refused(
            "its pager is gone, and this node takes no guest over from one",
            false,
        ));
    }
    let document = MemoryChainDocument::decode(spec.manifest.as_bytes()).map_err(|error| {
        RemoteError::refused(format!("the memory chain does not decode: {error}"), false)
    })?;
    serve(reading, left, spec, document.document().total_pages(), ctx)
}

#[cfg(not(target_os = "linux"))]
fn serve(
    _reading: &Reading,
    _left: &LeftGuests,
    _spec: &MemoryBackingSpec,
    _pages: u64,
    _ctx: OpenContext,
) -> Result<Box<dyn ServedBacking>> {
    UnsupportedSnafu {
        what: "a pager of guests' faults on this system",
    }
    .fail()
}

// `userfaultfd` is Linux's alone.
#[cfg(target_os = "linux")]
use linux::serve;

#[cfg(target_os = "linux")]
mod linux {
    use std::future::Future;
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

    use agentrun_artifact_format::PAGE_SIZE;
    use agentrun_pager::{
        Armed, FaultSource, HandshakeSocket, Inherited, LeftGuests, Pager, PagerError, PagerParts,
        PagerSettings, PeerIdentity, PlaybackInstall, Records, VmRecord, VmmWatch,
    };
    use agentrun_remote_reads::{BrokerObject, RangeBroker};
    use agentrun_ublk::BlockFile;
    use agentrun_uffd_sys::{Install, UffdMsg, Userfaultfd};
    use parking_lot::Mutex;
    use snafu::ResultExt;
    use tokio::io::unix::AsyncFd;
    use tokio::runtime::Handle;
    use tokio::sync::oneshot;
    use tokio::task::JoinSet;

    use super::super::playback;
    use super::super::reading::Reading;
    use super::super::shared::DeviceReads;
    use crate::backing::{
        BackingEvents, ExpectedVmm, Liveness, OpenContext, PresentedDevice, ServedBacking,
    };
    use crate::chains::OpenedMemory;
    use crate::error::{PagerSnafu, RemoteError, Result, TaskSnafu, chain_text};
    use crate::records::backing::{ArmedPagerReceipt, MEMORY_ARMED, MemoryBackingSpec};
    use crate::records::{RecordDir, RecordVersion};

    /// How long a chain's indexes and its VMM's handshake take at most, from the open on.
    const ARMING_WAIT: Duration = Duration::from_secs(120);

    /// A guest's memory served by a pager.
    #[derive(Debug)]
    struct PagedMemory {
        /// Takes the VMM that the pager waits for; none once it was named.
        vmm: Mutex<Option<oneshot::Sender<ExpectedVmm>>>,
        /// What the guest read first, from the arming on.
        reads: Arc<OnceLock<DeviceReads>>,
        records: RecordDir,
        liveness: Arc<Liveness>,
        /// The pager: aborted as this goes.
        pager: JoinSet<()>,
        runtime: Handle,
    }

    /// What one pager starts from.
    struct Paged {
        reading: Reading,
        spec: Arc<MemoryBackingSpec>,
        /// The image's pages.
        pages: u64,
        vmm: oneshot::Receiver<ExpectedVmm>,
        /// The VMM of a pager that is gone, and its descriptor.
        left: Option<(PeerIdentity, Userfaultfd)>,
        reads: Arc<OnceLock<DeviceReads>>,
        records: RecordDir,
        liveness: Arc<Liveness>,
        events: BackingEvents,
    }

    /// The VMM's side, of its handshake or of the pager before this one.
    enum Arrived {
        First(Armed),
        Taken(Inherited, Userfaultfd),
    }

    pub(super) fn serve(
        reading: &Reading,
        left: &LeftGuests,
        spec: &MemoryBackingSpec,
        pages: u64,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        let left = match spec.take_over {
            Some(vmm) => {
                let peer = PeerIdentity {
                    pid: vmm.pid,
                    start_time: vmm.start_time,
                    uid: vmm.uid,
                };
                Some((peer, left.take(&peer).context(PagerSnafu)?))
            }
            None => None,
        };
        let (named, vmm) = oneshot::channel();
        let reads = Arc::new(OnceLock::new());
        let paged = Paged {
            reading: reading.clone(),
            spec: Arc::new(spec.clone()),
            pages,
            vmm,
            left,
            reads: Arc::clone(&reads),
            records: ctx.records.clone(),
            liveness: Arc::clone(&ctx.liveness),
            events: ctx.events,
        };
        let mut pager = JoinSet::new();
        pager.spawn_on(paged.run(ctx.backing), &reading.runtime);
        Ok(Box::new(PagedMemory {
            vmm: Mutex::new(Some(named)),
            reads,
            records: ctx.records,
            liveness: ctx.liveness,
            pager,
            runtime: reading.runtime.clone(),
        }))
    }

    impl ServedBacking for PagedMemory {
        fn device(&self) -> Option<PresentedDevice> {
            None
        }

        fn descriptor(&self) -> Result<Option<BlockFile>> {
            Ok(None)
        }

        fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<()> {
            let named = self.vmm.lock().take();
            named
                .and_then(|named| named.send(vmm).ok())
                .ok_or_else(|| RemoteError::refused("the pager waits for no VMM", false))
        }

        fn flush_reads(&self) -> Result<()> {
            self.reads
                .get()
                .map_or(Ok(()), |reads| reads.publish(&self.records))
        }

        fn close(self: Box<Self>) -> Result<()> {
            self.liveness.end();
            let PagedMemory {
                mut pager, runtime, ..
            } = *self;
            runtime.block_on(pager.shutdown());
            Ok(())
        }

        fn leave(self: Box<Self>) {
            // The next process's record goes on behind this one. The guest's faults wait for it in
            // the kernel.
            if let Err(error) = self.flush_reads() {
                tracing::warn!(%error, "what a guest read is not kept for the next process");
            }
            self.liveness.end();
        }
    }

    impl Paged {
        async fn run(self, backing: u64) {
            let events = self.events.clone();
            match self.page(backing).await {
                Ok(()) => tracing::debug!(backing, "a guest's pager ended with its VMM"),
                Err(error) => {
                    let reason = chain_text(&error);
                    tracing::warn!(backing, reason, "a guest's pager failed");
                    events.end(reason);
                }
            }
        }

        async fn page(self, backing: u64) -> Result<()> {
            let began = std::time::Instant::now();
            let Paged {
                reading,
                spec,
                pages,
                vmm,
                left,
                reads,
                records,
                liveness,
                ..
            } = self;
            let taken = left.is_some();
            let opening = {
                let spec = Arc::clone(&spec);
                async move {
                    tokio::task::spawn_blocking(move || reading.open_memory(&spec))
                        .await
                        .context(TaskSnafu)?
                }
            };
            let arriving = async {
                match left {
                    Some((peer, uffd)) => {
                        let dir = Records::in_dir(records.dir());
                        let inherited = dir.inherit(&peer, pages).context(PagerSnafu)?;
                        Ok((peer, Arrived::Taken(inherited, uffd)))
                    }
                    None => arrive(&spec, pages, vmm, &records).await,
                }
            };
            let (opened, (peer, arrived)) =
                within(ARMING_WAIT, async { tokio::try_join!(opening, arriving) }).await?;
            let vmm = VmmWatch::of(&peer).context(PagerSnafu)?;
            let receipt = ArmedPagerReceipt {
                version: RecordVersion::CURRENT,
                sandbox: spec.sandbox,
                execution: spec.execution,
                vmm: peer.pid,
                image_bytes: pages.saturating_mul(PAGE_SIZE),
                generations: u32::try_from(opened.1.readers.len()).unwrap_or(u32::MAX),
            };
            // The VMM's socket stays open until the pager ends: its end would tell the VMM so.
            let (pager, recorded, _socket) =
                pager(&spec, opened, (peer, arrived), &records, liveness)?;
            let _ = reads.set(DeviceReads::Memory {
                record: Arc::clone(pager.read_record()),
                plays_recorded: recorded,
            });
            let armed = || {
                tracing::debug!(
                    backing,
                    vmm = peer.pid,
                    taken,
                    took_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "a guest's pager is armed"
                );
                let published = records.publish(MEMORY_ARMED, &receipt);
                published.map_err(|error| PagerError::refused("a receipt", chain_text(&error)))
            };
            pager
                .serve(Some(Box::new(armed)), taken, vmm.ended())
                .await
                .context(PagerSnafu)?;
            Ok(())
        }
    }

    /// Waits for the VMM's name, binds the socket for it and takes its handshake. Whoever waits for
    /// a record is woken as the socket is there.
    async fn arrive(
        spec: &MemoryBackingSpec,
        pages: u64,
        vmm: oneshot::Receiver<ExpectedVmm>,
        records: &RecordDir,
    ) -> Result<(PeerIdentity, Arrived)> {
        let vmm = vmm.await.map_err(|_| {
            RemoteError::refused("the backing was closed before its VMM was named", false)
        })?;
        let peer = PeerIdentity {
            pid: vmm.pid,
            start_time: vmm.start_time,
            uid: vmm.uid,
        };
        let socket = HandshakeSocket::bind(&spec.listener_path, peer).context(PagerSnafu)?;
        records.waker().wake();
        let bytes = pages.saturating_mul(PAGE_SIZE);
        let armed = socket.accept(bytes).await.context(PagerSnafu)?;
        Ok((peer, Arrived::First(armed)))
    }

    /// The pager of the VMM that arrived, its records begun or taken over; whether it plays back what
    /// an earlier guest was recorded with; and the VMM's socket.
    fn pager(
        spec: &MemoryBackingSpec,
        (broker, opened): (RangeBroker, OpenedMemory<BrokerObject>),
        (peer, arrived): (PeerIdentity, Arrived),
        records: &RecordDir,
        liveness: Arc<Liveness>,
    ) -> Result<(Arc<Pager<Answered>>, bool, Option<tokio::net::UnixStream>)> {
        let first = matches!(arrived, Arrived::First(_));
        let (uffd, regions, journal, mark, removed, socket) = match arrived {
            Arrived::First(armed) => {
                let vm = VmRecord::new(peer, &armed.regions);
                let begun = Records::in_dir(records.dir()).begin(&vm);
                let (journal, mark) = begun.context(PagerSnafu)?;
                let socket = Some(armed.socket);
                (armed.uffd, armed.regions, journal, mark, None, socket)
            }
            Arrived::Taken(left, uffd) => {
                let removed = Some(left.removed);
                (uffd, left.regions, left.journal, left.mark, removed, None)
            }
        };
        let installs = spec.playback_install.unwrap_or(true);
        let plan = playback::plan(
            spec,
            &opened.document,
            &opened.chain,
            None,
            first && installs,
        );
        let recorded = playback::order(spec, &opened.document) == playback::RECORDED;
        let background = broker.engine().scheduler().settings().background_budget;
        let pager = Pager::new(PagerParts {
            chain: opened.chain,
            fetches: opened.readers.into_iter().map(|(fetch, _)| fetch).collect(),
            data: Arc::new(broker),
            regions,
            uffd: Answered {
                uffd: Arc::new(uffd),
                liveness,
            },
            journal: Some(journal),
            mark: Some(mark),
            playback: PlaybackInstall {
                plan,
                at_once: background,
            },
            settings: PagerSettings {
                span_pages: match spec.prefetch_pages {
                    0 => PagerSettings::default().span_pages,
                    pages => u64::from(pages),
                },
                deadline: Duration::from_millis(spec.fault_deadline_ms),
            },
            metrics: &agentrun_pager::METRICS,
        })
        .context(PagerSnafu)?;
        if let Some(removed) = &removed {
            pager.inherit(removed).context(PagerSnafu)?;
        }
        Ok((pager, recorded, socket))
    }

    async fn within<T>(bound: Duration, work: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::time::timeout(bound, work).await.unwrap_or_else(|_| {
            let secs = bound.as_secs();
            Err(RemoteError::refused(
                format!("the VMM and its memory's indexes were not there within {secs} s"),
                true,
            ))
        })
    }

    /// A VMM's `userfaultfd` whose every answer moves the backing's liveness count.
    struct Answered {
        uffd: Arc<Userfaultfd>,
        liveness: Arc<Liveness>,
    }

    impl Answered {
        fn count(&self, install: Install) -> Install {
            self.liveness.add(install.done / PAGE_SIZE);
            install
        }
    }

    impl FaultSource for Answered {
        type Readiness = <Userfaultfd as FaultSource>::Readiness;

        fn readable(this: &Arc<Self>) -> std::io::Result<AsyncFd<Self::Readiness>> {
            <Userfaultfd as FaultSource>::readable(&this.uffd)
        }

        fn read_events(&self, out: &mut Vec<UffdMsg>, max: usize) -> std::io::Result<usize> {
            self.uffd.read_events(out, max)
        }

        fn copy(&self, dst: u64, src: &[u8], mode: u64) -> Install {
            self.count(self.uffd.copy(dst, src, mode))
        }

        fn zeropage(&self, start: u64, len: u64, mode: u64) -> Install {
            self.count(self.uffd.zeropage(start, len, mode))
        }

        fn wake(&self, start: u64, len: u64) -> std::io::Result<()> {
            self.liveness.add(1);
            self.uffd.wake(start, len)
        }
    }
}

#[cfg(test)]
#[path = "paged.test.rs"]
mod tests;
