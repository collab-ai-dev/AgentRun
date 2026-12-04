//! The `--log` line of a failed command: JSON `{"level":"error","msg":...,"time":...}` or text
//! `<time> level=error msg=<quoted>`, the time in RFC 3339 with 9 fraction digits.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;

use crate::cli::LogFormat;

/// A JSON string of a text.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The line of an error at a time.
pub fn line(format: LogFormat, time: &str, message: &str) -> String {
    match format {
        LogFormat::Json => format!(
            "{{\"level\":\"error\",\"msg\":{},\"time\":{}}}\n",
            quoted(message),
            quoted(time)
        ),
        LogFormat::Text => format!("{time} level=error msg={}\n", quoted(message)),
    }
}

/// Appends an error line to the log; a log that cannot be written loses the line.
pub fn append(path: &Path, format: LogFormat, message: &str) {
    let text = line(format, &crate::state::now_rfc3339(), message);
    if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(path) {
        let _ = f.write_all(text.as_bytes());
    }
}

#[cfg(test)]
#[path = "log.test.rs"]
mod tests;
