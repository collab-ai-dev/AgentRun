use super::*;

fn start() -> StartSession {
    StartSession {
        session: SessionName::parse("prov-0a1b").unwrap(),
        operation: "op-1".into(),
        store: StoreSpec {
            endpoint: "http://127.0.0.1:9000".into(),
            region: None,
            product: None,
            bucket: "data".into(),
            prefix: "team/".into(),
        },
        read_only: false,
        exclusive: true,
        cache_max_bytes: Some(1 << 20),
        file_mode: Some(0o777),
        keep_attributes: Some(false),
        credential: Some(Secret::new(
            "access_key_id=AKIDEXAMPLE\nsecret_access_key=wJalrXUtnFEMI\n",
        )),
    }
}

#[test]
fn a_request_is_one_line_and_reads_back() {
    let line = encode(&Request::Start(start())).unwrap();
    assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
    assert_eq!(*line.last().unwrap(), b'\n');
    let back: Request = serde_json::from_slice(&line).unwrap();
    assert_eq!(back, Request::Start(start()));
}

#[test]
fn a_request_debug_never_shows_the_credential() {
    let text = format!("{:?}", Request::Start(start()));
    assert!(!text.contains("wJalrXUtnFEMI"), "{text}");
    assert!(!text.contains("AKIDEXAMPLE"), "{text}");
}

#[test]
fn a_session_id_names_a_file() {
    assert!(SessionName::parse("prov-abc123").is_ok());
    for bad in ["", "-x", "a/b", "A", "..", &"a".repeat(97)] {
        assert!(SessionName::parse(bad).is_err(), "{bad:?}");
    }
    let refused: std::result::Result<Request, _> =
        serde_json::from_str(r#"{"op":"status","session":"../x"}"#);
    assert!(refused.is_err());
}

#[test]
fn an_unknown_field_or_operation_is_refused() {
    assert!(serde_json::from_str::<Request>(r#"{"op":"format"}"#).is_err());
    assert!(
        serde_json::from_str::<Request>(r#"{"op":"status","session":"prov-a","x":1}"#).is_err()
    );
}

#[test]
fn scrubbing_replaces_every_piece_of_the_credential() {
    let credential = Secret::new("access_key_id=AKIDEXAMPLE\nsecret_access_key=wJalrXUtnFEMI\n");
    let text = "refused AKIDEXAMPLE with wJalrXUtnFEMI";
    let scrubbed = scrub(text, Some(&credential));
    assert_eq!(scrubbed, "refused [redacted] with [redacted]");
    assert_eq!(scrub(text, None), text);
}

#[test]
fn states_and_answers_read_back() {
    for response in [
        Response::Hello {
            pid: 7,
            start_time: 9,
            version: PROTOCOL_VERSION,
        },
        Response::Started {
            port: 30_000,
            adopted: true,
            set_aside: false,
        },
        Response::Status(SessionState::Running { port: 1 }),
        Response::Status(SessionState::Stopped { pending: 2 }),
        Response::Status(SessionState::Changing),
        Response::Status(SessionState::Absent),
        Response::Stopped {
            uploaded: 3,
            conflicts: 1,
        },
        Response::Owes { changes: 4 },
        Response::Error {
            message: "no".into(),
            fault: Fault::Request,
        },
    ] {
        let line = encode(&response).unwrap();
        assert_eq!(serde_json::from_slice::<Response>(&line).unwrap(), response);
    }
}

#[test]
fn an_answer_whose_fault_is_unknown_is_the_host_s() {
    for line in [
        r#"{"answer":"error","message":"no"}"#,
        r#"{"answer":"error","message":"no","fault":"moon"}"#,
    ] {
        assert_eq!(
            serde_json::from_str::<Response>(line).unwrap(),
            Response::Error {
                message: "no".into(),
                fault: Fault::Host,
            },
            "{line}"
        );
    }
}
