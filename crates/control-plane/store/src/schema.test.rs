use sha2::{Digest, Sha256};

use super::*;

/// The digest of every layout number ever declared. A number is never used twice: a change of a
/// table or an index moves [`LAYOUT`] to a new number and appends its digest here.
const LAYOUTS: &[(i64, &str)] = &[(
    1,
    "0bbab764c2115c7ce348397996ade2056d8b317a5114bddadb51306826f1ea6b",
)];

fn digest() -> String {
    hex::encode(Sha256::digest(canonical_text().as_bytes()))
}

#[test]
fn the_declared_tables_are_the_pinned_layout() {
    let numbers: Vec<i64> = LAYOUTS.iter().map(|(n, _)| *n).collect();
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(
        sorted, numbers,
        "a layout number is used twice or out of order"
    );
    let (last, pinned) = LAYOUTS.last().copied().unwrap();
    assert_eq!(
        last, LAYOUT,
        "the newest pinned layout is not the declared one"
    );
    let actual = digest();
    assert_eq!(
        actual, pinned,
        "the declared tables changed: move LAYOUT to a new number and pin {actual}"
    );
}

#[test]
fn every_key_index_and_reference_names_declared_columns() {
    let mut names = Vec::new();
    for table in Table::ALL {
        let def = table.def();
        names.push(def.name);
        assert!(!def.key.is_empty(), "{} has no key", def.name);
        for k in def.key {
            assert!(def.position(k).is_some(), "{}: key column {k}", def.name);
        }
        assert_eq!(def.key_positions().count(), def.key.len());
        for index in def.indexes {
            for c in index.columns {
                assert!(def.position(c).is_some(), "{}: index column {c}", def.name);
            }
            match &index.partial {
                Some(Partial::Equals(c, _) | Partial::EqualsText(c, _) | Partial::NotNull(c)) => {
                    assert!(
                        def.position(c).is_some(),
                        "{}: partial column {c}",
                        def.name
                    );
                }
                None => {}
            }
        }
        for fk in def.foreign_keys {
            let target = fk.table.def();
            assert_eq!(
                fk.columns.len(),
                target.key.len(),
                "{} -> {}",
                def.name,
                target.name
            );
            for c in fk.columns {
                assert!(
                    def.position(c).is_some(),
                    "{}: reference column {c}",
                    def.name
                );
            }
            let created_before = Table::ALL.iter().position(|t| t == &fk.table).unwrap()
                <= Table::ALL.iter().position(|t| t == table).unwrap();
            assert!(
                created_before,
                "{} references {} declared later",
                def.name, target.name
            );
        }
        let mut columns: Vec<_> = def.columns.iter().map(|c| c.name).collect();
        columns.sort_unstable();
        columns.dedup();
        assert_eq!(
            columns.len(),
            def.columns.len(),
            "{} repeats a column",
            def.name
        );
    }
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "two tables share a name");
}

#[test]
fn only_the_stamp_counter_is_sqlite_only() {
    let only: Vec<_> = Table::ALL
        .iter()
        .filter(|t| t.def().sqlite_only)
        .map(|t| t.def().name)
        .collect();
    assert_eq!(only, ["stamps"]);
}

#[test]
fn the_store_holds_every_table_of_its_schema() {
    let names: Vec<_> = Table::ALL.iter().map(|t| t.def().name).collect();
    for expected in [
        "tenants",
        "tenant_policies",
        "warm_profiles",
        "nodes",
        "node_tags",
        "tenures",
        "operations",
        "anchors",
        "archive_attempts",
        "archive_objects",
        "handoffs",
        "evacuations",
        "node_notices",
        "artifacts",
        "artifact_contents",
        "artifact_refs",
        "artifact_grants",
        "artifact_blobs",
        "artifact_copies",
        "condemnations",
        "template_names",
        "templates",
        "template_startups",
        "template_catalog_marks",
        "toolkit_hosts",
        "tools_releases",
        "network_policy_contents",
        "network_policy_versions",
        "network_policy_changes",
        "tenant_network_catalogs",
        "stamps",
        "store_layout",
    ] {
        assert!(names.contains(&expected), "{expected} is not declared");
    }
}
