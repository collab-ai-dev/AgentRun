use std::io::Cursor;

use super::*;

#[test]
fn a_malformed_request_is_refused_with_status_1_and_no_answer() {
    let mut out = Vec::new();
    let error = helper(Cursor::new(b"{\"operation\":\"draw\"}".to_vec()), &mut out).unwrap_err();
    assert_eq!(error.exit(), HelperExit::Refused);
    assert_eq!(error.exit().code(), 1);
    assert!(out.is_empty());
}

#[test]
fn a_busy_application_ends_with_status_75() {
    let error = error::BusySnafu {
        action: "read an element",
    }
    .build();
    assert_eq!(error.exit().code(), 75);
    assert!(error.exit().is_retryable());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn off_macos_every_request_is_refused() {
    let mut out = Vec::new();
    let request = br#"{"operation":"tree","application":null,"depth":1,"elements":1}"#;
    let error = helper(Cursor::new(request.to_vec()), &mut out).unwrap_err();
    assert!(matches!(error, Error::Unsupported { .. }));
}
