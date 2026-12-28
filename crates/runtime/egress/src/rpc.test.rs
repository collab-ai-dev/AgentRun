use super::*;

/// A call record's body: header and an AUTH_SYS credential.
pub(crate) fn call(
    xid: u32,
    program: u32,
    version: u32,
    procedure: u32,
    arguments: &[u8],
) -> Vec<u8> {
    let mut credential = XdrOut::default();
    credential
        .u32(0)
        .opaque(b"guest")
        .u32(1000)
        .u32(1000)
        .u32(1)
        .u32(27);
    let credential = credential.into_bytes();
    let mut out = XdrOut::default();
    out.u32(xid)
        .u32(0)
        .u32(2)
        .u32(program)
        .u32(version)
        .u32(procedure);
    out.u32(AUTH_SYS).opaque(&credential).u32(0).u32(0);
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(arguments);
    bytes
}

fn marked(record: &[u8], fragments: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let size = record.len().div_ceil(fragments);
    let chunks: Vec<&[u8]> = record.chunks(size).collect();
    for (index, chunk) in chunks.iter().enumerate() {
        let mut header = chunk.len() as u32;
        if index + 1 == chunks.len() {
            header |= 0x8000_0000;
        }
        out.extend_from_slice(&header.to_be_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

#[test]
fn records_are_reassembled_from_fragments_and_bounded() {
    let record = call(7, 100_003, 3, 0, &[]);
    let mut reader = RecordReader::default();
    let bytes = marked(&record, 3);
    reader.push(&bytes[..5]);
    assert_eq!(reader.next_record().unwrap(), None);
    reader.push(&bytes[5..]);
    assert_eq!(reader.next_record().unwrap(), Some(record));
    // Fragments of nothing hold up what follows them no longer than their bytes take.
    let mut empty = RecordReader::default();
    empty.push(&vec![0; 4 * 100_000]);
    empty.push(&marked(&call(8, 100_003, 3, 0, &[]), 64));
    let next = empty.next_record().unwrap();
    assert_eq!(next, Some(call(8, 100_003, 3, 0, &[])));
    assert_eq!(empty.next_record().unwrap(), None);
    let mut huge = RecordReader::default();
    huge.push(&((MAX_CALL_BYTES as u32 + 1) | 0x8000_0000).to_be_bytes());
    assert_eq!(huge.next_record(), Err(RecordRefusal::TooLarge));
}

#[test]
fn a_call_parses_with_its_credential() {
    let record = call(9, 100_005, 3, 1, &[1, 2, 3, 4]);
    let parsed = parse_call(&record).unwrap();
    assert_eq!(
        (parsed.xid, parsed.program, parsed.version, parsed.procedure),
        (9, 100_005, 3, 1)
    );
    let auth = parsed.auth.unwrap();
    assert_eq!(
        (
            auth.machine.as_str(),
            auth.uid,
            auth.gid,
            auth.groups.as_slice()
        ),
        ("guest", 1000, 1000, &[27][..])
    );
    assert_eq!(parsed.arguments, &[1, 2, 3, 4]);
}

#[test]
fn bad_calls_are_refused_and_answered_where_they_can_be() {
    let mut version = call(5, 1, 1, 0, &[]);
    version[8..12].copy_from_slice(&3u32.to_be_bytes());
    let refusal = parse_call(&version).unwrap_err();
    assert_eq!(refusal, CallRefusal::RpcMismatch(5));
    assert!(denied(refusal).is_some());

    let mut groups = XdrOut::default();
    groups.u32(0).opaque(b"m").u32(0).u32(0).u32(17);
    let mut out = XdrOut::default();
    out.u32(6)
        .u32(0)
        .u32(2)
        .u32(1)
        .u32(1)
        .u32(0)
        .u32(AUTH_SYS)
        .opaque(&groups.into_bytes())
        .u32(0)
        .u32(0);
    assert_eq!(
        parse_call(&out.into_bytes()).unwrap_err(),
        CallRefusal::BadCredential(6)
    );
    assert_eq!(
        parse_call(&[0, 0, 0, 1, 0, 0, 0, 1]).unwrap_err(),
        CallRefusal::Garbage
    );
    assert!(denied(CallRefusal::Garbage).is_none());
}

#[test]
fn a_reply_carries_its_marker_in_the_same_buffer() {
    let mut reply = accepted(11, Accept::Success);
    reply.u32(0);
    let reply = reply.into_record();
    let header = u32::from_be_bytes(reply[..4].try_into().unwrap());
    assert_eq!(header & 0x8000_0000, 0x8000_0000);
    assert_eq!((header & 0x7fff_ffff) as usize, reply.len() - 4);
    assert_eq!(&reply[4..8], &11u32.to_be_bytes());
}
