use super::*;

fn artifact(n: usize) -> ArtifactId {
    ArtifactId::parse(&format!("art1-abcd1234-0190f5a87c3e7d4a9b2c{n:012x}")).unwrap()
}

fn chain(n: usize) -> ChainIdentity {
    ChainIdentity::of_bytes(&n.to_le_bytes())
}

#[test]
fn the_checkpoints_restored_last_come_first_and_the_oldest_go() {
    let chains = CheckpointChains::default();
    for n in 0..KEPT + 3 {
        chains.note(artifact(n), chain(n));
        // One restored again and again is never the oldest.
        chains.note(artifact(0), chain(0));
    }
    let recent = chains.recent();
    assert_eq!(recent.len(), KEPT);
    assert_eq!(recent[0], (artifact(0), chain(0)));
    assert_eq!(recent[1], (artifact(KEPT + 2), chain(KEPT + 2)));
    assert!(!recent.iter().any(|(kept, _)| *kept == artifact(1)));
}

#[test]
fn a_chain_is_named_by_the_checkpoint_restored_last_over_it() {
    let chains = CheckpointChains::default();
    assert_eq!(chains.restored_of(&chain(1)), None);
    chains.note(artifact(1), chain(1));
    chains.note(artifact(2), chain(1));
    chains.note(artifact(3), chain(3));
    assert_eq!(chains.restored_of(&chain(1)), Some(artifact(2)));
    chains.note(artifact(1), chain(1));
    assert_eq!(chains.restored_of(&chain(1)), Some(artifact(1)));
}
