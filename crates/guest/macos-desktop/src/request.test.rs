use std::io::Cursor;

use super::*;

#[test]
fn a_request_is_read_to_its_end_and_decoded() {
    let json = br#"{"operation":"tree","application":null,"depth":2,"elements":10}"#;
    let bytes = read_request(Cursor::new(json.to_vec()), REQUEST_DEADLINE).unwrap();
    assert_eq!(bytes, json);
    assert_eq!(
        decode(&bytes).unwrap(),
        AccessibilityRequest::Tree {
            application: None,
            depth: 2,
            elements: 10,
        }
    );
}

#[test]
fn a_request_past_its_bound_is_refused_by_size() {
    let bytes = read_request(
        Cursor::new(vec![b' '; MAX_HELPER_REQUEST_BYTES + 100]),
        REQUEST_DEADLINE,
    )
    .unwrap();
    assert_eq!(bytes.len(), MAX_HELPER_REQUEST_BYTES + 1);
    let error = decode(&bytes).unwrap_err();
    assert!(matches!(
        error,
        Error::Request {
            source: agentrun_desktop_protocol::Error::TooLarge { .. },
            ..
        }
    ));
}

#[test]
fn a_request_out_of_its_bounds_is_refused() {
    let error =
        decode(br#"{"operation":"tree","application":1,"depth":65,"elements":1}"#).unwrap_err();
    assert!(matches!(error, Error::Request { .. }));
    assert!(decode(b"{}").is_err());
}

#[test]
fn a_request_that_does_not_end_in_time_is_refused() {
    let (reader, writer) = std::io::pipe().unwrap();
    let error = read_request(reader, Duration::from_millis(50)).unwrap_err();
    assert!(matches!(
        error,
        Error::Deadline {
            deadline_ms: 50,
            ..
        }
    ));
    drop(writer);
}
