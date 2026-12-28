use std::time::Duration;

use agentrun_node_channel::net::v1 as wire;
use sha2::Digest as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::*;
use crate::export::{Handle, Tree};
use crate::metrics::Procedure;
use crate::rpc::XdrOut;
use crate::rpc::tests::call;
use crate::support::sample_toolkit;

fn key() -> AdmissionKey {
    AdmissionKey {
        epoch: "e1".into(),
        mark: 3,
    }
}

fn service() -> Arc<ExportService> {
    let service = ExportService::new();
    let image = sample_toolkit();
    let digest: [u8; 32] = sha2::Sha256::digest(&image).into();
    let mut tables = service.write();
    tables.add_image_bytes(digest, Box::new(image));
    tables
        .set_table(
            &key(),
            &[wire::ExportEntry {
                index: 0,
                tree: wire::ExportTree::Mounts as i32,
                name: "0".into(),
                digest: digest.to_vec(),
                toolkit: "tk".into(),
            }],
        )
        .unwrap();
    drop(tables);
    service
}

fn marked(record: &[u8]) -> Vec<u8> {
    let mut out = ((record.len() as u32) | 0x8000_0000).to_be_bytes().to_vec();
    out.extend_from_slice(record);
    out
}

type Served = tokio::task::JoinHandle<(Result<(), Broken>, u64, u64)>;

/// Serves `connection`; answers how it ended, and the bytes it read and wrote.
fn serving(connection: ExportConnection, server: tokio::io::DuplexStream) -> Served {
    tokio::spawn(async move {
        let moved = Moved::default();
        let ended = connection.serve(server, &moved).await;
        let bytes = |moved: &std::sync::atomic::AtomicU64| moved.load(Ordering::Relaxed);
        (ended, bytes(&moved.up), bytes(&moved.down))
    })
}

/// Reads one reply record; answers its xid and body after the accept status.
async fn reply(stream: &mut tokio::io::DuplexStream) -> (u32, Vec<u8>) {
    let mut marker = [0u8; 4];
    stream.read_exact(&mut marker).await.unwrap();
    let length = (u32::from_be_bytes(marker) & 0x7fff_ffff) as usize;
    let mut record = vec![0u8; length];
    stream.read_exact(&mut record).await.unwrap();
    let xid = u32::from_be_bytes(record[..4].try_into().unwrap());
    (xid, record[20..].to_vec())
}

#[tokio::test]
async fn pipelined_calls_are_each_answered_by_xid() {
    let (server, mut guest) = duplex(1 << 20);
    let cut = CancellationToken::new();
    let connection = ExportConnection {
        service: service(),
        key: key(),
        execution_reads: Arc::new(Semaphore::new(READS_PER_EXECUTION)),
        cut: cut.clone(),
    };
    let served = serving(connection, server);
    let mut path = XdrOut::default();
    path.opaque(b"/mounts");
    let mut lookup = XdrOut::default();
    lookup
        .opaque(&Handle::Root(Tree::Mounts).encode())
        .opaque(b"0");
    let mut calls = Vec::new();
    calls.extend(marked(&call(1, 100_005, 3, 1, &path.into_bytes())));
    calls.extend(marked(&call(2, 100_003, 3, 3, &lookup.into_bytes())));
    for xid in 3..10 {
        calls.extend(marked(&call(xid, 100_003, 3, 0, &[])));
    }
    // One write of every call: more than may be in flight at once.
    guest.write_all(&calls).await.unwrap();
    let mut seen = Vec::new();
    for _ in 1..10 {
        let (xid, body) = tokio::time::timeout(Duration::from_secs(5), reply(&mut guest))
            .await
            .unwrap();
        assert_eq!(&body[..4], &[0, 0, 0, 0], "accepted, call {xid}");
        if xid == 2 {
            assert_eq!(&body[4..8], &[0, 0, 0, 0], "the lookup found mount 0");
        }
        seen.push(xid);
    }
    seen.sort_unstable();
    assert_eq!(seen, (1..10).collect::<Vec<_>>());
    cut.cancel();
    let served = tokio::time::timeout(Duration::from_secs(5), served);
    let (ended, up, _) = served.await.unwrap().unwrap();
    assert_eq!((ended, up), (Err(Broken::Cut), calls.len() as u64));
}

#[tokio::test]
async fn a_record_past_its_bound_ends_the_connection() {
    let (server, mut guest) = duplex(1 << 20);
    let connection = ExportConnection {
        service: service(),
        key: key(),
        execution_reads: Arc::new(Semaphore::new(READS_PER_EXECUTION)),
        cut: CancellationToken::new(),
    };
    let served = serving(connection, server);
    guest
        .write_all(&(9_000u32 | 0x8000_0000).to_be_bytes())
        .await
        .unwrap();
    let served = tokio::time::timeout(Duration::from_secs(5), served);
    assert_eq!(served.await.unwrap().unwrap().0, Ok(()));
    let mut rest = Vec::new();
    guest.read_to_end(&mut rest).await.unwrap();
    assert!(rest.is_empty());
}

/// A connection of an execution with its own two places, over a pipe that holds `pipe` bytes.
fn connected(
    service: &Arc<ExportService>,
    pipe: usize,
) -> (
    tokio::io::DuplexStream,
    CancellationToken,
    Arc<Semaphore>,
    Served,
) {
    let (server, guest) = duplex(pipe);
    let cut = CancellationToken::new();
    let execution_reads = Arc::new(Semaphore::new(READS_PER_EXECUTION));
    let connection = ExportConnection {
        service: Arc::clone(service),
        key: key(),
        execution_reads: Arc::clone(&execution_reads),
        cut: cut.clone(),
    };
    let served = serving(connection, server);
    (guest, cut, execution_reads, served)
}

/// Waits, for at most 5 s, until `done`.
async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} within 5 s");
}

#[tokio::test]
async fn guests_that_take_no_reply_hold_up_their_own_reads_alone() {
    let service = service();
    let mut stalled = Vec::new();
    for _ in 0..READS_PER_PROCESS {
        // The pipe holds less than one reply.
        let (guest, cut, places, served) = connected(&service, 16);
        let (reads, mut writes) = tokio::io::split(guest);
        let sending = tokio::spawn(async move {
            for xid in 0..32 {
                let call = marked(&call(xid, 100_003, 3, 0, &[]));
                if writes.write_all(&call).await.is_err() {
                    return;
                }
            }
        });
        stalled.push((reads, cut, places, served, sending));
    }
    for (_, _, places, ..) in &stalled {
        until("a guest's two places are taken", || {
            places.available_permits() == 0
        })
        .await;
    }
    until("the process's places are free", || {
        service.reads.available_permits() == READS_PER_PROCESS
    })
    .await;
    let (mut guest, _cut, _places, _served) = connected(&service, 1 << 20);
    guest
        .write_all(&marked(&call(7, 100_003, 3, 0, &[])))
        .await
        .unwrap();
    let (xid, _) = tokio::time::timeout(Duration::from_secs(5), reply(&mut guest))
        .await
        .unwrap();
    assert_eq!(xid, 7);
    // The admissions end: the calls, their replies and the sockets go with them.
    for (mut reads, cut, places, served, sending) in stalled {
        cut.cancel();
        let served = tokio::time::timeout(Duration::from_secs(5), served);
        assert_eq!(served.await.unwrap().unwrap().0, Err(Broken::Cut));
        until("the guest's places are free", || {
            places.available_permits() == READS_PER_EXECUTION
        })
        .await;
        let mut rest = Vec::new();
        reads.read_to_end(&mut rest).await.unwrap();
        assert!(rest.len() <= 16);
        sending.await.unwrap();
    }
    assert_eq!(service.reads.available_permits(), READS_PER_PROCESS);
}

#[test]
fn a_call_is_timed_by_what_it_asks() {
    let service = service();
    let read = || METRICS.export_call_seconds.count_of(Procedure::Read);
    let before = read();
    // The largest call, less its marker.
    assert!(
        service
            .answer(&key(), &reads(&service, 1..2)[4..])
            .is_some()
    );
    assert!(read() > before);
}

/// The handle of `name` in the directory `from`.
fn look_up(service: &ExportService, from: &Handle, name: &[u8]) -> Handle {
    let mut arguments = XdrOut::default();
    arguments.opaque(&from.encode()).opaque(name);
    let record = call(1, 100_003, 3, 3, &arguments.into_bytes());
    let reply = service.answer(&key(), &record).unwrap();
    // The marker, the header, the status and the handle's length are before it.
    Handle::decode(&reply[36..36 + 29]).unwrap()
}

/// Calls on the export port that ask for the start of the toolkit's large file.
fn reads(service: &ExportService, calls: std::ops::Range<u32>) -> Vec<u8> {
    let mount = look_up(service, &Handle::Root(Tree::Mounts), b"0");
    let file = look_up(service, &look_up(service, &mount, b"data"), b"big.bin");
    let mut arguments = XdrOut::default();
    arguments.opaque(&file.encode()).u64(0).u32(1 << 20);
    let arguments = arguments.into_bytes();
    calls
        .flat_map(|xid| marked(&call(xid, 100_003, 3, 6, &arguments)))
        .collect()
}

/// The clock of these tests stands still but where every task waits.
#[tokio::test(start_paused = true)]
async fn a_guest_that_takes_nothing_of_a_reply_loses_its_connection_alone() {
    let service = service();
    // Two of its connections hold its two places; the third one waits behind them.
    let places = Arc::new(Semaphore::new(READS_PER_EXECUTION));
    let started = tokio::time::Instant::now();
    let mut stalled = Vec::new();
    for _ in 0..3 {
        let (server, mut guest) = duplex(4_096);
        let connection = ExportConnection {
            service: Arc::clone(&service),
            key: key(),
            execution_reads: Arc::clone(&places),
            cut: CancellationToken::new(),
        };
        let served = serving(connection, server);
        guest.write_all(&reads(&service, 0..5)).await.unwrap();
        stalled.push((guest, served));
    }
    for (mut guest, served) in stalled {
        let (ended, _, down) = served.await.unwrap();
        assert_eq!((ended, down), (Err(Broken::Stalled), 4_096));
        let mut taken = Vec::new();
        guest.read_to_end(&mut taken).await.unwrap();
        assert_eq!(taken.len(), 4_096, "what the pipe held of one reply");
    }
    let lasted = started.elapsed();
    assert!(lasted >= REPLY_STALL, "{lasted:?}");
    assert!(lasted <= 4 * REPLY_STALL, "{lasted:?}");
    assert_eq!(places.available_permits(), READS_PER_EXECUTION);
    assert_eq!(service.reads.available_permits(), READS_PER_PROCESS);
}

#[tokio::test(start_paused = true)]
async fn a_guest_that_takes_a_reply_slowly_gets_all_of_it() {
    let service = service();
    let (mut guest, cut, _places, served) = connected(&service, 1_024);
    guest.write_all(&reads(&service, 7..8)).await.unwrap();
    let mut taken = Vec::new();
    let mut part = [0; 1_024];
    while taken.len() < 10_000 {
        tokio::time::sleep(REPLY_STALL * 9 / 10).await;
        let read = guest.read(&mut part).await.unwrap();
        assert_ne!(read, 0, "after {} bytes", taken.len());
        taken.extend_from_slice(&part[..read]);
    }
    assert_eq!(taken[4..8], 7u32.to_be_bytes());
    cut.cancel();
    assert_eq!(served.await.unwrap().0, Err(Broken::Cut));
}

/// An image whose reads wait until the test lets them go.
struct Held {
    image: Vec<u8>,
    reading: std::sync::mpsc::Sender<()>,
    go: Arc<parking_lot::Mutex<()>>,
}

impl crate::erofs::ImageBytes for Held {
    fn len(&self) -> u64 {
        self.image.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let _ = self.reading.send(());
        drop(self.go.lock());
        self.image.read_exact_at(offset, buf)
    }
}

/// An image of which the host's memory holds nothing.
struct Cold(Vec<u8>);

impl crate::erofs::ImageBytes for Cold {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.0.read_exact_at(offset, buf)
    }
}

#[test]
fn a_call_is_answered_at_once_where_its_answer_is_short_and_in_memory() {
    let at_once = |service: &ExportService, record: &[u8]| {
        let reply = service.answer_held(&key(), record, Instant::now());
        // What is answered at once is what the other thread answers.
        assert!(reply.is_none() || reply == service.answer(&key(), record));
        reply.is_some()
    };
    let warm = service();
    let read = |count: u32| {
        let mut record = reads(&warm, 1..2)[4..].to_vec();
        let end = record.len();
        record[end - 4..].copy_from_slice(&count.to_be_bytes());
        record
    };
    let small = read(4_096);
    assert!(at_once(&warm, &small));
    // What takes long is not for the thread of the flows.
    let mount = look_up(&warm, &Handle::Root(Tree::Mounts), b"0");
    let mut listing = XdrOut::default();
    listing.opaque(&mount.encode()).u64(0).u64(0);
    listing.u32(4_096).u32(4_096);
    let listing = call(1, 100_003, 3, 17, &listing.into_bytes());
    assert!(!at_once(&warm, &listing));
    // The first read of an image opens it, which may wait for the disk.
    let fresh = service();
    assert!(!at_once(&fresh, &small));
    assert!(fresh.answer(&key(), &small).is_some());
    assert!(at_once(&fresh, &small));

    let image = sample_toolkit();
    let digest: [u8; 32] = sha2::Sha256::digest(&image).into();
    let cold = ExportService::new();
    cold.write().add_image_bytes(digest, Box::new(Cold(image)));
    let entry = wire::ExportEntry {
        index: 0,
        tree: wire::ExportTree::Mounts as i32,
        name: "0".into(),
        digest: digest.to_vec(),
        toolkit: "tk".into(),
    };
    cold.write().set_table(&key(), &[entry]).unwrap();
    assert!(cold.answer(&key(), &small).is_some());
    assert!(!at_once(&cold, &small));
}

#[test]
fn the_tables_change_while_an_image_is_read() {
    let image = sample_toolkit();
    let digest: [u8; 32] = sha2::Sha256::digest(&image).into();
    let entry = wire::ExportEntry {
        index: 0,
        tree: wire::ExportTree::Mounts as i32,
        name: "0".into(),
        digest: digest.to_vec(),
        toolkit: "tk".into(),
    };
    let (reading, started) = std::sync::mpsc::channel();
    let go = Arc::new(parking_lot::Mutex::new(()));
    let disk = go.lock();
    let service = ExportService::new();
    let held = Held {
        image,
        reading,
        go: Arc::clone(&go),
    };
    // Neither the image nor the table reads the disk: the thread of the flows makes them.
    service.write().add_image_bytes(digest, Box::new(held));
    service
        .write()
        .set_table(&key(), std::slice::from_ref(&entry))
        .unwrap();
    assert!(started.try_recv().is_err());
    let reader = {
        let service = Arc::clone(&service);
        std::thread::spawn(move || {
            let mut arguments = XdrOut::default();
            arguments
                .opaque(&Handle::Root(Tree::Mounts).encode())
                .opaque(b"0");
            let record = call(1, 100_003, 3, 3, &arguments.into_bytes());
            service.answer(&key(), &record).unwrap()
        })
    };
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    // The admission ends, another begins, and a change of the tables waits for no read.
    let other = AdmissionKey {
        epoch: "e1".into(),
        mark: 4,
    };
    let mut tables = service.tables.try_write().unwrap();
    tables.remove_table(&key());
    tables.set_table(&other, &[entry]).unwrap();
    tables.remove_table(&other);
    tables.forget_unnamed();
    assert_eq!(tables.images(), 0);
    drop(tables);
    // The read goes on with the table it began with.
    drop(disk);
    let reply = reader.join().unwrap();
    assert_eq!(reply[28..32], [0; 4], "the lookup found mount 0");
}
