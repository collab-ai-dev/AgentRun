use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use super::*;

#[tokio::test]
async fn an_owned_descriptor_wakes_its_reader() {
    let (reader, mut writer) = UnixStream::pair().unwrap();
    reader.set_nonblocking(true).unwrap();
    let registered = register_readable_fd(OwnedFd::from(reader)).unwrap();
    writer.write_all(&[1]).unwrap();
    let mut guard = registered.readable().await.unwrap();
    let mut byte = [0u8; 1];
    let read = guard
        .try_io(|fd| UnixStream::from(fd.get_ref().try_clone()?).read(&mut byte))
        .unwrap()
        .unwrap();
    assert_eq!((read, byte), (1, [1]));
}
