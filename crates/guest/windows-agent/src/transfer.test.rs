use std::io;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::agent::v1::{self as pb, guest_envelope};

use super::*;
use crate::outbox::Frame;
use crate::slots::Slots;

#[derive(Default)]
struct Memory {
    bytes: Arc<Mutex<Vec<u8>>>,
    committed: Arc<Mutex<bool>>,
}

impl UploadSink for Memory {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut bytes = self.bytes.lock();
        let end = offset as usize + data.len();
        if bytes.len() < end {
            bytes.resize(end, 0);
        }
        bytes[offset as usize..end].copy_from_slice(data);
        Ok(())
    }

    fn commit(self: Box<Self>) -> io::Result<()> {
        *self.committed.lock() = true;
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

fn decode(frame: Frame) -> guest_envelope::Payload {
    let bytes = match frame {
        Frame::Whole(bytes) => bytes,
        Frame::Split(split) => split.to_vec(),
    };
    agentrun_guest_wire::decode_guest(Bytes::from(bytes[4..].to_vec()))
        .unwrap()
        .payload
        .unwrap()
}

fn control(payload: guest_envelope::Payload) -> GuestFrame {
    let guest_envelope::Payload::ControlJson(json) = payload else {
        panic!("not a control frame: {payload:?}");
    };
    agentrun_guest_wire::decode_control_json(&json).unwrap()
}

#[test]
fn an_upload_writes_by_offset_grants_credit_and_commits() {
    let sink = Memory::default();
    let bytes = Arc::clone(&sink.bytes);
    let committed = Arc::clone(&sink.committed);
    let upload = Upload::new(4, "key", Box::new(sink), 8, 2, true);
    let outbox = Outbox::new(4, 16, 1 << 20);
    assert_eq!(upload.attach(1, Arc::clone(&outbox)), (0, 8));
    upload.announce(1, 8);
    assert_eq!(
        upload.receive(0, Bytes::from_static(b"abcd"), false),
        UploadStep::StartWriter
    );
    assert_eq!(
        upload.receive(2, Bytes::from_static(b"cdef"), false),
        UploadStep::Queued
    );
    assert_eq!(upload.write(), UploadEnd::Idle);
    assert_eq!(&*bytes.lock(), b"abcdef");
    // The credit moved past a step: the window ahead of what was written.
    let frames = outbox.drain();
    let credits: Vec<_> = frames
        .into_iter()
        .map(decode)
        .filter_map(|payload| match payload {
            guest_envelope::Payload::FileCredit(credit) => Some(credit.up_to),
            _ => None,
        })
        .collect();
    assert_eq!(credits.last(), Some(&14));
    assert_eq!(
        upload.receive(6, Bytes::from_static(b"gh"), true),
        UploadStep::StartWriter
    );
    let UploadEnd::Done(result) = upload.write() else {
        panic!("no commit");
    };
    assert_eq!(result.bytes, 8);
    assert_eq!(
        result.sha256.as_deref(),
        Some("9c56cc51b374c3ba189210d5b6d4bf57790d351c96c47c02190ecf1e430635ab")
    );
    assert!(*committed.lock());
    // Its connection hears of it once the ledger holds it, once.
    assert_eq!(outbox.queued(), 0);
    upload.tell();
    upload.tell();
    let ended = outbox
        .drain()
        .into_iter()
        .map(decode)
        .filter(|payload| matches!(payload, guest_envelope::Payload::ControlJson(_)))
        .map(control)
        .last();
    assert!(matches!(ended, Some(GuestFrame::TransferEnded(_))));
    assert!(matches!(
        upload.receive(8, Bytes::from_static(b"i"), false),
        UploadStep::Broken(_)
    ));
}

#[test]
fn a_gap_or_bytes_past_the_credit_break_the_upload() {
    let upload = Upload::new(1, "key", Box::new(Memory::default()), 4, 1, false);
    let UploadStep::Broken(gap) = upload.receive(1, Bytes::from_static(b"x"), false) else {
        panic!("a gap was taken");
    };
    assert_eq!(gap.code, AgentErrorCode::InvalidRequest);
    assert!(matches!(
        upload.receive(0, Bytes::from_static(b"abcde"), false),
        UploadStep::Broken(_)
    ));
    assert!(upload.end());
    assert!(!upload.end());
}

#[test]
fn a_takeover_answers_from_the_offset_held() {
    let upload = Upload::new(1, "key", Box::new(Memory::default()), 16, 4, false);
    let first = Outbox::new(4, 4, 1 << 20);
    upload.attach(1, Arc::clone(&first));
    upload.receive(0, Bytes::from_static(b"abc"), false);
    upload.detach(1);
    assert!(upload.detached_at().is_some());
    upload.attach(1, Arc::clone(&first));
    let (offset, credit) = upload.attach(2, Outbox::new(4, 4, 1 << 20));
    assert_eq!((offset, credit), (3, 16));
    assert!(upload.attached_to(2));
    assert!(!upload.attached_to(1));
    // The connection before hears that it lost it.
    let told: Vec<_> = first.drain().into_iter().map(decode).map(control).collect();
    let [GuestFrame::TransferFailed(lost)] = &told[..] else {
        panic!("not told: {told:?}");
    };
    assert_eq!(lost.error.code, AgentErrorCode::Conflict);
}

/// A credit or an end that a connection hears before the answer that names the upload means nothing
/// to it, and it would wait for one for good.
#[test]
fn what_happens_before_the_answer_is_told_after_it() {
    let upload = Upload::new(1, "key", Box::new(Memory::default()), 4, 1, false);
    let outbox = Outbox::new(4, 4, 1 << 20);
    let (_, credit) = upload.attach(1, Arc::clone(&outbox));
    upload.receive(0, Bytes::from_static(b"abcd"), false);
    assert_eq!(upload.write(), UploadEnd::Idle);
    upload.tell();
    assert_eq!(outbox.queued(), 0);
    upload.announce(1, credit);
    let told: Vec<_> = outbox.drain().into_iter().map(decode).collect();
    let [guest_envelope::Payload::FileCredit(told)] = &told[..] else {
        panic!("no credit: {told:?}");
    };
    assert_eq!(told.up_to, 8);
    // Another connection takes it over while its last bytes are written.
    let second = Outbox::new(4, 4, 1 << 20);
    upload.receive(4, Bytes::from_static(b"e"), true);
    let (_, credit) = upload.attach(2, Arc::clone(&second));
    assert!(matches!(upload.write(), UploadEnd::Done(_)));
    upload.tell();
    assert_eq!(second.queued(), 0);
    upload.announce(2, credit);
    let told: Vec<_> = second
        .drain()
        .into_iter()
        .map(decode)
        .map(control)
        .collect();
    assert!(
        matches!(told[..], [GuestFrame::TransferEnded(_)]),
        "{told:?}"
    );
}

#[test]
fn the_last_bytes_of_an_upload_bring_no_credit() {
    let upload = Upload::new(1, "key", Box::new(Memory::default()), 4, 1, false);
    let outbox = Outbox::new(4, 4, 1 << 20);
    let (_, credit) = upload.attach(1, Arc::clone(&outbox));
    upload.announce(1, credit);
    upload.receive(0, Bytes::from_static(b"abcd"), true);
    assert!(matches!(upload.write(), UploadEnd::Done(_)));
    assert_eq!(outbox.queued(), 0);
}

#[test]
fn the_ledger_forgets_the_oldest_ended_upload_past_its_records() {
    let mut ledger = UploadLedger::new(2);
    let places = Slots::new(3);
    let upload = |key: &str| {
        Arc::new(Upload::new(
            1,
            key,
            Box::new(Memory::default()),
            4,
            1,
            false,
        ))
    };
    let result = |bytes| TransferResult {
        bytes,
        sha256: None,
    };
    let (a, b) = (upload("a"), upload("b"));
    ledger.insert(Arc::clone(&a), places.take().unwrap());
    ledger.insert(Arc::clone(&b), places.take().unwrap());
    assert_eq!(places.used(), 2);
    // Another upload under the same key, as after a clone, is not the one that ended.
    assert!(!ledger.complete(&upload("a"), result(9)));
    assert!(!ledger.remove(&upload("a")));
    assert!(ledger.complete(&a, result(1)));
    assert!(ledger.complete(&b, result(2)));
    assert!(!ledger.remove(&a));
    assert!(matches!(ledger.lookup("a"), UploadLookup::Ended(r) if r.bytes == 1));
    assert_eq!(places.used(), 0, "an upload that ended has no place");
    ledger.insert(upload("c"), places.take().unwrap());
    assert!(matches!(ledger.lookup("a"), UploadLookup::Absent));
    assert!(matches!(ledger.lookup("b"), UploadLookup::Ended(_)));
    assert!(matches!(ledger.lookup("c"), UploadLookup::Open(_)));
    assert_eq!(ledger.clear().len(), 1);
    assert_eq!(places.used(), 0);
    assert!(matches!(ledger.lookup("b"), UploadLookup::Absent));
}

struct Source(Vec<u8>);

impl DownloadSource for Source {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let from = (offset as usize).min(self.0.len());
        let read = buf.len().min(self.0.len() - from);
        buf[..read].copy_from_slice(&self.0[from..from + read]);
        Ok(read)
    }
}

#[test]
fn a_download_sends_within_credit_then_ends() {
    let download = Arc::new(Download::new(9, 3));
    let outbox = Outbox::new(4, 64, 1 << 20);
    let sender = {
        let download = Arc::clone(&download);
        let outbox = Arc::clone(&outbox);
        std::thread::spawn(move || {
            let mut source = Source(b"0123456789".to_vec());
            let span = DownloadSpan::of(1, None, 10).unwrap();
            download.send(&mut source, span, false, &outbox, 4);
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(50));
    let first: Vec<_> = outbox.drain().into_iter().map(decode).collect();
    assert_eq!(
        first,
        vec![guest_envelope::Payload::FileOutput(pb::FileOutput {
            transfer_id: 9,
            data: Bytes::from_static(b"12"),
            offset: 1,
        })]
    );
    download.grant(100);
    sender.join().unwrap();
    let rest: Vec<_> = outbox.drain().into_iter().map(decode).collect();
    assert_eq!(rest.len(), 3);
    let GuestFrame::TransferEnded(ended) = control(rest[2].clone()) else {
        panic!("no end");
    };
    assert_eq!(ended.result.bytes, 9);
}

#[test]
fn a_closed_download_stops() {
    let download = Download::new(1, 0);
    download.close();
    let outbox = Outbox::new(4, 4, 1 << 20);
    let span = DownloadSpan::of(0, None, 3).unwrap();
    download.send(&mut Source(vec![1, 2, 3]), span, false, &outbox, 4);
    assert_eq!(outbox.queued(), 0);
}

#[test]
fn a_download_of_a_file_that_shrank_fails() {
    let download = Download::new(1, 100);
    let outbox = Outbox::new(4, 4, 1 << 20);
    let span = DownloadSpan::of(0, None, 10).unwrap();
    download.send(&mut Source(vec![1, 2, 3]), span, true, &outbox, 64);
    let frames: Vec<_> = outbox.drain().into_iter().map(decode).collect();
    assert_eq!(frames.len(), 2);
    let GuestFrame::TransferFailed(failed) = control(frames[1].clone()) else {
        panic!("a cut file was taken for a whole one");
    };
    assert!(failed.error.message.contains("ends at 3 of 10"));
}

#[test]
fn a_span_lies_within_its_file_and_a_size_of_zero_says_nothing() {
    let span = |offset, end, is_sized| {
        Ok(DownloadSpan {
            offset,
            end,
            is_sized,
        })
    };
    assert_eq!(DownloadSpan::of(2, None, 10), span(2, 10, true));
    assert_eq!(DownloadSpan::of(2, Some(3), 10), span(2, 5, true));
    assert_eq!(DownloadSpan::of(2, Some(30), 10), span(2, 10, true));
    assert_eq!(DownloadSpan::of(10, None, 10), span(10, 10, true));
    assert_eq!(
        DownloadSpan::of(11, None, 10).unwrap_err().code,
        AgentErrorCode::InvalidRequest
    );
    assert_eq!(DownloadSpan::of(0, None, 0), span(0, u64::MAX, false));
    assert_eq!(DownloadSpan::of(4, Some(4), 0), span(4, 8, false));
}

/// A file whose writes and commit wait until they are let go.
struct Held {
    entered: std::sync::mpsc::Sender<&'static str>,
    go: std::sync::mpsc::Receiver<()>,
    ends: Arc<Mutex<Vec<&'static str>>>,
}

impl UploadSink for Held {
    fn write_at(&mut self, _offset: u64, _data: &[u8]) -> io::Result<()> {
        self.entered.send("write").unwrap();
        self.go.recv().unwrap();
        Ok(())
    }

    fn commit(self: Box<Self>) -> io::Result<()> {
        self.entered.send("commit").unwrap();
        self.go.recv().unwrap();
        self.ends.lock().push("commit");
        Ok(())
    }

    fn abort(self: Box<Self>) {
        self.ends.lock().push("abort");
    }
}

/// A clone, or a broken frame, ends an upload while its last bytes are being written: what comes
/// after must not replace the target.
#[test]
fn an_upload_ended_in_a_write_commits_nothing() {
    let (entered, calls) = std::sync::mpsc::channel();
    let (go, held) = std::sync::mpsc::channel();
    let ends = Arc::new(Mutex::new(Vec::new()));
    let sink = Held {
        entered,
        go: held,
        ends: Arc::clone(&ends),
    };
    let upload = Arc::new(Upload::new(1, "key", Box::new(sink), 16, 4, false));
    upload.receive(0, Bytes::from_static(b"all"), true);
    let writer = {
        let upload = Arc::clone(&upload);
        std::thread::spawn(move || upload.write())
    };
    assert_eq!(calls.recv().unwrap(), "write");
    assert!(upload.end());
    go.send(()).unwrap();
    assert_eq!(writer.join().unwrap(), UploadEnd::Ended);
    assert_eq!(*ends.lock(), ["abort"]);
}

#[test]
fn an_upload_whose_commit_began_is_waited_for() {
    let (entered, calls) = std::sync::mpsc::channel();
    let (go, held) = std::sync::mpsc::channel();
    let ends = Arc::new(Mutex::new(Vec::new()));
    let sink = Held {
        entered,
        go: held,
        ends: Arc::clone(&ends),
    };
    let upload = Arc::new(Upload::new(1, "key", Box::new(sink), 16, 4, false));
    upload.receive(0, Bytes::new(), true);
    let writer = {
        let upload = Arc::clone(&upload);
        std::thread::spawn(move || upload.write())
    };
    assert_eq!(calls.recv().unwrap(), "commit");
    let ender = {
        let (upload, ends) = (Arc::clone(&upload), Arc::clone(&ends));
        std::thread::spawn(move || (upload.end(), ends.lock().clone()))
    };
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!ender.is_finished());
    go.send(()).unwrap();
    assert_eq!(ender.join().unwrap(), (false, vec!["commit"]));
    assert!(matches!(writer.join().unwrap(), UploadEnd::Done(_)));
}
