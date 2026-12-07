use agentrun_identity::{ArtifactId, TenantId};

use super::*;

fn checkpoint() -> ArtifactId {
    ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap())
}

#[test]
fn each_start_says_what_its_written_pages_lie_over() {
    let restored = checkpoint();
    assert_eq!(
        MemoryStart::boot().written_over(),
        Some(WrittenOver::Nothing)
    );
    assert_eq!(
        MemoryStart::restored(restored).written_over(),
        Some(WrittenOver::Checkpoint(restored))
    );
    assert_eq!(MemoryStart::warm().written_over(), None);
}

#[test]
fn a_sealed_capture_moves_the_base_and_one_in_flight_hides_it() {
    let mut start = MemoryStart::boot();
    let first = checkpoint();
    start.capturing = Some(first);
    assert_eq!(start.written_over(), None, "a capture in flight");
    start.capturing = None;
    start.captured = Some(first);
    assert_eq!(start.written_over(), Some(WrittenOver::Checkpoint(first)));
    // A warm take captured since runs over its own checkpoint.
    let mut warm = MemoryStart::warm();
    warm.captured = Some(first);
    assert_eq!(warm.written_over(), Some(WrittenOver::Checkpoint(first)));
}

#[test]
fn the_section_reads_back_as_written_and_refuses_unknown_fields() {
    let mut start = MemoryStart::restored(checkpoint());
    start.captured = Some(checkpoint());
    let text = serde_json::to_value(&start).unwrap();
    assert_eq!(text["from"], "checkpoint");
    let back: MemoryStart = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(back, start);
    let mut unknown = text;
    unknown["later"] = serde_json::json!(true);
    assert!(serde_json::from_value::<MemoryStart>(unknown).is_err());
}
