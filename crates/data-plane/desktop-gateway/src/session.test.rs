use std::collections::HashSet;

use super::*;

const ALL: [RelayEnd; 11] = [
    RelayEnd::BrowserClosed,
    RelayEnd::GuestClosed,
    RelayEnd::TransportEnded,
    RelayEnd::Replaced,
    RelayEnd::GatewayStopping,
    RelayEnd::BrowserProtocol,
    RelayEnd::UnsupportedMessage,
    RelayEnd::MessageTooLarge,
    RelayEnd::GuestFailed,
    RelayEnd::BrowserSilent,
    RelayEnd::WriteStalled,
];

#[test]
fn every_end_but_the_browsers_own_close_sends_a_fixed_close() {
    assert_eq!(ALL.len(), RelayEnd::CARDINALITY);
    assert_eq!(RelayEnd::BrowserClosed.close(), None);
    let closes: HashSet<GatewayClose> = ALL.iter().filter_map(|end| end.close()).collect();
    assert_eq!(closes.len(), ALL.len() - 1);
    assert_eq!(
        RelayEnd::GuestClosed.close(),
        Some(GatewayClose::GuestClosed)
    );
    assert_eq!(
        RelayEnd::BrowserSilent.close(),
        Some(GatewayClose::BrowserSilent)
    );
    assert!(!closes.contains(&GatewayClose::Refused));
}

#[test]
fn every_end_has_its_own_name() {
    let names: HashSet<&str> = ALL.iter().map(|end| end.as_str()).collect();
    assert_eq!(names.len(), ALL.len());
    assert_eq!(RelayEnd::GuestClosed.as_str(), "guest_closed");
    assert_eq!(RelayEnd::WriteStalled.as_str(), "write_stalled");
}

/// A guest whose TLS gives one record a read, as rustls does: each entry is one record, and at the
/// end of them it is still there and silent.
struct Records(std::collections::VecDeque<Vec<u8>>);

impl AsyncRead for Records {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let Some(mut record) = self.0.pop_front() else {
            return Poll::Pending;
        };
        let taken = record.len().min(buf.remaining());
        buf.put_slice(&record[..taken]);
        if taken < record.len() {
            self.0.push_front(record.split_off(taken));
        }
        Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn what_is_ready_leaves_in_few_messages_and_unchanged() {
    let records: Vec<Vec<u8>> = (0..10u8).map(|n| vec![n; 16 << 10]).collect();
    let sent = records.concat();
    let mut guest = Records(records.into());
    let mut buffer = BytesMut::new();
    let mut messages: Vec<Vec<u8>> = Vec::new();
    while messages.concat().len() < sent.len() {
        let read = batch(&mut guest, &mut buffer).await.unwrap();
        assert_eq!(read, buffer.len());
        assert!(read <= BATCH_BYTES, "{read}");
        messages.push(buffer.split().to_vec());
    }
    assert_eq!(messages.len(), sent.len().div_ceil(BATCH_BYTES));
    assert_eq!(messages.concat(), sent);
}

#[tokio::test]
async fn a_small_record_leaves_without_a_wait_for_more() {
    let mut guest = Records([vec![7; 100]].into());
    let mut buffer = BytesMut::new();
    let read = futures_util::FutureExt::now_or_never(batch(&mut guest, &mut buffer));
    assert_eq!(read.unwrap().unwrap(), 100);
    assert_eq!(buffer.split(), vec![7; 100]);
    // Nothing is read twice, and an empty read is no end.
    assert!(futures_util::FutureExt::now_or_never(batch(&mut guest, &mut buffer)).is_none());
}

#[tokio::test]
async fn bytes_before_an_end_come_before_it() {
    let mut guest = &b"last words"[..];
    let mut buffer = BytesMut::new();
    assert_eq!(batch(&mut guest, &mut buffer).await.unwrap(), 10);
    assert_eq!(buffer.split(), "last words");
    assert_eq!(batch(&mut guest, &mut buffer).await.unwrap(), 0);
}
