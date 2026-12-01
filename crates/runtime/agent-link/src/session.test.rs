use super::*;

#[test]
fn json_stream_bytes_are_standard_base64() {
    assert_eq!(base64_bytes(None).unwrap(), Bytes::new());
    assert_eq!(base64_bytes(Some("")).unwrap(), Bytes::new());
    assert_eq!(&base64_bytes(Some("YWJj")).unwrap()[..], b"abc");
    assert!(base64_bytes(Some("YWJj_")).is_err());
}

#[test]
fn an_output_stream_is_one_the_wire_names() {
    assert_eq!(wire_stream(1).unwrap(), OutputStream::Stdout);
    assert_eq!(wire_stream(2).unwrap(), OutputStream::Stderr);
    assert_eq!(wire_stream(3).unwrap(), OutputStream::Pty);
    assert!(wire_stream(0).is_err());
    assert!(wire_stream(9).is_err());
}

#[tokio::test]
async fn a_frame_s_parts_are_written_whole() {
    let (mut a, mut b) = tokio::io::duplex(4);
    let writer = tokio::spawn(async move {
        write_parts(&mut a, [b"head", b"-data-", b"tail"])
            .await
            .unwrap();
    });
    let mut got = [0u8; 14];
    b.read_exact(&mut got).await.unwrap();
    writer.await.unwrap();
    assert_eq!(&got, b"head-data-tail");
}

#[tokio::test]
async fn a_payload_is_read_into_a_reused_buffer_and_a_bad_length_refused() {
    let mut bytes = vec![0, 0, 0, 3, 7, 8, 9, 0, 0, 0, 1, 5];
    let mut buffer = BytesMut::new();
    let mut reader = &bytes[..];
    assert_eq!(
        &read_payload(&mut reader, &mut buffer)
            .await
            .unwrap()
            .unwrap()[..],
        [7, 8, 9]
    );
    assert_eq!(
        &read_payload(&mut reader, &mut buffer)
            .await
            .unwrap()
            .unwrap()[..],
        [5]
    );
    assert!(
        read_payload(&mut reader, &mut buffer)
            .await
            .unwrap()
            .is_none()
    );
    bytes = vec![0, 0x20, 0, 0];
    let mut reader = &bytes[..];
    assert!(read_payload(&mut reader, &mut buffer).await.is_err());
    let truncated = [0u8, 0];
    let mut reader = &truncated[..];
    assert!(read_payload(&mut reader, &mut buffer).await.is_err());
}

#[test]
fn the_defaults_keep_the_silence_past_two_keepalives() {
    let config = SessionConfig::default();
    assert!(config.silence >= 2 * config.keepalive_after);
    assert!(config.upload_chunk < agentrun_guest_wire::MAX_PAYLOAD_BYTES as usize);
}
