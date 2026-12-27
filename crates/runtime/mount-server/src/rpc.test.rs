use super::*;

#[test]
fn a_call_reads_back_through_the_record_reader() {
    let record = call(7, 100_003, 3, 1, 1000, 100, &[0, 0, 0, 4, 1, 2, 3, 4]);
    let mut reader = RecordReader::default();
    // In two pieces, as TCP may deliver it.
    reader.push(&record[..5]);
    assert_eq!(reader.next_record(), Ok(None));
    reader.push(&record[5..]);
    let whole = reader.next_record().unwrap().unwrap();
    let parsed = parse_call(&whole).unwrap();
    assert_eq!(parsed.xid, 7);
    assert_eq!(parsed.program, 100_003);
    assert_eq!(parsed.procedure, 1);
    assert_eq!(
        parsed.auth,
        Some(AuthSys {
            uid: 1000,
            gid: 100,
            groups: vec![]
        })
    );
    assert_eq!(
        Xdr::new(parsed.arguments).opaque(64),
        Some(&[1, 2, 3, 4][..])
    );
}

#[test]
fn fragments_join_into_one_record() {
    let mut reader = RecordReader::default();
    reader.push(&[0, 0, 0, 2, 9, 9]);
    reader.push(&[0x80, 0, 0, 1, 8]);
    assert_eq!(reader.next_record(), Ok(Some(vec![9, 9, 8])));
    assert_eq!(reader.next_record(), Ok(None));
}

#[test]
fn a_record_past_the_bound_is_refused() {
    let mut reader = RecordReader::default();
    let length = u32::try_from(MAX_CALL_BYTES + 1).unwrap() | 0x8000_0000;
    reader.push(&length.to_be_bytes());
    assert_eq!(reader.next_record(), Err(TooLarge));
}

#[test]
fn replies_are_marked_and_read_back() {
    let mut out = XdrOut::answer();
    out.u32(0);
    let reply = answered(9, Accept::Success, out);
    let (xid, body) = reply_body(&reply[4..]).unwrap();
    assert_eq!(xid, 9);
    assert_eq!(body, &[0, 0, 0, 0]);
    assert!(reply_body(&unanswered(9, Accept::GarbageArguments)[4..]).is_none());
    assert!(denied(CallRefusal::Garbage).is_none());
    assert!(denied(CallRefusal::RpcMismatch(3)).is_some());
}

#[test]
fn a_bad_header_is_refused() {
    assert_eq!(parse_call(&[0, 0, 0, 1]), Err(CallRefusal::Garbage));
    let mut record = call(5, 1, 1, 0, 0, 0, &[]);
    // RPC version 3.
    record[4 + 11] = 3;
    assert_eq!(parse_call(&record[4..]), Err(CallRefusal::RpcMismatch(5)));
}

/// A node holds a connection for each live mount of each sandbox, most of them idle.
#[test]
fn a_connection_that_asks_nothing_keeps_room_for_one_small_call() {
    let mut reader = RecordReader::default();
    assert!(reader.room().capacity() <= SMALL_READ_BYTES);
    let write = call(7, 100_003, 3, 7, 0, 0, &vec![1; 1 << 20]);
    let mut left = &write[..];
    while !left.is_empty() {
        let room = reader.room();
        let taken = left.len().min(room.capacity() - room.len());
        room.extend_from_slice(&left[..taken]);
        left = &left[taken..];
    }
    assert_eq!(reader.next_record(), Ok(Some(write[4..].to_vec())));
    assert!(reader.room().capacity() <= SMALL_READ_BYTES);
}
