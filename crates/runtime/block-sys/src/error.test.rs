use std::io;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;

fn io_error(errno: rustix::io::Errno) -> BlockError {
    Err::<(), _>(os(errno)).context_op("pwrite").unwrap_err()
}

trait ContextOp<T> {
    fn context_op(self, op: &'static str) -> Result<T>;
}

impl<T> ContextOp<T> for std::result::Result<T, io::Error> {
    fn context_op(self, op: &'static str) -> Result<T> {
        use snafu::ResultExt;
        self.context(IoSnafu { op })
    }
}

#[test]
fn a_full_filesystem_is_a_full_root() {
    for errno in [rustix::io::Errno::NOSPC, rustix::io::Errno::DQUOT] {
        let error = io_error(errno);
        assert!(error.is_no_space());
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(InternalCode::RootFull)
        );
        assert!(error.is_retryable());
    }
}

#[test]
fn another_io_failure_is_a_backing_failure() {
    let error = io_error(rustix::io::Errno::IO);
    assert!(!error.is_no_space());
    assert_eq!(
        error.raw_os_error(),
        Some(rustix::io::Errno::IO.raw_os_error())
    );
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
}

#[test]
fn a_device_mismatch_refuses_the_open() {
    let error = MismatchSnafu {
        field: "size",
        expected: 4096u64,
        actual: 8192u64,
    }
    .build();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NotRestorable)
    );
    assert!(error.to_string().contains("size"));
    assert_eq!(error.raw_os_error(), None);
    let unsupported = UnsupportedSnafu { what: "FIEMAP" }.build();
    assert_eq!(
        unsupported.status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
}
