use super::*;

#[test]
fn attributes_are_padded_and_nests_measured() {
    let mut attrs = Attrs::new();
    attrs.strz(1, "ab").begin(2).be32(1, 7).end().u8(3, 9);
    let bytes = attrs.into_bytes();
    // "ab\0" is 7 bytes with its header, padded to 8.
    assert_eq!(&bytes[0..2], &7u16.to_ne_bytes());
    assert_eq!(&bytes[2..4], &1u16.to_ne_bytes());
    assert_eq!(&bytes[4..8], b"ab\0\0");
    // The nest holds one 8-byte attribute.
    assert_eq!(&bytes[8..10], &12u16.to_ne_bytes());
    assert_eq!(&bytes[10..12], &(2 | NLA_F_NESTED).to_ne_bytes());
    assert_eq!(&bytes[16..20], &7u32.to_be_bytes());
    assert_eq!(bytes.len(), 28);
    let parsed = super::attrs(&bytes).unwrap();
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].str(), Some("ab"));
    assert_eq!(parsed[1].kind, 2);
    let inner = super::attrs(parsed[1].value).unwrap();
    assert_eq!(inner[0].be32(), Some(7));
    assert_eq!(find(&parsed, 3).unwrap().u8(), Some(9));
}

#[test]
fn a_message_carries_both_headers() {
    let mut attrs = Attrs::new();
    attrs.strz(1, "t");
    let attrs = attrs.into_bytes();
    let message = message(
        NFNL_SUBSYS_NFTABLES,
        0,
        NLM_F_REQUEST | NLM_F_ACK,
        9,
        1,
        0,
        &attrs,
    );
    assert_eq!(message.len(), 28);
    assert_eq!(&message[0..4], &28u32.to_ne_bytes());
    assert_eq!(&message[4..6], &(10u16 << 8).to_ne_bytes());
    assert_eq!(&message[6..8], &5u16.to_ne_bytes());
    assert_eq!(&message[8..12], &9u32.to_ne_bytes());
    assert_eq!(message[16], 1);
    let parsed = split(&message).unwrap();
    assert_eq!(parsed[0].sequence, 9);
    assert_eq!(parsed[0].payload.len(), 12);
}

#[test]
fn a_batch_delimiter_names_nf_tables() {
    let begin = batch_delimiter(NFNL_MSG_BATCH_BEGIN, 1);
    assert_eq!(begin.len(), 20);
    assert_eq!(&begin[4..6], &0x10u16.to_ne_bytes());
    assert_eq!(&begin[18..20], &[0, 10]);
}

#[test]
fn errors_and_malformed_datagrams_are_read() {
    let mut ack = Vec::new();
    ack.extend_from_slice(&36u32.to_ne_bytes());
    ack.extend_from_slice(&NLMSG_ERROR.to_ne_bytes());
    ack.extend_from_slice(&0u16.to_ne_bytes());
    ack.extend_from_slice(&3u32.to_ne_bytes());
    ack.extend_from_slice(&0u32.to_ne_bytes());
    ack.extend_from_slice(&(-17i32).to_ne_bytes());
    ack.extend_from_slice(&[0u8; 16]);
    let parsed = split(&ack).unwrap();
    assert_eq!(parsed[0].kind, NLMSG_ERROR);
    assert_eq!(error_code(parsed[0].payload), Some(17));
    let mut short = ack.clone();
    short[0..4].copy_from_slice(&100u32.to_ne_bytes());
    assert!(split(&short).is_none());
    assert!(super::attrs(&[9, 0, 1, 0]).is_none());
}
