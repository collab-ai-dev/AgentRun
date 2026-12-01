use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, OwnedFd};

use agentrun_node_channel::remote::v1 as wire;
use prost::Message;
use tokio::net::UnixStream;

use super::{FrameReader, MAX_DESCRIPTORS_PER_RECEIVE, write_all, write_frame};
use crate::error::RemoteError;

fn hello() -> wire::Request {
    wire::Request {
        version: Some(wire::Version { major: 1, minor: 0 }),
        request: Some(wire::request::Request::Hello(wire::Hello {})),
    }
}

fn temp_file(text: &str) -> std::fs::File {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(text.as_bytes()).unwrap();
    file
}

fn read_back(fd: OwnedFd) -> String {
    let mut file = std::fs::File::from(fd);
    file.seek(SeekFrom::Start(0)).unwrap();
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    text
}

#[tokio::test]
async fn frames_cross_whole_and_in_order() {
    let (a, b) = UnixStream::pair().unwrap();
    write_frame(&a, &hello(), None).await.unwrap();
    write_frame(&a, &hello(), None).await.unwrap();
    drop(a);
    let mut reader = FrameReader::new();
    for _ in 0..2 {
        let frame = reader.read_frame(&b).await.unwrap().unwrap();
        assert_eq!(wire::Request::decode(frame.as_slice()).unwrap(), hello());
    }
    assert!(reader.read_frame(&b).await.unwrap().is_none());
}

#[tokio::test]
async fn descriptors_pair_with_their_frames_by_order() {
    let (a, b) = UnixStream::pair().unwrap();
    let first = temp_file("first");
    let second = temp_file("second");
    write_frame(&a, &hello(), Some(first.as_fd()))
        .await
        .unwrap();
    write_frame(&a, &hello(), None).await.unwrap();
    write_frame(&a, &hello(), Some(second.as_fd()))
        .await
        .unwrap();
    drop(a);
    let mut reader = FrameReader::new();
    let mut frames = 0;
    while reader.read_frame(&b).await.unwrap().is_some() {
        frames += 1;
    }
    assert_eq!(frames, 3);
    assert_eq!(reader.unclaimed(), 2);
    assert_eq!(read_back(reader.take_descriptor().unwrap()), "first");
    assert_eq!(read_back(reader.take_descriptor().unwrap()), "second");
    assert!(reader.take_descriptor().is_none());
}

#[tokio::test]
async fn a_length_past_the_bound_is_refused_before_it_is_read() {
    let (a, b) = UnixStream::pair().unwrap();
    write_all(&a, &((64u32 << 20) + 1).to_be_bytes())
        .await
        .unwrap();
    let mut reader = FrameReader::new();
    let error = reader.read_frame(&b).await.unwrap_err();
    assert!(matches!(error, RemoteError::Frame { .. }), "{error:?}");
}

#[tokio::test]
async fn a_stream_that_ends_inside_a_frame_is_refused() {
    let (a, b) = UnixStream::pair().unwrap();
    write_all(&a, &[0, 0, 0, 9, 1, 2]).await.unwrap();
    drop(a);
    let mut reader = FrameReader::new();
    assert!(matches!(
        reader.read_frame(&b).await.unwrap_err(),
        RemoteError::Protocol { .. }
    ));
}

#[tokio::test]
async fn more_descriptors_than_frames_carry_end_the_connection() {
    let (a, b) = UnixStream::pair().unwrap();
    let file = temp_file("x");
    let mut reader = FrameReader::new();
    let mut failed = false;
    for _ in 0..=super::MAX_UNCLAIMED_DESCRIPTORS {
        write_frame(&a, &hello(), Some(file.as_fd())).await.unwrap();
        loop {
            match reader.next_frame() {
                Ok(Some(_)) => continue,
                Ok(None) => break,
                Err(_) => break,
            }
        }
        if reader.fill(&b).await.is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed, "a reader holds at most 16 unclaimed descriptors");
    const { assert!(MAX_DESCRIPTORS_PER_RECEIVE <= 4) };
}
