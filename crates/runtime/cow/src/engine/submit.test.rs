use super::*;
use crate::engine::{FileRole, IoFactory, PositionalFactory};

fn segments(bytes: &mut [u8], cuts: &[usize]) -> Vec<Segment> {
    let mut list = Vec::new();
    let mut rest = bytes;
    for cut in cuts {
        let (part, left) = rest.split_at_mut(*cut);
        list.push(Segment::new(part.as_mut_ptr(), part.len()));
        rest = left;
    }
    list.push(Segment::new(rest.as_mut_ptr(), rest.len()));
    list
}

#[test]
fn a_cursor_takes_a_list_part_by_part() {
    let mut bytes = [0u8; 100];
    let list = segments(&mut bytes, &[10, 0, 50]);
    let mut run = Vec::new();
    let mut cursor = Cursor::default();
    // All of it is the list itself.
    let (parts, taken) = cursor.take(&list, 100, &mut run);
    assert_eq!((parts.as_ptr(), taken), (list.as_ptr(), 100));
    assert_eq!(cursor.take(&list, 1, &mut run).1, 0);
    let mut cursor = Cursor::default();
    cursor.skip(&list, 4);
    let (parts, taken) = cursor.take(&list, 20, &mut run);
    let lengths: Vec<usize> = parts.iter().map(Segment::len).collect();
    assert_eq!((lengths, taken), (vec![6, 14], 20));
    let (parts, taken) = cursor.take(&list, 1_000, &mut run);
    let lengths: Vec<usize> = parts.iter().map(Segment::len).collect();
    assert_eq!((lengths, taken), (vec![36, 40], 76));
}

#[test]
fn a_cursor_takes_no_more_segments_than_one_operation_does() {
    let mut bytes = vec![0u8; 3_000];
    let list: Vec<Segment> = bytes
        .chunks_mut(2)
        .map(|part| Segment::new(part.as_mut_ptr(), part.len()))
        .collect();
    let mut run = Vec::new();
    let mut cursor = Cursor::default();
    assert_eq!(cursor.take(&list, 3_000, &mut run).1, 2_048);
    assert_eq!(run.len(), MAX_SEGMENTS);
    assert_eq!(cursor.take(&list, 3_000, &mut run).1, 952);
}

#[test]
fn a_cursor_zeroes_and_copies_across_segments() {
    let mut bytes: Vec<u8> = (0..60).collect();
    let list = segments(&mut bytes, &[7, 13]);
    let mut out = [0xFFu8; 20];
    let mut cursor = Cursor::default();
    cursor.skip(&list, 5);
    // SAFETY: the segments are parts of `bytes`, which nothing else borrows meanwhile.
    #[allow(unsafe_code)]
    unsafe {
        cursor.copy(&list, &mut out);
        cursor.zero(&list, 10);
    }
    assert_eq!(out.to_vec(), (5..25).collect::<Vec<u8>>());
    assert!(bytes[25..35].iter().all(|b| *b == 0));
    assert_eq!((bytes[24], bytes[35]), (24, 35));
}

#[test]
fn operations_that_run_where_they_are_pushed_take_many_segments() {
    let io = PositionalFactory.wrap(tempfile::tempfile().unwrap(), FileRole::Writer);
    let mut submitter = Positional::default();
    let mut from: Vec<u8> = (0..200).collect();
    let list = segments(&mut from, &[3, 90]);
    let mut into = vec![0u8; 250];
    let back = segments(&mut into, &[100]);
    for (user, kind) in [
        (1, OpKind::Write(Segments::of(&list))),
        (2, OpKind::Read(Segments::of(&back))),
        (3, OpKind::Sync),
    ] {
        // SAFETY: the lists and their memory live to the end of the test.
        #[allow(unsafe_code)]
        unsafe {
            submitter.push(Op {
                user,
                io: &io,
                offset: 0,
                kind,
                again: false,
            });
        }
    }
    assert_eq!(submitter.untaken(), 3);
    submitter.enter(Wait::One).unwrap();
    assert_eq!(submitter.untaken(), 0);
    let mut done = Vec::new();
    submitter.reap(&mut done);
    let done: Vec<(u64, u64)> = done
        .into_iter()
        .map(|c| (c.user, c.result.unwrap()))
        .collect();
    // The read ends with the file.
    assert_eq!(done, [(1, 200), (2, 200), (3, 0)]);
    assert_eq!(into[..200], from[..]);
    assert!(into[200..].iter().all(|b| *b == 0));
    let counts = submitter.counts();
    assert_eq!((counts.enters, counts.operations), (1, 3));
}

#[test]
fn a_timer_ends_a_wait() {
    let mut submitter = Positional::default();
    submitter.push_timer(7, Duration::from_millis(2));
    let mut done = Vec::new();
    submitter.reap(&mut done);
    assert!(done.is_empty());
    submitter.enter(Wait::One).unwrap();
    submitter.reap(&mut done);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].user, 7);
}
