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

/// A damaged cell is an error of its row. Read as something else, a count below 0 would be a record
/// that nobody holds.
#[test]
fn a_cell_reads_only_as_the_kind_it_holds() {
    let holding = |value: Value| {
        let mut row = Row::new(
            Table::TemplateNames,
            vec![Value::Null; Table::TemplateNames.def().columns.len()],
        )
        .unwrap();
        row.set("flat_disk", value).unwrap();
        row
    };
    let (seven, below) = (holding(Value::Int(7)), holding(Value::Int(-1)));
    let (word, null) = (holding(Value::text("seven")), holding(Value::Null));
    let cell = "flat_disk";
    assert_eq!(seven.int(cell).unwrap(), 7);
    assert_eq!(seven.count(cell).unwrap(), 7);
    assert_eq!(below.opt_int(cell).unwrap(), Some(-1));
    assert_eq!(word.text(cell).unwrap(), "seven");
    assert_eq!(null.opt_int(cell).unwrap(), None);
    assert_eq!(null.opt_text(cell).unwrap(), None);
    for (value, flag) in [(0, false), (1, true)] {
        assert_eq!(holding(Value::Int(value)).flag(cell).unwrap(), flag);
    }
    let damaged = [
        word.int(cell).unwrap_err(),
        word.opt_int(cell).unwrap_err(),
        null.int(cell).unwrap_err(),
        null.text(cell).unwrap_err(),
        seven.text(cell).unwrap_err(),
        seven.opt_text(cell).unwrap_err(),
        seven.int("no_column").unwrap_err(),
        below.count(cell).unwrap_err(),
        seven.flag(cell).unwrap_err(),
        below.flag(cell).unwrap_err(),
        null.flag(cell).unwrap_err(),
    ];
    for error in damaged {
        assert!(matches!(error, StoreError::Invariant { .. }), "{error:?}");
    }
}
