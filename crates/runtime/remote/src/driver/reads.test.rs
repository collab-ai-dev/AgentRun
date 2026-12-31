use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_artifact_format::{
    Generation, GenerationBitmap, GenerationData, ObjectName, PAGE_SIZE,
};
use agentrun_layer_codec::SliceError;
use agentrun_pager::{DeviceKind, GenerationChain, GenerationPages, PageFetch};
use agentrun_remote_reads::{BoxFuture, Delivered, ObjectRef, ReadKind};
use parking_lot::Mutex;
use tokio::sync::Notify;

use super::*;

const PAGES: u64 = 8;

fn name(seed: u8) -> ObjectName {
    ObjectName::parse(&format!("sha256:{}", format!("{seed:02x}").repeat(32))).unwrap()
}

fn bytes() -> Vec<u8> {
    (0..PAGES * PAGE_SIZE)
        .map(|i| ((i / PAGE_SIZE) as u8).wrapping_mul(13) ^ (i as u8))
        .collect()
}

/// The object's bytes as a source that holds the first half and waits for the rest.
struct Half {
    data: Vec<u8>,
    held_pages: u64,
}

impl ByteSource for Half {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), SliceError> {
        self.data.as_slice().read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        offset + length <= self.held_pages * PAGE_SIZE
    }
}

/// A reader that waits to be let go before it answers, and counts its reads.
struct Slow {
    data: Vec<u8>,
    go: Notify,
    reads: AtomicUsize,
    waiting: Mutex<Vec<usize>>,
}

impl agentrun_pager::DataReader for Slow {
    fn read<'a>(
        &'a self,
        _object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        _kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            // Listens before it says it waits: a test lets it go once it has said so.
            let go = self.go.notified();
            self.waiting.lock().push(buf.len());
            go.await;
            self.reads.fetch_add(1, Ordering::SeqCst);
            let at = offset as usize;
            buf.copy_from_slice(&self.data[at..at + buf.len()]);
            Ok(())
        })
    }
}

fn chain() -> GenerationChain {
    let mut whole = GenerationPages {
        owned: GenerationBitmap::new(PAGES),
        zero: GenerationBitmap::new(PAGES),
    };
    for p in 0..PAGES {
        whole.owned.set(p);
    }
    GenerationChain::from_bitmaps(PAGES, vec![whole]).unwrap()
}

fn fetch() -> PageFetch {
    let generation = Generation {
        owned: agentrun_artifact_format::ChainObject {
            media_type: "application/octet-stream".to_owned(),
            name: name(200),
            size: 8,
        },
        zero: agentrun_artifact_format::ChainObject {
            media_type: "application/octet-stream".to_owned(),
            name: name(201),
            size: 8,
        },
        data: GenerationData::Raw {
            object: agentrun_artifact_format::ChainObject {
                media_type: "application/octet-stream".to_owned(),
                name: name(1),
                size: PAGES * PAGE_SIZE,
            },
        },
        owned_pages: PAGES,
        zero_pages: 0,
    };
    PageFetch::open(&generation, None).unwrap()
}

fn backing(held_pages: u64, reader: Arc<Slow>, rooms: ReadRooms) -> MemoryReads<Half> {
    let source = Arc::new(
        DeviceSource::new(
            DeviceKind::Whole,
            chain(),
            vec![(
                fetch(),
                Some(Half {
                    data: bytes(),
                    held_pages,
                }),
            )],
        )
        .unwrap(),
    );
    let waiting = Arc::new(WaitingSource::new(
        Arc::clone(&source),
        reader,
        ReadKind::Guest,
    ));
    MemoryReads::new(
        source,
        waiting,
        Handle::current(),
        (rooms, std::time::Duration::from_secs(30)),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_of_held_bytes_is_answered_at_once_and_one_that_must_fetch_is_handed_off() {
    let reader = Arc::new(Slow {
        data: bytes(),
        go: Notify::new(),
        reads: AtomicUsize::new(0),
        waiting: Mutex::new(Vec::new()),
    });
    let backing = backing(4, Arc::clone(&reader), ReadRooms::default());
    // The first four pages are held: no read goes out.
    let mut held = vec![0u8; 2 * PAGE_SIZE as usize];
    assert!(backing.read_now(0, &mut held).unwrap());
    assert_eq!(held, bytes()[..2 * PAGE_SIZE as usize]);
    assert_eq!(reader.reads.load(Ordering::SeqCst), 0);
    // The rest is not: it is handed off and answered once its fetch lands.
    let mut rest = vec![0u8; PAGE_SIZE as usize];
    assert!(!backing.read_now(5 * PAGE_SIZE, &mut rest).unwrap());
    let answered = Arc::new(Mutex::new(None));
    let noted = Arc::clone(&answered);
    let done = Detached::new(move |buf, read| *noted.lock() = Some((buf, read.is_ok())));
    assert!(matches!(
        backing.read_detached(5 * PAGE_SIZE, PAGE_SIZE as usize, done),
        Handed::Started
    ));
    while reader.waiting.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    reader.go.notify_waiters();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while answered.lock().is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the read never landed"
        );
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    let (buf, ok) = answered.lock().take().unwrap();
    assert!(ok);
    assert_eq!(buf, bytes()[5 * PAGE_SIZE as usize..6 * PAGE_SIZE as usize]);
}

/// Reads of a reader with no cache fetch with their buffers, in the room of such reads: past it
/// they wait, holding none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_past_the_room_makes_no_buffer_until_it_has_room() {
    let reader = slow();
    // Room for one page.
    let rooms = ReadRooms::of(PAGE_SIZE, PAGE_SIZE);
    let backing = backing(0, Arc::clone(&reader), rooms.clone());
    let answers: Vec<_> = (0..3).map(|n| hand_at(&backing, n, 1)).collect();
    // Only one of the three is reading: the others wait for room, holding no buffer.
    while reader.waiting.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert_eq!(reader.waiting.lock().len(), 1);
    assert_eq!(rooms.free_to_fetch(), 0);
    assert_eq!(
        rooms.free(),
        PAGE_SIZE,
        "a read that fetches holds none of it"
    );
    // Each lands as the one before it gives its room back.
    for answered in &answers {
        assert!(answer(&reader, answered).await.1);
    }
    assert_eq!(rooms.free_to_fetch(), PAGE_SIZE);
}

#[test]
fn a_read_whose_runtime_is_gone_is_answered_eio() {
    let reader = Arc::new(Slow {
        data: bytes(),
        go: Notify::new(),
        reads: AtomicUsize::new(0),
        waiting: Mutex::new(Vec::new()),
    });
    let answered = Arc::new(Mutex::new(None));
    {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let backing = {
            let _guard = runtime.enter();
            backing(0, Arc::clone(&reader), ReadRooms::default())
        };
        let noted = Arc::clone(&answered);
        let done = Detached::new(move |_, read| *noted.lock() = Some(read.is_ok()));
        backing.read_detached(0, PAGE_SIZE as usize, done);
        runtime.shutdown_timeout(std::time::Duration::from_millis(50));
    }
    // The task was dropped with the runtime: its hand-off answered the read.
    assert_eq!(*answered.lock(), Some(false));
}

fn slow() -> Arc<Slow> {
    Arc::new(Slow {
        data: bytes(),
        go: Notify::new(),
        reads: AtomicUsize::new(0),
        waiting: Mutex::new(Vec::new()),
    })
}

/// The slot a detached read's answer lands in: its bytes, and whether the read succeeded.
type Answered = Arc<Mutex<Option<(Vec<u8>, bool)>>>;

/// Hands `pages` pages at 0 to `backing`'s detached read; its answer lands in the slot answered.
fn hand<S: ByteSource + Send + Sync + 'static>(backing: &MemoryReads<S>, pages: u64) -> Answered {
    hand_at(backing, 0, pages)
}

/// [`hand`] of `pages` pages from page `first`.
fn hand_at<S: ByteSource + Send + Sync + 'static>(
    backing: &MemoryReads<S>,
    first: u64,
    pages: u64,
) -> Answered {
    let answered = Arc::new(Mutex::new(None));
    let noted = Arc::clone(&answered);
    let done = Detached::new(move |buf, read| *noted.lock() = Some((buf, read.is_ok())));
    assert!(matches!(
        backing.read_detached(first * PAGE_SIZE, (pages * PAGE_SIZE) as usize, done),
        Handed::Started
    ));
    answered
}

/// Lets `reader` answer until `answered` holds the read's answer.
async fn answer(reader: &Slow, answered: &Mutex<Option<(Vec<u8>, bool)>>) -> (Vec<u8>, bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(answer) = answered.lock().take() {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the read never landed"
        );
        reader.go.notify_waiters();
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
}

/// What a node's cache holds, by page: a warm lands there.
#[derive(Default)]
struct Cache {
    held: Mutex<std::collections::BTreeSet<u64>>,
    /// The pages of a source that answers nothing.
    silent: std::ops::Range<u64>,
    warmed: AtomicUsize,
}

struct Cached {
    data: Vec<u8>,
    cache: Arc<Cache>,
}

impl ByteSource for Cached {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), SliceError> {
        self.data.as_slice().read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        let held = self.cache.held.lock();
        (offset / PAGE_SIZE..(offset + length).div_ceil(PAGE_SIZE)).all(|page| held.contains(&page))
    }
}

impl agentrun_pager::DataReader for Cache {
    fn read<'a>(
        &'a self,
        _object: &'a ObjectRef,
        _offset: u64,
        _buf: &'a mut [u8],
        _kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        panic!("no read fetches with its buffer");
    }

    fn warm_guest<'a>(
        &'a self,
        _object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<Delivered, BoxError>> {
        Box::pin(async move {
            let pages = offset / PAGE_SIZE..(offset + length).div_ceil(PAGE_SIZE);
            self.warmed.fetch_add(1, Ordering::SeqCst);
            if self.silent.contains(&pages.start) {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            self.held.lock().extend(pages);
            Ok(Delivered::default())
        })
    }
}

/// Reads that wait for a source that answers nothing take none of the room: another guest's read,
/// whose source answers, is served beside them, and they end at their deadline.
#[tokio::test(start_paused = true)]
async fn reads_of_a_silent_source_hold_no_room_from_another_guest() {
    let cache = Arc::new(Cache {
        silent: 0..4,
        ..Cache::default()
    });
    let held = Cached {
        data: bytes(),
        cache: Arc::clone(&cache),
    };
    let source = DeviceSource::new(DeviceKind::Whole, chain(), vec![(fetch(), Some(held))]);
    let source = Arc::new(source.unwrap());
    let reader = Arc::clone(&cache) as Arc<dyn agentrun_pager::DataReader>;
    let waiting = WaitingSource::new(Arc::clone(&source), reader, ReadKind::Guest);
    // Room for four pages, and twenty reads of four pages that nothing answers.
    let rooms = ReadRooms::of(4 * PAGE_SIZE, PAGE_SIZE);
    let limits = (rooms.clone(), std::time::Duration::from_secs(30));
    let backing = MemoryReads::new(source, Arc::new(waiting), Handle::current(), limits);
    let begun = tokio::time::Instant::now();
    let silent: Vec<_> = (0..20).map(|_| hand(&backing, 4)).collect();
    while cache.warmed.load(Ordering::SeqCst) < silent.len() {
        tokio::task::yield_now().await;
    }
    assert_eq!(rooms.free(), 4 * PAGE_SIZE);
    let other = hand_at(&backing, 5, 1);
    while other.lock().is_none() {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    assert!(begun.elapsed() < std::time::Duration::from_millis(50));
    let (buf, ok) = other.lock().take().unwrap();
    assert!(ok);
    assert_eq!(buf, bytes()[5 * PAGE_SIZE as usize..6 * PAGE_SIZE as usize]);
    assert!(silent.iter().all(|answered| answered.lock().is_none()));
    tokio::time::sleep(std::time::Duration::from_secs(31)).await;
    for answered in &silent {
        let (buf, ok) = answered.lock().take().unwrap();
        assert!(!ok && buf.is_empty(), "it made no buffer");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_read_takes_room_for_its_whole_length_when_the_room_is_nearly_full() {
    let reader = slow();
    let rooms = ReadRooms::of(4 * PAGE_SIZE, 4 * PAGE_SIZE);
    let by = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    // 12 KiB of the 16 are held by reads already served.
    let mut held = Vec::new();
    for _ in 0..3 {
        held.push(rooms.to_serve(PAGE_SIZE as usize, by).await.unwrap());
    }
    let backing = backing(0, Arc::clone(&reader), rooms.clone());
    let answered = hand(&backing, 2);
    // Its 8 KiB are not free: it neither reads nor makes its buffer.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(reader.waiting.lock().is_empty());
    // Another 4 KiB go back: its 8 KiB are free, and it reads.
    drop(held.pop());
    let (buf, ok) = answer(&reader, &answered).await;
    assert!(ok);
    assert_eq!(buf, bytes()[..2 * PAGE_SIZE as usize]);
    assert_eq!(*reader.waiting.lock(), vec![2 * PAGE_SIZE as usize]);
    drop(held);
    assert_eq!(
        (rooms.free(), rooms.free_to_fetch()),
        (4 * PAGE_SIZE, 4 * PAGE_SIZE),
        "its room went back with its answer"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_larger_than_the_room_waits_for_the_whole_room() {
    let reader = slow();
    let rooms = ReadRooms::of(4 * PAGE_SIZE, 4 * PAGE_SIZE);
    let by = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    let held = rooms.to_serve(PAGE_SIZE as usize, by).await.unwrap();
    let backing = backing(0, Arc::clone(&reader), rooms.clone());
    // 32 KiB against a room of 16: it waits for all 16.
    let answered = hand(&backing, PAGES);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(reader.waiting.lock().is_empty());
    drop(held);
    let (buf, ok) = answer(&reader, &answered).await;
    assert!(ok);
    assert_eq!(buf, bytes(), "it still answers every byte it was asked");
    assert_eq!(rooms.free(), 4 * PAGE_SIZE);
}

/// A read that fetches with its buffer and one that waits for the room it holds are both answered
/// `EIO` at their deadline, from their hand-off.
#[tokio::test(start_paused = true)]
async fn a_read_and_one_that_waits_for_its_room_end_at_their_deadline() {
    let reader = slow();
    let rooms = ReadRooms::of(PAGE_SIZE, PAGE_SIZE);
    let backing = backing(0, Arc::clone(&reader), rooms.clone());
    let ends_at_its_deadline = async |answered: Answered| {
        tokio::time::sleep(std::time::Duration::from_secs(29)).await;
        assert!(answered.lock().is_none());
        assert_eq!(rooms.free_to_fetch(), 0);
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let is_ok = answered.lock().as_ref().map(|(_, ok)| *ok);
        assert_eq!(is_ok, Some(false), "answered EIO at its deadline");
    };
    let answered = hand_at(&backing, 0, 1);
    while reader.waiting.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    ends_at_its_deadline(answered).await;
    assert_eq!(rooms.free_to_fetch(), PAGE_SIZE);
    // One that finds the room taken for all its time reads nothing.
    let far = tokio::time::Instant::now() + std::time::Duration::from_secs(1000);
    let held = rooms.to_fetch(PAGE_SIZE as usize, far).await.unwrap();
    ends_at_its_deadline(hand_at(&backing, 1, 1)).await;
    assert_eq!(reader.waiting.lock().len(), 1, "it never read");
    drop(held);
    assert_eq!(rooms.free_to_fetch(), PAGE_SIZE);
}
