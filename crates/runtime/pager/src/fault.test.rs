use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::pending;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;

use agentrun_artifact_format::{GenerationBitmap, ObjectName};
use agentrun_error::BoxError;
use agentrun_remote_reads::{BoxFuture, ObjectRef};
use agentrun_uffd_sys::abi::{
    UFFD_EVENT_FORK, UFFD_EVENT_PAGEFAULT, UFFD_EVENT_REMOVE, UFFD_EVENT_UNMAP,
};

use super::*;
use crate::chain::{GenerationPages, PageSource};
use crate::metrics::METRICS;
use crate::succession::journal_records;

const PAGES: u64 = 64;
/// Where the guest's memory starts in the fake VMM's address space.
const BASE: u64 = 0x4000_0000;
const ENODEV: i32 = 19;
const EAGAIN: i32 = 11;
const EEXIST: i32 = 17;
const ENOENT: i32 = 2;

/// The one region of a guest of `pages` pages.
fn regions(pages: u64) -> Regions {
    let size = pages * PAGE_SIZE;
    let body = format!(r#"[{{"base_host_virt_addr":{BASE},"size":{size},"offset":0}}]"#);
    Regions::parse(body.as_bytes(), size).unwrap()
}

/// An install as the fake kernel saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Copy { at: u64, len: u64, mode: u64 },
    Zero { at: u64, len: u64 },
    Wake { at: u64, len: u64 },
}

#[derive(Default)]
struct Kernel {
    queue: VecDeque<UffdMsg>,
    /// How a read answers once the queue is empty and the address space is gone: `Some(0)` a
    /// read of nothing, another value that errno.
    gone: Option<i32>,
    /// The guest's present pages, by host address.
    pages: BTreeMap<u64, Vec<u8>>,
    calls: Vec<Call>,
    /// Answers for the next installs: pages installed, then the errno that stops it.
    answers: VecDeque<(u64, i32)>,
    /// Runs once, after the next fill with zeros and before its caller goes on.
    after_zero: Option<Hook>,
    /// Runs once, as the next events are handed over.
    at_read: Option<Hook>,
}

type Hook = Box<dyn FnOnce() + Send>;

/// A VMM's `userfaultfd` and guest memory stood in for: events wait in a queue behind a
/// doorbell socket the runtime's reactor watches, and installs fill a map of present pages,
/// refusing a present one as the kernel does.
struct FakeUffd {
    doorbell: UnixStream,
    ring: parking_lot::Mutex<UnixStream>,
    kernel: parking_lot::Mutex<Kernel>,
}

impl FakeUffd {
    fn new() -> Arc<Self> {
        let (doorbell, ring) = UnixStream::pair().unwrap();
        doorbell.set_nonblocking(true).unwrap();
        Arc::new(FakeUffd {
            doorbell,
            ring: parking_lot::Mutex::new(ring),
            kernel: parking_lot::Mutex::new(Kernel::default()),
        })
    }

    fn ring(&self) {
        let _ = self.ring.lock().write_all(&[1]);
    }

    fn push(&self, events: &[UffdMsg]) {
        self.kernel.lock().queue.extend(events);
        self.ring();
    }

    /// The address space ends: reads answer `how` once the queue drains.
    fn end(&self, how: i32) {
        self.kernel.lock().gone = Some(how);
        self.ring();
    }

    fn present(&self, page: u64) -> Option<Vec<u8>> {
        self.kernel.lock().pages.get(&host(page)).cloned()
    }

    /// The guest discards `page`: the kernel drops it, then tells the pager.
    fn discard(&self, page: u64) {
        self.kernel.lock().pages.remove(&host(page));
        self.push(&[removal(page, page + 1)]);
    }

    fn calls(&self) -> Vec<Call> {
        self.kernel.lock().calls.clone()
    }

    /// Installs `pages` pages from `at` with `bytes` (zeros where none), as the kernel does.
    fn install(&self, at: u64, len: u64, bytes: Option<&[u8]>) -> Install {
        let mut kernel = self.kernel.lock();
        let (limit, errno) = match kernel.answers.pop_front() {
            Some((pages, errno)) => (pages * PAGE_SIZE, Some(errno)),
            None => (len, None),
        };
        let mut done = 0;
        while done < len.min(limit) {
            let address = at + done;
            if kernel.pages.contains_key(&address) {
                // After pages that went in, the kernel says only that it stopped.
                let errno = if done == 0 { EEXIST } else { EAGAIN };
                return Install {
                    done,
                    errno: Some(errno),
                };
            }
            let page = match bytes {
                Some(bytes) => bytes[done as usize..(done + PAGE_SIZE) as usize].to_vec(),
                None => vec![0; PAGE_SIZE as usize],
            };
            kernel.pages.insert(address, page);
            done += PAGE_SIZE;
        }
        Install { done, errno }
    }
}

impl FaultSource for FakeUffd {
    type Readiness = OwnedFd;

    fn readable(this: &Arc<Self>) -> std::io::Result<AsyncFd<OwnedFd>> {
        agentrun_uffd_sys::register_readable_fd(OwnedFd::from(this.doorbell.try_clone()?))
    }

    fn read_events(&self, out: &mut Vec<UffdMsg>, max: usize) -> std::io::Result<usize> {
        let mut bell = [0u8; 64];
        while matches!((&self.doorbell).read(&mut bell), Ok(n) if n > 0) {}
        let mut kernel = self.kernel.lock();
        let take = kernel.queue.len().min(max);
        if take == 0 {
            return match kernel.gone {
                Some(0) => Ok(0),
                Some(errno) => Err(std::io::Error::from_raw_os_error(errno)),
                None => Err(std::io::ErrorKind::WouldBlock.into()),
            };
        }
        out.extend(kernel.queue.drain(..take));
        if let Some(hook) = kernel.at_read.take() {
            hook();
        }
        // Readable stays readable: events left, or an address space that is gone.
        if !kernel.queue.is_empty() || kernel.gone.is_some() {
            drop(kernel);
            self.ring();
        }
        Ok(take)
    }

    fn copy(&self, dst: u64, src: &[u8], mode: u64) -> Install {
        let len = src.len() as u64;
        self.kernel
            .lock()
            .calls
            .push(Call::Copy { at: dst, len, mode });
        self.install(dst, len, Some(src))
    }

    fn zeropage(&self, start: u64, len: u64, _mode: u64) -> Install {
        self.kernel.lock().calls.push(Call::Zero { at: start, len });
        let filled = self.install(start, len, None);
        let hook = self.kernel.lock().after_zero.take();
        if let Some(hook) = hook {
            hook();
        }
        filled
    }

    fn wake(&self, start: u64, len: u64) -> std::io::Result<()> {
        self.kernel.lock().calls.push(Call::Wake { at: start, len });
        Ok(())
    }
}

/// A shared handle the pager owns: the test keeps the same fake.
#[derive(Clone)]
struct Shared(Arc<FakeUffd>);

impl FaultSource for Shared {
    type Readiness = OwnedFd;

    fn readable(this: &Arc<Self>) -> std::io::Result<AsyncFd<OwnedFd>> {
        FakeUffd::readable(&this.0)
    }

    fn read_events(&self, out: &mut Vec<UffdMsg>, max: usize) -> std::io::Result<usize> {
        self.0.read_events(out, max)
    }

    fn copy(&self, dst: u64, src: &[u8], mode: u64) -> Install {
        self.0.copy(dst, src, mode)
    }

    fn zeropage(&self, start: u64, len: u64, mode: u64) -> Install {
        self.0.zeropage(start, len, mode)
    }

    fn wake(&self, start: u64, len: u64) -> std::io::Result<()> {
        self.0.wake(start, len)
    }
}

fn host(page: u64) -> u64 {
    BASE + page * PAGE_SIZE
}

fn fault(page: u64) -> UffdMsg {
    // A fault names the byte touched, anywhere in the page.
    UffdMsg::with_words(UFFD_EVENT_PAGEFAULT, [0, host(page) + 123, 0])
}

fn removal(first: u64, end: u64) -> UffdMsg {
    UffdMsg::with_words(UFFD_EVENT_REMOVE, [host(first), host(end), 0])
}

/// Objects in memory, read as the range broker would; a read of an object not there never
/// ends.
struct Objects(HashMap<ObjectName, Vec<u8>>);

impl DataReader for Objects {
    fn read<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        _kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            let Some(data) = self.0.get(&object.name) else {
                return pending().await;
            };
            let at = offset as usize;
            buf.copy_from_slice(&data[at..at + buf.len()]);
            Ok(())
        })
    }
}

fn name(seed: u8) -> ObjectName {
    ObjectName::parse(&format!("sha256:{}", format!("{seed:02x}").repeat(32))).unwrap()
}

/// A generation owning `owned` pages, `zero` of them as zero, and its packed data.
fn generation(
    seed: u8,
    owned: impl Fn(u64) -> bool,
    zero: impl Fn(u64) -> bool,
) -> (GenerationPages, Vec<u8>) {
    let mut owned_map = GenerationBitmap::new(PAGES);
    let mut zero_map = GenerationBitmap::new(PAGES);
    let mut data = Vec::new();
    for page in 0..PAGES {
        if !owned(page) {
            continue;
        }
        owned_map.set(page);
        if zero(page) {
            zero_map.set(page);
        } else {
            data.extend((0..PAGE_SIZE).map(|i| seed ^ (page as u8).wrapping_mul(31) ^ (i as u8)));
        }
    }
    (
        GenerationPages {
            owned: owned_map,
            zero: zero_map,
        },
        data,
    )
}

/// A chain of two generations: the base owns every page, one in three as zero; the top owns
/// pages 20 to 40, one in five of them as zero.
struct Image {
    chain: GenerationChain,
    data: Vec<Vec<u8>>,
}

impl Image {
    fn new() -> Self {
        let (base, base_data) = generation(0x11, |_| true, |p| p % 3 == 1);
        let (top, top_data) = generation(0x77, |p| (20..40).contains(&p), |p| p % 5 == 0);
        Image {
            chain: GenerationChain::from_bitmaps(PAGES, vec![base, top]).unwrap(),
            data: vec![base_data, top_data],
        }
    }

    fn expected(&self, page: u64) -> Vec<u8> {
        match self.chain.resolve(page) {
            PageSource::Data {
                generation,
                data_page,
            } => {
                let at = (data_page * PAGE_SIZE) as usize;
                self.data[generation][at..at + PAGE_SIZE as usize].to_vec()
            }
            PageSource::Zero { .. } | PageSource::Unowned => vec![0; PAGE_SIZE as usize],
        }
    }

    fn is_data(&self, page: u64) -> bool {
        matches!(self.chain.resolve(page), PageSource::Data { .. })
    }

    /// A pager over the image and `uffd`; `readable` names the objects the reader finds (a
    /// read of the others never ends).
    fn pager(
        &self,
        uffd: &Arc<FakeUffd>,
        readable: &[usize],
        settings: PagerSettings,
        journal: Option<RemovalJournal>,
        mark: Option<ReadingMark>,
    ) -> Arc<Pager<Shared>> {
        self.playing(uffd, readable, settings, (journal, mark), &[])
    }

    /// [`Image::pager`] that plays `plan` back.
    fn playing(
        &self,
        uffd: &Arc<FakeUffd>,
        readable: &[usize],
        settings: PagerSettings,
        (journal, mark): (Option<RemovalJournal>, Option<ReadingMark>),
        plan: &[Range<u64>],
    ) -> Arc<Pager<Shared>> {
        let objects = readable
            .iter()
            .map(|&g| (name(g as u8 + 1), self.data[g].clone()))
            .collect();
        let fetches = (0..self.data.len())
            .map(|g| PageFetch::Raw {
                object: ObjectRef::new(name(g as u8 + 1), self.data[g].len() as u64),
            })
            .collect();
        Pager::new(PagerParts {
            chain: self.chain.clone(),
            fetches,
            data: Arc::new(Objects(objects)),
            regions: regions(PAGES),
            uffd: Shared(Arc::clone(uffd)),
            journal,
            mark,
            playback: PlaybackInstall {
                plan: plan.to_vec(),
                at_once: 2,
            },
            settings,
            metrics: &METRICS,
        })
        .unwrap()
    }
}

fn settings(span_pages: u64) -> PagerSettings {
    PagerSettings {
        span_pages,
        ..PagerSettings::default()
    }
}

/// Waits until `page` is present in the guest, as a faulting thread waits in the kernel.
async fn present(uffd: &FakeUffd, page: u64) -> Vec<u8> {
    for _ in 0..5_000 {
        if let Some(bytes) = uffd.present(page) {
            return bytes;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("page {page} was never installed");
}

/// Whether `page` is in the pager's read record, what it plays back included.
fn was_read<F: FaultSource>(pager: &Pager<F>, page: u64) -> bool {
    let runs = pager.read_record().runs();
    (runs.iter()).any(|run| (run.first_page..run.first_page + run.pages).contains(&page))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn faults_install_the_chain_and_wake_every_data_page_installed() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    let serving = tokio::spawn({
        let pager = Arc::clone(&pager);
        async move { pager.serve(None, false, pending()).await }
    });
    // Faults in bursts larger than one read, each page touched twice.
    for round in 0..2 {
        let events: Vec<UffdMsg> = (0..PAGES).rev().map(fault).collect();
        for chunk in events.chunks(40) {
            uffd.push(chunk);
        }
        for page in 0..PAGES {
            assert!(
                present(&uffd, page).await == image.expected(page),
                "page {page}, round {round}"
            );
        }
    }
    assert_eq!(pager.served().count(), PAGES);
    for page in 0..PAGES {
        assert_eq!(was_read(&pager, page), image.is_data(page), "{page}");
    }
    // Data goes in without a wake, and one wake per span covers what it installed; zeros wake
    // as they install.
    let calls = uffd.calls();
    for call in &calls {
        if let Call::Copy { mode, .. } = call {
            assert_eq!(*mode, UFFDIO_COPY_MODE_DONTWAKE);
        }
    }
    let copied: u64 = calls
        .iter()
        .map(|c| match c {
            Call::Copy { len, .. } => *len,
            _ => 0,
        })
        .sum();
    let woken_after_copy: u64 = calls
        .windows(2)
        .filter_map(|w| match w {
            [Call::Copy { .. }, Call::Wake { len, .. }] => Some(*len),
            _ => None,
        })
        .sum();
    assert!(copied > 0);
    assert!(woken_after_copy > 0);
    assert!(!serving.is_finished());
    serving.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_discarded_page_joins_the_removal_set_and_faults_back_as_zero() {
    let image = Image::new();
    let dir = tempfile::tempdir().unwrap();
    let journal_path = dir.path().join("removals");
    let journal = RemovalJournal::open(&journal_path, &dir.path().join("discarded")).unwrap();
    let mark = ReadingMark::create(&dir.path().join("reading")).unwrap();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(4), Some(journal), Some(mark));
    let serving = tokio::spawn({
        let pager = Arc::clone(&pager);
        async move { pager.serve(None, false, pending()).await }
    });
    let page = 22;
    assert!(image.is_data(page));
    uffd.push(&[fault(page)]);
    assert_eq!(present(&uffd, page).await, image.expected(page));
    assert!(pager.served().contains(page));

    uffd.discard(page);
    for _ in 0..5_000 {
        if pager.removed().contains(page) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(pager.removed().contains(page));
    assert!(!pager.served().contains(page));
    // An unmap counts the same, for whole pages only.
    uffd.push(&[UffdMsg::with_words(
        UFFD_EVENT_UNMAP,
        [host(50) + 1, host(53), 0],
    )]);
    uffd.push(&[fault(page)]);
    assert!(present(&uffd, page).await.iter().all(|b| *b == 0));
    for _ in 0..5_000 {
        if pager.removed().contains(51) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(pager.removed().contains(51) && pager.removed().contains(52));
    assert!(!pager.removed().contains(50), "a part page is not removed");
    let records = journal_records(&std::fs::read(&journal_path).unwrap()).unwrap();
    assert!(records.contains(&(page..page + 1)), "{records:?}");
    assert!(records.contains(&(51..53)), "{records:?}");
    serving.abort();
}

#[tokio::test]
async fn the_loop_ends_when_the_address_space_is_gone() {
    for how in [ENODEV, 0] {
        let image = Image::new();
        let uffd = FakeUffd::new();
        let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
        uffd.end(how);
        let end = tokio::time::timeout(Duration::from_secs(5), pager.serve(None, false, pending()))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(end, FaultEnd::VmmExited);
    }
    // The descriptor says nothing of it while the pager holds it: the VMM's own end does.
    let image = Image::new();
    let pager = image.pager(&FakeUffd::new(), &[0, 1], settings(8), None, None);
    let end = tokio::time::timeout(Duration::from_secs(5), pager.serve(None, false, async {}));
    assert_eq!(end.await.unwrap().unwrap(), FaultEnd::VmmExited);
    // Any other read error is the pager's failure.
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    uffd.end(5);
    assert!(pager.serve(None, false, pending()).await.is_err());
}

#[tokio::test]
async fn an_event_no_feature_asked_for_or_a_fault_outside_the_image_ends_the_loop() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    uffd.push(&[UffdMsg::with_words(UFFD_EVENT_FORK, [7, 0, 0])]);
    let error = pager.serve(None, false, pending()).await.unwrap_err();
    assert!(error.to_string().contains("refused"), "{error}");

    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    uffd.push(&[UffdMsg::with_words(
        UFFD_EVENT_PAGEFAULT,
        [0, BASE + PAGES * PAGE_SIZE, 0],
    )]);
    assert!(pager.serve(None, false, pending()).await.is_err());
}

#[tokio::test]
async fn a_takeover_publishes_its_receipt_and_wakes_every_region() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    let dir = tempfile::tempdir().unwrap();
    let receipt = dir.path().join("armed.json");
    uffd.end(ENODEV);
    let calls = || uffd.calls().len();
    let armed = Box::new(|| {
        assert_eq!(calls(), 0);
        crate::write_replacing(&receipt, b"armed")
    });
    let end = pager.serve(Some(armed), true, pending()).await.unwrap();
    assert_eq!(end, FaultEnd::VmmExited);
    assert_eq!(std::fs::read(&receipt).unwrap(), b"armed");
    assert_eq!(
        uffd.calls(),
        [Call::Wake {
            at: BASE,
            len: PAGES * PAGE_SIZE
        }]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_present_page_ends_a_span_and_is_woken_and_counted_served() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    // Pages 21 to 24 are data pages of the top generation, one span; page 23 is in the guest
    // already.
    assert!((21..25).all(|p| image.is_data(p)));
    let mut kernel_page = vec![0xee; PAGE_SIZE as usize];
    kernel_page[0] = 1;
    uffd.kernel
        .lock()
        .pages
        .insert(host(23), kernel_page.clone());
    let serving = tokio::spawn({
        let pager = Arc::clone(&pager);
        async move { pager.serve(None, false, pending()).await }
    });
    uffd.push(&[fault(21)]);
    assert_eq!(present(&uffd, 21).await, image.expected(21));
    for _ in 0..5_000 {
        if pager.served().contains(23) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(pager.served().contains(22) && pager.served().contains(23));
    assert!(
        !pager.served().contains(24),
        "the copy stopped at the present page"
    );
    assert_eq!(uffd.present(23).unwrap(), kernel_page, "never overwritten");
    let calls = uffd.calls();
    assert!(calls.contains(&Call::Wake {
        at: host(23),
        len: PAGE_SIZE
    }));
    assert!(calls.contains(&Call::Wake {
        at: host(21),
        len: 2 * PAGE_SIZE
    }));
    // The page past it faults in on its own.
    uffd.push(&[fault(24)]);
    assert_eq!(present(&uffd, 24).await, image.expected(24));
    serving.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deferred_install_waits_and_tries_again() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(1), None, None);
    let serving = tokio::spawn({
        let pager = Arc::clone(&pager);
        async move { pager.serve(None, false, pending()).await }
    });
    // A data page and a zero page each meet an unread removal (`EAGAIN`, nothing installed).
    let (data, zero) = (3, 4);
    assert!(image.is_data(data) && !image.is_data(zero));
    uffd.kernel.lock().answers.extend([(0, EAGAIN)]);
    uffd.push(&[fault(data)]);
    assert_eq!(present(&uffd, data).await, image.expected(data));
    uffd.kernel.lock().answers.extend([(0, EAGAIN)]);
    uffd.push(&[fault(zero)]);
    assert!(present(&uffd, zero).await.iter().all(|b| *b == 0));
    let calls = uffd.calls();
    let copies = calls
        .iter()
        .filter(|c| matches!(c, Call::Copy { at, .. } if *at == host(data)))
        .count();
    let zeros = calls
        .iter()
        .filter(|c| matches!(c, Call::Zero { at, .. } if *at == host(zero)))
        .count();
    assert_eq!((copies, zeros), (2, 2));
    serving.abort();
}

#[tokio::test]
async fn an_address_space_gone_mid_install_ends_the_fault_quietly() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(1), None, None);
    uffd.kernel.lock().answers.extend([(0, ENOENT)]);
    uffd.push(&[fault(3)]);
    uffd.end(ENODEV);
    let end = tokio::time::timeout(Duration::from_secs(5), pager.serve(None, false, pending()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(end, FaultEnd::VmmExited);
    assert!(!pager.served().contains(3));
}

#[tokio::test]
async fn an_install_the_kernel_refuses_otherwise_ends_the_pager() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(1), None, None);
    uffd.kernel.lock().answers.extend([(0, 14)]);
    uffd.push(&[fault(3)]);
    let error = tokio::time::timeout(Duration::from_secs(5), pager.serve(None, false, pending()))
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("refused"), "{error}");
}

#[tokio::test]
async fn a_fault_past_its_deadline_ends_the_pager() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    // The base's object never answers.
    let pager = image.pager(
        &uffd,
        &[1],
        PagerSettings {
            span_pages: 1,
            deadline: Duration::from_millis(50),
        },
        None,
        None,
    );
    uffd.push(&[fault(3)]);
    let error = tokio::time::timeout(Duration::from_secs(5), pager.serve(None, false, pending()))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(error, PagerError::Deadline { .. }), "{error:?}");
}

#[test]
fn a_pager_whose_regions_do_not_hold_the_chain_is_refused() {
    let image = Image::new();
    let parts = PagerParts {
        chain: image.chain.clone(),
        fetches: Vec::new(),
        data: Arc::new(Objects(HashMap::new())),
        regions: regions(PAGES - 1),
        uffd: Shared(FakeUffd::new()),
        journal: None,
        mark: None,
        playback: PlaybackInstall::default(),
        settings: PagerSettings::default(),
        metrics: &METRICS,
    };
    assert!(Pager::new(parts).is_err());
}

#[tokio::test]
async fn a_page_removed_right_after_its_zero_fill_is_not_counted_served() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(1), None, None);
    let zero = 4;
    assert!(!image.is_data(zero));
    // The guest discards the page between the fill and its count, and the loop records it.
    let (seen, kernel) = (Arc::clone(&pager), Arc::clone(&uffd));
    uffd.kernel.lock().after_zero = Some(Box::new(move || {
        kernel.kernel.lock().pages.remove(&host(zero));
        let _write = seen.install.write().unwrap();
        seen.remove(host(zero), host(zero + 1));
    }));
    let serving = tokio::spawn({
        let pager = Arc::clone(&pager);
        async move { pager.serve(None, false, pending()).await }
    });
    uffd.push(&[fault(zero)]);
    for _ in 0..5_000 {
        if pager.removed().contains(zero) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(pager.removed().contains(zero));
    // The next touch is answered with a page, not with a wake alone.
    uffd.push(&[fault(zero)]);
    assert!(present(&uffd, zero).await.iter().all(|b| *b == 0));
    assert!(!pager.served().contains(zero));
    serving.abort();
}

#[tokio::test]
async fn no_install_runs_between_a_removals_read_and_its_record() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(1), None, None);
    let (seen, told) = (Arc::clone(&pager), Arc::new(Mutex::new(None)));
    let tell = Arc::clone(&told);
    uffd.kernel.lock().at_read = Some(Box::new(move || {
        *tell.lock() = Some(seen.install.try_read().is_err());
    }));
    let serving = tokio::spawn({
        let pager = Arc::clone(&pager);
        async move { pager.serve(None, false, pending()).await }
    });
    uffd.discard(3);
    for _ in 0..5_000 {
        if pager.removed().contains(3) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(pager.removed().contains(3));
    assert_eq!(*told.lock(), Some(true), "installs wait for the record");
    serving.abort();
}

#[tokio::test]
async fn a_zero_fill_the_kernel_refuses_ends_the_pager() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(1), None, None);
    assert!(!image.is_data(4));
    // The loop tries it first and then its task.
    uffd.kernel.lock().answers.extend([(0, 14), (0, 14)]);
    uffd.push(&[fault(4)]);
    let error = tokio::time::timeout(Duration::from_secs(5), pager.serve(None, false, pending()))
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("ZEROPAGE"), "{error}");
}

fn serving(
    pager: &Arc<Pager<Shared>>,
    takeover: bool,
) -> tokio::task::JoinHandle<Result<FaultEnd>> {
    let pager = Arc::clone(pager);
    tokio::spawn(async move { pager.serve(None, takeover, pending()).await })
}

/// The bytes of `pages` as the chain holds them, zeros where it has none.
fn bytes_of(image: &Image, pages: Range<u64>) -> Vec<u8> {
    pages.flat_map(|page| image.expected(page)).collect()
}

#[tokio::test]
async fn a_playback_installs_its_plan_with_no_fault_and_leaves_zeros_to_the_guest() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let plan = [30..PAGES, 0..10];
    let pager = image.playing(&uffd, &[0, 1], settings(8), (None, None), &plan);
    let loop_ = serving(&pager, false);
    let planned = |page: u64| !(10..30).contains(&page);
    for page in (0..PAGES).filter(|page| planned(*page) && image.is_data(*page)) {
        assert!(
            present(&uffd, page).await == image.expected(page),
            "page {page}"
        );
    }
    for page in (0..PAGES).filter(|page| !planned(*page) || !image.is_data(*page)) {
        assert!(uffd.present(page).is_none(), "page {page}");
        assert!(!pager.served().contains(page), "page {page}");
    }
    // What nobody asked for is no first read, and each install wakes who waits.
    assert_eq!(pager.read_record().reads(), 0);
    assert!((0..PAGES).all(|page| was_read(&pager, page) == planned(page)));
    for call in uffd.calls() {
        assert!(matches!(call, Call::Copy { mode: 0, .. }), "{call:?}");
    }
    // The guest faults the rest in, and its touch of a page that is there is a wake.
    uffd.push(&[fault(31), fault(11), fault(12)]);
    assert!(present(&uffd, 11).await == image.expected(11));
    assert!(present(&uffd, 12).await == image.expected(12));
    uffd.end(ENODEV);
    assert_eq!(loop_.await.unwrap().unwrap(), FaultEnd::VmmExited);
}

#[tokio::test]
async fn a_successor_plays_nothing_back() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let plan = [0..1, 1..PAGES];
    let pager = image.playing(&uffd, &[0, 1], settings(8), (None, None), &plan);
    let loop_ = serving(&pager, true);
    uffd.push(&[fault(0)]);
    present(&uffd, 0).await;
    uffd.end(ENODEV);
    loop_.await.unwrap().unwrap();
    let copies = uffd.calls();
    let copies = copies.iter().filter(|c| matches!(c, Call::Copy { .. }));
    assert_eq!(copies.count(), 1);
}

#[test]
fn a_piece_of_a_playback_goes_around_what_is_there_and_what_was_discarded() {
    let image = Image::new();
    let uffd = FakeUffd::new();
    let pager = image.pager(&uffd, &[0, 1], settings(8), None, None);
    let piece = bytes_of(&image, 0..16);
    // Page 3 was discarded, page 6 is served, and page 9 was installed a moment ago.
    pager.removed.insert(3..4);
    pager.served.insert(6..7);
    uffd.kernel.lock().pages.insert(host(9), vec![7; 4]);
    assert!(pager.play_piece(0, &piece).unwrap());
    for page in 0..16 {
        let there = uffd.present(page);
        match page {
            3 | 6 => assert!(there.is_none(), "page {page}"),
            9 => assert_eq!(there.unwrap(), vec![7; 4], "a present page stays"),
            _ => assert!(there.unwrap() == image.expected(page), "page {page}"),
        }
    }
    assert!(pager.served().contains(9));
    assert!(!pager.served().contains(3));

    // A discard under way, or a VMM that is gone, ends the span; what went in counts.
    for errno in [EAGAIN, ESRCH] {
        uffd.kernel.lock().answers.extend([(2, EAGAIN), (0, errno)]);
        let piece = bytes_of(&image, 40..44);
        let at = if errno == EAGAIN { 40 } else { 44 };
        assert!(!pager.play_piece(at, &piece).unwrap());
        assert_eq!(pager.served().run_from(at, 4), 2, "errno {errno}");
    }
    uffd.kernel.lock().answers.push_back((0, 14));
    let error = pager.play_piece(50, &bytes_of(&image, 50..51)).unwrap_err();
    assert!(error.to_string().contains("errno 14"), "{error}");
}

#[tokio::test]
async fn a_playback_that_fails_or_never_ends_leaves_the_guest_its_faults() {
    let image = Image::new();
    for refused in [false, true] {
        let uffd = FakeUffd::new();
        // The top generation's object never answers; the base's installs are refused once.
        let limit = PagerSettings {
            span_pages: 1,
            deadline: Duration::from_millis(50),
        };
        if refused {
            uffd.kernel.lock().answers.push_back((0, 14));
        }
        let plan = if refused {
            [0..10, 10..20]
        } else {
            [20..30, 30..40]
        };
        let pager = image.playing(&uffd, &[0], limit, (None, None), &plan);
        let loop_ = serving(&pager, false);
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(!loop_.is_finished(), "refused {refused}");
        uffd.push(&[fault(0), fault(50)]);
        for page in [0, 50] {
            assert!(present(&uffd, page).await == image.expected(page));
        }
        uffd.end(ENODEV);
        assert_eq!(loop_.await.unwrap().unwrap(), FaultEnd::VmmExited);
    }
}

#[tokio::test]
async fn a_long_journal_is_folded_by_the_loop_and_a_successor_finds_every_page() {
    use crate::peer::PeerIdentity;
    use crate::succession::{JOURNAL_FOLD_BYTES, Records, VmRecord};
    let image = Image::new();
    let uffd = FakeUffd::new();
    let dir = tempfile::tempdir().unwrap();
    let records = Records::in_dir(dir.path());
    let peer = PeerIdentity {
        pid: 1,
        start_time: 2,
        uid: 3,
    };
    let vm = VmRecord::new(peer, &regions(PAGES));
    let (mut journal, mark) = records.begin(&vm).unwrap();
    // One record short of its fold, each of page 1.
    while !journal.is_long() {
        journal.append(1..2).unwrap();
    }
    let path = dir.path().join("pager.removals");
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(JOURNAL_FOLD_BYTES - 16).unwrap();
    drop(journal);
    let journal = RemovalJournal::open(&path, &dir.path().join("pager.discarded")).unwrap();
    let pager = image.pager(&uffd, &[0, 1], settings(1), Some(journal), Some(mark));
    pager.removed.insert(1..2);
    let loop_ = serving(&pager, false);
    uffd.discard(5);
    for _ in 0..5_000 {
        if std::fs::metadata(&path).unwrap().len() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    uffd.discard(7);
    uffd.end(ENODEV);
    loop_.await.unwrap().unwrap();
    let left = records.inherit(&vm.peer, PAGES).unwrap();
    assert_eq!(left.removed, pager.removed().to_bitmap());
    assert_eq!(left.regions, regions(PAGES));

    // The successor answers each of them with zeros.
    let uffd = FakeUffd::new();
    let next = image.pager(&uffd, &[0, 1], settings(1), None, None);
    next.inherit(&left.removed).unwrap();
    let loop_ = serving(&next, true);
    uffd.push(&[fault(1), fault(5), fault(7), fault(0)]);
    for page in [1, 5, 7] {
        assert!(present(&uffd, page).await.iter().all(|byte| *byte == 0));
    }
    assert!(present(&uffd, 0).await == image.expected(0));
    uffd.end(ENODEV);
    loop_.await.unwrap().unwrap();
}
