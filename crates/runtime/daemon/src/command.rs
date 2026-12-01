//! `agentrund`'s command forms. One binary runs as three processes, each a systemd unit of its
//! own, and as the confined egress workers; the other forms check, qualify or set the host up and
//! exit.
//!
//! | Form | Process |
//! |---|---|
//! | `--config FILE` | the control process |
//! | `remote --config FILE` | the remote process |
//! | `net --config FILE` | the network process |
//! | `egress --settings FILE --id UUID --socket PATH` | an egress worker |
//! | `--dev [DIR] [--listen ADDR]` | the development profile on the simulated backend |
//! | `--check --config FILE` | validate the node file and exit |
//! | `--doctor [--json] [--config FILE]` | qualify the host, print the report and exit |
//! | `--setup-host [--config FILE]` | set the host up once, as root, and exit |
//!
//! The parser is strict: a flag a form does not take, a repeated flag or a stray word refuses the
//! command line, so a unit that passes one fails its check.

use std::net::SocketAddr;
use std::path::PathBuf;

use agentrun_identity::Uuid;

/// One command form of `agentrund`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Run the control process over a node file.
    Run {
        /// The node file.
        config: PathBuf,
    },
    /// Run the development profile: a standalone node on the simulated backend, every directory
    /// under `root`, listening on `listen`.
    Dev {
        /// The root of every directory.
        root: PathBuf,
        /// The control listener.
        listen: SocketAddr,
    },
    /// Validate a node file, print the result and exit.
    Check {
        /// The node file.
        config: PathBuf,
    },
    /// Probe the host, print the report and exit.
    Doctor {
        /// The node file whose binaries and directories the probes read.
        config: Option<PathBuf>,
        /// Print JSON.
        json: bool,
    },
    /// Set the host up to fit the node file, never lowering a limit, and exit.
    SetupHost {
        /// The node file; its defaults where absent.
        config: Option<PathBuf>,
    },
    /// Run the remote process over a node file.
    Remote {
        /// The node file.
        config: PathBuf,
    },
    /// Run the network process over a node file.
    Net {
        /// The node file.
        config: PathBuf,
    },
    /// Run an egress worker of one group.
    Egress {
        /// The version's settings file.
        settings: PathBuf,
        /// The group's ID.
        id: Uuid,
        /// The management socket the worker binds.
        socket: PathBuf,
    },
}

impl Command {
    /// The form's name, as a unit's `ExecStart` names it.
    pub const fn form(&self) -> &'static str {
        match self {
            Command::Run { .. } => "control",
            Command::Dev { .. } => "dev",
            Command::Check { .. } => "check",
            Command::Doctor { .. } => "doctor",
            Command::SetupHost { .. } => "setup-host",
            Command::Remote { .. } => "remote",
            Command::Net { .. } => "net",
            Command::Egress { .. } => "egress",
        }
    }
}

/// The usage text.
pub const USAGE: &str = "usage: agentrund --config <file>
       agentrund remote --config <file>
       agentrund net --config <file>
       agentrund egress --settings <file> --id <uuid> --socket <path>
       agentrund --dev [<dir>] [--listen <addr>]
       agentrund --check --config <file>
       agentrund --doctor [--json] [--config <file>]
       agentrund --setup-host [--config <file>]";

/// The development profile's control listener.
pub const DEV_LISTEN: &str = "127.0.0.1:7070";

/// The development profile's root where none is named.
pub const DEV_ROOT: &str = "agentrun-dev";

/// A flag of a form: its name and whether a value follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flag {
    /// The flag, with its dashes.
    pub name: &'static str,
    /// Whether the next word is its value.
    pub takes_value: bool,
}

const fn flag(name: &'static str) -> Flag {
    Flag {
        name,
        takes_value: false,
    }
}

const fn valued(name: &'static str) -> Flag {
    Flag {
        name,
        takes_value: true,
    }
}

/// The flags of the forms without a subcommand.
pub const CONTROL_FLAGS: &[Flag] = &[
    valued("--config"),
    flag("--check"),
    flag("--doctor"),
    flag("--json"),
    flag("--setup-host"),
    flag("--dev"),
    valued("--listen"),
];

/// Each subcommand and the flags it takes.
pub const SUBCOMMANDS: &[(&str, &[Flag])] = &[
    ("remote", &[valued("--config")]),
    ("net", &[valued("--config")]),
    (
        "egress",
        &[valued("--settings"), valued("--id"), valued("--socket")],
    ),
];

/// The words of a command line, each flag with its value.
#[derive(Debug, Default)]
struct Words {
    flags: Vec<(&'static str, Option<String>)>,
    /// The one word after `--dev` that is not a flag.
    dev_root: Option<String>,
}

impl Words {
    fn read(args: &[String], flags: &[Flag], dev_root: bool) -> Result<Words, String> {
        let mut words = Words::default();
        let mut at = 0;
        while let Some(arg) = args.get(at) {
            at += 1;
            let Some(known) = flags.iter().find(|f| f.name == arg) else {
                let after_dev = dev_root
                    && words.dev_root.is_none()
                    && !arg.starts_with('-')
                    && args
                        .get(at.wrapping_sub(2))
                        .is_some_and(|prev| prev == "--dev");
                if after_dev {
                    words.dev_root = Some(arg.clone());
                    continue;
                }
                return Err(format!("{arg}: not a flag of this form\n{USAGE}"));
            };
            if words.flags.iter().any(|(name, _)| *name == known.name) {
                return Err(format!("{} is given twice", known.name));
            }
            let value = if known.takes_value {
                let value = args
                    .get(at)
                    .filter(|value| !value.starts_with("--"))
                    .ok_or_else(|| format!("{} needs a value", known.name))?;
                at += 1;
                Some(value.clone())
            } else {
                None
            };
            words.flags.push((known.name, value));
        }
        Ok(words)
    }

    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(flag, _)| *flag == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(flag, _)| *flag == name)
            .and_then(|(_, value)| value.as_deref())
    }

    fn path(&self, name: &str) -> Option<PathBuf> {
        self.value(name).map(PathBuf::from)
    }

    fn required(&self, name: &str, form: &str) -> Result<PathBuf, String> {
        self.path(name)
            .ok_or_else(|| format!("{form} needs {name} <value>"))
    }

    /// Refuses every flag but `allowed`.
    fn only(&self, form: &str, allowed: &[&str]) -> Result<(), String> {
        match self.flags.iter().find(|(flag, _)| !allowed.contains(flag)) {
            Some((flag, _)) => Err(format!("{form} does not take {flag}")),
            None => Ok(()),
        }
    }
}

/// Parses the command line (without the program name).
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let args: Vec<String> = args.into_iter().collect();
    if let Some(first) = args.first().filter(|first| !first.starts_with('-')) {
        let Some((name, flags)) = SUBCOMMANDS.iter().find(|(name, _)| name == first) else {
            return Err(format!("{first}: not a command of agentrund\n{USAGE}"));
        };
        let words = Words::read(&args[1..], flags, false)?;
        return match *name {
            "remote" => Ok(Command::Remote {
                config: words.required("--config", "remote")?,
            }),
            "net" => Ok(Command::Net {
                config: words.required("--config", "net")?,
            }),
            _ => {
                let id = words
                    .value("--id")
                    .ok_or("egress needs --id <uuid>")?
                    .parse::<Uuid>()
                    .map_err(|error| format!("--id: {error}"))?;
                Ok(Command::Egress {
                    settings: words.required("--settings", "egress")?,
                    id,
                    socket: words.required("--socket", "egress")?,
                })
            }
        };
    }
    let words = Words::read(&args, CONTROL_FLAGS, true)?;
    let config = words.path("--config");
    if words.has("--doctor") {
        words.only("--doctor", &["--doctor", "--json", "--config"])?;
        return Ok(Command::Doctor {
            config,
            json: words.has("--json"),
        });
    }
    if words.has("--setup-host") {
        words.only("--setup-host", &["--setup-host", "--config"])?;
        return Ok(Command::SetupHost { config });
    }
    if words.has("--check") {
        words.only("--check", &["--check", "--config"])?;
        return config
            .map(|config| Command::Check { config })
            .ok_or_else(|| "--check needs --config <file>".to_owned());
    }
    if words.has("--dev") {
        words.only("--dev", &["--dev", "--listen"])?;
        let listen = words
            .value("--listen")
            .unwrap_or(DEV_LISTEN)
            .parse()
            .map_err(|error| format!("--listen: {error}"))?;
        return Ok(Command::Dev {
            root: PathBuf::from(words.dev_root.as_deref().unwrap_or(DEV_ROOT)),
            listen,
        });
    }
    words.only("the control process", &["--config"])?;
    config
        .map(|config| Command::Run { config })
        .ok_or_else(|| USAGE.to_owned())
}

#[cfg(test)]
#[path = "command.test.rs"]
mod tests;
