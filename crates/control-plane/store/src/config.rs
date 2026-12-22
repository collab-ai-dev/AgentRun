//! Opening a database: the backend, where it is, and the secrets read from files only their owner
//! can read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_metrics::ExportSettings;
use agentrun_telemetry::{DEFAULT_PERIODIC_INTERVAL_SECS, ExportSection, PeriodicSection};
use snafu::ResultExt;

use crate::backend::postgres::{PostgresDatabase, PostgresSettings, Transport};
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Clock, Database};
use crate::error::{ConfigSnafu, ReadFileSnafu, Result};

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
    /// How the store reaches PostgreSQL.
    #[arg(long, value_enum, default_value = "tls")]
    pub postgres_transport: TransportKind,
    /// The CA file a `tls` transport checks the server against.
    #[arg(long)]
    pub postgres_ca_file: Option<PathBuf>,
    /// The schema the store's tables live in.
    #[arg(long, default_value = "agentrun")]
    pub postgres_schema: String,
}

impl DatabaseFlags {
    /// The backend settings the flags name, the connection string read from its file.
    pub fn settings(&self, call_threads: usize, replicas: usize) -> Result<BackendSettings> {
        let refuse = |reason: &str| ConfigSnafu { reason }.fail();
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
                let transport = match self.postgres_transport {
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
                    schema: self.postgres_schema.clone(),
                    call_threads,
                    replicas,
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

/// Opens the database the settings name.
pub fn open(settings: &BackendSettings, clock: Arc<dyn Clock>) -> Result<Database> {
    match settings {
        BackendSettings::Sqlite { path } => {
            Ok(Database::Sqlite(SqliteDatabase::open(path, clock)?))
        }
        BackendSettings::Postgres(settings) => Ok(Database::Postgres(Box::new(
            PostgresDatabase::open(settings.clone())?,
        ))),
    }
}

/// Reads a secret from a file only its owner can read; surrounding whitespace is dropped.
pub fn read_secret(path: &Path) -> Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(path).context(ReadFileSnafu { path })?;
        if meta.permissions().mode() & 0o077 != 0 {
            return ConfigSnafu {
                reason: format!("{} may be read by others than its owner", path.display()),
            }
            .fail();
        }
    }
    let text = std::fs::read_to_string(path).context(ReadFileSnafu { path })?;
    let secret = text.trim().to_owned();
    if secret.is_empty() {
        return ConfigSnafu {
            reason: format!("{} is empty", path.display()),
        }
        .fail();
    }
    Ok(secret)
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
