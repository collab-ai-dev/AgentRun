//! The node's systemd units read back: a unit file's sections and assignments, and the command
//! form its `ExecStart` runs, parsed by the binary's own parser so a unit that passes a flag the
//! binary does not take is refused.

use crate::command::{Command, parse};

/// A unit file (or a drop-in): its sections, each with its assignments in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitFile {
    sections: Vec<(String, Vec<(String, String)>)>,
}

impl UnitFile {
    /// Parses a unit file: `[Section]` headers, `Key=Value` assignments, `#` and `;` comments,
    /// and lines continued by a trailing backslash.
    pub fn parse(text: &str) -> Result<UnitFile, String> {
        let mut file = UnitFile::default();
        let mut pending = String::new();
        for (number, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if pending.is_empty() && (line.is_empty() || line.starts_with(['#', ';'])) {
                continue;
            }
            if let Some(continued) = line.strip_suffix('\\') {
                pending.push_str(continued);
                pending.push(' ');
                continue;
            }
            pending.push_str(line);
            let line = std::mem::take(&mut pending);
            let line = line.trim();
            if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                file.sections.push((section.to_owned(), Vec::new()));
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("line {}: not an assignment: {line}", number + 1))?;
            let Some((_, assignments)) = file.sections.last_mut() else {
                return Err(format!(
                    "line {}: an assignment outside a section",
                    number + 1
                ));
            };
            assignments.push((key.trim().to_owned(), value.trim().to_owned()));
        }
        if !pending.is_empty() {
            return Err("the file ends inside a continued line".to_owned());
        }
        Ok(file)
    }

    /// The section names, in order.
    pub fn sections(&self) -> Vec<&str> {
        self.sections
            .iter()
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Every value of `key` in `section`, in order.
    pub fn all(&self, section: &str, key: &str) -> Vec<&str> {
        self.sections
            .iter()
            .filter(|(name, _)| name == section)
            .flat_map(|(_, assignments)| assignments.iter())
            .filter(|(held, _)| held == key)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    /// The value of `key` in `section` that holds: the last one.
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.all(section, key).last().copied()
    }

    /// The command form the unit's `ExecStart` runs.
    pub fn command(&self) -> Result<Command, String> {
        let starts = self.all("Service", "ExecStart");
        let [exec] = starts.as_slice() else {
            return Err(format!("{} ExecStart lines, not one", starts.len()));
        };
        exec_command(exec)
    }
}

/// The words of an `ExecStart` value, its prefixes (`-`, `@`, `+`, `!`, `:`) taken off the
/// program.
pub fn exec_words(exec: &str) -> Vec<String> {
    let mut words: Vec<String> = exec.split_whitespace().map(str::to_owned).collect();
    if let Some(program) = words.first_mut() {
        *program = program
            .trim_start_matches(['-', '@', '+', '!', ':'])
            .to_owned();
    }
    words
}

/// The command form an `ExecStart` value runs: its program must be `agentrund` by absolute
/// path, and its arguments a command line the binary accepts.
pub fn exec_command(exec: &str) -> Result<Command, String> {
    let words = exec_words(exec);
    let Some((program, args)) = words.split_first() else {
        return Err("an empty ExecStart".to_owned());
    };
    if !program.starts_with('/') || !program.ends_with("/agentrund") {
        return Err(format!("{program} is not agentrund by absolute path"));
    }
    parse(args.iter().cloned())
}

#[cfg(test)]
#[path = "units.test.rs"]
mod tests;
