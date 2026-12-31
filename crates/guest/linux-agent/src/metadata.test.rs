use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

#[test]
fn the_server_answers_a_token_and_the_document() {
    let token = answer(
        "PUT /latest/api/token HTTP/1.1\r\nHost: x\r\n\r\n",
        "{}",
        "t0k",
    );
    assert_eq!((token.status, token.body.as_str()), (200, "t0k"));
    let document = answer("GET / HTTP/1.1\r\n\r\n", "{\"instanceID\":\"i\"}", "t");
    assert_eq!(document.status, 200);
    assert_eq!(document.content_type, "application/json");
    assert_eq!(document.body, "{\"instanceID\":\"i\"}");
    assert_eq!(answer("GET /?x=1 HTTP/1.1\r\n\r\n", "d", "t").body, "d");
    assert_eq!(answer("DELETE / HTTP/1.1\r\n\r\n", "d", "t").status, 405);
    assert_eq!(answer("GET /other HTTP/1.1\r\n\r\n", "d", "t").status, 404);
    assert_eq!(answer("", "d", "t").status, 404);
}

#[tokio::test]
async fn the_server_serves_on_a_loopback_port_and_takes_a_new_document() {
    let server = MetadataServer::start("{\"a\":1}".to_string(), "tok".to_string())
        .await
        .unwrap();
    assert!(server.port() > 0);
    let get = |port: u16| async move {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: 169.254.169.254\r\n\r\n")
            .await
            .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        reply
    };
    let reply = get(server.port()).await;
    assert!(reply.starts_with("HTTP/1.1 200 OK\r\n"), "{reply}");
    assert!(reply.ends_with("\r\n\r\n{\"a\":1}"), "{reply}");
    assert!(reply.contains("Content-Length: 7\r\n"));
    server.replace("{\"a\":2}".to_string());
    assert!(get(server.port()).await.ends_with("{\"a\":2}"));
    // A head that never ends is refused.
    let mut stream = TcpStream::connect(("127.0.0.1", server.port()))
        .await
        .unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\n").await.unwrap();
    stream.shutdown().await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 400"), "{reply}");
}

#[tokio::test]
async fn connections_that_say_nothing_keep_nobody_out_and_end_by_themselves() {
    let server = MetadataServer::start("{}".to_string(), "tok".to_string())
        .await
        .unwrap();
    let connect = || TcpStream::connect(("127.0.0.1", server.port()));
    let mut silent = Vec::new();
    for _ in 0..40 {
        silent.push(connect().await.unwrap());
    }
    let started = std::time::Instant::now();
    let mut stream = connect().await.unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(started.elapsed() < CONNECTION_TIME, "it waited for nobody");
    // The oldest ended as others came, and the rest end at their time.
    let mut byte = [0u8; 1];
    let ended = silent[0].read(&mut byte).await;
    assert!(!matches!(ended, Ok(1..)));
    for stream in &mut silent {
        let read = tokio::time::timeout(CONNECTION_TIME * 2, stream.read(&mut byte));
        assert!(!matches!(read.await.unwrap(), Ok(1..)));
    }
}

/// What a program makes of a connect: the fields of its `struct bpf_sock_addr` by their offsets.
fn run(program: &[Instruction], connect: &mut [u8; 72]) {
    let (mut at, mut r0, mut r2) = (0usize, None, 0u32);
    loop {
        let Instruction {
            code,
            registers,
            offset,
            immediate,
        } = program[at];
        at += 1;
        let field = offset as usize..offset as usize + 4;
        match (code, registers) {
            (0x61, 0x12) => r2 = u32::from_ne_bytes(connect[field].try_into().unwrap()),
            (0x56, 0x02) if r2 != immediate as u32 => at += offset as usize,
            (0x56, 0x02) => {}
            (0x62, 0x01) => connect[field].copy_from_slice(&immediate.to_ne_bytes()),
            (0xb7, 0x00) => r0 = Some(immediate),
            (0x95, 0x00) => return assert_eq!(r0, Some(1), "every connect is allowed"),
            other => panic!("an instruction that no redirect has: {other:x?}"),
        }
    }
}

/// A connect to `address`, of four or of sixteen bytes, and `port`, as the kernel shows it.
fn connect(address: &[u8], port: u16) -> [u8; 72] {
    let mut shown = [0u8; 72];
    let at = if address.len() == 4 { 4 } else { 8 };
    shown[at..at + address.len()].copy_from_slice(address);
    shown[24..26].copy_from_slice(&port.to_be_bytes());
    shown
}

#[test]
fn the_redirects_rewrite_only_the_metadata_address() {
    let Redirects { connect4, connect6 } = redirect_programs(0x1234);
    let mapped = |address: [u8; 4]| [&[0; 10][..], &[0xff; 2], &address].concat();
    let metadata = METADATA_ADDRESS;

    let mut asked = connect(&metadata, 80);
    run(&connect4, &mut asked);
    assert_eq!(asked, connect(&[127, 0, 0, 1], 0x1234));
    let mut asked = connect(&mapped(metadata), 80);
    run(&connect6, &mut asked);
    assert_eq!(asked, connect(&mapped([127, 0, 0, 1]), 0x1234));

    for (address, port) in [
        (metadata.to_vec(), 81),
        (vec![169, 254, 169, 253], 80),
        (vec![127, 0, 0, 1], 80),
    ] {
        let mut asked = connect(&address, port);
        run(&connect4, &mut asked);
        assert_eq!(asked, connect(&address, port), "{address:?} {port}");
    }
    // The address in another IPv6 form is another address: `::a9fe:a9fe` and `64:ff9b::a9fe:a9fe`.
    let compatible = [&[0; 12][..], &metadata].concat();
    let translated = [&[0, 0x64, 0xff, 0x9b][..], &[0; 8], &metadata].concat();
    for (address, port) in [
        (mapped(metadata), 81),
        (mapped([169, 254, 169, 253]), 80),
        (compatible, 80),
        (translated, 80),
        ([&[0; 15][..], &[1]].concat(), 80),
    ] {
        let mut asked = connect(&address, port);
        run(&connect6, &mut asked);
        assert_eq!(asked, connect(&address, port), "{address:?} {port}");
    }
}

#[test]
fn an_instruction_is_laid_out_as_the_kernel_reads_it() {
    let bytes = redirect_programs(80).connect4[1].bytes();
    assert_eq!(bytes[..2], [0x56, 0x02]);
    assert_eq!(i16::from_ne_bytes([bytes[2], bytes[3]]), 4);
    assert_eq!(bytes[4..], METADATA_ADDRESS);
}
