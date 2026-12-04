use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;

#[test]
fn codes_name_the_failure() {
    let refused = PagerError::refused("a handshake", "no region");
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::NotRestorable)
    );
    assert!(refused.to_string().contains("no region"));
    let late = DeadlineSnafu {
        deadline: Duration::from_secs(30),
    }
    .build();
    assert_eq!(
        late.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    assert!(!late.is_retryable());
}
