use std::time::Duration;

use super::*;
use crate::error::StoreError;

#[test]
fn a_statement_is_named_by_its_start_on_one_line() {
    let long = format!(
        "SELECT a,\n    b\n  FROM t WHERE {}",
        "x = $1 AND ".repeat(40)
    );
    let start = start_of(&long);
    assert!(
        start.starts_with("SELECT a, b FROM t WHERE x = $1"),
        "{start}"
    );
    assert!(start.ends_with('…') && !start.contains('\n'), "{start}");
    assert!(start.len() < 100, "{}", start.len());
    // The cut never falls inside a character.
    assert_eq!(start_of(&"é".repeat(200)).chars().count(), 97);
    assert_eq!(start_of("SELECT 1"), "SELECT 1");
}

#[test]
fn no_statement_is_sent_after_the_deadline() {
    in_time(None, "SELECT 1").unwrap();
    in_time(Some(Instant::now() + Duration::from_secs(60)), "SELECT 1").unwrap();
    let late = in_time(Some(Instant::now()), "SELECT 1").unwrap_err();
    assert!(matches!(late, StoreError::TimedOut { .. }), "{late:?}");
    assert!(late.to_string().contains("SELECT 1"), "{late}");
}
