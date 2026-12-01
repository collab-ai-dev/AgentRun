//! A Windows process's command line and environment block, built from an explicit argv and
//! environment.
//!
//! The command line follows the rules the C runtime parses it by: an argument is quoted only
//! when it needs it (it is empty or holds a space, a tab, a newline, a vertical tab or a quote),
//! so a switch such as `/c` reaches its program as written; inside quotes, a run of backslashes
//! before a quote is doubled and the quote escaped, and a run before the closing quote doubled.
//!
//! The environment block is `NAME=VALUE` strings in UTF-16, each ended by a NUL and the block by
//! another, sorted by name without regard to case as Windows requires; a request's names replace
//! the service's names that differ only in case.

use std::collections::BTreeMap;

use agentrun_guest_wire::AgentError;

use crate::refusal::invalid;

/// The longest command line Windows takes, in UTF-16 units, its NUL included.
pub const MAX_COMMAND_LINE_UNITS: usize = 32_767;

/// Whether an argument needs quotes to reach its program as one argument, unchanged.
fn needs_quotes(arg: &str) -> bool {
    arg.is_empty() || arg.contains([' ', '\t', '\n', '\u{0b}', '"'])
}

/// Appends one argument, quoted only where it needs it.
fn push_arg(out: &mut String, arg: &str) {
    if !needs_quotes(arg) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                // The backslashes before a quote and the quote itself are escaped.
                out.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    // The backslashes before the closing quote are doubled so that it stays a quote.
    out.extend(std::iter::repeat_n('\\', backslashes));
    out.push('"');
}

/// The command line of `argv`, as text.
pub fn command_line_text(argv: &[String]) -> String {
    let mut out = String::new();
    for (index, arg) in argv.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        push_arg(&mut out, arg);
    }
    out
}

/// The command line of `argv` in UTF-16 with its NUL: refused past Windows' bound.
pub fn command_line(argv: &[String]) -> Result<Vec<u16>, AgentError> {
    let mut units: Vec<u16> = command_line_text(argv).encode_utf16().collect();
    units.push(0);
    if units.len() > MAX_COMMAND_LINE_UNITS {
        return Err(invalid(format!(
            "the command line is {} UTF-16 units; Windows takes {MAX_COMMAND_LINE_UNITS}",
            units.len()
        )));
    }
    Ok(units)
}

/// A name as Windows compares it: without regard to case.
fn fold(name: &str) -> String {
    name.chars().flat_map(char::to_uppercase).collect()
}

/// The environment a process starts with: `base` (the service's own) with `overrides` (the
/// request's) over it, a request's name replacing every base name equal to it without regard to
/// case; sorted as Windows requires.
pub fn merged_environment(
    base: impl IntoIterator<Item = (String, String)>,
    overrides: Option<&BTreeMap<String, String>>,
) -> Vec<(String, String)> {
    let mut merged: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (name, value) in base {
        merged.insert(fold(&name), (name, value));
    }
    for (name, value) in overrides.into_iter().flatten() {
        merged.insert(fold(name), (name.clone(), value.clone()));
    }
    merged.into_values().collect()
}

/// The UTF-16 environment block of `environment`: each `NAME=VALUE` ended by a NUL, and the
/// block by another.
pub fn environment_block(environment: &[(String, String)]) -> Vec<u16> {
    let mut block = Vec::new();
    for (name, value) in environment {
        block.extend(name.encode_utf16());
        block.push(u16::from(b'='));
        block.extend(value.encode_utf16());
        block.push(0);
    }
    if environment.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

/// `text` in UTF-16 with a NUL, for a Windows call.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
#[path = "command_line.test.rs"]
mod tests;
