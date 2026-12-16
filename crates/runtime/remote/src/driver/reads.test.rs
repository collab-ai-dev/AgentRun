use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_artifact_format::{
    Generation, GenerationBitmap, GenerationData, ObjectName, PAGE_SIZE,
};
use agentrun_layer_codec::SliceError;
use agentrun_pager::{DeviceKind, GenerationChain, GenerationPages, PageFetch};
use agentrun_remote_reads::{BoxFuture, ObjectRef, ReadKind};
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
            self.waiting.lock().push(buf.len());
            self.go.notified().await;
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

fn backing(held_pages: u64, reader: Arc<Slow>, room: Arc<DetachedRoom>) -> MemoryReads<Half> {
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
    MemoryReads::new(source, waiting, Handle::current(), room)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_of_held_bytes_is_answered_at_once_and_one_that_must_fetch_is_handed_off() {
    let reader = Arc::new(Slow {
        data: bytes(),
        go: Notify::new(),
        reads: AtomicUsize::new(0),
        waiting: Mutex::new(Vec::new()),
    });
    let backing = backing(4, Arc::clone(&reader), Arc::new(DetachedRoom::default()));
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_past_the_room_makes_no_buffer_until_it_has_room() {
    let reader = Arc::new(Slow {
        data: bytes(),
        go: Notify::new(),
        reads: AtomicUsize::new(0),
        waiting: Mutex::new(Vec::new()),
    });
    // Room for one page.
    let room = Arc::new(DetachedRoom::new(PAGE_SIZE));
    let backing = backing(0, Arc::clone(&reader), Arc::clone(&room));
    let answers: Vec<_> = (0..3).map(|_| Arc::new(Mutex::new(None::<bool>))).collect();
    for (n, answer) in answers.iter().enumerate() {
        let noted = Arc::clone(answer);
        let done = Detached::new(move |_, read| *noted.lock() = Some(read.is_ok()));
        backing.read_detached(n as u64 * PAGE_SIZE, PAGE_SIZE as usize, done);
    }
    // Only one of the three is reading: the others wait for room, holding no buffer.
    while reader.waiting.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert_eq!(reader.waiting.lock().len(), 1);
    assert_eq!(room.free_bytes(), 0);
    // Each lands as the one before it gives its room back.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while answers.iter().any(|answer| answer.lock().is_none()) {
        assert!(std::time::Instant::now() < deadline, "a read never landed");
        reader.go.notify_waiters();
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    assert!(answers.iter().all(|answer| answer.lock().unwrap()));
    assert_eq!(room.free_bytes(), PAGE_SIZE);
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
            backing(0, Arc::clone(&reader), Arc::new(DetachedRoom::default()))
        };
        let noted = Arc::clone(&answered);
        let done = Detached::new(move |_, read| *noted.lock() = Some(read.is_ok()));
        backing.read_detached(0, PAGE_SIZE as usize, done);
        runtime.shutdown_timeout(std::time::Duration::from_millis(50));
    }
    // The task was dropped with the runtime: its hand-off answered the read.
    assert_eq!(*answered.lock(), Some(false));
}
