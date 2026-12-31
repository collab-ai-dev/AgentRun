use super::*;

fn taken(cursor: &mut StreamCursor, stream: OutputStream, at: u64, text: &str) -> (String, u64) {
    let (fresh, lost) = cursor.accept(stream, at, Bytes::copy_from_slice(text.as_bytes()));
    (String::from_utf8(fresh.to_vec()).unwrap(), lost)
}

#[test]
fn a_cursor_takes_each_byte_once_and_counts_what_is_gone() {
    use OutputStream::{Pty, Stderr, Stdout};
    let mut cursor = StreamCursor::default();
    assert!(cursor.offsets().is_empty());
    let mut stdout = |at, text| taken(&mut cursor, Stdout, at, text);
    assert_eq!(stdout(0, "hello"), ("hello".to_string(), 0));
    assert_eq!(stdout(3, "lo world"), (" world".to_string(), 0));
    assert_eq!(stdout(0, "hello world"), (String::new(), 0));
    assert_eq!(stdout(20, "more"), ("more".to_string(), 9));
    assert_eq!(stdout(40, ""), (String::new(), 0));
    assert_eq!(taken(&mut cursor, Stderr, 0, "e"), ("e".to_string(), 0));
    let at = [Stdout, Stderr, Pty].map(|stream| cursor.offset(stream));
    assert_eq!(at, [24, 1, 0]);
    let named: Vec<_> = (cursor.offsets().iter())
        .map(|held| (held.stream, held.offset))
        .collect();
    let (out, err) = (OutputStreamName::Stdout, OutputStreamName::Stderr);
    assert_eq!(named, [(out, 24), (err, 1)]);
}

#[test]
fn a_long_stream_keeps_its_first_and_its_last_bytes() {
    let source: Vec<u8> = (0..100).collect();
    for most in [0, 1, 7, 10, 99, 100, 101] {
        for chunk in [1, 3, 50, 100] {
            let mut ends = Ends::new(most);
            source.chunks(chunk).for_each(|chunk| ends.push(chunk));
            let omitted = ends.omitted;
            let kept = ends.whole();
            assert_eq!(kept.len(), most.min(100), "{most} in chunks of {chunk}");
            assert_eq!(omitted, 100 - kept.len() as u64);
            let first = most.min(100) - most.min(100) / 2;
            let expected = match omitted {
                0 => source.clone(),
                _ => [&source[..first], &source[100 - most / 2..]].concat(),
            };
            assert_eq!(kept, expected, "{most} in chunks of {chunk}");
        }
    }
}
