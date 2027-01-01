use std::io::Cursor;
use std::time::Duration;

use agentrun_desktop_protocol::{CertificateDescriptor, DesktopRequest, DesktopState};

use super::*;
use crate::setup::tests::{FakeSystem, grant, store};
use crate::system::Unsupported;

fn request_bytes(request: DesktopRequest) -> Vec<u8> {
    HelperRequest::Windows(request).encode().unwrap()
}

#[test]
fn one_request_in_one_answer_out() {
    let (store, dir) = store("helper");
    let system = FakeSystem::prepared();
    let input = request_bytes(DesktopRequest::Open { grant: grant(1, 1) });
    let mut output = Vec::new();
    let (exit, error) = run(
        Cursor::new(input),
        &mut output,
        &store,
        &system,
        Duration::from_secs(5),
    );
    assert!(error.is_none(), "{error:?}");
    assert_eq!(exit, HelperExit::Answered);
    let answer: CertificateDescriptor = serde_json::from_slice(&output).unwrap();
    assert_eq!(answer.state, DesktopState::Ready);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_bad_request_or_a_refusal_exits_one() {
    let (store, dir) = store("refusal");
    let system = FakeSystem::prepared();
    for input in [
        b"not json".to_vec(),
        vec![b' '; MAX_HELPER_REQUEST_BYTES + 1],
        request_bytes(DesktopRequest::Fork {
            sandbox_id: "child".to_string(),
        }),
    ] {
        let mut output = Vec::new();
        let (exit, error) = run(
            Cursor::new(input),
            &mut output,
            &store,
            &system,
            Duration::from_secs(5),
        );
        assert_eq!(exit, HelperExit::Refused);
        assert_eq!(exit.code(), 1);
        assert!(error.is_some());
        assert!(output.is_empty());
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_request_that_does_not_come_is_refused_at_its_deadline() {
    struct Silent;
    impl Read for Silent {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            std::thread::sleep(Duration::from_secs(5));
            Ok(0)
        }
    }
    let error = read_request(Silent, Duration::from_millis(50)).unwrap_err();
    assert!(error.to_string().contains("within"));
}

#[test]
fn away_from_windows_every_request_is_refused() {
    let (store, dir) = store("unsupported");
    let input = request_bytes(DesktopRequest::Open { grant: grant(1, 1) });
    let mut output = Vec::new();
    let (exit, _) = run(
        Cursor::new(input),
        &mut output,
        &store,
        &Unsupported::default(),
        Duration::from_secs(5),
    );
    assert_eq!(exit, HelperExit::Refused);
    let _ = std::fs::remove_dir_all(dir);
}
