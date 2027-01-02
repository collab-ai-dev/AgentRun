use std::os::unix::net::UnixListener;

use super::*;

/// A device that answers one dial with `answer` and hands on what came after the dial's line.
fn device(answer: &'static [u8], after: usize) -> (Guest, std::thread::JoinHandle<Vec<u8>>) {
    let dir = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let socket = dir.path().join("s");
    let listener = UnixListener::bind(&socket).unwrap();
    let served = std::thread::spawn(move || {
        let _dir = dir;
        let mut stream = listener.accept().unwrap().0;
        let mut line = vec![0; "CONNECT 5000\n".len()];
        stream.read_exact(&mut line).unwrap();
        assert_eq!(line, b"CONNECT 5000\n");
        stream.write_all(answer).unwrap();
        let mut rest = vec![0; after];
        stream.read_exact(&mut rest).unwrap();
        rest
    });
    (Guest::behind(socket), served)
}

#[test]
fn a_dial_reads_the_devices_line_and_no_byte_of_the_guest() {
    let (guest, served) = device(b"OK 1073741824\nfirst", 9);
    let mut stream = guest.ask(Ask::Up(0x0102)).unwrap();
    let mut first = [0; 5];
    stream.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"first");
    assert_eq!(served.join().unwrap(), [b'u', 2, 1, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn a_dial_that_the_device_closes_is_refused_and_another_answer_is_an_error() {
    let (guest, served) = device(b"", 0);
    assert!(guest.dial(PORT).unwrap().is_none());
    served.join().unwrap();
    let (guest, served) = device(b"NO\n", 0);
    assert!(guest.dial(PORT).is_err());
    served.join().unwrap();
}

#[test]
fn the_counts_are_read_in_the_guests_order() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    for number in [5_u64, 6, 7, 8] {
        theirs.write_all(&number.to_le_bytes()).unwrap();
    }
    let counts = Counting(ours).read().unwrap();
    let wanted = Counts {
        received: 5,
        sent: 6,
        open: 7,
        late: 8,
    };
    assert_eq!(counts, wanted);
}
