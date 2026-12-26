//! `agentrun-store-maintenance`: the control store's maintenance, run by a timer or a scheduled
//! job beside the store's replicas, and by an operator who puts a store back.
//!
//! | Command | What it does |
//! |---|---|
//! | `backup --to FILE`, `backup --into DIR` | An online, consistent logical copy of the database, read in one snapshot; into a directory under a name of its time, where `--keep N` removes the oldest |
//! | `integrity` | The database holds this build's layout, the backend's storage checks pass, its rows are of its history, every table reads |
//! | `drill` | Restores a backup into a scratch SQLite database of its own and checks it; the live database is not touched |
//! | `restore --from FILE` | Loads a backup into a database that holds no table, and starts a new feed epoch |
//! | `new-epoch` | Starts a new feed epoch, after the database's own recovery put it back to an earlier time |
//!
//! The database is named by the same flags as `agentrun-store`. Only `restore` makes a layout: the
//! others refuse a database that holds none. `--check` checks the flags and the files they name and
//! exits without opening the database. Each command prints one JSON line and exits 0 when it found
//! no problem, 1 otherwise.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use agentrun_cp_store::backend::{Access, Database, Purpose, SystemClock};
use agentrun_cp_store::config::{self, DatabaseFlags};
use agentrun_cp_store::maintenance::{self, BackupSummary};
use agentrun_metrics::{Descriptor, Gauge, Registry, write_snapshot};
use clap::{Args, Parser, Subcommand};
use serde_json::{Value, json};

/// The control store's maintenance: online backups, the integrity check, the restore drill and the
/// restore.
#[derive(Debug, Parser)]
#[command(name = "agentrun-store-maintenance", version)]
struct Flags {
    /// The database.
    #[command(flatten)]
    database: DatabaseFlags,
    /// Checks the flags and the files they name, then exits without opening the database.
    #[arg(long)]
    check: bool,
    /// What to do.
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Writes an online, consistent backup of the database to a file that does not exist yet.
    Backup {
        /// Where it goes.
        #[command(flatten)]
        destination: Destination,
        /// How many backups of `--into` are kept, this one included. All of them without it.
        #[arg(long, requires = "into", value_parser = clap::value_parser!(u32).range(1..))]
        keep: Option<u32>,
        /// A file this backup's time, rows and bytes are written to as Prometheus metrics, for a
        /// collector of text files.
        #[arg(long)]
        metrics_file: Option<PathBuf>,
    },
    /// Checks the database: its layout, its storage, its history and every table readable.
    Integrity,
    /// Restores a backup into a scratch database of its own and checks it.
    Drill {
        /// Which backup.
        #[command(flatten)]
        source: Source,
        /// Where the scratch database is made (a fresh directory under it, removed afterwards).
        #[arg(long)]
        scratch: Option<PathBuf>,
    },
    /// Loads a backup into the database the flags name, which must hold no table.
    Restore {
        /// The backup file.
        #[arg(long)]
        from: PathBuf,
    },
    /// Starts a new feed epoch: every process that follows a feed of the store reads it again from
    /// the beginning. Run it after the database went back to an earlier time.
    NewEpoch,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Destination {
    /// The backup file; it takes this name only once it is on disk and was read again.
    #[arg(long)]
    to: Option<PathBuf>,
    /// A directory the backup is written into, under a name of its time.
    #[arg(long)]
    into: Option<PathBuf>,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Source {
    /// The backup file.
    #[arg(long)]
    from: Option<PathBuf>,
    /// The newest backup of a directory that `backup --into` writes to.
    #[arg(long)]
    newest_in: Option<PathBuf>,
}

type Outcome<T> = Result<T, String>;

fn said<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

impl Source {
    fn file(&self) -> Outcome<PathBuf> {
        match (&self.from, &self.newest_in) {
            (Some(from), _) => Ok(from.clone()),
            (None, Some(directory)) => maintenance::dated_in(directory)
                .map_err(said)?
                .pop()
                .ok_or_else(|| format!("{} holds no backup", directory.display())),
            (None, None) => Err("name a backup".to_owned()),
        }
    }
}

fn open(flags: &DatabaseFlags, purpose: Purpose) -> Outcome<Database> {
    let settings = flags.settings(1, 1).map_err(said)?;
    config::open_for(&settings, Arc::new(SystemClock), purpose)
        .map_err(|e| format!("cannot open the database: {e}"))
}

fn now() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn scratch_dir(base: Option<&Path>) -> PathBuf {
    let base = base.map_or_else(std::env::temp_dir, Path::to_path_buf);
    let name = format!(
        "agentrun-store-drill-{}-{}",
        std::process::id(),
        now().as_nanos()
    );
    base.join(name)
}

fn is_directory(path: &Path) -> Outcome<()> {
    if path.is_dir() {
        return Ok(());
    }
    Err(format!("{} is not a directory", path.display()))
}

/// Checks what a command needs without opening the database.
fn check(flags: &Flags) -> Outcome<()> {
    let database = || flags.database.settings(1, 1).map(drop).map_err(said);
    let readable = |file: &Path| match std::fs::metadata(file) {
        Ok(_) => Ok(()),
        Err(error) => Err(format!("cannot read {}: {error}", file.display())),
    };
    match &flags.command {
        Command::Backup { destination, .. } => {
            database()?;
            is_directory(match (&destination.into, &destination.to) {
                (Some(into), _) => into,
                (None, Some(to)) => maintenance::directory(to),
                (None, None) => return Err("name where the backup goes".to_owned()),
            })
        }
        Command::Integrity | Command::NewEpoch => database(),
        Command::Restore { from } => {
            database()?;
            readable(from)
        }
        Command::Drill { source, scratch } => {
            readable(&source.file()?)?;
            scratch.as_deref().map_or(Ok(()), is_directory)
        }
    }
}

fn facts(command: &str, summary: &BackupSummary) -> Value {
    json!({
        "command": command,
        "backend": summary.backend,
        "layout": summary.layout,
        "epoch": summary.epoch,
        "horizon": summary.horizon,
        "taken_ms": summary.taken_ms,
        "rows": summary.rows(),
        "counts": summary.counts,
    })
}

static LAST_SUCCESS: Gauge = Gauge::new(Descriptor::new(
    "agentrun_control_store_backup_last_success_seconds",
    "When the last backup of the store was taken, in Unix seconds.",
));
static ROWS: Gauge = Gauge::new(Descriptor::new(
    "agentrun_control_store_backup_rows",
    "The rows the last backup of the store holds.",
));
static BYTES: Gauge = Gauge::new(Descriptor::new(
    "agentrun_control_store_backup_bytes",
    "The bytes of the last backup of the store.",
));

/// Replaces `path` with this backup's facts. A reader of the file sees the old ones or the new.
fn write_metrics(
    path: &Path,
    summary: &BackupSummary,
    bytes: u64,
) -> std::result::Result<(), agentrun_metrics::Error> {
    LAST_SUCCESS.set(summary.taken_ms / 1000);
    ROWS.set(i64::try_from(summary.rows()).unwrap_or(i64::MAX));
    BYTES.set(i64::try_from(bytes).unwrap_or(i64::MAX));
    let registry = Registry::new();
    for family in [&LAST_SUCCESS, &ROWS, &BYTES] {
        registry.register(family);
    }
    write_snapshot(&registry, path)
}

fn run(flags: &Flags) -> Outcome<bool> {
    let (facts, sound) = match &flags.command {
        Command::Backup {
            destination,
            keep,
            metrics_file,
        } => {
            let db = open(&flags.database, Purpose::Read)?;
            let to = match (&destination.to, &destination.into) {
                (Some(to), _) => to.clone(),
                (None, Some(into)) => {
                    let ms = i64::try_from(now().as_millis()).unwrap_or(i64::MAX);
                    maintenance::dated(into, ms)
                }
                (None, None) => return Err("name where the backup goes".to_owned()),
            };
            let summary = maintenance::backup(&db, &to).map_err(said)?;
            let bytes = std::fs::metadata(&to).map_err(said)?.len();
            let removed = match (&destination.into, keep) {
                (Some(into), Some(keep)) => {
                    let keep = usize::try_from(*keep).unwrap_or(usize::MAX);
                    maintenance::keep_newest(into, keep).map_err(said)?
                }
                _ => Vec::new(),
            };
            if let Some(path) = metrics_file {
                write_metrics(path, &summary, bytes)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            }
            let mut facts = facts("backup", &summary);
            facts["to"] = json!(to);
            facts["bytes"] = json!(bytes);
            facts["removed"] = json!(removed);
            (facts, true)
        }
        Command::Integrity => {
            let db = open(&flags.database, Purpose::Read)?;
            let report = maintenance::integrity(&db).map_err(said)?;
            let sound = report.problems.is_empty();
            let facts = json!({
                "command": "integrity",
                "backend": db.backend(),
                "passed": sound,
                "problems": report.problems,
                "counts": report.counts,
            });
            (facts, sound)
        }
        Command::Drill { source, scratch } => {
            let from = source.file()?;
            let scratch = scratch_dir(scratch.as_deref());
            let (summary, report) = maintenance::drill(&from, &scratch).map_err(said)?;
            let sound = report.problems.is_empty();
            let mut facts = facts("drill", &summary);
            facts["from"] = json!(from);
            facts["passed"] = json!(sound);
            facts["problems"] = json!(report.problems);
            (facts, sound)
        }
        Command::Restore { from } => {
            let settings = flags.database.settings(1, 1).map_err(said)?;
            let clock = Arc::new(SystemClock);
            let summary = maintenance::restore(from, &settings, clock).map_err(said)?;
            let mut facts = facts("restore", &summary);
            facts["from"] = json!(from);
            (facts, true)
        }
        Command::NewEpoch => {
            let db = open(&flags.database, Purpose::Repair)?;
            let mut epoch = String::new();
            db.transaction(Access::Write, &mut |tx| {
                epoch = tx.new_epoch()?;
                Ok(())
            })
            .map_err(said)?;
            (json!({ "command": "new-epoch", "epoch": epoch }), true)
        }
    };
    println!("{facts}");
    Ok(sound)
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let done = if flags.check {
        check(&flags).map(|()| {
            println!("agentrun-store-maintenance: valid");
            true
        })
    } else {
        run(&flags)
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("agentrun-store-maintenance: {message}");
            ExitCode::FAILURE
        }
    }
}
