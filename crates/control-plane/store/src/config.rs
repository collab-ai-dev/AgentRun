//! Opening a database: the backend, where it is, and the secrets read from files only their owner
//! can read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_metrics::ExportSettings;
use agentrun_telemetry::{DEFAULT_PERIODIC_INTERVAL_SECS, ExportSection, PeriodicSection};
use snafu::ResultExt;

use crate::backend::postgres::{PostgresDatabase, PostgresSettings, Transport};
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Clock, Database, Purpose, Tx};
use crate::error::{ConfigSnafu, Result, SecretFileSnafu};

/// A database backend, as a flag names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum BackendKind {
    /// A SQLite file.
    Sqlite,
    /// A PostgreSQL database.
    Postgres,
}

/// How the store reaches PostgreSQL, as a flag names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum TransportKind {
    /// TLS checked against a CA file.
    Tls,
    /// Cleartext to a loopback host only.
    LoopbackCleartext,
    /// Cleartext to a proxy that carries TLS for the store.
    TrustedProxy,
}

/// The flags that name the database, shared by the store and its maintenance tool.
#[derive(Clone, Debug, clap::Args)]
pub struct DatabaseFlags {
    /// The database backend.
    #[arg(long, value_enum)]
    pub backend: Option<BackendKind>,
    /// The SQLite database file.
    #[arg(long)]
    pub sqlite_path: Option<PathBuf>,
    /// A file, readable only by its owner, that holds the PostgreSQL connection string.
    #[arg(long)]
    pub postgres_url_file: Option<PathBuf>,
    /// How the store reaches PostgreSQL [default: tls].
    #[arg(long, value_enum)]
    pub postgres_transport: Option<TransportKind>,
    /// The CA file a `tls` transport checks the server against.
    #[arg(long)]
    pub postgres_ca_file: Option<PathBuf>,
    /// The schema the store's tables live in [default: agentrun].
    #[arg(long)]
    pub postgres_schema: Option<String>,
    /// The connections of the PostgreSQL server that its other users need [default: 0].
    #[arg(long)]
    pub reserve_connections: Option<usize>,
}

impl DatabaseFlags {
    /// The first flag given that the backend named does not take: half of the flags would be
    /// ignored, and a mistyped backend would run a cell on a local file.
    fn foreign(&self) -> Option<&'static str> {
        let postgres = [
            ("--postgres-url-file", self.postgres_url_file.is_some()),
            ("--postgres-transport", self.postgres_transport.is_some()),
            ("--postgres-ca-file", self.postgres_ca_file.is_some()),
            ("--postgres-schema", self.postgres_schema.is_some()),
            ("--reserve-connections", self.reserve_connections.is_some()),
        ];
        let sqlite = [("--sqlite-path", self.sqlite_path.is_some())];
        let mut foreign = match self.backend? {
            BackendKind::Sqlite => postgres.iter(),
            BackendKind::Postgres => sqlite.iter(),
        };
        foreign.find(|(_, given)| *given).map(|(flag, _)| *flag)
    }

    /// The backend settings the flags name, the connection string read from its file.
    pub fn settings(&self, call_threads: usize, replicas: usize) -> Result<BackendSettings> {
        let refuse = |reason: &str| ConfigSnafu { reason }.fail();
        if let Some(flag) = self.foreign() {
            return refuse(&format!("{flag} is of the other --backend"));
        }
        match self.backend {
            None => refuse("--backend is required"),
            Some(BackendKind::Sqlite) => match &self.sqlite_path {
                Some(path) => Ok(BackendSettings::Sqlite { path: path.clone() }),
                None => refuse("--sqlite-path is required with --backend sqlite"),
            },
            Some(BackendKind::Postgres) => {
                let Some(url_file) = &self.postgres_url_file else {
                    return refuse("--postgres-url-file is required with --backend postgres");
                };
                let url = read_secret(url_file)?;
                let transport = match self.postgres_transport.unwrap_or(TransportKind::Tls) {
                    TransportKind::Tls => match &self.postgres_ca_file {
                        Some(ca_file) => Transport::Tls {
                            ca_file: ca_file.clone(),
                        },
                        None => {
                            return refuse("--postgres-ca-file is required with the tls transport");
                        }
                    },
                    TransportKind::LoopbackCleartext => Transport::LoopbackCleartext,
                    TransportKind::TrustedProxy => Transport::TrustedProxy,
                };
                Ok(BackendSettings::Postgres(PostgresSettings {
                    url,
                    transport,
                    schema: self
                        .postgres_schema
                        .clone()
                        .unwrap_or_else(|| "agentrun".to_owned()),
                    call_threads,
                    replicas,
                    reserve_connections: self.reserve_connections.unwrap_or(0),
                }))
            }
        }
    }
}

/// The flags that name the files the store writes its metrics to.
#[derive(Clone, Debug, clap::Args)]
pub struct MetricsFlags {
    /// A file the metrics are written to at exit.
    #[arg(long)]
    pub metrics_exit_file: Option<PathBuf>,
    /// A file the metrics are written to every interval.
    #[arg(long)]
    pub metrics_file: Option<PathBuf>,
    /// The periodic metrics file's interval.
    #[arg(long, default_value_t = DEFAULT_PERIODIC_INTERVAL_SECS)]
    pub metrics_file_interval_secs: u64,
}

impl MetricsFlags {
    /// The export the flags ask, checked; none where they name no file.
    pub fn export(&self) -> Result<Option<ExportSettings>> {
        let section = ExportSection {
            exit_file: self.metrics_exit_file.clone(),
            periodic: self.metrics_file.clone().map(|file| PeriodicSection {
                file,
                interval_secs: self.metrics_file_interval_secs,
            }),
            ..ExportSection::default()
        };
        section.settings().map_err(|error| {
            ConfigSnafu {
                reason: format!("the metrics files: {error:?}"),
            }
            .build()
        })
    }
}

/// Which backend a store opens.
#[derive(Clone, Debug)]
pub enum BackendSettings {
    /// A SQLite file, for development and drills.
    Sqlite { path: PathBuf },
    /// A PostgreSQL database, for production.
    Postgres(PostgresSettings),
}

impl BackendSettings {
    /// Whether the database is a SQLite file.
    pub fn is_sqlite(&self) -> bool {
        matches!(self, BackendSettings::Sqlite { .. })
    }
}

/// Opens the database the settings name, for a store that serves it.
pub fn open(settings: &BackendSettings, clock: Arc<dyn Clock>) -> Result<Database> {
    open_for(settings, clock, Purpose::Serve)
}

/// Opens the database the settings name for `purpose`.
pub fn open_for(
    settings: &BackendSettings,
    clock: Arc<dyn Clock>,
    purpose: Purpose,
) -> Result<Database> {
    Ok(match settings {
        BackendSettings::Sqlite { path } => {
            Database::Sqlite(SqliteDatabase::open_for(path, clock, purpose)?)
        }
        BackendSettings::Postgres(settings) => {
            let db = PostgresDatabase::open_for(settings.clone(), purpose)?;
            Database::Postgres(Box::new(db))
        }
    })
}

/// Declares the layout in the empty database the settings name, and runs `body` in the same
/// transaction: it holds what `body` wrote, or nothing. A database that holds a table is refused.
pub fn fill(
    settings: &BackendSettings,
    clock: Arc<dyn Clock>,
    body: &mut dyn FnMut(&mut dyn Tx) -> Result<()>,
) -> Result<()> {
    match settings {
        BackendSettings::Sqlite { path } => SqliteDatabase::fill(path, clock, body),
        BackendSettings::Postgres(settings) => PostgresDatabase::fill(settings.clone(), body),
    }
}

/// The text of a file only its owner can read: at most 16 KiB, and never through a link.
pub fn read_secret_text(path: &Path) -> Result<String> {
    let bytes = agentrun_secret_file::read_secret_file(path).context(SecretFileSnafu)?;
    String::from_utf8(bytes).map_err(|_| {
        ConfigSnafu {
            reason: format!("{} is not text", path.display()),
        }
        .build()
    })
}

/// Reads one secret from a file only its owner can read; surrounding whitespace is dropped.
pub fn read_secret(path: &Path) -> Result<String> {
    let secret = read_secret_text(path)?.trim().to_owned();
    if secret.is_empty() {
        let reason = format!("{} is empty", path.display());
        return ConfigSnafu { reason }.fail();
    }
    Ok(secret)
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
