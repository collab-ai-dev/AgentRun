use std::sync::atomic::AtomicBool;

use agentrun_guest_wire::agent::v1::{self as pb, guest_envelope};
use bytes::Bytes;

use super::*;

const NOW: Duration = Duration::ZERO;

fn whole(byte: u8) -> Frame {
    Frame::Whole(vec![byte])
}

fn byte_of(next: Next) -> Option<u8> {
    match next {
        Next::Write(Frame::Whole(bytes)) => bytes.first().copied(),
        _ => None,
    }
}

#[test]
fn the_control_lane_goes_first() {
    let outbox = Outbox::new(4, 4, 1 << 20);
    outbox.data(whole(1)).unwrap();
    outbox.control(whole(2), NOW).unwrap();
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(2));
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(1));
    assert!(matches!(
        outbox.next(Duration::from_millis(1)),
        Next::Silence
    ));
}

#[test]
fn a_full_control_lane_drops_the_connection() {
    let outbox = Outbox::new(1, 4, 1 << 20);
    outbox.control(whole(1), NOW).unwrap();
    assert_eq!(outbox.control(whole(2), NOW), Err(Closed));
    assert!(outbox.is_closed());
    assert_eq!(outbox.data(whole(3)), Err(Closed));
}

#[test]
fn a_producer_waits_for_room_and_fails_on_close() {
    let outbox = Outbox::new(1, 1, 1 << 20);
    outbox.data(whole(1)).unwrap();
    let waiting = {
        let outbox = Arc::clone(&outbox);
        std::thread::spawn(move || outbox.data(whole(2)))
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!waiting.is_finished());
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(1));
    assert_eq!(waiting.join().unwrap(), Ok(()));
    let blocked = {
        let outbox = Arc::clone(&outbox);
        std::thread::spawn(move || outbox.data(whole(3)))
    };
    std::thread::sleep(Duration::from_millis(50));
    outbox.close();
    assert_eq!(blocked.join().unwrap(), Err(Closed));
}

#[test]
fn a_finishing_outbox_writes_what_is_queued() {
    let outbox = Outbox::new(2, 2, 1 << 20);
    outbox.data(whole(1)).unwrap();
    outbox.finish();
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(1));
    assert!(matches!(outbox.next(Duration::from_millis(1)), Next::End));
}

#[test]
fn the_writer_sends_keepalives_after_silence_once_allowed() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    let outbox = Outbox::new(2, 2, 1 << 20);
    let keepalive = Arc::new(AtomicBool::new(true));
    let writer = {
        let outbox = Arc::clone(&outbox);
        let keepalive = Arc::clone(&keepalive);
        std::thread::spawn(move || {
            run_writer(
                &server,
                &outbox,
                &keepalive,
                b"K",
                Duration::from_millis(20),
            );
        })
    };
    let mut buf = [0u8; 2];
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    std::io::Read::read_exact(&mut &client, &mut buf).unwrap();
    assert_eq!(&buf, b"KK");
    outbox.close();
    writer.join().unwrap();
}

#[test]
fn the_reader_waits_for_a_peer_that_reads_on() {
    let outbox = Outbox::new(1, 4, 1 << 20);
    outbox.control(whole(1), NOW).unwrap();
    let waiting = {
        let outbox = Arc::clone(&outbox);
        std::thread::spawn(move || outbox.control(whole(2), Duration::from_secs(30)))
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!waiting.is_finished());
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(1));
    assert_eq!(waiting.join().unwrap(), Ok(()));
}

#[test]
fn the_data_lane_holds_so_many_bytes_and_one_frame_whatever_its_size() {
    let outbox = Outbox::new(1, 8, 10);
    let of = |bytes: usize| Frame::Whole(vec![7; bytes]);
    outbox.data(of(30)).unwrap();
    let waiting = {
        let outbox = Arc::clone(&outbox);
        std::thread::spawn(move || {
            outbox.data(of(6)).unwrap();
            outbox.data(of(4)).unwrap();
            outbox.data(of(1))
        })
    };
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(outbox.queued(), 1);
    outbox.next(Duration::from_millis(1));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(outbox.queued(), 2);
    outbox.close();
    assert_eq!(waiting.join().unwrap(), Err(Closed));
}

/// What was sent, a call each.
#[derive(Default)]
struct Sends(Mutex<Vec<Vec<u8>>>);

impl Transport for Sends {
    fn receive(&self, _: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    fn send_all(&self, bytes: &[u8]) -> std::io::Result<()> {
        self.0.lock().push(bytes.to_vec());
        Ok(())
    }

    fn set_read_deadline(&self, _: Option<Duration>) -> std::io::Result<()> {
        Ok(())
    }

    fn shutdown_write(&self) {}

    fn close(&self) {}
}

#[test]
fn a_frame_is_one_send() {
    let output = pb::FileOutput {
        transfer_id: 1,
        data: Bytes::from_static(b"the bytes"),
        offset: 0,
    };
    let split = StreamFrame::guest(guest_envelope::Payload::FileOutput(output)).unwrap();
    let whole = split.to_vec();
    let sends = Sends::default();
    write_frame(&sends, &Frame::Split(split), &mut vec![1, 2, 3]).unwrap();
    assert_eq!(*sends.0.lock(), [whole]);
}
