use super::*;

fn server_name_extension(name: &str) -> Vec<u8> {
    let mut entry = vec![0u8];
    entry.extend_from_slice(&(name.len() as u16).to_be_bytes());
    entry.extend_from_slice(name.as_bytes());
    let mut list = (entry.len() as u16).to_be_bytes().to_vec();
    list.extend_from_slice(&entry);
    let mut extension = 0u16.to_be_bytes().to_vec();
    extension.extend_from_slice(&(list.len() as u16).to_be_bytes());
    extension.extend_from_slice(&list);
    extension
}

/// A ClientHello of these raw extensions, in one record.
pub(crate) fn hello_with(extensions: &[u8]) -> Vec<u8> {
    let mut body = vec![3, 3];
    body.extend_from_slice(&[7; 32]);
    body.push(0);
    body.extend_from_slice(&[0, 2, 0x13, 0x01]);
    body.extend_from_slice(&[1, 0]);
    body.extend_from_slice(&(extensions.len() as u16).to_be_bytes());
    body.extend_from_slice(extensions);
    let mut handshake = vec![1];
    handshake.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
    handshake.extend_from_slice(&body);
    let mut record = vec![22, 3, 1];
    record.extend_from_slice(&(handshake.len() as u16).to_be_bytes());
    record.extend_from_slice(&handshake);
    record
}

/// A ClientHello naming `server_name`, offering ECH where `ech`.
pub(crate) fn client_hello(server_name: Option<&str>, ech: bool) -> Vec<u8> {
    let mut extensions = server_name.map(server_name_extension).unwrap_or_default();
    if ech {
        extensions.extend_from_slice(&0xfe0du16.to_be_bytes());
        extensions.extend_from_slice(&3u16.to_be_bytes());
        extensions.extend_from_slice(&[1, 2, 3]);
    }
    hello_with(&extensions)
}

#[test]
fn the_server_name_and_ech_are_read() {
    let hello = client_hello(Some("cover.example.com"), true);
    assert_eq!(
        parse_client_hello(&hello),
        HelloParse::Hello(ClientHello {
            server_name: Some("cover.example.com".into()),
            ech: true
        })
    );
    let plain = client_hello(None, false);
    assert_eq!(
        parse_client_hello(&plain),
        HelloParse::Hello(ClientHello {
            server_name: None,
            ech: false
        })
    );
}

#[test]
fn a_hello_across_records_and_a_partial_one() {
    let whole = client_hello(Some("a.example"), false);
    let handshake = &whole[5..];
    let (first, second) = handshake.split_at(10);
    let mut split = vec![22, 3, 1];
    split.extend_from_slice(&(first.len() as u16).to_be_bytes());
    split.extend_from_slice(first);
    split.extend_from_slice(&[22, 3, 1]);
    split.extend_from_slice(&(second.len() as u16).to_be_bytes());
    split.extend_from_slice(second);
    assert!(matches!(parse_client_hello(&split), HelloParse::Hello(_)));
    for cut in [3, 5, 20, whole.len() - 1] {
        assert_eq!(
            parse_client_hello(&whole[..cut]),
            HelloParse::NeedMore,
            "{cut}"
        );
    }
}

#[test]
fn malformed_hellos_are_invalid() {
    let mut not_hello = client_hello(Some("a"), false);
    not_hello[5] = 2;
    assert!(matches!(
        parse_client_hello(&not_hello),
        HelloParse::Invalid(_)
    ));
    assert!(matches!(
        parse_client_hello(&[23, 3, 3, 0, 1, 0]),
        HelloParse::Invalid(_)
    ));
    let mut huge = vec![22, 3, 1, 0x40, 0, 1, 0x01, 0x00, 0x00];
    huge.resize(100, 0);
    assert!(matches!(parse_client_hello(&huge), HelloParse::Invalid(_)));
    let mut repeated = server_name_extension("a");
    repeated.extend_from_slice(&server_name_extension("b"));
    let twice = hello_with(&repeated);
    assert!(matches!(parse_client_hello(&twice), HelloParse::Invalid(_)));
}
