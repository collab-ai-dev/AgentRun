use std::sync::atomic::AtomicBool;

use super::*;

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
    let outbox = Outbox::new(4, 4);
    outbox.data(whole(1)).unwrap();
    outbox.control(whole(2)).unwrap();
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(2));
    assert_eq!(byte_of(outbox.next(Duration::from_millis(1))), Some(1));
    assert!(matches!(
        outbox.next(Duration::from_millis(1)),
        Next::Silence
    ));
}

#[test]
fn a_full_control_lane_drops_the_connection() {
    let outbox = Outbox::new(1, 4);
    outbox.control(whole(1)).unwrap();
    assert_eq!(outbox.control(whole(2)), Err(Closed));
    assert!(outbox.is_closed());
    assert_eq!(outbox.data(whole(3)), Err(Closed));
}

#[test]
fn a_producer_waits_for_room_and_fails_on_close() {
    let outbox = Outbox::new(1, 1);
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
    let outbox = Outbox::new(2, 2);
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
    let outbox = Outbox::new(2, 2);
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
