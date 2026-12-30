use sha2::{Digest, Sha256};

use super::*;

/// The digest of every layout number ever declared. A number is never used twice: a change of a
/// table or an index moves [`LAYOUT`] to a new number and appends its digest here.
const LAYOUTS: &[(i64, &str)] = &[
    (
        1,
        "0bbab764c2115c7ce348397996ade2056d8b317a5114bddadb51306826f1ea6b",
    ),
    (
        2,
        "34de255290068b69616fb50c4431e30cd3917f1cfb6ab31a5de134d3058cbce8",
    ),
    (
        3,
        "33e6ce9db57caf2ad2045308b6b9332c38a75afc604b3c7210dbe9d2ae0181bc",
    ),
    (
        4,
        "1b38fc0b2ecb2ca8acdace305ac9eb4bc0ffc66541f9b36709dbd789855d4fd5",
    ),
    (
        5,
        "07817c23776dde54581df05a20ee4a7ced50abbdb20bc832029ffd032cade996",
    ),
    (
        6,
        "f920cbb850790d88c1d82dcce4e51c2fa371723558c02a00444aea8eb39ffe9a",
    ),
    (
        7,
        "e0ab31856cd8026d796fc8c1e3a8d1b297160d9f9b6b0a1c207a3898a5885d97",
    ),
    (
        8,
        "7b77d15a7d68a9056fea6c2186256cc11df2a5ce8edd4557a717c8ac997252a2",
    ),
    (
        9,
        "493317a868e3a06c9a08b81cf772abc263f76d03938d8ff9b53dba19dcf373f6",
    ),
];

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
                Some(
                    Partial::Equals(c, _)
                    | Partial::EqualsText(c, _)
                    | Partial::DiffersText(c, _)
                    | Partial::NotNull(c),
                ) => {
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
        for check in def.checks {
            let Check::FlagWhere { flag, column, .. } = check;
            let typed = |name: &str, ty: ColumnType| {
                def.columns
                    .iter()
                    .any(|c| c.name == name && c.ty == ty && !(ty == ColumnType::Int && c.nullable))
            };
            assert!(
                typed(flag, ColumnType::Int),
                "{}: check flag {flag}",
                def.name
            );
            assert!(
                typed(column, ColumnType::Text),
                "{}: check column {column}",
                def.name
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

/// The database numbers a row only by a key that is the number alone.
#[test]
fn a_drawn_number_is_the_whole_key_of_its_table() {
    let mut numbered = Vec::new();
    for def in Table::ALL.iter().map(|t| t.def()) {
        for c in def.columns.iter().filter(|c| c.ty == ColumnType::Serial) {
            assert_eq!(def.key, [c.name], "{}", def.name);
            assert!(!c.nullable, "{}", def.name);
            numbered.push(def.name);
        }
    }
    assert_eq!(numbered, ["node_notices"]);
}

/// A check's condition holds a flag of 0 everywhere, a flag of 1 only beside a named value, and
/// never beside a null: the same text renders in both backends.
#[test]
fn a_check_names_its_values_and_refuses_a_null() {
    let check = Check::FlagWhere {
        flag: "flat_disk",
        column: "distribution_level",
        values: &["disk", "full"],
    };
    assert_eq!(
        check.condition(),
        "flat_disk = 0 OR (flat_disk = 1 AND distribution_level IS NOT NULL AND \
         distribution_level IN ('disk', 'full'))"
    );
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
        "toolkit_hosts",
        "feed_revisions",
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
