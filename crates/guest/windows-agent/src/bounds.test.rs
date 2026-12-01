use super::*;

#[test]
fn the_profile_bounds_hold() {
    let bounds = Bounds::DEFAULT;
    assert_eq!(bounds.connections, 32);
    assert_eq!(bounds.running_executions, 32);
    assert_eq!(bounds.exited_kept, 64);
    assert_eq!(bounds.upload_records, 1024);
    assert_eq!(bounds.output_chunks, 32);
    assert_eq!(bounds.upload_window, 4 * bounds.upload_chunk);
    assert_eq!(bounds.upload_chunk, 256 << 10);
    assert_eq!(bounds.io_timeout, Duration::from_secs(40));
    assert_eq!(bounds.listen_timeout, Duration::from_secs(120));
    assert_eq!(bounds.listen_retry, Duration::from_secs(1));
}

#[test]
fn the_open_bounds_fit_the_wire() {
    let bounds = Bounds::default();
    // A pipe read and a download chunk each fit one frame with room for its envelope.
    let frame = agentrun_guest_wire::MAX_PAYLOAD_BYTES as usize;
    assert!(bounds.output_read_bytes + 64 < frame);
    assert!(bounds.download_chunk + 64 < frame);
    // A stream keeps at least one pipe read for a replay.
    assert!(bounds.stream_replay_bytes >= bounds.output_read_bytes as u64);
    // The keepalive is well inside the read deadline, so a quiet peer is never dropped.
    assert!(bounds.keepalive_after * 2 < bounds.io_timeout);
}
