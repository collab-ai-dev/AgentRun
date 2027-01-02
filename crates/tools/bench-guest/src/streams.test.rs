use std::net::TcpListener;
use std::time::Instant;

use super::*;

const INTERRUPTS: &str = "           CPU0       CPU1
  4:          9          0   IO-APIC   4-edge      ttyS0
 24:          0          0  PCI-MSIX-0000:00:01.0   0-edge      virtio0-config
 25:         12          3  PCI-MSIX-0000:00:01.0   1-edge      virtio0-rx
 26:          0          7  PCI-MSIX-0000:00:01.0   2-edge      virtio0-tx
 27:          1          0  PCI-MSIX-0000:00:01.0   3-edge      virtio0-event
 28:          5          5  PCI-MSIX-0000:00:02.0   1-edge      virtio1-input
LOC:       1000       2000   Local timer interrupts
";

#[test]
fn the_interrupts_are_those_of_the_device_s_two_queues() {
    assert_eq!(interrupts(INTERRUPTS), (15, 7));
    assert_eq!(interrupts(""), (0, 0));
}

/// Streams to a server that takes `streams` of them and then ends.
fn served(streams: usize, client: impl FnOnce(&mut dyn FnMut(u8, u64) -> TcpStream)) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let mut left = streams;
    let server = std::thread::spawn(move || {
        serve_each(|| {
            if left == 0 {
                return Ok(None);
            }
            left -= 1;
            listener.accept().map(|(stream, _)| Some(stream))
        })
    });
    client(&mut |what, number| {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut head = vec![what];
        head.extend_from_slice(&number.to_le_bytes());
        stream.write_all(&head).unwrap();
        stream
    });
    server.join().unwrap().unwrap();
}

fn number(stream: &mut TcpStream) -> u64 {
    let mut bytes = [0; 8];
    stream.read_exact(&mut bytes).unwrap();
    u64::from_le_bytes(bytes)
}

fn counts(stream: &mut TcpStream) -> [u64; 4] {
    stream.write_all(b"?").unwrap();
    [(); 4].map(|()| number(stream))
}

#[test]
fn each_stream_gets_what_it_asks_for() {
    served(6, |ask| {
        let mut counting = ask(b'q', 0);
        assert_eq!(counts(&mut counting)[2], 1, "the one that asks");

        let mut echo = ask(b'e', 0);
        echo.write_all(b"there and back").unwrap();
        echo.shutdown(Shutdown::Write).unwrap();
        let mut back = String::new();
        echo.read_to_string(&mut back).unwrap();
        assert_eq!(back, "there and back");

        let mut up = ask(b'u', 100_000);
        up.write_all(&vec![1; 100_000]).unwrap();
        assert_eq!(number(&mut up), 100_000);

        // The guest ends its side first, and still takes what the host sends after that.
        let mut down = ask(b'd', 200_000);
        let mut given = Vec::new();
        down.read_to_end(&mut given).unwrap();
        assert_eq!(given.len(), 200_000);
        down.write_all(&[2; 77]).unwrap();
        drop(down);

        let began = Instant::now();
        let mut pausing = ask(b'p', 50);
        pausing.write_all(&[3; 5_000]).unwrap();
        pausing.shutdown(Shutdown::Write).unwrap();
        assert_eq!(number(&mut pausing), 5_000);
        assert!(began.elapsed() >= Duration::from_millis(50));

        let mut closing = ask(b'c', 0);
        assert_eq!(closing.read(&mut [0; 8]).unwrap(), 0);

        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let [_, _, open, late] = counts(&mut counting);
            if (open, late) == (1, 77) {
                break;
            }
            assert!(Instant::now() < deadline, "open {open}, late {late}");
            std::thread::sleep(Duration::from_millis(5));
        }
    });
}
