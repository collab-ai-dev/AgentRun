use super::*;

#[test]
fn each_capture_form_names_its_operation_and_what_follows() {
    assert_eq!(CaptureForm::Resumes.operation(), "snapshot");
    assert_eq!(CaptureForm::Ends.operation(), "checkpoint");
    assert_eq!(CaptureForm::Held.operation(), "checkpoint_held");
    assert!(CaptureForm::Resumes.guest_runs_after());
    assert!(!CaptureForm::Held.guest_runs_after());
    assert_eq!(CaptureForm::Resumes.disks(), DiskFate::Cut);
    assert_eq!(CaptureForm::Ends.disks(), DiskFate::SealedInPlace);
    assert_eq!(CaptureForm::Held.disks(), DiskFate::SealedInPlace);
}

#[test]
fn a_handle_given_back_keeps_the_disposition() {
    let back = HandleBack::keep(
        7u8,
        DriverError::failed("kill", Disposition::StillRunning, "alive"),
    );
    assert_eq!(back.vm, Some(7));
    assert_eq!(back.disposition(), Disposition::StillRunning);
    let lost: HandleBack<u8> =
        HandleBack::lost(DriverError::failed("kill", Disposition::Gone, "x"));
    assert!(lost.vm.is_none());
    assert!(format!("{lost:?}").contains("kill failed"));
}
