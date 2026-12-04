use std::collections::HashSet;

use agentrun_api::models::{Sandbox as NativeSandbox, SandboxState as NativeState};

use super::{echoed, end_at, mint_key, transition};
use crate::time::NEVER;
use crate::wire::models::SandboxState;

#[test]
fn a_minted_key_is_e2b_and_a_fresh_uuidv7() {
    let keys: HashSet<String> = (0..64)
        .map(|_| mint_key().unwrap().as_str().to_owned())
        .collect();
    assert_eq!(keys.len(), 64);
    for key in keys {
        let uuid = key.strip_prefix("e2b-").unwrap();
        assert_eq!(uuid.len(), 32, "{key}");
        assert!(
            uuid.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        // The version nibble of a UUIDv7.
        assert_eq!(&uuid[12..13], "7", "{key}");
    }
}

#[test]
fn an_echoed_id_is_bounded() {
    assert_eq!(echoed("short"), "short");
    let long = "x".repeat(100);
    assert_eq!(echoed(&long), format!("{}...", "x".repeat(64)));
    // A multi-byte character at the cut is never split.
    let wide = format!("{}\u{e9}{}", "x".repeat(63), "y".repeat(10));
    assert_eq!(echoed(&wide), format!("{}...", "x".repeat(63)));
}

#[test]
fn end_at_is_the_deadline_the_last_change_or_never() {
    let mut record = NativeSandbox {
        created_at_ms: 1_000,
        updated_at_ms: 1_709_210_096_000,
        expires_at_ms: Some(1_709_210_100_500),
        ..NativeSandbox::default()
    };
    assert_eq!(
        end_at(&record, SandboxState::Running),
        "2024-02-29T12:35:00.500Z"
    );
    assert_eq!(
        end_at(&record, SandboxState::Paused),
        "2024-02-29T12:34:56Z"
    );
    record.expires_at_ms = None;
    assert_eq!(end_at(&record, SandboxState::Running), NEVER);
}

#[test]
fn a_wait_names_its_transition() {
    assert_eq!(transition(NativeState::Pausing), "pausing");
    assert_eq!(transition(NativeState::Archiving), "archiving");
    assert_eq!(transition(NativeState::Creating), "creating");
}
