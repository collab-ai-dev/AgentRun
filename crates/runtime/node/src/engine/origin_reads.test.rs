#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agentrun_identity::CopyId;

use super::{ObjectRead, OriginReads, Untrusted};

fn read(name: &str, copy: Option<CopyId>) -> ObjectRead {
    ObjectRead {
        name: name.to_owned(),
        copy,
    }
}

#[test]
fn a_fetch_s_key_names_its_object_and_its_copy() {
    let copy = CopyId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    for (key, name, at) in [
        (
            "objects/sha256:abc.0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
            "sha256:abc",
            Some(copy),
        ),
        (
            "objects/uuid7:t0a1b2c3-01a22be7.0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
            "uuid7:t0a1b2c3-01a22be7",
            Some(copy),
        ),
        ("sha256:abc", "sha256:abc", None),
    ] {
        assert_eq!(ObjectRead::of_key(key), read(name, at));
    }
}

#[test]
fn a_walk_hears_of_every_read_that_ran_while_it_did() {
    let reads = Arc::new(OriginReads::default());
    let copy = Some(CopyId::new_v7());
    let admit = |name: &str| reads.admit(vec![read(name, copy)]).unwrap();
    let ended_before = admit("ended before");
    drop(ended_before);
    let running = admit("running");
    let ends = admit("ends in the walk");
    let pending = reads.pend();
    drop(ends);
    let passed = admit("began and ended in the walk");
    drop(passed);
    let began = admit("began in the walk");
    let heard = reads.fix(pending, |heard, _| {
        let mut heard: Vec<String> = heard.iter().cloned().collect();
        heard.sort_unstable();
        heard
    });
    assert_eq!(
        heard,
        [
            "began and ended in the walk",
            "began in the walk",
            "ends in the walk",
            "running"
        ]
    );
    drop((running, began));
    assert_eq!(reads.reading(), 0);
}

#[test]
fn a_run_laid_out_during_a_walk_is_heard_by_the_copies_of_its_closure() {
    let dir = tempfile::tempdir().unwrap();
    let copy = CopyId::new_v7();
    std::fs::write(
        dir.path().join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&serde_json::json!({
            "source": "sha256:0123",
            "grants": [{ "blob": "sha256:abc", "copy": copy }],
        }))
        .unwrap(),
    )
    .unwrap();
    let reads = Arc::new(OriginReads::default());
    // One that was under way is named by its directory, for the walk to read.
    let early = reads.lay_out(dir.path()).unwrap();
    let pending = reads.pend();
    assert_eq!(pending.laying_out, [dir.path()]);
    drop(early);
    drop(reads.lay_out(dir.path()).unwrap());
    assert!(reads.fix(pending, |heard, _| heard.contains("sha256:abc")));
    // A closure that does not read stops the run while an answer waits for it, and no other.
    std::fs::write(dir.path().join(crate::subsystems::SERVED_CLOSURE), b"{").unwrap();
    assert!(reads.lay_out(dir.path()).is_ok());
    let _pending = reads.pend();
    assert!(reads.lay_out(dir.path()).is_err());
}

#[test]
fn a_read_is_judged_by_its_copy() {
    let reads = Arc::new(OriginReads::default());
    let (old, new, watched) = (CopyId::new_v7(), CopyId::new_v7(), CopyId::new_v7());
    let mut untrusted = Untrusted::default();
    untrusted.add("object", &[old], true);
    untrusted.add("object", &[watched], false);
    untrusted.add("whole", &[], true);
    reads.distrust(untrusted);
    let admitted = |name: &str, copy| reads.admit(vec![read(name, copy)]).is_ok();
    assert!(!admitted("object", Some(old)));
    assert!(admitted("object", Some(new)), "stored again since");
    assert!(admitted("object", Some(watched)), "only counted");
    assert!(!admitted("whole", Some(new)), "every copy of it was taken");
    assert!(
        admitted("whole", None),
        "with no copy no origin is asked for it"
    );
    assert!(admitted("another", Some(old)));

    let mut unread = Untrusted::default();
    unread.refuse_all("7 of drill".to_owned());
    reads.distrust(unread);
    let error = reads.admit(vec![read("another", Some(old))]).unwrap_err();
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
}
