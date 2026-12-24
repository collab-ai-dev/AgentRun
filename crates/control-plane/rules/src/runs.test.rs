use super::*;
use crate::testkit::{active, archived, deleted, node, uuid};

#[test]
fn only_a_newer_place_a_tombstone_or_a_revert_ends_a_run() {
    let (here, there) = (node("here", 1), node("there", 2));
    // The same node after a reboot is another owner.
    let again = node("here", 3);
    let run = Run {
        owner: here.clone(),
        tenancy: 2,
        execution_id: uuid(7),
    };
    let obsolete = Verdict::Obsolete;
    for (anchor, want) in [
        (None, Verdict::Unknown),
        (Some(active(&here, 2, None)), Verdict::Current),
        (Some(active(&here, 2, Some(uuid(4)))), Verdict::Current),
        (Some(active(&there, 2, None)), Verdict::Conflict),
        (Some(active(&again, 2, None)), Verdict::Conflict),
        (
            Some(active(&there, 3, None)),
            obsolete(Superseded::ByTenancy),
        ),
        (
            Some(active(&here, 3, None)),
            obsolete(Superseded::ByTenancy),
        ),
        (Some(active(&here, 1, None)), Verdict::Unknown),
        (Some(archived(2, None)), Verdict::Unknown),
        (Some(archived(2, Some(&there))), Verdict::Unknown),
        (Some(archived(2, Some(&again))), Verdict::Unknown),
        (
            Some(archived(2, Some(&here))),
            obsolete(Superseded::ByRevert),
        ),
        (Some(archived(3, None)), obsolete(Superseded::ByTenancy)),
        (Some(archived(1, Some(&here))), Verdict::Unknown),
        (Some(deleted(1, None)), Verdict::Unknown),
        (Some(deleted(2, None)), obsolete(Superseded::ByTombstone)),
        (Some(deleted(3, None)), obsolete(Superseded::ByTombstone)),
    ] {
        assert_eq!(judge(anchor.as_ref(), &run), want, "{anchor:?}");
    }
}
