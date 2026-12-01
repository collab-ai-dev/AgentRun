use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;

#[test]
fn codes_name_the_failure() {
    let unsupported = UnsupportedSnafu { what: "ublk" }.build();
    assert_eq!(
        unsupported.status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
    let room = NoRoomSnafu {
        count: 8100u32,
        limit: 8192u32,
    }
    .build();
    assert_eq!(
        room.status_code(),
        StatusCode::Internal(InternalCode::CapacityUnavailable)
    );
    assert!(room.is_retryable());
    let command = CommandSnafu {
        op: "START_DEV",
        dev_id: 3u32,
        errno: 12,
    }
    .build();
    assert_eq!(command.errno(), Some(12));
    assert_eq!(
        command.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    assert!(!command.is_retryable());
    assert!(command.to_string().contains("START_DEV"));
}
