//! The databases a run measures: a SQLite file, or a PostgreSQL server that the bench starts for
//! itself and stops at its end. Each is new for each run, and durable as production runs it.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use agentrun_cp_store::backend::postgres::{PostgresSettings, Transport};
use agentrun_cp_store::backend::{Database, SystemClock};
use agentrun_cp_store::config::{BackendKind, BackendSettings, open, read_secret};
use clap::Args;
use snafu::ResultExt;
use tempfile::TempDir;

use crate::error::{IoSnafu, Result, ToolSnafu, part, refuse};

/// Which database a run measures.
#[derive(Clone, Debug, Args)]
pub(crate) struct DatabaseArgs {
    /// The database backend.
    #[arg(long, value_enum)]
    pub(crate) backend: BackendKind,
    /// Where the SQLite file, or the data of a PostgreSQL server the bench starts, lives while the
    /// run lasts: the disk that is measured. The host's directory for temporary files without it.
    #[arg(long, value_name = "DIR")]
    pub(crate) dir: Option<PathBuf>,
    /// The directory of `initdb` and `pg_ctl`: the bench starts a server of its own on loopback,
    /// with the server's own settings of durability.
    #[arg(long, value_name = "DIR", conflicts_with = "postgres_url_file")]
    pub(crate) postgres_bin: Option<PathBuf>,
    /// A file, readable only by its owner, with the connection string of a server that runs
    /// already, reached over loopback in cleartext. The run leaves the schema it made there.
    #[arg(long, value_name = "FILE")]
    pub(crate) postgres_url_file: Option<PathBuf>,
}

/// What holds the run's database: dropping it stops the server and removes the files.
#[derive(Debug)]
pub(crate) struct Held {
    server: Option<Server>,
    _dir: TempDir,
    /// The schema left behind on a server that is not the bench's own.
    pub(crate) schema: Option<String>,
}

#[derive(Debug)]
struct Server {
    pg_ctl: PathBuf,
    data: PathBuf,
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            let _ = Command::new(&server.pg_ctl)
                .arg("-D")
                .arg(&server.data)
                .args(["-m", "immediate", "-w", "stop"])
                .output();
        }
    }
}

/// Runs a tool of the server to its end.
fn tool(command: &mut Command, what: &str) -> Result<()> {
    let output = command.output().context(IoSnafu {
        what: "starting a tool of PostgreSQL",
    })?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    ToolSnafu { what, said }.fail()
}

/// Starts a server on a free port of loopback, with one user that needs no password there.
fn start(bin: &Path, dir: &Path, connections: usize) -> Result<(Server, String)> {
    let data = dir.join("data");
    tool(
        Command::new(bin.join("initdb")).arg("-D").arg(&data).args([
            "-U",
            "agentrun",
            "-A",
            "trust",
            "-E",
            "UTF8",
            "--locale=C",
        ]),
        "initdb",
    )?;
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .context(IoSnafu {
            what: "looking for a free port",
        })?
        .port();
    let server = Server {
        pg_ctl: bin.join("pg_ctl"),
        data,
    };
    let options =
        format!("-p {port} -k '' -c listen_addresses=127.0.0.1 -c max_connections={connections}");
    // The answer of `pg_ctl` goes to a file: the server keeps the descriptors it is started with,
    // and a pipe to this process would never end.
    tool(
        Command::new(&server.pg_ctl)
            .arg("-D")
            .arg(&server.data)
            .arg("-l")
            .arg(dir.join("server.log"))
            .args(["-o", &options, "-w", "start"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()),
        "pg_ctl start",
    )?;
    let url = format!("postgresql://agentrun@127.0.0.1:{port}/postgres");
    Ok((server, url))
}

/// Opens a new database for a store of `call_threads`. It blocks: the PostgreSQL client may not be
/// used on a thread of an async runtime.
pub(crate) fn fresh(args: &DatabaseArgs, call_threads: usize) -> Result<(Database, Held)> {
    let dir = match &args.dir {
        Some(dir) => TempDir::with_prefix_in("agentrun-bench-", dir),
        None => TempDir::with_prefix("agentrun-bench-"),
    }
    .context(IoSnafu {
        what: "making a directory for the database",
    })?;
    let mut held = Held {
        server: None,
        _dir: dir,
        schema: None,
    };
    let settings = match args.backend {
        BackendKind::Sqlite => BackendSettings::Sqlite {
            path: held._dir.path().join("store.db"),
        },
        BackendKind::Postgres => {
            let schema = format!("agentrun_bench_{}", std::process::id());
            let url = match (&args.postgres_bin, &args.postgres_url_file) {
                (Some(bin), _) => {
                    let (server, url) = start(bin, held._dir.path(), call_threads + 20)?;
                    held.server = Some(server);
                    url
                }
                (None, Some(file)) => {
                    held.schema = Some(schema.clone());
                    read_secret(file).map_err(part("reading the connection string"))?
                }
                (None, None) => {
                    return refuse(
                        "--backend postgres needs --postgres-bin or --postgres-url-file",
                    );
                }
            };
            BackendSettings::Postgres(PostgresSettings {
                url,
                transport: Transport::LoopbackCleartext,
                schema,
                call_threads,
                replicas: 1,
                reserve_connections: 0,
            })
        }
    };
    let database = open(&settings, Arc::new(SystemClock)).map_err(part("opening the database"))?;
    Ok((database, held))
}
