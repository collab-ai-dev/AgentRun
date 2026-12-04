//! `agentrun-store-maintenance`: the control store's maintenance, run by a timer or a scheduled
//! job beside the store's replicas.
//!
//! | Command | What it does |
//! |---|---|
//! | `backup --to FILE` | An online, consistent logical copy of the database, read in one snapshot |
//! | `integrity` | The database opens at this build's layout, the backend's storage checks pass, every table reads |
//! | `drill --from FILE` | Restores a backup into a scratch SQLite database of its own and checks it; the live database is not touched |
//!
//! The database is named by the same flags as `agentrun-store`. `--check` checks the flags and the
//! files they name and exits without opening the database. Each command prints one JSON line and
//! exits 0 when it found no problem, 1 otherwise.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use agentrun_cp_store::backend::{Database, SystemClock};
use agentrun_cp_store::config::{self, DatabaseFlags};
use agentrun_cp_store::maintenance;
use clap::{Parser, Subcommand};
use serde_json::json;

/// The control store's maintenance: online backups, the integrity check and the restore drill.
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
    /// Writes an online, consistent backup of the database to a file.
    Backup {
        /// The backup file; written beside its name, and named only once it is on disk.
        #[arg(long)]
        to: PathBuf,
    },
    /// Checks the database: its layout, its storage and every table readable.
    Integrity,
    /// Restores a backup into a scratch database of its own and checks it.
    Drill {
        /// The backup file.
        #[arg(long)]
        from: PathBuf,
        /// Where the scratch database is made (a fresh directory under it, removed afterwards).
        #[arg(long)]
        scratch: Option<PathBuf>,
    },
}

fn open(flags: &DatabaseFlags) -> Result<Database, String> {
    let settings = flags.settings(1, 1).map_err(|e| e.to_string())?;
    config::open(&settings, Arc::new(SystemClock))
        .map_err(|e| format!("cannot open the database: {e}"))
}

fn scratch_dir(base: Option<&Path>) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    base.map_or_else(std::env::temp_dir, Path::to_path_buf)
        .join(format!(
            "agentrun-store-drill-{}-{nanos}",
            std::process::id()
        ))
}

/// Checks what a command needs without opening the database.
fn check(flags: &Flags) -> Result<(), String> {
    match &flags.command {
        Command::Backup { to } => {
            flags.database.settings(1, 1).map_err(|e| e.to_string())?;
            let parent = to
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            if !parent.is_dir() {
                return Err(format!("{} is not a directory", parent.display()));
            }
        }
        Command::Integrity => {
            flags.database.settings(1, 1).map_err(|e| e.to_string())?;
        }
        Command::Drill { from, scratch } => {
            std::fs::metadata(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
            if let Some(scratch) = scratch.as_deref().filter(|s| !s.is_dir()) {
                return Err(format!("{} is not a directory", scratch.display()));
            }
        }
    }
    Ok(())
}

fn run(flags: &Flags) -> Result<bool, String> {
    match &flags.command {
        Command::Backup { to } => {
            let db = open(&flags.database)?;
            let summary = maintenance::backup(&db, to).map_err(|e| e.to_string())?;
            println!(
                "{}",
                json!({
                    "command": "backup",
                    "to": to,
                    "backend": summary.backend,
                    "layout": summary.layout,
                    "horizon": summary.horizon,
                    "rows": summary.rows(),
                    "counts": summary.counts,
                })
            );
            Ok(true)
        }
        Command::Integrity => {
            let db = open(&flags.database)?;
            let report = maintenance::integrity(&db).map_err(|e| e.to_string())?;
            println!(
                "{}",
                json!({
                    "command": "integrity",
                    "backend": db.backend(),
                    "passed": report.problems.is_empty(),
                    "problems": report.problems,
                    "counts": report.counts,
                })
            );
            Ok(report.problems.is_empty())
        }
        Command::Drill { from, scratch } => {
            let scratch = scratch_dir(scratch.as_deref());
            let (summary, report) =
                maintenance::drill(from, &scratch).map_err(|e| e.to_string())?;
            println!(
                "{}",
                json!({
                    "command": "drill",
                    "from": from,
                    "backend": summary.backend,
                    "rows": summary.rows(),
                    "passed": report.problems.is_empty(),
                    "problems": report.problems,
                    "counts": report.counts,
                })
            );
            Ok(report.problems.is_empty())
        }
    }
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    if flags.check {
        return match check(&flags) {
            Ok(()) => {
                println!("agentrun-store-maintenance: valid");
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("agentrun-store-maintenance: {message}");
                ExitCode::FAILURE
            }
        };
    }
    match run(&flags) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("agentrun-store-maintenance: {message}");
            ExitCode::FAILURE
        }
    }
}
