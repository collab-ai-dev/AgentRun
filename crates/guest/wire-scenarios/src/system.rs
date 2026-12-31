//! What differs between the guests' systems: their commands and their paths.

const CMD: &str = r"C:\Windows\System32\cmd.exe";
const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";

/// Whose commands a guest runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commands {
    /// A shell and the tools of a Unix.
    Unix,
    /// The programs every Windows carries.
    Windows,
}

/// One guest's system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System {
    /// Its commands.
    pub commands: Commands,
    /// A directory of the guest the scenarios may write to, without a separator at its end.
    pub directory: String,
}

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_string()).collect()
}

impl System {
    /// Writes `out` and `err` with no newline, then exits with `status`.
    pub(crate) fn output(&self, out: &str, err: &str, status: i64) -> Vec<String> {
        match self.commands {
            Commands::Unix => argv(&[
                "/bin/sh",
                "-c",
                &format!("printf %s '{out}'; printf %s '{err}' >&2; exit {status}"),
            ]),
            Commands::Windows => powershell(&format!(
                "[Console]::Out.Write('{out}');[Console]::Error.Write('{err}');exit {status}"
            )),
        }
    }

    /// Exits with 0, as cheaply as the system can.
    pub(crate) fn succeed(&self) -> Vec<String> {
        match self.commands {
            Commands::Unix => argv(&["/bin/sh", "-c", "exit 0"]),
            Commands::Windows => argv(&[CMD, "/d", "/c", "exit /b 0"]),
        }
    }

    /// Copies its input to its output until the input ends.
    pub(crate) fn copy_input(&self) -> Vec<String> {
        match self.commands {
            Commands::Unix => argv(&["/bin/cat"]),
            Commands::Windows => powershell(
                "$i=[Console]::OpenStandardInput();$o=[Console]::OpenStandardOutput();\
                 $i.CopyTo($o);$o.Flush()",
            ),
        }
    }

    /// Removes the file at `path`.
    pub(crate) fn remove(&self, path: &str) -> Vec<String> {
        match self.commands {
            Commands::Unix => argv(&["/bin/rm", "-f", path]),
            Commands::Windows => argv(&[CMD, "/d", "/c", "del", "/q", path]),
        }
    }

    /// The path of the file `name`.
    pub(crate) fn path(&self, name: &str) -> String {
        match self.commands {
            Commands::Unix => format!("{}/{name}", self.directory),
            Commands::Windows => format!("{}\\{name}", self.directory),
        }
    }
}

fn powershell(command: &str) -> Vec<String> {
    argv(&[
        POWERSHELL,
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        command,
    ])
}

#[cfg(test)]
#[path = "system.test.rs"]
mod tests;
