use serde_json::{Value, json};

use super::{
    ControlFrame, check_schema, decode_checked, decode_control, decode_control_json, encode_control,
};
use crate::error::Error;
use crate::frame::split_frame;
use crate::operations::{
    self, AgentRequest, AgentResponse, ExecRequest, GuestFrame, Hello, HostFrame, Keepalive,
    ReclaimStep, RequestFrame, RestoreSeed,
};
use crate::version::GuestWireVersion;

fn host(value: Value) -> Result<HostFrame, Error> {
    decode_control_json(&serde_json::to_vec(&value).unwrap())
}

fn guest(value: Value) -> Result<GuestFrame, Error> {
    decode_control_json(&serde_json::to_vec(&value).unwrap())
}

#[test]
fn each_frame_encodes_canonically_and_decodes_back() {
    let frames = [
        HostFrame::Hello(Hello {
            wire: GuestWireVersion::CURRENT,
            restore: Some(RestoreSeed {
                machine_id: "m".to_string(),
                wall_clock_unix_nanos: u64::MAX,
            }),
            reclaim_min_age_ms: Some(0),
            trim_free_lists_secs: None,
            idle_reclaim: None,
        }),
        HostFrame::Request(RequestFrame {
            request_id: 9,
            idempotency_key: "k".try_into().unwrap(),
            request: AgentRequest::Probe,
        }),
        HostFrame::Keepalive(Keepalive {}),
    ];
    for frame in frames {
        let bytes = encode_control(&frame).unwrap();
        let (payload, used) = split_frame(&bytes).unwrap().unwrap();
        assert_eq!(used, bytes.len());
        let decoded = decode_control::<HostFrame>(payload).unwrap();
        assert_eq!(decoded, frame);
        assert_eq!(encode_control(&decoded).unwrap(), bytes);
    }
    let bytes = encode_control(&HostFrame::Keepalive(Keepalive {})).unwrap();
    assert_eq!(&bytes[6..], br#"{"op":"keepalive"}"#);
}

#[test]
fn every_object_refuses_an_unknown_field() {
    assert!(host(json!({"op": "keepalive"})).is_ok());
    assert!(host(json!({"op": "keepalive", "x": 1})).is_err());
    let hello = |when: Value| host(json!({"op": "hello", "wire": "1.7", "idle_reclaim": when}));
    let when = json!({"after_secs": 0, "min_growth_mib": 1, "max_cpu_millicores": 1});
    assert!(hello(when.clone()).is_ok());
    for (field, value) in [
        ("x", 1),
        ("after_secs", 86_401),
        ("min_growth_mib", 0),
        ("max_cpu_millicores", 1_000_001),
    ] {
        let mut wrong = when.clone();
        wrong[field] = value.into();
        assert!(hello(wrong).is_err(), "{field}");
    }
    assert!(
        host(
            json!({"op": "request", "request_id": 1, "idempotency_key": "k",
            "request": {"operation": "probe", "x": 1}})
        )
        .is_err()
    );
    assert!(
        guest(json!({"op": "error",
            "error": {"code": "internal", "message": "m", "retryable": false, "x": 1}}))
        .is_err()
    );
    // The models refuse an unknown field without the schema too.
    assert!(serde_json::from_value::<GuestFrame>(json!({"op": "keepalive", "x": 1})).is_err());
    assert!(
        serde_json::from_value::<Hello>(json!({"wire": "1.3", "restore": null})).is_err(),
        "an optional field refuses null"
    );
}

/// Neither end knows the other's wire while they greet, so what one says beyond what the other
/// knows is passed over.
#[test]
fn a_greeting_may_say_more_than_its_reader_knows() {
    let HostFrame::Hello(hello) = host(json!({"op": "hello", "wire": "1.99", "x": 1,
        "restore": {"machine_id": "m", "wall_clock_unix_nanos": 1, "x": 1}}))
    .unwrap() else {
        panic!("a hello");
    };
    assert_eq!(hello.restore.unwrap().machine_id, "m");
    let GuestFrame::HelloAck(ack) =
        guest(json!({"op": "hello_ack", "wire": "1.99", "agent": "a", "x": {"y": 1}})).unwrap()
    else {
        panic!("a hello_ack");
    };
    assert_eq!(ack.agent, "a");
}

#[test]
fn values_outside_the_schema_are_refused() {
    let request = |key: &str, request: Value| {
        host(json!({"op": "request", "request_id": 1, "idempotency_key": key, "request": request}))
    };
    let probe = json!({"operation": "probe"});
    assert!(request("k", probe.clone()).is_ok());
    assert!(request("", probe.clone()).is_err());
    assert!(request(&"k".repeat(128), probe.clone()).is_ok());
    assert!(request(&"k".repeat(129), probe.clone()).is_err());
    assert!(request("k", json!({"operation": "reboot"})).is_err());
    assert!(request("k", json!({"operation": "probe", "payload": null})).is_err());
    assert!(host(json!({"op": "hello", "wire": "1"})).is_err());
    assert!(host(json!({"op": "hello", "wire": "1.3", "restore": null})).is_err());
    assert!(host(json!({"op": "hello", "wire": "1.3", "reclaim_min_age_ms": -1})).is_err());
    assert!(host(json!({"op": "reboot"})).is_err());
    assert!(guest(json!({"op": "hello_ack", "wire": "1.3"})).is_err());
    assert!(
        guest(json!({"op": "response", "request_id": 1.5,
        "response": {"operation": "alive"}}))
        .is_err()
    );
    assert!(
        guest(json!({"op": "error",
        "error": {"code": "unknown", "message": "m", "retryable": false}}))
        .is_err()
    );

    let reclaim = |payload: Value| {
        request(
            "k",
            json!({"operation": "reclaim_guest", "payload": payload}),
        )
    };
    let ok = json!({"generation": 1, "steps": ["sync", "stop_reclaim"], "step_budget_ms": 60000});
    let HostFrame::Request(parsed) = reclaim(ok).unwrap() else {
        panic!("a request");
    };
    let AgentRequest::ReclaimGuest(payload) = parsed.request else {
        panic!("a reclaim");
    };
    assert_eq!(payload.steps, [ReclaimStep::Sync, ReclaimStep::StopReclaim]);
    for bad in [
        json!({"generation": 0, "steps": ["sync"], "step_budget_ms": 1}),
        json!({"generation": 1, "steps": [], "step_budget_ms": 1}),
        json!({"generation": 1, "steps": vec!["sync"; 9], "step_budget_ms": 1}),
        json!({"generation": 1, "steps": ["sync"], "step_budget_ms": 0}),
        json!({"generation": 1, "steps": ["sync"], "step_budget_ms": 60001}),
        json!({"generation": 1, "steps": ["reboot"], "step_budget_ms": 1}),
        json!({"generation": 1, "steps": ["sync"], "step_budget_ms": 1, "trim_round": ""}),
        json!({"generation": 1, "steps": ["sync"], "step_budget_ms": 1, "extra": 1}),
        json!({"generation": 1, "steps": ["sync"]}),
    ] {
        assert!(reclaim(bad.clone()).is_err(), "{bad}");
    }
    assert!(request("k", json!({"operation": "reclaim_guest"})).is_err());
}

#[test]
fn every_host_frame_of_the_wire_decodes() {
    let execute = json!({"op": "request", "request_id": 3, "idempotency_key": "e",
        "request": {"operation": "execute", "payload": {"argv": ["true"]}}});
    let HostFrame::Request(request) = host(execute).unwrap() else {
        panic!("a request");
    };
    let AgentRequest::Execute(exec) = request.request else {
        panic!("an execute");
    };
    assert_eq!(exec.argv, ["true"]);
    assert!(host(json!({"op": "kill_execution", "execution_id": 1, "grace_ms": 5})).is_ok());
    assert!(host(json!({"op": "end_transfer", "transfer_id": 1})).is_ok());
}

#[test]
fn a_streams_bytes_have_no_json_form() {
    let input = json!({"op": "execution_input", "execution_id": 1, "data": "YQ==", "eof": true});
    assert!(host(input).is_err());
    let typed = json!({"op": "request", "request_id": 3, "idempotency_key": "i",
        "request": {"operation": "session_input", "payload": {"session_id": 1, "data": "YQ=="}}});
    assert!(host(typed).is_err());
    for output in [
        json!({"op": "stdout", "execution_id": 1, "offset": 0, "data": "YQ=="}),
        json!({"op": "stderr", "execution_id": 1, "offset": 0, "data": "YQ=="}),
        json!({"op": "session_output", "session_id": 1, "stream": "pty", "data": "YQ=="}),
        json!({"op": "response_data", "request_id": 1, "data": "YQ=="}),
    ] {
        assert!(guest(output.clone()).is_err(), "{output}");
    }
}

/// Neither end knows what the other reads until it has the other's version, so what greets may say
/// more than the reader knows. Everything after it is exact.
#[test]
fn a_greeting_of_a_later_minor_is_read_for_what_is_known_of_it() {
    let hello = json!({"op": "hello", "wire": "1.99", "x_later": [1],
        "restore": {"machine_id": "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978", "wall_clock_unix_nanos": 1, "x_later": {}}});
    let HostFrame::Hello(hello) = host(hello).unwrap() else {
        panic!("a hello");
    };
    assert_eq!(
        hello.restore.unwrap().machine_id,
        "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978"
    );
    let ack = json!({"op": "hello_ack", "wire": "1.99", "agent": "a", "x_later": true});
    assert!(matches!(guest(ack).unwrap(), GuestFrame::HelloAck(_)));
    assert!(host(json!({"op": "hello", "x_later": 1})).is_err());
    assert!(host(json!({"op": "keepalive", "x_later": 1})).is_err());
}

#[test]
fn a_payload_is_checked_against_its_definition() {
    let ok: ExecRequest = decode_checked(json!({"argv": ["sh"], "oom_score_adj": -1000})).unwrap();
    assert_eq!(ok.oom_score_adj, Some(-1000));
    let err =
        decode_checked::<ExecRequest>(json!({"argv": ["sh"], "oom_score_adj": -1001})).unwrap_err();
    let Error::Schema { at, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(at, "$.oom_score_adj");
    assert!(decode_checked::<ExecRequest>(json!({"argv": []})).is_err());
    assert!(matches!(
        check_schema("NoSuchDefinition", &json!({})),
        Err(Error::NoSchema { .. })
    ));
}

#[test]
fn a_stream_envelope_is_not_a_control_frame() {
    use prost::Message;

    use crate::agent::v1::{HostEnvelope, host_envelope};

    let envelope = HostEnvelope {
        payload: Some(host_envelope::Payload::FileCredit(Default::default())),
    };
    assert!(decode_control::<HostFrame>(&envelope.encode_to_vec()).is_err());
    assert_eq!(
        guest(json!({"op": "response", "request_id": 1, "response": {"operation": "alive"}}))
            .unwrap(),
        GuestFrame::Response(operations::Response {
            request_id: 1,
            response: AgentResponse::Alive
        })
    );
    assert_eq!(
        <GuestFrame as ControlFrame>::SCHEMA,
        Some("GuestFrame"),
        "the guest's frames are checked"
    );
}
