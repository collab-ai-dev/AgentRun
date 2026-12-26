//! Who may read a process's metrics. They name the cell's load and its tenants' use, so a listener
//! that other hosts reach asks for a token, or its settings say in so many words that it asks for
//! none.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_secret_file::{FileMarks, Token, read_secret_file};
use http::HeaderMap;
use http::header::AUTHORIZATION;
use parking_lot::Mutex;
use snafu::{ResultExt, ensure};
use subtle::ConstantTimeEq;

use crate::error::{AccessSnafu, Error, TokenFileSnafu, TokenListSnafu};

/// How long a scrape goes by the last look at the token file.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// The most tokens one file holds: the one in use, and those that a rotation brings or retires.
const MAX_TOKENS: usize = 8;

/// Who a metrics listener answers. The default is a listener on the loopback that asks for nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetricsAccess {
    /// The secret file of the scraper's bearer tokens, one a line. Read again when it changes.
    pub token_file: Option<PathBuf>,
    /// Whether a listener that other hosts reach answers whoever asks.
    pub is_open: bool,
}

impl MetricsAccess {
    /// Refuses settings that leave a listener at `listen` open by omission, or that say both.
    pub fn check(&self, listen: SocketAddr) -> Result<(), Error> {
        ensure!(
            !(self.is_open && self.token_file.is_some()),
            AccessSnafu {
                listen,
                reason: "it has a token file and is said to be open",
            }
        );
        ensure!(
            self.is_open || self.token_file.is_some() || listen.ip().is_loopback(),
            AccessSnafu {
                listen,
                reason: "other hosts reach it, and it has no token file and is not said to be open",
            }
        );
        Ok(())
    }

    /// Reads the token file, where one is named, as a listener does at its start.
    pub fn check_file(&self) -> Result<(), Error> {
        self.gate().map(drop)
    }

    /// The gate of the settings; none where every caller is answered.
    pub(crate) fn gate(&self) -> Result<Option<Gate>, Error> {
        self.token_file.as_deref().map(Gate::read).transpose()
    }
}

/// The tokens a listener takes, kept as its file has them.
pub(crate) struct Gate {
    file: PathBuf,
    held: Mutex<Held>,
}

struct Held {
    marks: FileMarks,
    looked: Instant,
    tokens: Vec<Token>,
}

impl Gate {
    fn read(file: &Path) -> Result<Self, Error> {
        // The marks come first: what changes during the read shows at the next look.
        let marks = FileMarks::of([file]);
        Ok(Gate {
            file: file.to_owned(),
            held: Mutex::new(Held {
                marks,
                looked: Instant::now(),
                tokens: read_tokens(file)?,
            }),
        })
    }

    /// Whether `headers` present one of the tokens. Looks at the file, so it runs where blocking is
    /// allowed.
    pub(crate) fn admits(&self, headers: &HeaderMap) -> bool {
        let Some(presented) = bearer(headers) else {
            return false;
        };
        let mut held = self.held.lock();
        if held.looked.elapsed() >= LOOK_EVERY {
            self.look(&mut held);
        }
        held.tokens.iter().fold(false, |is_one, token| {
            is_one | bool::from(token.get().as_bytes().ct_eq(presented.as_bytes()))
        })
    }

    /// Takes the file's tokens where it changed. A file that is refused leaves the tokens in use,
    /// and is logged once.
    fn look(&self, held: &mut Held) {
        held.looked = Instant::now();
        let marks = held.marks.again();
        if marks == held.marks {
            return;
        }
        held.marks = marks;
        match read_tokens(&self.file) {
            Ok(tokens) => {
                held.tokens = tokens;
                tracing::info!(file = %self.file.display(), "the scraper's tokens were read again");
            }
            Err(error) => {
                tracing::error!(%error, "the scraper's token file is refused, and the tokens in use stay");
            }
        }
    }
}

/// The tokens of `file`, one a line.
fn read_tokens(file: &Path) -> Result<Vec<Token>, Error> {
    let bytes = read_secret_file(file).context(TokenFileSnafu)?;
    let text = String::from_utf8_lossy(&bytes);
    let tokens = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(Token::parse)
        .collect::<Result<Vec<_>, _>>()
        .context(TokenFileSnafu)?;
    ensure!(
        (1..=MAX_TOKENS).contains(&tokens.len()),
        TokenListSnafu {
            path: file,
            found: tokens.len(),
            most: MAX_TOKENS,
        }
    );
    Ok(tokens)
}

/// The bearer token that `headers` present.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|token| !token.is_empty())
}

#[cfg(test)]
#[path = "access.test.rs"]
mod tests;
