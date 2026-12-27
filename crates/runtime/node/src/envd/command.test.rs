#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{CommandAnswer, answer_of, start_request, unchunked};

/// An envelope of `message`.
fn enveloped(flags: u8, message: &str) -> Vec<u8> {
    let mut bytes = vec![flags];
    bytes.extend_from_slice(&u32::try_from(message.len()).unwrap().to_be_bytes());
    bytes.extend_from_slice(message.as_bytes());
    bytes
}

/// A daemon's answer: `messages` in envelopes, each a chunk of its own, and its end.
fn streamed(messages: &[(u8, &str)]) -> Vec<u8> {
    let mut bytes = b"HTTP/1.1 200 OK\r\nContent-Type: application/connect+json\r\n\
                      Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        .to_vec();
    for (flags, message) in messages {
        let envelope = enveloped(*flags, message);
        bytes.extend_from_slice(format!("{:x}\r\n", envelope.len()).as_bytes());
        bytes.extend_from_slice(&envelope);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(b"0\r\n\r\n");
    bytes
}

const START: (u8, &str) = (0, r#"{"event":{"start":{"pid":412}}}"#);

#[test]
fn a_command_is_asked_for_as_the_sdk_asks() {
    let request = start_request(49983, "secret", &["/bin/bash", "-l", "-c", "true"]);
    let end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(request[..end].to_vec()).unwrap();
    let body = &request[end + 4..];
    assert!(head.starts_with("POST /process.Process/Start HTTP/1.1\r\n"));
    for line in [
        "X-Access-Token: secret",
        "Content-Type: application/connect+json",
        "Connect-Protocol-Version: 1",
        "Connection: close",
        &format!("Content-Length: {}", body.len()),
    ] {
        assert!(head.lines().any(|held| held == line), "{line}: {head}");
    }
    // No user is named: the daemon takes its default, as it does for the SDK.
    assert!(!head.to_ascii_lowercase().contains("authorization"));
    let message: serde_json::Value = serde_json::from_slice(&body[5..]).unwrap();
    assert_eq!(body[0], 0);
    assert_eq!(
        body[1..5],
        u32::try_from(body.len() - 5).unwrap().to_be_bytes()
    );
    assert_eq!(
        message,
        serde_json::json!({
            "process": {"cmd": "/bin/bash", "args": ["-l", "-c", "true"]},
            "stdin": false,
        })
    );
}

#[test]
fn an_answer_is_read_once_it_says_how_the_command_ended() {
    let ended = |code: &str| format!(r#"{{"event":{{"end":{{{code}"exited":true}}}}}}"#);
    let said = (0, r#"{"event":{"data":{"stderr":"bm8K"}}}"#);
    for (end, expected) in [("", 0), (r#""exitCode":127,"#, 127)] {
        let end = ended(end);
        let answer = streamed(&[START, said, (0, &end), (2, "{}")]);
        let expected = Some(CommandAnswer::Exited(expected));
        assert_eq!(answer_of(&answer, true), expected);
        // Each cut before the end says nothing yet, and none is taken for an end.
        let whole = (0..answer.len())
            .find(|cut| answer_of(&answer[..*cut], false).is_some())
            .unwrap();
        assert_eq!(answer_of(&answer[..whole], false), expected);
        assert!(whole > streamed(&[START, said]).len() - 5);
    }
}

#[test]
fn a_daemon_that_runs_no_command_says_why() {
    let refused = |answer: Vec<u8>| match answer_of(&answer, true) {
        Some(CommandAnswer::Refused(reason)) => reason,
        other => panic!("{other:?}"),
    };
    let error = r#"{"error":{"code":"unauthenticated","message":"invalid default user: 'app'"}}"#;
    assert_eq!(
        refused(streamed(&[(2, error)])),
        "invalid default user: 'app'"
    );
    let plain = b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 14\r\n\r\nno such\n  user";
    assert_eq!(refused(plain.to_vec()), "it answered 401: no such user");
    assert!(refused(streamed(&[START, (2, "{}")])).contains("before the command did"));
    assert!(refused(streamed(&[START])).contains("broke off"));
    assert!(refused(b"hello".to_vec()).contains("no HTTP answer"));
    // An answer that is not whole is no refusal yet.
    assert_eq!(answer_of(plain, false), None);
}

#[test]
fn chunks_are_joined_and_a_broken_one_ends_them() {
    assert_eq!(unchunked(b"3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\n"), b"abcde");
    assert_eq!(unchunked(b"3\r\nabc\r\n5\r\nde"), b"abc");
    assert_eq!(unchunked(b"zz\r\nabc"), b"");
}
