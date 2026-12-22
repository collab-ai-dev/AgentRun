use super::*;

#[test]
fn a_create_answers_the_outcome_of_its_application_s_start() {
    use internal::ApplicationStart::{None as NoApplication, Restored, Started};
    let template = Some(ServedFrom::Template);
    // A boot launches the application its template declares, and none where it declares none.
    assert_eq!(
        start_outcome(template, StartKind::Boot, true, false),
        Started
    );
    assert_eq!(
        start_outcome(template, StartKind::Boot, false, false),
        NoApplication
    );
    // A restored guest runs on as its checkpoint held it, with an application or none.
    for application in [true, false] {
        assert_eq!(
            start_outcome(
                Some(ServedFrom::Snapshot),
                StartKind::Restore,
                application,
                false
            ),
            Restored
        );
        // Stock runs on as it was built, whichever way it was.
        for kind in [StartKind::Boot, StartKind::Restore] {
            assert_eq!(
                start_outcome(Some(ServedFrom::Warm), kind, application, false),
                Restored
            );
        }
    }
    // The caller had the application replaced: it was started, whatever served the create.
    for served in [ServedFrom::Snapshot, ServedFrom::Warm] {
        assert_eq!(
            start_outcome(Some(served), StartKind::Restore, false, true),
            Started
        );
    }
}
