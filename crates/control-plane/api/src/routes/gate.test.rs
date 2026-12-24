use std::collections::BTreeSet;

use super::*;

#[test]
fn a_request_has_one_row() {
    let rows: BTreeSet<(String, &str, &str)> = PUBLIC
        .iter()
        .map(|row| (row.method.to_string(), row.path, row.verb))
        .collect();
    assert_eq!(rows.len(), PUBLIC.len());
}

#[test]
fn a_verb_is_read_where_a_path_serves_several() {
    let id = "0190f0e8-7c1a-7000-8000-000000000001";
    let group = |last: &str| row_of(&POST, SANDBOX, last).map(|row| PUBLIC[row].group);
    assert_eq!(group(&format!("{id}:pause")), Some(Group::Pause));
    assert_eq!(group(&format!("{id}:fork")), Some(Group::Create));
    assert_eq!(group(&format!("{id}:touch")), Some(Group::Mutate));
    assert_eq!(group(&format!("{id}:nope")), None);
    assert_eq!(group(id), None);
    assert_eq!(
        row_of(&Method::HEAD, SANDBOX, id).map(|row| PUBLIC[row].group),
        Some(Group::Read)
    );
    assert!(row_of(&PUT, SANDBOX, id).is_none());
}

#[test]
fn a_pause_of_no_sandbox_takes_no_budget() {
    let row = &PUBLIC[row_of(&POST, SANDBOX, "x:pause").unwrap()];
    let refused = group_of(row, "x:pause").unwrap_err();
    assert_eq!(
        refused.public_code(OperationKind::Other),
        PublicCode::NotFound
    );
}
