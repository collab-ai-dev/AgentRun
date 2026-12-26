//! The public code table against the `errors/codes.valid.json` vector.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use agentrun_error::{HttpStatus, PublicCode};

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

fn numbers(text: &str) -> BTreeSet<u16> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|part| part.len() == 3)
        .map(|part| part.parse().unwrap())
        .collect()
}

fn words(text: &str) -> BTreeSet<bool> {
    text.split(|c: char| !c.is_ascii_alphabetic())
        .filter_map(|word| match word {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        })
        .collect()
}

/// The statuses `invalid_request` has where the exchange itself is refused, before a request is
/// read: a method its path does not serve, a body that is late, and one that is too large. The
/// server that refuses it names the status; the code's own table holds none of them.
const OF_THE_EXCHANGE: [u16; 3] = [405, 408, 413];

#[test]
fn every_public_code_answers_its_row() {
    let text = std::fs::read_to_string(vectors().join("errors/codes.valid.json")).unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    assert_eq!(rows.len(), PublicCode::ALL.len());
    for (row, expected) in rows.iter().zip(PublicCode::ALL) {
        let name = row["code"].as_str().unwrap();
        let code: PublicCode = name.parse().unwrap();
        assert_eq!(code, *expected, "the table keeps the vector's order");

        // The default answer and the answer under each condition of the row, together, give
        // exactly the statuses and retryabilities the row states.
        let mut answers = vec![code.answer()];
        answers.extend(code.conditions().iter().map(|c| code.answer_when(*c)));
        let statuses: BTreeSet<u16> = answers.iter().map(|a| a.status.0).collect();
        let retryable: BTreeSet<bool> = answers.iter().map(|a| a.retryable).collect();
        // A row may state a conditional status in its retryability cell ("503 and yes where").
        let stated: BTreeSet<u16> = numbers(row["http"].as_str().unwrap())
            .union(&numbers(row["retryable"].as_str().unwrap()))
            .copied()
            .collect();
        let extra: BTreeSet<u16> = stated.difference(&statuses).copied().collect();
        assert!(statuses.is_subset(&stated), "{name}: {statuses:?}");
        let expected: &[u16] = match expected {
            PublicCode::InvalidRequest => &OF_THE_EXCHANGE,
            _ => &[],
        };
        assert!(extra.iter().eq(expected), "{name}: {extra:?}");
        assert_eq!(
            retryable,
            words(row["retryable"].as_str().unwrap()),
            "{name}"
        );
        assert!(
            numbers(row["http"].as_str().unwrap()).contains(&code.answer().status.0),
            "{name}: the status column names the default answer"
        );
    }
    assert!(
        PublicCode::ALL
            .iter()
            .all(|c| c.answer().status >= HttpStatus::BAD_REQUEST)
    );
}
