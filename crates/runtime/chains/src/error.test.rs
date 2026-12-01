use std::io;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use snafu::ResultExt;

use super::*;

fn io_error(errno: rustix::io::Errno) -> ChainError {
    Err::<(), _>(io::Error::from_raw_os_error(errno.raw_os_error()))
        .context(IoSnafu {
            op: "link",
            path: PathBuf::from("x"),
        })
        .unwrap_err()
}

#[test]
fn each_refusal_has_its_code() {
    assert_eq!(
        ChainFullSnafu { sealed: 31usize }.build().status_code(),
        StatusCode::Internal(InternalCode::ChainFull)
    );
    let limit = LinkLimitSnafu {
        path: PathBuf::from("x"),
    }
    .build();
    assert_eq!(
        limit.status_code(),
        StatusCode::Internal(InternalCode::CapacityUnavailable)
    );
    assert!(limit.is_retryable());
    assert_eq!(
        io_error(rustix::io::Errno::NOSPC).status_code(),
        StatusCode::Internal(InternalCode::RootFull)
    );
    assert_eq!(
        io_error(rustix::io::Errno::IO).status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    assert_eq!(
        io_error(rustix::io::Errno::IO).raw_os_error(),
        Some(rustix::io::Errno::IO.raw_os_error())
    );
}

#[test]
fn a_failed_update_answers_with_its_cause() {
    let cause = ChainFullSnafu { sealed: 31usize }.build();
    let error = Err::<(), _>(BoxError::new(cause))
        .context(UpdateSnafu)
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::ChainFull)
    );
    assert!(is_errno(
        &io::Error::from_raw_os_error(rustix::io::Errno::XDEV.raw_os_error()),
        rustix::io::Errno::XDEV
    ));
}
