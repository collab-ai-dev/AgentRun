use std::sync::Arc;

use parking_lot::Mutex as PlMutex;
use tokio::sync::Semaphore;

use super::*;
use crate::platform::UploadSink;

/// The writes a sink was given, by offset.
type Writes = Arc<PlMutex<Vec<(u64, Vec<u8>)>>>;

/// A sink that keeps what it was given; with `gate`, a write waits there first.
#[derive(Clone, Default)]
struct Memory {
    written: Writes,
    committed: Arc<PlMutex<bool>>,
    aborted: Arc<PlMutex<bool>>,
    gate: Option<Arc<std::sync::Barrier>>,
    full: bool,
}

impl UploadSink for Memory {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        if let Some(gate) = &self.gate {
            gate.wait();
            gate.wait();
        }
        if self.full {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        self.written.lock().push((offset, data.to_vec()));
        Ok(())
    }

    fn commit(self: Box<Self>) -> std::io::Result<()> {
        *self.committed.lock() = true;
        Ok(())
    }

    fn abort(self: Box<Self>) {
        *self.aborted.lock() = true;
    }
}

fn upload_of(memory: &Memory, window: u64, places: &Arc<Semaphore>) -> Arc<Upload<()>> {
    let sink = OpenSink {
        sink: Box::new(memory.clone()),
        place: Arc::clone(places).try_acquire_owned().unwrap(),
    };
    Arc::new(Upload::new(1, "k", sink, window, true))
}

fn outbox() -> Outbox {
    let sizes = crate::writer::LaneSizes {
        control_frames: 4,
        data_slots: 4,
        data_bytes: 4096,
        file_slots: 4,
        file_bytes: 4096,
    };
    crate::writer::lanes(sizes, watch::Sender::new(Default::default()).subscribe()).1
}

fn receive(upload: &Upload<()>, offset: u64, data: &'static [u8], eof: bool) -> InputStep {
    upload.receive(9, offset, Bytes::from_static(data), eof, || ())
}

#[test]
fn hex_is_lowercase() {
    assert_eq!(hex(&[0x00, 0xab, 0xff, 0x10]), "00abff10");
    assert_eq!(hex(&[]), "");
}

#[tokio::test]
async fn small_frames_are_gathered_into_one_write_and_committed_with_their_digest() {
    let memory = Memory::default();
    let places = Arc::new(Semaphore::new(1));
    let upload = upload_of(&memory, 1 << 20, &places);
    upload.attach(9, outbox(), || ());
    assert!(matches!(
        receive(&upload, 0, b"abc", false),
        InputStep::StartJob
    ));
    assert!(matches!(
        receive(&upload, 3, b"def", false),
        InputStep::Queued
    ));
    assert!(matches!(receive(&upload, 6, b"g", true), InputStep::Queued));
    let Some(TransferEnd::Done(result)) = write_job(Arc::clone(&upload)).await else {
        panic!("not done")
    };
    assert_eq!(result.bytes, 7);
    assert_eq!(
        result.sha256.as_deref(),
        Some(hex(&Sha256::digest(b"abcdefg")).as_str())
    );
    assert_eq!(*memory.written.lock(), vec![(0, b"abcdefg".to_vec())]);
    assert!(*memory.committed.lock());
    // The file is closed: its place is free, before anybody was told.
    assert_eq!(places.available_permits(), 1);
    assert!(matches!(
        receive(&upload, 7, b"h", false),
        InputStep::Broken(_)
    ));
    assert!(upload.end().is_some());
    assert!(upload.end().is_none());
    assert!(matches!(receive(&upload, 7, b"h", false), InputStep::Gone));
}

#[test]
fn long_frames_are_written_as_they_came_and_short_ones_together() {
    let long = Bytes::from(vec![1u8; GATHER_BELOW]);
    let short = Bytes::from(vec![2u8; 10]);
    let mut queue = VecDeque::new();
    let mut offset = 0;
    for data in [&short, &short, &long, &short, &short, &short] {
        queue.push_back((offset, data.clone()));
        offset += data.len() as u64;
    }
    // After a gap in the queue nothing is joined.
    queue.push_back((offset + 5, short.clone()));
    let writes = gather(&mut queue);
    assert!(queue.is_empty());
    let sizes: Vec<_> = writes.iter().map(|(at, data)| (*at, data.len())).collect();
    let after = 20 + GATHER_BELOW as u64;
    assert_eq!(
        sizes,
        [(0, 20), (20, GATHER_BELOW), (after, 30), (after + 35, 10)]
    );
    assert_eq!(writes[1].1.as_ptr(), long.as_ptr());
    let mut many: VecDeque<_> = (0..GATHERED as u64 / 10 + 1)
        .map(|n| (n * 10, short.clone()))
        .collect();
    assert_eq!(gather(&mut many).len(), 2);
}

#[tokio::test]
async fn a_frame_past_the_credit_or_a_gap_breaks_the_upload() {
    let places = Arc::new(Semaphore::new(1));
    let upload = upload_of(&Memory::default(), 4, &places);
    let (opened, before) = upload.attach(9, outbox(), || ());
    assert_eq!((opened.offset, opened.up_to), (0, 4));
    assert!(before.is_none());
    assert!(matches!(
        receive(&upload, 0, b"12345", false),
        InputStep::Broken(_)
    ));
    assert!(matches!(
        receive(&upload, 1, b"1", false),
        InputStep::Broken(_)
    ));
}

#[tokio::test]
async fn an_upload_has_one_connection_and_the_one_before_is_named() {
    let places = Arc::new(Semaphore::new(1));
    let upload = upload_of(&Memory::default(), 4, &places);
    upload.attach(9, outbox(), || ());
    let (_, before) = upload.attach(9, outbox(), || ());
    assert!(before.is_none(), "the same connection asked again");
    let (_, before) = upload.attach(8, outbox(), || ());
    assert_eq!(before.unwrap().connection, 9);
    assert!(matches!(receive(&upload, 0, b"1", false), InputStep::Gone));
    // Only its own connection lets it go, and with an end of bytes seen only for good.
    assert!(!upload.detach(9, false));
    assert!(upload.reclaim().is_none());
    let last = upload.receive(8, 0, Bytes::from_static(b"1"), true, || ());
    assert!(matches!(last, InputStep::StartJob));
    assert!(!upload.detach(8, true));
    assert!(upload.detach(8, false));
    assert!(!upload.detach(8, false));
}

/// The upload ended while a write of it ran: its file is given up, and its place is taken until
/// the write is over.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_ends_during_a_write_leaves_no_file_and_keeps_its_place_until_then() {
    let gate = Arc::new(std::sync::Barrier::new(2));
    let memory = Memory {
        gate: Some(Arc::clone(&gate)),
        ..Memory::default()
    };
    let places = Arc::new(Semaphore::new(1));
    let upload = upload_of(&memory, 1 << 20, &places);
    upload.attach(9, outbox(), || ());
    receive(&upload, 0, b"abc", true);
    let job = tokio::spawn(write_job(Arc::clone(&upload)));
    let writes = Arc::clone(&gate);
    tokio::task::spawn_blocking(move || writes.wait())
        .await
        .unwrap();
    // No connection has it and its bytes are being written: it is not taken for its place.
    assert!(upload.detach(9, false));
    assert!(upload.reclaim().is_none());
    let (sink, client) = upload.end().unwrap();
    assert!(sink.is_none() && client.is_none());
    assert_eq!(places.available_permits(), 0);
    tokio::task::spawn_blocking(move || gate.wait())
        .await
        .unwrap();
    assert!(job.await.unwrap().is_none());
    let _place = places.acquire().await.unwrap();
    assert!(*memory.aborted.lock());
    assert!(!*memory.committed.lock());
}

#[tokio::test]
async fn a_write_that_fails_gives_the_file_up() {
    let memory = Memory {
        full: true,
        ..Memory::default()
    };
    let places = Arc::new(Semaphore::new(1));
    let upload = upload_of(&memory, 1 << 20, &places);
    upload.attach(9, outbox(), || ());
    receive(&upload, 0, b"abc", false);
    let Some(TransferEnd::Failed(error)) = write_job(Arc::clone(&upload)).await else {
        panic!("not failed")
    };
    assert!(error.message.contains("cannot write"), "{error:?}");
    assert!(*memory.aborted.lock());
    assert_eq!(places.available_permits(), 1);
}

#[tokio::test]
async fn an_upload_without_a_connection_gives_its_place() {
    let memory = Memory::default();
    let places = Arc::new(Semaphore::new(1));
    let upload = upload_of(&memory, 1 << 20, &places);
    let place = upload.reclaim().unwrap().give_up();
    assert_eq!(places.available_permits(), 0);
    drop(place);
    assert_eq!(places.available_permits(), 1);
    assert!(upload.reclaim().is_none() && upload.end().is_none());
}

#[test]
fn a_download_raises_its_credit_and_never_lowers_it() {
    let download = Download::new(5, 0, 100, 10);
    download.grant(50);
    download.grant(20);
    assert_eq!(download.credit.lock().granted(), 50);
    assert_eq!(download.transfer_id, 5);
}

/// A file whose bytes count up.
struct Counting;

impl DownloadSource for Counting {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        for (at, byte) in buf.iter_mut().enumerate() {
            *byte = ((offset + at as u64) % 251) as u8;
        }
        Ok(buf.len())
    }
}

/// A download reads into the buffers that its connection wrote, and never into one that still
/// waits.
#[test]
fn a_download_uses_its_buffers_again() {
    let mut reading = Reading::new(Box::new(Counting), true);
    let mut whole = Sha256::new();
    let mut places = std::collections::HashSet::new();
    let mut on_its_way = VecDeque::new();
    for at in 0..32 {
        // The last is a short one.
        let want = if at == 31 { 100 } else { 4096 };
        let chunk = reading.chunk(at * 4096, want).unwrap();
        let right = (0..want).all(|n| chunk[n as usize] == ((at * 4096 + n) % 251) as u8);
        assert!(right && chunk.len() as u64 == want, "chunk {at}");
        whole.update(&chunk);
        places.insert(chunk.as_ptr());
        on_its_way.push_back((chunk.clone(), chunk.to_vec()));
        if on_its_way.len() > 1 {
            let (written, was) = on_its_way.pop_front().unwrap();
            assert_eq!(written, was, "read over while it waited");
        }
    }
    assert!(places.len() <= BUFFERS, "{} buffers", places.len());
    let digest = reading.hasher.take().unwrap().finalize();
    assert_eq!(digest, whole.finalize());
}
