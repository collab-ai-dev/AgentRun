use super::*;

const NONE: ArchiveTarget = ArchiveTarget::None;
const STORAGE: ArchiveTarget = ArchiveTarget::ObjectStorage;
const NODE_LOCAL: Option<PauseRetention> = Some(PauseRetention::NodeLocal);
const ARCHIVED: Option<PauseRetention> = Some(PauseRetention::Archived);

#[test]
fn every_row_of_the_plan() {
    use PausePlan::{Archived, Local, LocalThenArchive};
    let after = |after_secs| Ok(LocalThenArchive { after_secs });
    let conflict = Err(PublicCode::LifecycleConflict);
    let unsupported = Err(PublicCode::UnsupportedCombination);
    for (retention, asked, target, delay, want) in [
        (None, None, NONE, 0, Ok(Local)),
        (None, None, NONE, 600, Ok(Local)),
        (None, None, STORAGE, 0, Ok(Archived)),
        (None, None, STORAGE, 600, after(600)),
        (NODE_LOCAL, None, NONE, 0, Ok(Local)),
        (NODE_LOCAL, None, NONE, 600, Ok(Local)),
        (NODE_LOCAL, None, STORAGE, 0, Ok(Local)),
        (NODE_LOCAL, None, STORAGE, 600, Ok(Local)),
        (ARCHIVED, None, NONE, 0, conflict),
        (ARCHIVED, None, NONE, 600, conflict),
        (ARCHIVED, None, STORAGE, 0, Ok(Archived)),
        (ARCHIVED, None, STORAGE, 600, Ok(Archived)),
        (None, Some(5), NONE, 0, conflict),
        (None, Some(5), STORAGE, 0, after(5)),
        (None, Some(0), STORAGE, 600, after(0)),
        (NODE_LOCAL, Some(5), STORAGE, 0, unsupported),
        (ARCHIVED, Some(5), STORAGE, 0, unsupported),
        (ARCHIVED, Some(5), NONE, 0, unsupported),
    ] {
        let ask = PauseAsk {
            retention,
            archive_after_secs: asked,
        };
        let policy = ArchivePolicy {
            target,
            after_secs: delay,
        };
        let plan = pause_plan(ask, policy).map_err(|refused| refused.code());
        assert_eq!(plan, want, "{ask:?} under {policy:?}");
    }
}

#[test]
fn a_node_is_never_asked_for_an_archive_with_a_delay() {
    for (plan, want) in [
        (PausePlan::Local, (PauseRetention::NodeLocal, None)),
        (PausePlan::Archived, (PauseRetention::Archived, None)),
        (
            PausePlan::LocalThenArchive { after_secs: 0 },
            (PauseRetention::NodeLocal, Some(0)),
        ),
    ] {
        assert_eq!(plan.of_node(), want);
    }
}

#[test]
fn a_run_carries_a_delay_of_nought() {
    let delay = |target, after_secs| ArchivePolicy { target, after_secs }.delay();
    assert_eq!(delay(STORAGE, 0), Some(0));
    assert_eq!(delay(STORAGE, 600), Some(600));
    assert_eq!(delay(NONE, 600), None);
}
