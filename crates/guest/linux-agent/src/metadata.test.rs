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

#[test]
fn the_redirect_program_rewrites_only_the_metadata_address() {
    let program: Vec<[u8; 8]> = redirect_program(0x1234)
        .into_iter()
        .map(Instruction::bytes)
        .collect();
    assert_eq!(program.len(), 8);
    // r2 = *(u32 *)(r1 + 4): the connect's IPv4 address.
    assert_eq!(program[0][..4], [0x61, 0x12, 4, 0]);
    // if (u32) r2 != 169.254.169.254 goto allow.
    assert_eq!(program[1][..2], [0x56, 0x02]);
    assert_eq!(i16::from_ne_bytes([program[1][2], program[1][3]]), 4);
    assert_eq!(program[1][4..], [169, 254, 169, 254]);
    // if (u32) r2 != port 80 goto allow: the port in network order in the low bytes.
    assert_eq!(program[3][4..], [0, 80, 0, 0]);
    assert_eq!(i16::from_ne_bytes([program[3][2], program[3][3]]), 2);
    // The rewrite to 127.0.0.1 and the loopback port.
    assert_eq!(program[4][..2], [0x62, 0x01]);
    assert_eq!(program[4][4..], [127, 0, 0, 1]);
    assert_eq!(program[5][4..], [0x12, 0x34, 0, 0]);
    // r0 = 1 (allow); exit. Both jumps land on the allow.
    assert_eq!(
        program[6],
        Instruction {
            code: 0xb7,
            registers: 0,
            offset: 0,
            immediate: 1
        }
        .bytes()
    );
    assert_eq!(program[7][0], 0x95);
    assert_eq!(1 + 1 + 4, 6);
    assert_eq!(3 + 1 + 2, 6);
}
