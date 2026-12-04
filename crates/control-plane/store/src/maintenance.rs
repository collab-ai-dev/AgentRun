//! Store maintenance: an online backup of the database, its integrity check, and the restore drill
//! that proves a backup restores.
//!
//! A backup is a logical copy read in one transaction (one snapshot), the same on both backends: a
//! header line, then each row of every table of the layout as one JSON line, table by table in
//! creation order (a referenced table first) and by key within a table, then a trailer with each
//! table's row count; a file without its trailer is not a whole backup. It is written beside its
//! name and takes the name only once it is on disk. A PostgreSQL backup restores into SQLite, which
//! is what the drill does: it loads the backup into a fresh SQLite file of its own (never the live
//! database), checks that file's storage and layout, and compares its row counts with the backup's.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value as Json, json};
use snafu::ResultExt;

use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Access, Database, Row, Select, SystemClock, Tx, Value};
use crate::error::{BadBackupSnafu, ReadFileSnafu, Result, WriteFileSnafu};
use crate::schema::{LAYOUT, Table};

/// The first field of a backup's header.
pub const FORMAT: &str = "agentrun-store-backup";

/// The version of the backup format.
pub const FORMAT_VERSION: i64 = 1;

/// Row counts by table name.
pub type Counts = BTreeMap<String, u64>;

/// What a backup holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    /// The backend the backup was read from.
    pub backend: String,
    /// The store layout of the database.
    pub layout: i64,
    /// The horizon of the snapshot it was read in.
    pub horizon: i64,
    /// Rows by table.
    pub counts: Counts,
}

impl BackupSummary {
    /// Every row of the backup.
    pub fn rows(&self) -> u64 {
        self.counts.values().sum()
    }
}

/// What an integrity check or a drill found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Rows by table, as the checked database holds them.
    pub counts: Counts,
    /// Each problem found; none on a sound database.
    pub problems: Vec<String>,
}

/// Whether a table is part of a backup of `backend`: every table but the layout's own record,
/// and the SQLite-only bookkeeping only from SQLite.
fn backed_up(table: Table, backend: &str) -> bool {
    let def = table.def();
    table != Table::StoreLayout && (!def.sqlite_only || backend == "sqlite")
}

fn cell(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Int(v) => json!(v),
        Value::Text(v) => json!(v),
    }
}

fn value(cell: &Json) -> Option<Value> {
    match cell {
        Json::Null => Some(Value::Null),
        Json::Number(n) => n.as_i64().map(Value::Int),
        Json::String(s) => Some(Value::Text(s.clone())),
        _ => None,
    }
}

fn partial_path(to: &Path) -> PathBuf {
    let mut name = OsString::from(to.as_os_str());
    name.push(".partial");
    PathBuf::from(name)
}

/// Writes an online, consistent backup of `db` to `to`.
pub fn backup(db: &Database, to: &Path) -> Result<BackupSummary> {
    let partial = partial_path(to);
    let file = File::create(&partial).context(WriteFileSnafu { path: &partial })?;
    let mut out = BufWriter::new(file);
    let backend = db.backend();
    let mut summary = BackupSummary {
        backend: backend.to_owned(),
        layout: LAYOUT,
        horizon: 0,
        counts: Counts::new(),
    };
    let written = db.transaction(Access::Read, &mut |tx: &mut dyn Tx| {
        summary.counts.clear();
        summary.horizon = tx.horizon()?;
        let header = json!({
            "format": FORMAT,
            "version": FORMAT_VERSION,
            "layout": LAYOUT,
            "backend": backend,
            "taken_ms": tx.now_ms()?,
            "horizon": summary.horizon,
        });
        writeln!(out, "{header}").context(WriteFileSnafu { path: &partial })?;
        for table in Table::ALL
            .iter()
            .copied()
            .filter(|t| backed_up(*t, backend))
        {
            let def = table.def();
            let mut select = Select::from(table);
            for column in def.key {
                select = select.asc(column);
            }
            let rows = tx.select(&select)?;
            for row in &rows {
                let line = json!({
                    "table": def.name,
                    "values": row.values().iter().map(cell).collect::<Vec<_>>(),
                });
                writeln!(out, "{line}").context(WriteFileSnafu { path: &partial })?;
            }
            summary
                .counts
                .insert(def.name.to_owned(), rows.len() as u64);
        }
        let trailer = json!({ "end": true, "counts": summary.counts });
        writeln!(out, "{trailer}").context(WriteFileSnafu { path: &partial })?;
        Ok(())
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    let file = out
        .into_inner()
        .map_err(|e| e.into_error())
        .context(WriteFileSnafu { path: &partial })?;
    // A backup is published: it is on disk before it takes its name.
    #[allow(clippy::disallowed_methods)]
    file.sync_all().context(WriteFileSnafu { path: &partial })?;
    drop(file);
    std::fs::rename(&partial, to).context(WriteFileSnafu { path: to })?;
    Ok(summary)
}

/// Every table's row count, read in one snapshot.
fn counts(db: &Database) -> Result<Counts> {
    let backend = db.backend();
    let mut out = Counts::new();
    db.transaction(Access::Read, &mut |tx: &mut dyn Tx| {
        out.clear();
        for table in Table::ALL
            .iter()
            .copied()
            .filter(|t| backed_up(*t, backend))
        {
            let count = tx.count(table, &[])?;
            out.insert(
                table.def().name.to_owned(),
                u64::try_from(count).unwrap_or(0),
            );
        }
        Ok(())
    })?;
    Ok(out)
}

/// Checks an open database: it opened at this build's layout (an open refuses another), the
/// backend's own storage checks pass, and every table reads in one snapshot.
pub fn integrity(db: &Database) -> Result<Report> {
    let problems = db.storage_problems()?;
    let counts = counts(db)?;
    Ok(Report { counts, problems })
}

/// A backup read line by line.
struct Reader {
    path: PathBuf,
    lines: std::io::Lines<BufReader<File>>,
    number: u64,
    trailer: Option<Counts>,
    loaded: Counts,
}

impl Reader {
    fn open(path: &Path) -> Result<(Reader, BackupSummary)> {
        let file = File::open(path).context(ReadFileSnafu { path })?;
        let mut reader = Reader {
            path: path.to_owned(),
            lines: BufReader::new(file).lines(),
            number: 0,
            trailer: None,
            loaded: Counts::new(),
        };
        let header = reader
            .next_json()?
            .ok_or_else(|| reader.bad("the file is empty"))?;
        if header["format"] != FORMAT {
            return Err(reader.bad("the first line is not a backup header"));
        }
        if header["version"] != FORMAT_VERSION {
            return Err(reader.bad(format!(
                "format version {} is not {FORMAT_VERSION}",
                header["version"]
            )));
        }
        let layout = header["layout"].as_i64().unwrap_or(-1);
        if layout != LAYOUT {
            return Err(reader.bad(format!(
                "it holds store layout {layout}, this build declares {LAYOUT}"
            )));
        }
        let summary = BackupSummary {
            backend: header["backend"].as_str().unwrap_or("").to_owned(),
            layout,
            horizon: header["horizon"].as_i64().unwrap_or(0),
            counts: Counts::new(),
        };
        Ok((reader, summary))
    }

    fn bad(&self, detail: impl Into<String>) -> crate::error::StoreError {
        BadBackupSnafu {
            path: &self.path,
            detail: format!("line {}: {}", self.number, detail.into()),
        }
        .build()
    }

    fn next_json(&mut self) -> Result<Option<Json>> {
        let Some(line) = self.lines.next() else {
            return Ok(None);
        };
        self.number += 1;
        let line = line.context(ReadFileSnafu { path: &self.path })?;
        serde_json::from_str(&line)
            .map(Some)
            .map_err(|e| self.bad(format!("not JSON: {e}")))
    }

    fn row(&mut self, line: &Json) -> Result<Row> {
        let name = line["table"].as_str().unwrap_or("");
        let Some(table) = Table::ALL.iter().copied().find(|t| t.def().name == name) else {
            return Err(self.bad(format!("no table {name:?} in this layout")));
        };
        let cells = line["values"].as_array().cloned().unwrap_or_default();
        let values = cells
            .iter()
            .map(value)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| self.bad("a value is neither null, an integer nor a text"))?;
        let row = Row::new(table, values).map_err(|e| self.bad(e.to_string()))?;
        *self.loaded.entry(name.to_owned()).or_default() += 1;
        Ok(row)
    }

    /// The next row; `None` after the trailer, which must be the last line.
    fn next_row(&mut self) -> Result<Option<Row>> {
        if self.trailer.is_some() {
            return match self.next_json()? {
                None => Ok(None),
                Some(_) => Err(self.bad("a line follows the trailer")),
            };
        }
        let Some(line) = self.next_json()? else {
            return Err(self.bad("the trailer is missing: the backup was cut short"));
        };
        if line["end"] == true {
            let counts = serde_json::from_value::<Counts>(line["counts"].clone())
                .map_err(|e| self.bad(format!("the trailer's counts: {e}")))?;
            self.trailer = Some(counts);
            return self.next_row();
        }
        self.row(&line).map(Some)
    }
}

impl Iterator for Reader {
    type Item = Result<Row>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_row().transpose()
    }
}

/// Restores the backup at `from` into a fresh SQLite database under `scratch` (a directory that
/// must not exist; it is removed afterwards) and checks it. The live database is not touched.
pub fn drill(from: &Path, scratch: &Path) -> Result<(BackupSummary, Report)> {
    std::fs::create_dir(scratch).context(WriteFileSnafu { path: scratch })?;
    let result = drill_in(from, scratch);
    let _ = std::fs::remove_dir_all(scratch);
    result
}

fn drill_in(from: &Path, scratch: &Path) -> Result<(BackupSummary, Report)> {
    let (mut reader, mut summary) = Reader::open(from)?;
    let db = SqliteDatabase::open(&scratch.join("drill.db"), Arc::new(SystemClock))?;
    db.load(&mut reader)?;
    let written = reader.trailer.clone().unwrap_or_default();
    let loaded = reader.loaded.clone();
    let db = Database::Sqlite(db);
    let mut report = integrity(&db)?;
    for (table, count) in &written {
        let read = loaded.get(table).copied().unwrap_or(0);
        if read != *count {
            report.problems.push(format!(
                "{table}: the trailer counts {count} rows, the backup holds {read}"
            ));
        }
        // The layout's own rows (the SQLite stamp counter) are made at open and replaced.
        let restored = report.counts.get(table).copied().unwrap_or(0);
        if restored != *count {
            report.problems.push(format!(
                "{table}: the backup holds {count} rows, the restored database {restored}"
            ));
        }
    }
    summary.counts = written;
    Ok((summary, report))
}

#[cfg(test)]
#[path = "maintenance.test.rs"]
mod tests;
