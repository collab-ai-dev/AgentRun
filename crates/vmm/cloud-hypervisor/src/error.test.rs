use std::io;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode};

use super::*;

fn status(code: u16) -> ChError {
    StatusSnafu {
        endpoint: "vm.pause",
        status: code,
        body: "x",
    }
    .build()
}

#[test]
fn only_an_unsent_or_refused_call_changed_nothing() {
    let connect = ConnectSnafu {
        path: PathBuf::from("/x"),
    }
    .into_error(io::Error::from(io::ErrorKind::NotFound));
    assert!(!connect.maybe_delivered());
    assert!(connect.changed_nothing());
    assert!(connect.unreachable());
    assert!(status(400).refused());
    assert!(status(400).changed_nothing());
    assert!(!status(500).refused());
    assert!(!status(500).changed_nothing());
    let unsent = TimeoutSnafu {
        endpoint: "vm.boot",
        waited: Duration::from_millis(1),
        sent: false,
    }
    .build();
    assert!(unsent.changed_nothing());
    assert!(unsent.timed_out());
    let sent = TimeoutSnafu {
        endpoint: "vm.boot",
        waited: Duration::from_millis(1),
        sent: true,
    }
    .build();
    assert!(!sent.changed_nothing());
    let partial = SendSnafu {
        endpoint: "vm.create",
        sent: 3usize,
        total: 10usize,
    }
    .into_error(io::Error::from(io::ErrorKind::BrokenPipe));
    assert!(partial.maybe_delivered());
    assert!(
        !NoAnswerSnafu {
            endpoint: "vm.info"
        }
        .build()
        .changed_nothing()
    );
}

#[test]
fn a_driver_error_carries_the_disposition_it_is_given() {
    let error = status(500).into_driver("suspend", Disposition::StillRunning);
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(
        status(500).status_code(),
        StatusCode::Internal(InternalCode::VmmFailed)
    );
    assert!(error.to_string().contains("suspend"));
}

use snafu::IntoError;
