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

/// What a row counts against follows from what the operation's name says it does, so that a new row
/// cannot be given the group of the one it was copied from.
#[test]
fn a_row_counts_against_what_its_operation_does() {
    let does = |name: &str| match name {
        "createSandbox" | "forkSandbox" => Group::Create,
        "pauseSandbox" => Group::Pause,
        _ if name.starts_with("list") => Group::List,
        _ if name.starts_with("get") || name.starts_with("stream") => Group::Read,
        _ if name.starts_with("issue") => Group::Ticket,
        _ if ["delete", "retire", "withdraw"]
            .iter()
            .any(|verb| name.starts_with(verb)) =>
        {
            Group::Delete
        }
        _ => Group::Mutate,
    };
    for row in PUBLIC {
        assert_eq!(row.group, does(row.name), "{}", row.name);
        let reads = matches!(row.group, Group::List | Group::Read);
        assert_eq!(reads, row.method == Method::GET, "{}", row.name);
        assert_eq!(
            row.group == Group::Delete,
            row.method == Method::DELETE,
            "{}",
            row.name
        );
    }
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
