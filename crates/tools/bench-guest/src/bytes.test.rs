use std::sync::atomic::Ordering;

use super::*;

#[test]
fn bytes_go_either_way_and_the_side_that_takes_them_counts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let served = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || serve(listener, &stop))
    };
    // Not a whole number of chunks.
    for length in [0, 1, (2 * CHUNK + 17) as u64] {
        assert_eq!(ask(address, Way::Up, length).unwrap().bytes, length);
        assert_eq!(ask(address, Way::Down, length).unwrap().bytes, length);
    }
    // One that ends early is told what came of it.
    let mut short = TcpStream::connect(address).unwrap();
    short.write_all(&[b'u', 100, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    short.write_all(&[FILL; 40]).unwrap();
    short.shutdown(std::net::Shutdown::Write).unwrap();
    let mut counted = [0; 8];
    short.read_exact(&mut counted).unwrap();
    assert_eq!(u64::from_le_bytes(counted), 40);
    stop.store(true, Ordering::SeqCst);
    served.join().unwrap().unwrap();
}
