use std::sync::Arc;

use parking_lot::Mutex as PlMutex;

use super::*;
use crate::platform::UploadSink;

/// The writes a sink was given, by offset.
type Writes = Arc<PlMutex<Vec<(u64, Vec<u8>)>>>;

/// A sink that keeps what it was given.
#[derive(Clone, Default)]
struct Memory {
    written: Writes,
    committed: Arc<PlMutex<bool>>,
}

impl UploadSink for Memory {
    fn write_at(&mut self, offset: u64, data: &[u8]) -> std::io::Result<()> {
        self.written.lock().push((offset, data.to_vec()));
        Ok(())
    }

    fn commit(self: Box<Self>) -> std::io::Result<()> {
        *self.committed.lock() = true;
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

#[test]
fn hex_is_lowercase() {
    assert_eq!(hex(&[0x00, 0xab, 0xff, 0x10]), "00abff10");
    assert_eq!(hex(&[]), "");
}

#[tokio::test]
async fn small_frames_are_gathered_into_one_write_and_committed_with_their_digest() {
    let memory = Memory::default();
    let budget = Arc::new(ByteBudget::new(1 << 20));
    let upload = Arc::new(Upload::new(1, "k", Box::new(memory.clone()), 1 << 20, true));
    upload.attach(
        9,
        crate::writer::lanes(crate::writer::LaneSizes {
            control_frames: 4,
            data_slots: 4,
            data_bytes: 4096,
            file_slots: 4,
            file_bytes: 4096,
        })
        .1,
        &budget,
    );
    assert!(matches!(
        upload.receive(0, Bytes::from_static(b"abc"), false),
        InputStep::StartJob
    ));
    assert!(matches!(
        upload.receive(3, Bytes::from_static(b"def"), false),
        InputStep::Queued
    ));
    assert!(matches!(
        upload.receive(6, Bytes::from_static(b"g"), true),
        InputStep::Queued
    ));
    let end = write_job(Arc::clone(&upload), Arc::clone(&budget)).await;
    let Some(UploadEnd::Done(result)) = end else {
        panic!("{end:?}")
    };
    assert_eq!(result.bytes, 7);
    assert_eq!(
        result.sha256.as_deref(),
        Some(hex(&Sha256::digest(b"abcdefg")).as_str())
    );
    assert_eq!(*memory.written.lock(), vec![(0, b"abcdefg".to_vec())]);
    assert!(*memory.committed.lock());
    assert_eq!(budget.used(), 0);
    // An ended upload takes no more bytes.
    assert!(matches!(
        upload.receive(7, Bytes::from_static(b"h"), false),
        InputStep::Broken(_)
    ));
}

#[test]
fn a_frame_past_the_credit_breaks_the_upload() {
    let budget = ByteBudget::new(1 << 20);
    let upload = Upload::new(1, "k", Box::new(Memory::default()), 4, false);
    let (_, credit) = upload.attach(
        1,
        crate::writer::lanes(crate::writer::LaneSizes {
            control_frames: 1,
            data_slots: 1,
            data_bytes: 1,
            file_slots: 1,
            file_bytes: 1,
        })
        .1,
        &budget,
    );
    assert_eq!(credit, 4);
    assert!(upload.attached_to(1));
    assert!(!upload.attached_to(2));
    assert!(matches!(
        upload.receive(0, Bytes::from_static(b"12345"), false),
        InputStep::Broken(_)
    ));
    assert!(matches!(
        upload.receive(1, Bytes::from_static(b"1"), false),
        InputStep::Broken(_)
    ));
    assert!(upload.detach(1));
    assert!(!upload.detach(1));
}

#[test]
fn an_upload_with_no_budget_is_starved_until_it_is_granted() {
    let budget = ByteBudget::new(0);
    let upload = Upload::new(1, "k", Box::new(Memory::default()), 4, false);
    assert!(upload.starved());
    let roomy = ByteBudget::new(10);
    upload.regrant(&roomy);
    assert!(!upload.starved());
    assert!(upload.end(&budget).is_some());
    assert!(upload.end(&budget).is_none());
    assert!(!upload.starved());
}

#[test]
fn a_download_raises_its_credit_and_never_lowers_it() {
    let download = Download::new(5, 0, 100, 10);
    download.grant(50);
    download.grant(20);
    assert_eq!(download.credit.lock().granted(), 50);
    assert_eq!(download.transfer_id, 5);
}
