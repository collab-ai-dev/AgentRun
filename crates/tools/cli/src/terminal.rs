//! The local terminal of `sandbox pty`: raw mode while the session runs, and its size.

use std::io::IsTerminal;

use rustix::termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr};

/// Raw mode on standard input until dropped: every key reaches the guest's terminal as typed.
#[derive(Debug)]
pub struct RawMode {
    saved: Termios,
}

impl RawMode {
    /// Puts standard input in raw mode where it is a terminal; `None` where it is not.
    pub fn enable() -> std::io::Result<Option<RawMode>> {
        let stdin = std::io::stdin();
        if !stdin.is_terminal() {
            return Ok(None);
        }
        let saved = tcgetattr(&stdin)?;
        let mut raw = saved.clone();
        raw.make_raw();
        tcsetattr(&stdin, OptionalActions::Now, &raw)?;
        Ok(Some(RawMode { saved }))
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // The terminal is restored as it was; a failure leaves nothing more to do.
        let _ = tcsetattr(std::io::stdin(), OptionalActions::Now, &self.saved);
    }
}

/// The size of the terminal standard output is: rows and columns, each at least 1.
pub fn size() -> Option<(u32, u32)> {
    let stdout = std::io::stdout();
    if !stdout.is_terminal() {
        return None;
    }
    let size = tcgetwinsize(&stdout).ok()?;
    (size.ws_row > 0 && size.ws_col > 0).then(|| (u32::from(size.ws_row), u32::from(size.ws_col)))
}

/// The terminal size a session opens with: the options, else this terminal's, else 24 by 80.
pub fn initial_size(
    rows: Option<u32>,
    cols: Option<u32>,
    terminal: Option<(u32, u32)>,
) -> (u32, u32) {
    let (terminal_rows, terminal_cols) = terminal.unwrap_or((24, 80));
    (
        rows.filter(|rows| *rows > 0).unwrap_or(terminal_rows),
        cols.filter(|cols| *cols > 0).unwrap_or(terminal_cols),
    )
}

#[cfg(test)]
#[path = "terminal.test.rs"]
mod tests;
