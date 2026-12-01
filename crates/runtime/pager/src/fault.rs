//! The fault loop (Linux): one task a VM on the serving runtime, the one reader of the VMM's
//! `userfaultfd`. Faults it cannot answer at once run as tasks of their own; removals are
//! handled in the loop, so the removal set changes before any later event is dispatched.
//!
//! The pager holds no permits: a faulting thread is blocked in the kernel until its page is
//! installed, so faults in flight cannot outnumber the threads touching guest memory, and the
//! range broker's foreground places bound the fetches. A loop that waited for a permit would
//! stop reading events, and an unread removal is the one thing that must not happen.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use agentrun_artifact_format::PAGE_SIZE;
use agentrun_remote_reads::ReadKind;
use agentrun_uffd_sys::abi::UFFDIO_COPY_MODE_DONTWAKE;
use agentrun_uffd_sys::{UffdEvent, UffdMsg, Userfaultfd};
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::io::Interest;
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinSet;

use crate::chain::GenerationChain;
use crate::error::{DeadlineSnafu, IoSnafu, PagerError, Result};
use crate::fetch::{DataReader, PageFetch};
use crate::geometry::{MAX_HANDSHAKE_BYTES, Regions};
use crate::inflight::{Claim, InFlight};
use crate::metrics::PagerMetrics;
use crate::peer::{PeerIdentity, read_start_time, staging_name};
use crate::sets::PageSet;
use crate::span::{Span, SpanSource, plan_span};
use crate::succession::{ReadingMark, RemovalJournal, write_replacing};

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

/// How a pager ended without failing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultEnd {
    /// The VMM's address space is gone (`ENODEV`, or a read of no event).
    VmmExited,
}

/// One VM's pager: its chain, its sets and its descriptor.
pub struct Pager {
    chain: GenerationChain,
    fetches: Vec<PageFetch>,
    data: Arc<dyn DataReader>,
    regions: Regions,
    removed: PageSet,
    served: PageSet,
    read_record: PageSet,
    inflight: Arc<InFlight>,
    // Data installs take it for read, removals for write: the install-time removal check is
    // the one ordering point between a copy resolved before a discard and the discard.
    install: RwLock<()>,
    journal: Mutex<Option<RemovalJournal>>,
    mark: Option<ReadingMark>,
    // A removal that could not be journaled leaves the reading mark set for good.
    mark_stuck: Mutex<bool>,
    uffd: Arc<Userfaultfd>,
    settings: PagerSettings,
    metrics: &'static PagerMetrics,
}

impl std::fmt::Debug for Pager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pager")
            .field("pages", &self.chain.pages())
            .field("served", &self.served.count())
            .field("removed", &self.removed.count())
            .finish()
    }
}

/// What a pager starts from.
pub struct PagerParts {
    pub chain: GenerationChain,
    /// Each generation's data reader, base first.
    pub fetches: Vec<PageFetch>,
    pub data: Arc<dyn DataReader>,
    pub regions: Regions,
    pub uffd: Userfaultfd,
    /// The succession records, where the pager keeps them.
    pub journal: Option<RemovalJournal>,
    pub mark: Option<ReadingMark>,
    pub settings: PagerSettings,
    pub metrics: &'static PagerMetrics,
}

impl std::fmt::Debug for PagerParts {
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

impl Pager {
    /// A pager over `parts`; the regions must hold the chain's image.
    pub fn new(parts: PagerParts) -> Result<Arc<Self>> {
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
            read_record: PageSet::new(pages),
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
            settings: parts.settings,
            metrics: parts.metrics,
        }))
    }

    /// The pages the guest discarded (loaded from a predecessor's records before serving).
    pub fn removed(&self) -> &PageSet {
        &self.removed
    }

    /// The pages installed, data or zero.
    pub fn served(&self) -> &PageSet {
        &self.served
    }

    /// The data pages served: the read record.
    pub fn read_record(&self) -> &PageSet {
        &self.read_record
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

    /// The fault loop. `receipt`, where given, is published just before the first wait; a
    /// takeover wakes every region after it.
    pub async fn serve(
        self: &Arc<Self>,
        receipt: Option<&Path>,
        takeover: bool,
    ) -> Result<FaultEnd> {
        let fd = agentrun_uffd_sys::register_readable(&self.uffd).context(IoSnafu {
            op: "register the userfaultfd",
        })?;
        if let Some(path) = receipt {
            write_replacing(path, b"{\"armed\":true}")?;
        }
        if takeover {
            self.wake_all()?;
        }
        let mut tasks: JoinSet<Result<()>> = JoinSet::new();
        let mut events: Vec<UffdMsg> = Vec::with_capacity(EVENTS_PER_READ);
        loop {
            tokio::select! {
                biased;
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
                    match self.uffd.read_events(&mut events, EVENTS_PER_READ) {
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
                            UffdEvent::Remove { start, end } | UffdEvent::Unmap { start, end } => {
                                self.remove(start, end);
                            }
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

    /// A removal: its whole pages join the removal set and leave the served set, and the
    /// journal records them, under the install lock taken for write.
    fn remove(&self, start: u64, end: u64) {
        let ranges = self.regions.whole_pages(start, end);
        let _write = self.install.write().unwrap_or_else(|e| e.into_inner());
        for range in ranges {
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
        !matches!(self.install_zero(&span), Installed::Deferred)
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
                self.install_zero(&span)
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

    /// Zeros need no removal check: they cannot bring back what was discarded.
    fn install_zero(&self, span: &Span) -> Installed {
        let Some(host) = self.regions.host_of(span.first) else {
            return Installed::Gone;
        };
        let out = self.uffd.zeropage(host, span.pages * PAGE_SIZE, 0);
        let done = out.done / PAGE_SIZE;
        if done > 0 {
            self.served.insert(span.first..span.first + done);
            self.metrics.zeroed(done);
        }
        match out.errno {
            None => Installed::Done,
            Some(EAGAIN) if done == 0 => Installed::Deferred,
            Some(EAGAIN) => Installed::Done,
            Some(EEXIST) => {
                self.served.insert(span.first + done..span.first + done + 1);
                self.wake_page(span.first + done);
                Installed::Done
            }
            Some(_) => Installed::Gone,
        }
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
                    let out =
                        self.uffd
                            .copy(host + at * PAGE_SIZE, piece, UFFDIO_COPY_MODE_DONTWAKE);
                    let done = out.done / PAGE_SIZE;
                    if done > 0 {
                        self.served.insert(first..first + done);
                        self.read_record.insert(first..first + done);
                        installed += done;
                    }
                    match out.errno {
                        None if done == pages => true,
                        None | Some(EAGAIN) => {
                            stop = Some(Ok(Installed::Deferred));
                            false
                        }
                        Some(EEXIST) => {
                            self.served.insert(first + done..first + done + 1);
                            self.wake_page(first + done);
                            stop = Some(Ok(Installed::Done));
                            false
                        }
                        Some(ESRCH) | Some(ENOENT) => {
                            stop = Some(Ok(Installed::Gone));
                            false
                        }
                        Some(errno) => {
                            stop = Some(Err(PagerError::refused(
                                "an install",
                                format!("UFFDIO_COPY answered errno {errno}"),
                            )));
                            false
                        }
                    }
                },
            )
            .await?;
        if installed > 0 {
            // The pages already installed are woken however the span ended.
            let _ = self.uffd.wake(host, installed * PAGE_SIZE);
            self.metrics.served(installed);
        }
        match stop {
            None => Ok(Installed::Done),
            Some(Ok(Installed::Deferred)) if installed > 0 => Ok(Installed::Done),
            Some(other) => other,
        }
    }
}

/// The VMM's end of the handshake: its descriptor, its regions, and the socket the pager keeps
/// open (closing it would tell the VMM its handler is gone).
#[derive(Debug)]
pub struct Armed {
    pub uffd: Userfaultfd,
    pub regions: Regions,
    pub socket: UnixStream,
}

/// The socket a VMM connects to: bound under its staging name, mode 0600, given to the VMM's
/// uid, then renamed into place; unlinked when dropped.
#[derive(Debug)]
pub struct HandshakeSocket {
    listener: UnixListener,
    path: PathBuf,
    expected: PeerIdentity,
}

impl HandshakeSocket {
    /// Binds the socket at `path` for the VMM `expected`; a stale file is removed first.
    pub fn bind(path: &Path, expected: PeerIdentity) -> Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| PagerError::refused("a socket path", "no file name"))?;
        let staging = path.with_file_name(staging_name(name));
        let op = |what: &str| format!("{what} {}", staging.display());
        let _ = std::fs::remove_file(&staging);
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(&staging).context(IoSnafu { op: op("bind") })?;
        std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o600))
            .context(IoSnafu { op: op("chmod") })?;
        std::os::unix::fs::chown(&staging, Some(expected.uid), None)
            .context(IoSnafu { op: op("chown") })?;
        std::fs::rename(&staging, path).context(IoSnafu { op: op("rename") })?;
        Ok(HandshakeSocket {
            listener,
            path: path.to_path_buf(),
            expected,
        })
    }

    /// Takes the one connection on readiness, unlinks the path, checks the peer, and reads one
    /// message within 10 s: exactly one descriptor and the regions of an image of
    /// `image_bytes`. The descriptor is made non-blocking whatever flags the VMM set.
    pub async fn accept(self, image_bytes: u64) -> Result<Armed> {
        let (socket, _) = self.listener.accept().await.context(IoSnafu {
            op: "accept the VMM",
        })?;
        let _ = std::fs::remove_file(&self.path);
        let peer =
            agentrun_uffd_sys::peer_credentials(&socket).context(IoSnafu { op: "SO_PEERCRED" })?;
        self.expected
            .check(peer.pid, peer.uid, read_start_time(peer.pid)?)?;
        let mut body = vec![0u8; MAX_HANDSHAKE_BYTES];
        let received = tokio::time::timeout(HANDSHAKE_WAIT, async {
            loop {
                socket.readable().await?;
                match socket.try_io(Interest::READABLE, || {
                    agentrun_uffd_sys::receive(&socket, &mut body)
                }) {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                    other => return other,
                }
            }
        })
        .await
        .map_err(|_| PagerError::refused("a handshake", "no message within 10 s"))?
        .context(IoSnafu {
            op: "receive the handshake",
        })?;
        if received.truncated || received.descriptors.len() != 1 {
            return Err(PagerError::refused(
                "a handshake",
                format!(
                    "{} descriptors{}",
                    received.descriptors.len(),
                    if received.truncated {
                        ", truncated"
                    } else {
                        ""
                    }
                ),
            ));
        }
        let regions = Regions::parse(body.get(..received.bytes).unwrap_or_default(), image_bytes)?;
        let Some(fd) = received.descriptors.into_iter().next() else {
            return Err(PagerError::refused("a handshake", "no descriptor"));
        };
        let uffd = Userfaultfd::from_fd(fd);
        uffd.set_nonblocking().context(IoSnafu {
            op: "make the userfaultfd non-blocking",
        })?;
        Ok(Armed {
            uffd,
            regions,
            socket,
        })
    }
}

impl Drop for HandshakeSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A replacement takes the VMM's descriptor: the one `userfaultfd` among its descriptors, by
/// `pidfd_getfd`, made non-blocking.
pub fn take_over(pid: i32) -> Result<Userfaultfd> {
    let number = agentrun_uffd_sys::find_userfaultfd(pid).context(IoSnafu {
        op: format!("find the userfaultfd of {pid}"),
    })?;
    let fd = agentrun_uffd_sys::take_descriptor(pid, number).context(IoSnafu {
        op: format!("take descriptor {number} of {pid}"),
    })?;
    let uffd = Userfaultfd::from_fd(fd);
    uffd.set_nonblocking().context(IoSnafu {
        op: "make the userfaultfd non-blocking",
    })?;
    Ok(uffd)
}

#[cfg(test)]
#[path = "fault.test.rs"]
mod tests;
