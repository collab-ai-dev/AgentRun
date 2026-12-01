use std::os::unix::net::UnixStream;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

#[tokio::test]
async fn a_socket_streams_both_ways_and_shuts_down_its_write_side() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut stream = FdStream::new(OwnedFd::from(ours), true).unwrap();
    let mut theirs = tokio::net::UnixStream::from_std({
        theirs.set_nonblocking(true).unwrap();
        theirs
    })
    .unwrap();
    stream.write_all(b"hello").await.unwrap();
    let mut read = [0u8; 5];
    theirs.read_exact(&mut read).await.unwrap();
    assert_eq!(&read, b"hello");
    theirs.write_all(b"back").await.unwrap();
    let mut back = [0u8; 4];
    stream.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"back");
    let slices = [std::io::IoSlice::new(b"a"), std::io::IoSlice::new(b"bc")];
    let written = stream.write_vectored(&slices).await.unwrap();
    assert_eq!(written, 3);
    stream.shutdown().await.unwrap();
    let mut rest = Vec::new();
    theirs.read_to_end(&mut rest).await.unwrap();
    assert_eq!(rest, b"abc");
}
