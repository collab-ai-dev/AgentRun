//! Store maintenance: a copy of the database read while it serves, its restore into an empty
//! database, the integrity check, and the drill that proves a backup restores.
//!
//! A backup is a logical copy read in one transaction (one snapshot), the same on both backends: a
//! header line, then each row of every table of the layout as one JSON line, table by table in
//! creation order (a referenced table first) and by key within a table, then a trailer with each
//! table's row count and the digest of every line before it. The file is one zstd stream. It is
//! written beside its name under a name of its own, put on disk and read again, and only then
//! takes its name, which nothing may hold yet: whatever fails, the backups that were there stay as
//! they were.
//!
//! A backup restores into either backend. The whole file is read and checked first, then one
//! transaction declares the layout, loads every row and gives the database a feed epoch of its
//! own, so a restore that fails leaves the database as empty as it was.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::backend::{Access, Clock, Database, Row, SystemClock, Tx, Value};
use crate::config::{self, BackendSettings};
use crate::error::{BadBackupSnafu, ReadFileSnafu, Result, StoreError, WriteFileSnafu};
use crate::logic::{anchors, disk_versions, handoffs};
use crate::schema::{LAYOUT, Table};

/// The first field of a backup's header.
pub const FORMAT: &str = "agentrun-store-backup";

/// The version of the backup format.
pub const FORMAT_VERSION: i64 = 2;

/// The rows one statement of a restore writes.
const LOAD_ROWS: usize = 1_000;

/// How hard a backup is compressed: its rows are text that repeats itself.
const COMPRESSION: i32 = 3;

/// What a backup of a directory is called: its start, the time it was taken, its end.
const PREFIX: &str = "agentrun-store-";
const SUFFIX: &str = ".backup.zst";

/// Row counts by table name.
pub type Counts = BTreeMap<String, u64>;

/// What a backup holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    /// The backend the backup was read from.
    pub backend: String,
    /// The store layout of the database.
    pub layout: i64,
    /// The feed epoch of the database.
    pub epoch: String,
    /// The horizon of the snapshot it was read in.
    pub horizon: i64,
    /// The database's time at the read, in Unix milliseconds.
    pub taken_ms: i64,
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

/// The tables of a backup: every table but the layout's own record, and the SQLite-only
/// bookkeeping only where both ends are SQLite.
fn backed_up(sqlite: bool) -> impl Iterator<Item = Table> {
    let holds = move |t: &Table| *t != Table::StoreLayout && (sqlite || !t.def().sqlite_only);
    Table::ALL.iter().copied().filter(holds)
}

fn is_sqlite(backend: &str) -> bool {
    backend == "sqlite"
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

/// The directory a file is in.
pub fn directory(of: &Path) -> &Path {
    match of.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// A file beside the backup it becomes, removed unless it took the backup's name.
struct Partial(PathBuf);

impl Partial {
    /// A new file of this process alone: two backups to one name never write one file.
    fn create(to: &Path) -> Result<(Partial, File)> {
        let mut name = OsString::from(to.as_os_str());
        name.push(format!(".{}.partial", uuid::Uuid::new_v4().simple()));
        let path = PathBuf::from(name);
        // The rows are the cell's own: only the account that took the copy reads it.
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        let file = options
            .open(&path)
            .context(WriteFileSnafu { path: &path })?;
        Ok((Partial(path), file))
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The lines of a backup as they are written: compressed, counted and digested.
struct Writer<'a> {
    path: &'a Path,
    out: zstd::Encoder<'static, BufWriter<File>>,
    digest: Sha256,
}

impl<'a> Writer<'a> {
    fn new(path: &'a Path, file: File) -> Result<Self> {
        let out = zstd::Encoder::new(BufWriter::new(file), COMPRESSION)
            .context(WriteFileSnafu { path })?;
        Ok(Writer {
            path,
            out,
            digest: Sha256::new(),
        })
    }

    fn line(&mut self, line: &Json) -> Result<()> {
        let mut text = line.to_string();
        text.push('\n');
        self.digest.update(&text);
        let written = self.out.write_all(text.as_bytes());
        written.context(WriteFileSnafu { path: self.path })
    }

    /// Writes the trailer and puts the file on disk.
    fn finish(mut self, counts: &Counts) -> Result<()> {
        let digest = hex::encode(self.digest.clone().finalize());
        self.line(&json!({ "end": true, "counts": counts, "sha256": digest }))?;
        let path = self.path;
        let whole = self.out.finish().and_then(|out| {
            let file = out.into_inner().map_err(|e| e.into_error())?;
            // A backup is published: it is on disk before it takes its name.
            #[allow(clippy::disallowed_methods)]
            file.sync_all()
        });
        whole.context(WriteFileSnafu { path })
    }
}

/// Writes a consistent backup of `db` to `to`, a name nothing holds. The database serves
/// meanwhile, and no writer waits for it.
pub fn backup(db: &Database, to: &Path) -> Result<BackupSummary> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into()).context(WriteFileSnafu { path: to });
    }
    let (partial, file) = Partial::create(to)?;
    let backend = db.backend();
    let mut file = Some(file);
    let mut taken = None;
    db.transaction(Access::Read, &mut |tx: &mut dyn Tx| {
        // The body of a maintenance read runs once: nothing runs it again.
        let Some(file) = file.take() else {
            return Err(std::io::ErrorKind::Other.into()).context(WriteFileSnafu { path: to });
        };
        let mut writer = Writer::new(&partial.0, file)?;
        let horizon = tx.horizon()?;
        let mut summary = BackupSummary {
            backend: backend.to_owned(),
            layout: LAYOUT,
            epoch: horizon.epoch,
            horizon: horizon.stamp,
            taken_ms: tx.now_ms()?,
            counts: Counts::new(),
        };
        writer.line(&json!({
            "format": FORMAT,
            "version": FORMAT_VERSION,
            "layout": summary.layout,
            "backend": summary.backend,
            "taken_ms": summary.taken_ms,
            "epoch": summary.epoch,
            "horizon": summary.horizon,
        }))?;
        for table in backed_up(is_sqlite(backend)) {
            let name = table.def().name;
            let mut count = 0;
            tx.each(table, &mut |row| {
                count += 1;
                let values: Vec<Json> = row.values().iter().map(cell).collect();
                writer.line(&json!({ "table": name, "values": values }))
            })?;
            summary.counts.insert(name.to_owned(), count);
        }
        writer.finish(&summary.counts)?;
        taken = Some(summary);
        Ok(())
    })?;
    let read = verify(&partial.0)?;
    // The name is taken by a link, which another backup's name refuses; then the directory holds
    // it for good.
    std::fs::hard_link(&partial.0, to).context(WriteFileSnafu { path: to })?;
    let held = File::open(directory(to));
    #[allow(clippy::disallowed_methods)]
    let synced = held.and_then(|directory| directory.sync_all());
    synced.context(WriteFileSnafu { path: to })?;
    match taken {
        Some(taken) if taken == read => Ok(taken),
        _ => Err(bad(to, "the file does not read as it was written")),
    }
}

/// The name of a backup taken at `ms` in `directory`: names sort by the time.
pub fn dated(directory: &Path, ms: i64) -> PathBuf {
    let at = jiff::Timestamp::from_millisecond(ms).unwrap_or_default();
    directory.join(format!(
        "{PREFIX}{}{SUFFIX}",
        at.strftime("%Y%m%dT%H%M%S%3fZ")
    ))
}

/// The backups of `directory` that [`dated`] named, the oldest first.
pub fn dated_in(directory: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(directory).context(ReadFileSnafu { path: directory })? {
        let entry = entry.context(ReadFileSnafu { path: directory })?;
        let name = entry.file_name();
        let named = name.to_str().and_then(|name| name.strip_prefix(PREFIX));
        if named.is_some_and(|name| name.ends_with(SUFFIX)) {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// Removes the oldest backups of `directory` beyond the newest `keep`. Only files a dated backup
/// named are looked at. Answers what was removed.
pub fn keep_newest(directory: &Path, keep: usize) -> Result<Vec<PathBuf>> {
    let mut old = dated_in(directory)?;
    old.truncate(old.len().saturating_sub(keep.max(1)));
    for path in &old {
        std::fs::remove_file(path).context(WriteFileSnafu { path })?;
    }
    Ok(old)
}

/// Every table's row count, read in one snapshot.
fn counts(tx: &mut dyn Tx, sqlite: bool) -> Result<Counts> {
    let mut out = Counts::new();
    for table in backed_up(sqlite) {
        let count = u64::try_from(tx.count(table, &[])?).unwrap_or(0);
        out.insert(table.def().name.to_owned(), count);
    }
    Ok(out)
}

/// Checks an open database: it opened at this build's layout (an open refuses another), the
/// backend's own storage checks pass, its rows are of its own history, and every table reads in
/// one snapshot.
pub fn integrity(db: &Database) -> Result<Report> {
    let mut problems = db.storage_problems()?;
    if let Err(ahead) = db.check_stamps() {
        problems.push(ahead.to_string());
    }
    let mut counted = Counts::new();
    let mut unread = Vec::new();
    db.transaction(Access::Read, &mut |tx: &mut dyn Tx| {
        counted = counts(tx, is_sqlite(db.backend()))?;
        unread = unreadable(tx)?;
        Ok(())
    })?;
    problems.append(&mut unread);
    Ok(Report {
        counts: counted,
        problems,
    })
}

/// The most problems of one table a report names.
const NAMED: usize = 100;

/// The rows whose document is another one than its columns say, or that no transition writes.
fn unreadable(tx: &mut dyn Tx) -> Result<Vec<String>> {
    let mut found = Vec::new();
    let mut check = |table: Table, read: &dyn Fn(&Row) -> Result<()>| {
        let mut named = 0;
        tx.each(table, &mut |row| {
            if let Err(error) = read(row)
                && named < NAMED
            {
                named += 1;
                found.push(format!("{} {:?}: {error}", table.def().name, row.key()));
            }
            Ok(())
        })
    };
    check(Table::Anchors, &|row| anchors::of_row(row).map(drop))?;
    check(Table::Handoffs, &|row| handoffs::of_row(row).map(drop))?;
    found.append(&mut disk_versions::miscounted(tx)?);
    Ok(found)
}

fn bad(path: &Path, detail: impl Into<String>) -> StoreError {
    BadBackupSnafu {
        path,
        detail: detail.into(),
    }
    .build()
}

/// A backup read line by line.
struct Reader {
    path: PathBuf,
    lines: Box<dyn BufRead>,
    line: String,
    number: u64,
    digest: Sha256,
    loaded: Counts,
    /// What the trailer says, once it was read.
    trailer: Option<Counts>,
}

/// The longest line a backup holds; a file with a longer one is something else.
const LINE_MAX: u64 = 64 << 20;

impl Reader {
    fn open(path: &Path) -> Result<(Reader, BackupSummary)> {
        let file = File::open(path).context(ReadFileSnafu { path })?;
        let stream = zstd::Decoder::new(file).context(ReadFileSnafu { path })?;
        let mut reader = Reader {
            path: path.to_owned(),
            lines: Box::new(BufReader::with_capacity(1 << 20, stream)),
            line: String::new(),
            number: 0,
            digest: Sha256::new(),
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
        let text = |name: &str| header[name].as_str().unwrap_or("").to_owned();
        let summary = BackupSummary {
            backend: text("backend"),
            layout,
            epoch: text("epoch"),
            horizon: header["horizon"].as_i64().unwrap_or(0),
            taken_ms: header["taken_ms"].as_i64().unwrap_or(0),
            counts: Counts::new(),
        };
        Ok((reader, summary))
    }

    fn bad(&self, detail: impl Into<String>) -> StoreError {
        bad(
            &self.path,
            format!("line {}: {}", self.number, detail.into()),
        )
    }

    /// The next line, which stays out of the digest until the caller adds it.
    fn next_json(&mut self) -> Result<Option<Json>> {
        self.digest.update(&self.line);
        self.line.clear();
        self.number += 1;
        let read = (&mut self.lines).take(LINE_MAX).read_line(&mut self.line);
        // The stream checks itself: what it cannot unpack is a broken file, not a broken disk.
        let read = read.map_err(|error| self.bad(format!("it does not unpack: {error}")))?;
        if read == 0 {
            return Ok(None);
        }
        serde_json::from_str(&self.line)
            .map(Some)
            .map_err(|e| self.bad(format!("not JSON: {e}")))
    }

    fn row(&mut self, line: &Json) -> Result<Row> {
        let name = line["table"].as_str().unwrap_or("");
        let Some(table) = Table::ALL.iter().copied().find(|t| t.def().name == name) else {
            return Err(self.bad(format!("no table {name:?} in this layout")));
        };
        let values = line["values"].as_array().map(Vec::as_slice);
        let values = values.unwrap_or_default().iter().map(value);
        let values = values
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| self.bad("a value is neither null, an integer nor a text"))?;
        let row = Row::new(table, values).map_err(|e| self.bad(e.to_string()))?;
        *self.loaded.entry(name.to_owned()).or_default() += 1;
        Ok(row)
    }

    /// The next row; `None` after the trailer, which must be the last line and agree with every
    /// line before it.
    fn next_row(&mut self) -> Result<Option<Row>> {
        let Some(line) = self.next_json()? else {
            return Err(self.bad("the trailer is missing: the backup was cut short"));
        };
        if line["end"] != true {
            return self.row(&line).map(Some);
        }
        let digest = hex::encode(self.digest.clone().finalize());
        if line["sha256"] != digest {
            return Err(self.bad("the lines are not those the trailer was written after"));
        }
        let counts = serde_json::from_value::<Counts>(line["counts"].clone())
            .map_err(|e| self.bad(format!("the trailer's counts: {e}")))?;
        for (table, count) in &counts {
            let read = self.loaded.get(table).copied().unwrap_or(0);
            if read != *count {
                return Err(self.bad(format!(
                    "the trailer counts {count} rows of {table}, the backup holds {read}"
                )));
            }
        }
        if self.loaded.keys().any(|table| !counts.contains_key(table)) {
            return Err(self.bad("the trailer leaves out a table"));
        }
        if self.next_json()?.is_some() {
            return Err(self.bad("a line follows the trailer"));
        }
        self.trailer = Some(counts);
        Ok(None)
    }
}

/// Reads a whole backup and checks it against its trailer.
pub fn verify(path: &Path) -> Result<BackupSummary> {
    let (mut reader, mut summary) = Reader::open(path)?;
    while reader.next_row()?.is_some() {}
    summary.counts = reader.trailer.unwrap_or_default();
    Ok(summary)
}

/// Restores the backup at `from` into the database of `settings`, which holds no table yet, and
/// gives it a feed epoch of its own. Every reader of a feed then starts over, those that followed
/// the database that was lost included. The file is checked whole before anything is written, and
/// the restore is one transaction.
pub fn restore(
    from: &Path,
    settings: &BackendSettings,
    clock: Arc<dyn Clock>,
) -> Result<BackupSummary> {
    let summary = verify(from)?;
    let sqlite = settings.is_sqlite();
    config::fill(settings, clock, &mut |tx: &mut dyn Tx| {
        let (mut reader, _) = Reader::open(from)?;
        let mut held: Vec<Row> = Vec::with_capacity(LOAD_ROWS);
        loop {
            let row = reader.next_row()?;
            let ends = match (&row, held.first()) {
                (None, _) => true,
                (Some(row), Some(first)) => row.table() != first.table() || held.len() >= LOAD_ROWS,
                (Some(_), None) => false,
            };
            if ends && let Some(first) = held.first() {
                let table = first.table();
                if sqlite || !table.def().sqlite_only {
                    tx.load(table, &held)?;
                }
                held.clear();
            }
            match row {
                Some(row) => held.push(row),
                None => break,
            }
        }
        let loaded = counts(tx, sqlite)?;
        for (table, written) in &summary.counts {
            // A backup of SQLite holds a table of bookkeeping that PostgreSQL has not.
            if let Some(count) = loaded.get(table).filter(|count| *count != written) {
                let what = format!("{table}: it holds {written} rows, the database now {count}");
                return Err(bad(from, what));
            }
        }
        tx.new_epoch()?;
        Ok(())
    })?;
    Ok(summary)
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
    let settings = BackendSettings::Sqlite {
        path: scratch.join("drill.db"),
    };
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let summary = restore(from, &settings, Arc::clone(&clock))?;
    let report = integrity(&config::open(&settings, clock)?)?;
    Ok((summary, report))
}

#[cfg(test)]
#[path = "maintenance.test.rs"]
mod tests;
