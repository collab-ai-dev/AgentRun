use std::collections::BTreeMap;
use std::fs;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ContentDigest, CopyId, ObjectDigest};

use super::*;
use crate::record::{PublicationOutcome, SentCopy, StepKind, StepRecord};
use crate::testkit::artifact;

fn record(fence: u64) -> StepRecord {
    StepRecord {
        kind: StepKind::Send,
        fence,
        outcome: PublicationOutcome::Gone,
    }
}

#[test]
fn an_outcome_is_kept_and_a_lower_fence_cannot_replace_it() {
    let state = tempfile::tempdir().unwrap();
    let journal = StepJournal::open(state.path()).unwrap();
    let a = artifact();
    assert_eq!(journal.read(&a).unwrap(), None);
    journal.write(&a, &record(4)).unwrap();
    assert_eq!(journal.read(&a).unwrap(), Some(record(4)));
    let error = journal.write(&a, &record(3)).unwrap_err();
    assert!(matches!(
        error,
        crate::PublicationError::Fenced {
            fence: 3,
            current: 4,
            ..
        }
    ));
    journal.write(&a, &record(5)).unwrap();
    assert_eq!(journal.artifacts().unwrap(), vec![a]);
    // A reopened journal reads what the first kept.
    let again = StepJournal::open(state.path()).unwrap();
    assert_eq!(again.read(&a).unwrap(), Some(record(5)));
}

#[test]
fn forgetting_takes_the_record_and_the_plan_unless_a_higher_fence_stands() {
    let state = tempfile::tempdir().unwrap();
    let journal = StepJournal::open(state.path()).unwrap();
    let a = artifact();
    journal.write(&a, &record(6)).unwrap();
    let plan = SendPlan {
        manifest_digest: ContentDigest::of_bytes(b"m"),
        root_copy: CopyId::new_v7(),
        copies: vec![],
    };
    journal.write_plan(&a, &plan, true).unwrap();
    assert!(journal.forget(&a, 5).is_err());
    assert!(journal.read(&a).unwrap().is_some());
    journal.forget(&a, 6).unwrap();
    assert_eq!(journal.read(&a).unwrap(), None);
    assert_eq!(journal.read_plan(&a).unwrap(), None);
    journal.forget(&a, 6).unwrap();
}

#[test]
fn a_send_that_is_tried_again_keeps_its_plan() {
    let state = tempfile::tempdir().unwrap();
    let journal = StepJournal::open(state.path()).unwrap();
    let a = artifact();
    let plan = SendPlan {
        manifest_digest: ContentDigest::of_bytes(b"m"),
        root_copy: CopyId::new_v7(),
        copies: vec![],
    };
    let failed = |fence, class| StepRecord {
        outcome: PublicationOutcome::Failed {
            class,
            reason: "the origin answered 503".to_owned(),
            open: BTreeMap::new(),
        },
        ..record(fence)
    };
    journal.write_plan(&a, &plan, true).unwrap();
    // No outcome: the control process heard none, and the step may run still.
    journal.forget(&a, 1).unwrap();
    for (fence, class) in [(2, FailureClass::Retryable), (3, FailureClass::Blocked)] {
        journal.write(&a, &failed(fence, class)).unwrap();
        journal.forget(&a, fence).unwrap();
        assert_eq!(journal.read(&a).unwrap(), None);
        assert_eq!(journal.read_plan(&a).unwrap().as_ref(), Some(&plan));
    }
    journal
        .write(&a, &failed(4, FailureClass::Terminal))
        .unwrap();
    journal.forget(&a, 4).unwrap();
    assert_eq!(journal.read_plan(&a).unwrap(), None);
}

#[test]
fn the_log_of_stored_copies_survives_a_torn_line() {
    let state = tempfile::tempdir().unwrap();
    let journal = StepJournal::open(state.path()).unwrap();
    let a = artifact();
    let one = ObjectName::Content(ObjectDigest::of_bytes(b"1"));
    let two = ObjectName::Content(ObjectDigest::of_bytes(b"2"));
    let (c1, c2) = (CopyId::new_v7(), CopyId::new_v7());
    journal.append_sent(&a, &one, &c1).unwrap();
    // A crash cut the next line short.
    let path = journal.dir().join(format!("{a}.sent"));
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend_from_slice(format!("{two} {}", &c2.to_string()[..10]).as_bytes());
    fs::write(&path, bytes).unwrap();
    let sent = journal.sent(&a).unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent.contains(&(one, c1)));
    // The torn line is cut off, so the next append starts whole.
    journal.append_sent(&a, &two, &c2).unwrap();
    let sent = journal.sent(&a).unwrap();
    assert!(sent.contains(&(one, c1)) && sent.contains(&(two, c2)));
    // A fresh plan starts the log afresh.
    let plan = SendPlan {
        manifest_digest: ContentDigest::of_bytes(b"m"),
        root_copy: CopyId::new_v7(),
        copies: vec![SentCopy {
            name: one,
            copy: c1,
            size: 1,
            new: true,
        }],
    };
    journal.write_plan(&a, &plan, true).unwrap();
    assert!(journal.sent(&a).unwrap().is_empty());
    assert_eq!(journal.read_plan(&a).unwrap(), Some(plan));
}

#[test]
fn a_record_a_power_loss_cut_short_is_none() {
    let state = tempfile::tempdir().unwrap();
    let journal = StepJournal::open(state.path()).unwrap();
    let a = artifact();
    let plan = SendPlan {
        manifest_digest: ContentDigest::of_bytes(b"m"),
        root_copy: CopyId::new_v7(),
        copies: vec![],
    };
    journal.write(&a, &record(6)).unwrap();
    journal.write_plan(&a, &plan, true).unwrap();
    for left in [&b""[..], b"{\"kind\":\"se", b"[1]", b"null"] {
        fs::write(journal.record_path(&a), left).unwrap();
        fs::write(journal.plan_path(&a), left).unwrap();
        assert_eq!(journal.read(&a).unwrap(), None);
        assert_eq!(journal.read_plan(&a).unwrap(), None);
        // The step that runs again writes them anew.
        journal.write(&a, &record(2)).unwrap();
        journal.write_plan(&a, &plan, false).unwrap();
        assert_eq!(journal.read(&a).unwrap(), Some(record(2)));
        assert_eq!(journal.read_plan(&a).unwrap().as_ref(), Some(&plan));
    }
}
