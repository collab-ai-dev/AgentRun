use std::io::{Read, Seek, SeekFrom, Write};

use super::*;

#[test]
fn a_store_reaches_the_file() {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&[0]).unwrap();
    let flag = SharedFlag::map(&file).unwrap();
    assert!(!flag.is_set());
    flag.set();
    let mut byte = [9u8];
    file.seek(SeekFrom::Start(0)).unwrap();
    file.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [1]);
    flag.clear();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [0]);
}

#[test]
fn a_write_to_the_file_is_seen() {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&[0]).unwrap();
    let flag = SharedFlag::map(&file).unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(&[1]).unwrap();
    assert!(flag.is_set());
}

#[test]
fn an_empty_file_is_refused() {
    let file = tempfile::tempfile().unwrap();
    assert_eq!(
        SharedFlag::map(&file).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}
