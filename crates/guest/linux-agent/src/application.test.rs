use std::collections::BTreeMap;

use agentrun_guest_wire::operations::{EnvironmentApplyMode, SetEnvironmentRequest};

use super::*;

const EPOCH: &str = "0123456789abcdef0123456789abcdef";

fn set(
    mode: EnvironmentApplyMode,
    env: &[(&str, &str)],
    revision: Option<u64>,
) -> SetEnvironmentRequest {
    SetEnvironmentRequest {
        env: env
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        mode,
        epoch: Some(EPOCH.to_owned()),
        revision,
        reader_gid: None,
    }
}

#[test]
fn a_set_merges_replaces_or_keeps_and_moves_the_revision() {
    let held = Environment::new(EPOCH.to_owned());
    let first = held
        .apply(&set(
            EnvironmentApplyMode::Replace,
            &[("A", "1"), ("B", "2")],
            None,
        ))
        .unwrap();
    assert_eq!(first.revision, 1);
    let merged = first
        .apply(&set(EnvironmentApplyMode::Merge, &[("B", "3")], None))
        .unwrap();
    assert_eq!(merged.revision, 2);
    assert_eq!(
        merged.entries,
        BTreeMap::from([
            ("A".to_owned(), "1".to_owned()),
            ("B".to_owned(), "3".to_owned())
        ])
    );
    let kept = merged
        .apply(&set(EnvironmentApplyMode::Inherit, &[], None))
        .unwrap();
    assert_eq!(kept, merged);
    // A replay of the same revision with the same values is taken; other values are not.
    assert!(
        merged
            .apply(&set(EnvironmentApplyMode::Merge, &[("B", "3")], Some(2)))
            .is_ok()
    );
    assert!(
        merged
            .apply(&set(EnvironmentApplyMode::Merge, &[("B", "4")], Some(2)))
            .is_err()
    );
    assert!(
        merged
            .apply(&set(EnvironmentApplyMode::Replace, &[], Some(1)))
            .is_err(),
        "a lower revision"
    );
}

#[test]
fn a_set_refuses_another_run_a_bad_name_and_a_reserved_one() {
    let held = Environment::new(EPOCH.to_owned());
    let mut other = set(EnvironmentApplyMode::Replace, &[], None);
    other.epoch = Some("ffffffffffffffffffffffffffffffff".to_owned());
    assert!(held.apply(&other).is_err());
    assert!(
        held.apply(&set(EnvironmentApplyMode::Merge, &[("1BAD", "x")], None))
            .is_err()
    );
    assert!(
        held.apply(&set(
            EnvironmentApplyMode::Merge,
            &[("AGENTRUN_INTERNAL_TOKEN", "x")],
            None
        ))
        .is_err()
    );
    let big = "x".repeat(40_000);
    assert!(
        held.apply(&set(EnvironmentApplyMode::Merge, &[("BIG", &big)], None))
            .is_err(),
        "a value above its bound"
    );
}

#[test]
fn an_http_status_line_passes_only_for_2xx() {
    assert!(status_is_success(b"HTTP/1.1 200"));
    assert!(status_is_success(b"HTTP/1.0 204 No"));
    assert!(!status_is_success(b"HTTP/1.1 302"));
    assert!(!status_is_success(b"HTTP/1.1 500"));
    assert!(!status_is_success(b"SSH-2.0-x"));
    assert!(!status_is_success(b""));
}
