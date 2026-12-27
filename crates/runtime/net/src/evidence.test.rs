use agentrun_identity::NodeId;
use agentrun_network_policy::PolicyDigest;

use super::*;
use crate::marks::Zone;
use crate::names::HostNames;

fn claim() -> TableRef {
    let names = HostNames::new(NodeId::parse("node-a").unwrap());
    TableRef::inet(names.claim_table())
}

fn generation(zone: u16) -> GenerationMark {
    Zone::new(zone).unwrap().mark()
}

fn evidence(mark: u64, phase: EvidencePhase) -> Evidence {
    Evidence {
        fence: [7; 32],
        operation: [3; 16],
        revision: 12,
        mark: MarkRange::DEFAULT.mark(mark).unwrap(),
        phase,
        digest: PolicyDigest::of(b"x"),
    }
}

#[test]
fn evidence_round_trips_through_its_comments() {
    let evidence = evidence(9, EvidencePhase::Committed);
    let fence = evidence.fence_comment();
    let state = evidence.state_comment();
    assert_eq!(fence.len(), 2 + 64 + 1 + 32);
    assert!(state.starts_with("2:000000000000000c:80000009:a:"));
    assert_eq!(
        Evidence::parse(&fence, &state, MarkRange::DEFAULT),
        Some(evidence)
    );
    assert_eq!(Evidence::parse("1:aa:bb", &state, MarkRange::DEFAULT), None);
}

#[test]
fn a_commit_moves_the_mark_with_its_evidence_in_the_claim_table_alone() {
    let previous = MarkRange::DEFAULT.mark(8).unwrap();
    let staged = evidence(9, EvidencePhase::Staged);
    let stage = write_evidence(&claim(), generation(1), &staged).render();
    assert_eq!(
        stage,
        format!(
            "destroy element inet ar_marks_node-a binding_fences {{ 0x00100001 }}\n\
             add element inet ar_marks_node-a binding_fences {{ 0x00100001 comment \"{}\" }}\n\
             destroy element inet ar_marks_node-a binding_states {{ 0x00100001 }}\n\
             add element inet ar_marks_node-a binding_states {{ 0x00100001 comment \"{}\" }}\n",
            staged.fence_comment(),
            staged.state_comment()
        )
    );
    let committed = evidence(9, EvidencePhase::Committed);
    let commit = commit_update(&claim(), generation(1), previous, &committed).render();
    let gates = "destroy element inet ar_marks_node-a open { 0x80000008 }\n\
                 add element inet ar_marks_node-a open { 0x80000009 }\n";
    let stated = write_evidence(&claim(), generation(1), &committed).render();
    assert_eq!(commit, format!("{gates}{stated}"));
}

#[test]
fn a_close_cuts_both_marks_and_an_abandoned_update_restates_the_binding_that_stands() {
    let previous = MarkRange::DEFAULT.mark(8).unwrap();
    let next = MarkRange::DEFAULT.mark(9).unwrap();
    let closed = evidence(9, EvidencePhase::Closed);
    let close = close_update(&claim(), generation(1), &[previous, next], &closed).render();
    let cut = "destroy element inet ar_marks_node-a open { 0x80000008, 0x80000009 }\n";
    assert!(close.starts_with(cut), "{close}");
    assert!(close.contains(&closed.state_comment()));
    // The evidence is written destroy-then-add, never by a flush.
    assert!(!close.contains("flush"));
    let stands = evidence(8, EvidencePhase::Committed);
    let abandon = close_update(&claim(), generation(1), &[next], &stands).render();
    let cut = "destroy element inet ar_marks_node-a open { 0x80000009 }\n";
    assert!(abandon.starts_with(cut), "{abandon}");
    assert!(abandon.contains(&stands.state_comment()));
}

#[test]
fn a_retired_generation_leaves_no_evidence() {
    let retired = [generation(1), generation(2)];
    assert_eq!(
        forget_evidence(&claim(), &retired).render(),
        "destroy element inet ar_marks_node-a binding_fences { 0x00100001, 0x00100002 }\n\
         destroy element inet ar_marks_node-a binding_states { 0x00100001, 0x00100002 }\n"
    );
}

#[test]
fn evidence_reads_back_by_its_generation_mark() {
    let staged = evidence(9, EvidencePhase::Staged);
    let element = |generation: GenerationMark, comment: String| DumpedElement {
        key: Value::mark(generation.get()).bytes,
        comment: Some(comment),
    };
    let fences = vec![element(generation(1), staged.fence_comment())];
    let states = vec![
        element(generation(2), "2:garbage".into()),
        element(generation(1), staged.state_comment()),
    ];
    let read = |generation: GenerationMark| {
        read_evidence(generation, MarkRange::DEFAULT, |set, key| {
            let elements = match set {
                "binding_fences" => &fences,
                "binding_states" => &states,
                _ => return Err(set),
            };
            Ok(elements.iter().find(|held| held.key == key).cloned())
        })
    };
    assert_eq!(read(generation(1)), Ok(Some(staged)));
    // An element of one set alone, or one that does not parse, proves nothing.
    assert_eq!(read(generation(2)), Ok(None));
    // A kernel that does not answer is no evidence of anything.
    let unread = read_evidence(generation(1), MarkRange::DEFAULT, |_, _| Err("lost"));
    assert_eq!(unread, Err("lost"));
}
