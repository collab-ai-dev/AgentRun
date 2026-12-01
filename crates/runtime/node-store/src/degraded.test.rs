use super::{DegradedReason, DegradedState};

#[test]
fn a_probe_clears_a_full_store_but_never_a_corrupt_one() {
    let state = DegradedState::default();
    assert_eq!(state.reason(), None);
    assert!(!state.clear(), "a healthy store has nothing to clear");

    state.degrade(DegradedReason::Full);
    assert_eq!(state.reason(), Some(DegradedReason::Full));
    state.degrade(DegradedReason::ReadOnly);
    assert_eq!(state.reason(), Some(DegradedReason::ReadOnly));
    assert!(state.clear());
    assert_eq!(state.reason(), None);

    state.degrade(DegradedReason::Corrupt);
    state.degrade(DegradedReason::Full);
    assert_eq!(state.reason(), Some(DegradedReason::Corrupt));
    assert!(!state.clear());
    assert_eq!(state.reason(), Some(DegradedReason::Corrupt));
}

#[test]
fn filesystem_errors_name_their_reason() {
    use std::io::{Error, ErrorKind};
    assert_eq!(
        DegradedReason::of_io(&Error::from(ErrorKind::StorageFull)),
        Some(DegradedReason::Full)
    );
    assert_eq!(
        DegradedReason::of_io(&Error::from(ErrorKind::ReadOnlyFilesystem)),
        Some(DegradedReason::ReadOnly)
    );
    assert_eq!(
        DegradedReason::of_io(&Error::from(ErrorKind::NotFound)),
        None
    );
    assert_eq!(DegradedReason::Full.to_string(), "full");
    assert_eq!(DegradedReason::ReadOnly.as_str(), "read_only");
}
