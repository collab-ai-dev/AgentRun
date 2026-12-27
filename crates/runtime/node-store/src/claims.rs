//! The rows that claim checkpoint directories, read and mended beside a running node: a row the
//! node cannot read keeps its sweep from deleting anything, and an operator removes it.

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use snafu::{IntoError, ResultExt};

use crate::backend::{self, node_sql};
use crate::config::node_path;
use crate::error::{IoSnafu, Result, SqliteSnafu, StoreError};
use crate::layout::{self, LayoutState, NODE_LAYOUT};
use crate::record::StoredClaim;

/// The database's name for errors.
const DATABASE: &str = "node";

/// The claims of a node's store, opened by another process than the node's.
pub struct ClaimsFile {
    path: PathBuf,
    conn: Connection,
}

impl std::fmt::Debug for ClaimsFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClaimsFile")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn sql(what: &'static str) -> impl FnOnce(rusqlite::Error) -> StoreError {
    move |error| {
        SqliteSnafu {
            database: DATABASE,
            what,
        }
        .into_error(error)
    }
}

impl ClaimsFile {
    /// Opens the claims of the store in `system_dir`: no store is made there, and one of another
    /// layout is refused.
    pub fn open(system_dir: &Path) -> Result<ClaimsFile> {
        let path = node_path(system_dir);
        std::fs::metadata(&path).context(IoSnafu {
            what: "read",
            path: path.clone(),
        })?;
        let conn = backend::open_beside(&path).map_err(sql("open"))?;
        let (found, populated) = backend::layout(&conn).map_err(sql("read the layout"))?;
        match layout::check(&path, found, populated, NODE_LAYOUT)? {
            LayoutState::Current => Ok(ClaimsFile { path, conn }),
            LayoutState::Empty => Err(layout::unreadable(&path, "it holds no table".to_owned())),
        }
    }

    /// Every claim as it is stored; `ended` are the phases of the jobs that claim nothing more.
    pub fn read(&self, ended: &[&str]) -> Result<Vec<StoredClaim>> {
        node_sql::claims(&self.conn, ended).map_err(sql("read the claims"))
    }

    /// Removes `claim` while its row still holds the body that was read; answers whether it did.
    pub fn delete(&self, claim: &StoredClaim) -> Result<bool> {
        node_sql::delete_claim(&self.conn, claim).map_err(sql("delete a claim"))
    }
}

#[cfg(test)]
#[path = "claims.test.rs"]
mod tests;
